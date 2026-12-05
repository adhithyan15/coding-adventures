# coding_adventures_constraint_vm (Dart)

The Constraint-VM instruction-stream executor: walks a program one
opcode at a time and drives the solver engine, accumulating state
(asserted predicates, push/pop scope stack). The Dart lane of the
Rust `constraint-vm` crate.

```dart
import 'package:coding_adventures_constraint_core/constraint_core.dart'
    as core;
import 'package:coding_adventures_constraint_vm/constraint_vm.dart';

final program = ProgramBuilder()
    .setLogic(core.Logic.QF_LIA)
    .declareInt('x')
    .assertGeInt('x', BigInt.zero)
    .assertLeInt('x', BigInt.from(100))
    .checkSat()
    .getModel()
    .build();
final out = Vm().execute(program);
print(out.lastSatResult()); // Sat — with x in [0, 100]
```

## API

- [Vm] — [Vm.execute] runs a program from the VM's current state
  (call [Vm.reset] first for a fresh run); [Vm.withConfig] sets
  resource limits.
- [VmOutput] — `satResults` (one per `CheckSat`), `models` (one
  per successful `GetModel`), `trace` (echo messages), and
  `instructionsExecuted`, with `lastSatResult`/`lastModel`.
- [VmError] — sealed error type (`NoModel`, `NoUnsatCore`,
  `NoPriorCheckSat`, `UnmatchedPop`, `LimitExceeded`,
  `EngineError`) with verbatim texts.
- [Config] — `maxInstrs` (10,000), `maxScopeDepth` (100),
  `maxAssertions` (10,000).
- [checkSat]/[getModel] — run a program for its last verdict /
  model (`Unknown` / null when absent).
- [ProgramBuilder] — fluent program construction (`setLogic`,
  `declareInt`/`declareBool`, `assertPred`, `assertGeInt`/
  `assertLeInt`/`assertEqInt`, `checkSat`, `getModel`,
  `pushScope`/`popScope`, `echo`, `push`, `build`).

`PushScope` snapshots the engine plus the assertion counter;
`PopScope` restores both and discards the last verdict. `Reset`
returns to a fresh engine. Declared functions are recorded as
uninterpreted sorts (full EUF is future work); `GetUnsatCore`
after UNSAT succeeds silently with the v1 empty core.

## Validation

- **Unit** (`test/vm_test.dart`): mirrors all 24 reference unit
  tests — execution, model extraction, scope handling, reset,
  the three resource limits, convenience functions, booleans,
  the builder, and error display.
- **Integration** (`test/qfbv_test.dart`): mirrors all 9
  reference QF_BV tests — the 15-file `.smt2` corpus
  (`test/qfbv/`, expectations verified), 400 brute-forced
  random problems, refusal needles, division semantics, the
  huge-declaration guard, boolean connectives, reset and
  redeclaration, and both security-review regression tiers.
  The independent `u128` evaluator, brute-forcer, and xorshift
  RNG are ported alongside.
- **Edge** (`test/edge_test.dart`): 22 tests — every error value,
  config/output corners, cross-program state, scope/limit
  interplay, builder extras, and top-level error paths.
- **Property** (`test/prop_test.dart`): 3 seeded properties over
  the in-lane `pbt` package — execution determinism, answer
  accounting, and trace fidelity.
- **Fuzz** (`test/fuzz_test.dart`): 2,000-iteration campaign over
  the in-lane `fuzz` package; only [VmError] escapes and reruns
  agree exactly.
- **Differential**: 1,000 hostile SMT-LIB programs against the
  compiled Rust reference through twin drivers, byte-comparing
  verdicts with models, trace, counts, and exact errors: zero
  mismatches.
- **Coverage**: 100% lines, branches, and functions.
