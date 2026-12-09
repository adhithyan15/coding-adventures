# coding_adventures_wolfram_vm (Dart)

Wolfram's v0 interpreter: executes `IIRModule`s against the
dynval-runtime value model and returns a `LispyValue`. The Dart
lane of the Rust `wolfram-vm` crate.

```dart
import 'package:coding_adventures_wolfram_vm/wolfram_vm.dart';
import 'package:coding_adventures_interpreter_ir/interpreter_ir.dart';

final main = IIRFunction(
    name: 'main',
    params: [],
    returnType: 'any',
    instructions: [
      IIRInstr(
          op: 'const',
          dest: 'v0',
          srcs: [const OpInt(42)],
          typeHint: 'i64'),
      IIRInstr(op: 'ret', srcs: [const OpVar('v0')], typeHint: 'any'),
    ]);
final module = IIRModule(name: 'demo', language: 'wolfram');
module.functions.add(main);
module.entryPoint = 'main';

final result = run(module); // LispyValue int 42
```

## API

- [run]/[runWithBudget] — execute a module's entry-point function
  under the default (or an explicit) instruction budget.
- [defaultInstructionBudget] — 10,000,000 steps.
- [VmError] — the sealed failure type: [NoEntryPoint],
  [UnknownFunction], [FellOffEnd], [UnsupportedOp], [Malformed],
  [UndefinedRegister], [UnknownBuiltin], [Runtime],
  [InstructionBudgetExceeded], [IntegerOutOfRange].

The v0 instruction set is `const` (int literals, the nil
sentinel, interned symbols), `call_builtin` (`+`, `-`, `*`, `/`,
`cons`, `car`, `cdr` dispatched to dynval-runtime), and `ret`.

Porting notes: the reference's `Result<_, VmError>` throws
instead; `u64` budgets are non-negative `int`s. Error texts are
byte-exact, including Rust `{:?}` quoting of names (short forms
plus `\u{hex}` per a scalar table probed against `rustc`;
unassigned scalars are the one known boundary) and the em dash
in the budget message.

## Validation

- **Unit** (`test/vm_test.dart`): mirrors all 15 reference tests.
- **Edge** (`test/edge_test.dart`): 16 tests — `*`/`car`/`cdr`
  through the VM, truncating division, immediate `ret`, const
  and value-position operand rejections,
  zero-without-nil-hint, missing dests and sources, negative
  range rejection, empty functions, exact budget boundaries,
  all eleven error texts, `{:?}` escaping, and value equality.
- **Property** (`test/prop_test.dart`): 3 seeded properties over
  the in-lane `pbt` package — run determinism, budget
  exactness, and literal round-trips with boundary rejection.
- **Fuzz** (`test/fuzz_test.dart`): 2,000-iteration campaign over
  the in-lane `fuzz` package; hostile bytes build module soup
  and the model asserts totality and determinism.
- **Differential**: 2 × 1,000 generated modules (two seeds)
  against the Rust reference through twin drivers, comparing
  structural values and errors: zero mismatches.
- **Coverage**: 100% lines, all branches hit, and all callable
  functions.
