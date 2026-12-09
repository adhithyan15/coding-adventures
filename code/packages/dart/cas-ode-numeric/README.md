# coding_adventures_cas_ode_numeric (Dart)

Fixed-step classical RK4 numeric ODE integrator over
`symbolic_ir` expression trees. The Dart lane of the Rust
`cas-ode-numeric` crate.

```dart
import 'package:coding_adventures_cas_ode_numeric/cas_ode_numeric.dart';
import 'package:coding_adventures_symbolic_ir/symbolic_ir.dart' as sir;

// dy/dt = -2y, y(0) = 1.
final f = sir.apply(
    sir.sym('Mul'), [sir.intNode(-2), sir.sym('y')]);
final traj = rk4Solve(
  fIr: [f],
  y0: [1.0],
  tSpan: (0.0, 1.0),
  dt: 0.001,
  evalFn: myEvaluator,
  options: const Rk4Options(stateNames: ['y']),
);
print(traj.last.state[0]); // ≈ e^-2
```

## API

- [rk4Solve] — integrate `dy/dt = f(t, y)` from `tStart` to
  `tEnd` at step `dt` (final step clamped to land on `tEnd`);
  returns the trajectory including the initial point.
- [Rk4Options] — state names (default `y0, y1, …`) and the time
  binding name (default `t`).
- [Binding]/[Rk4Point] — one variable binding / one trajectory
  sample.
- [Rk4Error] ([Y0LengthMismatch], [StateNamesLengthMismatch],
  [NonPositiveDt], [Eval]) — thrown on failure, mirroring the
  reference's `Result<_, Rk4Error>`.
- [EvalError] — what the user evaluator throws to report a
  failure; [rk4Solve] wraps it in [Eval] with the failing
  component index.
- [irToFloat] — read a numeric literal node as a double.
- [defaultStateNames]/[rk4SolveHead] — generated state names
  and the `RK4Solve` head spelling.

Porting notes: the reference's `Result<f64, String>` evaluator
becomes a callback that returns a double and throws [EvalError]
(Dart has no `Result` convention); the wrapping in [Eval] keeps
the same index/message contract. All arithmetic is plain
IEEE-754 doubles transcribed operator-for-operator, so
trajectories agree bit-for-bit with the reference on
`+,-,*,/`-only systems. Error-message text matches the
reference on ordinary values; extreme double exponents are a
documented boundary (Dart spells `-1e+21` where Rust's `{:?}`
spells `-1e21`).

## Validation

- **Unit** (`test/mirror_test.dart`): mirrors all 10 reference
  tests, including the scalar-decay, oscillator, and RLC
  integrations and the argument-error table.
- **Edge** (`test/edge_test.dart`): 11 tests — head spelling,
  default names, exact error text, value semantics,
  `irToFloat` corners, span/dt corners, evaluator plumbing
  (first-failing-index, error passthrough), and binding order.
- **Property** (`test/prop_test.dart`): 4 seeded properties over
  the in-lane `pbt` package — solving determinism, constant-RHS
  exactness, trajectory shape invariants, and error
  determinism.
- **Fuzz** (`test/fuzz_test.dart`): 2,000-iteration campaign over
  the in-lane `fuzz` package; hostile bytes build small ODE
  systems and the model asserts only-[Rk4Error] totality,
  determinism, and trajectory well-formedness.
- **Differential**: 2 × 1,000 generated systems (two seeds)
  against the Rust reference through twin drivers, comparing
  full trajectories bit-for-bit: zero mismatches.
- **Coverage**: 100% lines, all branches hit, and all callable
  functions.
