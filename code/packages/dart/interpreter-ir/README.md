# coding_adventures_interpreter_ir (Dart)

InterpreterIR bytecode model: instructions with operands and
profiling state, functions, modules with validation, the standard
operation registry, and versioned binary serialisation. The Dart
lane of the Rust `interpreter-ir` crate.

```dart
import 'package:coding_adventures_interpreter_ir/interpreter_ir.dart';

final module = IIRModule(name: 'add.bas', language: 'basic');
module.addOrReplace(IIRFunction(
  name: 'main',
  params: [],
  returnType: 'void',
  instructions: [
    IIRInstr(op: 'const', dest: 'v', srcs: [OpInt(41)], typeHint: 'i64'),
  ],
));
print(module.validate()); // [] — valid
final bytes = serialise(module);
print(deserialise(bytes).name); // add.bas
```

## API

- [Operand] — sealed operand hierarchy (`Var`, `Int`, `Float`,
  `Bool`, `Str`, `Bytes`) with literal accessors and exact
  display (Rust float formatting, hex-escaped byte literals).
- [IIRInstr] — one instruction with profiling fields
  (`observe` via [IIRInstr.recordObservation]), inline-cache
  slots, and exact display.
- [IIRFunction]/[FunctionTypeStatus] — functions with inferred
  tiers, label lookup, and call counters.
- [SlotState]/[SlotKind] — feedback-slot state machine with
  wrapping 32-bit counters.
- [SourceLoc] — clamped source positions with a synthetic
  sentinel.
- [IIRExport]/[IIRImport] — module linking declarations.
- Opcodes (`opcodes.dart`) — category predicates, type-string
  helpers, and trap tables.
- Registry (`op_registry.dart`) — [standardOps] with lookup,
  name rules, and backend table checking
  ([checkOpSupportTable] throws [FormatException]).
- [IIRModule] — validation, string ceilings, exports/imports,
  and display.
- Serialise (`serialise.dart`) — [serialise]/[deserialise]
  (versions 1.0–1.3) with [DeserialiseError]; Rust-compatible
  UTF-8 error texts.
- [ExceptionKind] helpers — `kindMatches`, trap ids, `CATCH_ANY`.

Integers are 64-bit (`int`, exactly the reference's `i64`/`u32`
domains with matching wrap and clamp rules); out-of-domain
writes fail closed with explicit errors.

## Validation

- **Unit** (`test/source_loc_test.dart`,
  `test/slot_state_test.dart`, `test/exception_kind_test.dart`,
  `test/instr_test.dart`, `test/function_test.dart`,
  `test/module_exports_test.dart`, `test/opcodes_test.dart`,
  `test/op_registry_test.dart`, `test/module_test.dart`,
  `test/serialise_test.dart`): mirrors all 149 reference tests.
- **Edge** (`test/edge_test.dart`): 47 tests — clamping and
  equality corners, accessor coverage, float display, exact
  instruction/registry/module displays, name rules, module
  error shapes, and every deserialiser error path.
- **Property** (`test/prop_test.dart`): 5 seeded properties over
  the in-lane `pbt` package — byte-identical round-trips,
  validation determinism, error-name bounds, trap-id inverses,
  and matcher laws.
- **Fuzz** (`test/fuzz_test.dart`): 2,000-iteration campaign over
  the in-lane `fuzz` package; modules round-trip, validation
  is deterministic, and only [DeserialiseError] escapes
  mutated streams.
- **Differential**: 1,000 recipe cases plus 1,000 mutated-stream
  cases against the compiled Rust reference through twin
  drivers, byte-comparing serialised bytes, validation errors,
  displays (including float formatting), lookups, slots,
  locations, registry verdicts, and decode outcomes: zero
  mismatches.
- **Coverage**: 100% lines, all 448 branches hit, and all
  callable functions. The only `FN` records without hit data
  are the four implicit enum constructors (`SlotKind`,
  `OpKind`, `OpFamily`, `FunctionTypeStatus`), which run only
  as compile-time const evaluation and cannot be invoked from
  Dart code (the coverage tool records the declaration but no
  hit, and ignore comments cannot remove `FN` records).
