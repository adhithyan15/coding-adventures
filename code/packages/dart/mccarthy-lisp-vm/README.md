# coding_adventures_mccarthy_lisp_vm (Dart)

McCarthy 1960 Lisp's own interpreter: executes `IIRModule`s
against the dynval-runtime value model and returns a
`LispyValue`. The Dart lane of the Rust `mccarthy-lisp-vm` crate.

```dart
import 'package:coding_adventures_mccarthy_lisp_vm/mccarthy_lisp_vm.dart';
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
final module = IIRModule(name: 'demo', language: 'mccarthy-lisp');
module.functions.add(main);
module.entryPoint = 'main';

final result = run(module); // LispyValue int 42
```

## API

- [run]/[runWithBudget] — execute a module's entry-point function
  under the default (or an explicit) instruction budget.
- [defaultInstructionBudget] — 10,000,000 steps.
- [maxCallDepth] — 256 nested user-function calls.
- [maxCallArgs] — 4,096 arguments per `call`.
- [VmError] — the sealed failure type: [NoEntryPoint],
  [UnknownFunction], [FellOffEnd], [UnsupportedOp], [Malformed],
  [UndefinedRegister], [UnknownBuiltin], [Runtime],
  [InstructionBudgetExceeded], [IntegerOutOfRange],
  [UnknownLabel], [ArityMismatch], [CallDepthExceeded],
  [NotAClosure].

The instruction set is `const` (int literals, the nil sentinel,
interned symbols, booleans), `call_builtin` (`cons`, `car`,
`cdr`, `pair?`, `not`, `equal?`), `ret`, `mov`, `jmp`,
`jmp_if_false` (falsy is `#f`/`nil`), `label`, `call` (fresh
frame, shared budget, depth-guarded), and `apply` (closures
`(*CLOSURE* fn-name . env)` with leading-arg environments).

Porting notes: the reference's `Result<_, VmError>` throws
instead; `u64` budgets are non-negative `int`s; the shared
step counter is a small holder object. Error texts are
byte-exact, including Rust `{:?}` quoting of names (short forms
plus `\u{hex}` per a scalar table probed against `rustc`;
unassigned scalars are the one known boundary) and the em
dashes in the budget/depth messages. Four defensive arms from
the reference's closure handling (post-`car` `cdr` failures and
the un-interned-name check) are provably dead — a successful
`car` proves pairhood, and the intern table only grows — so
they are removed with proof comments instead of coveraged out.

## Validation

- **Unit** (`test/vm_test.dart`): mirrors all 34 reference tests.
- **Edge** (`test/edge_test.dart`): 31 tests — booleans, operand
  rejections, missing dests and sources, label handling,
  call/apply guards, closure shapes, depth and budget
  boundaries, all fourteen error texts, `{:?}` escaping, and
  value equality.
- **Property** (`test/prop_test.dart`): 4 seeded properties over
  the in-lane `pbt` package — run determinism, budget
  exactness, literal round-trips with boundary rejection, and
  closure round-trips through `apply`.
- **Fuzz** (`test/fuzz_test.dart`): 2,000-iteration campaign over
  the in-lane `fuzz` package; hostile bytes build multi-function
  module soup (calls, jumps, closures) under small budgets and
  the model asserts totality and determinism.
- **Differential**: 2 × 1,000 generated modules (two seeds)
  against the Rust reference through twin drivers, comparing
  structural values and errors: zero mismatches.
- **Coverage**: 100% lines, all branches hit, and all callable
  functions.
