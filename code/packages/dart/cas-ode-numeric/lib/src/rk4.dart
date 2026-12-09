/// Fixed-step RK4 numeric ODE integrator over symbolic IR.
///
/// The Dart lane of the Rust `cas-ode-numeric` crate's `rk4` module.
library;

import 'dart:math' as math;

import 'package:coding_adventures_symbolic_ir/symbolic_ir.dart';

/// Head name under which solvers register RK4 integration.
const String rk4SolveHead = 'RK4Solve';

/// Options for [rk4Solve].
class Rk4Options {
  const Rk4Options({this.stateNames, this.tName = 't'});

  /// State variable names, in component order. When null,
  /// [defaultStateNames] supplies `y0, y1, …`.
  final List<String>? stateNames;

  /// Name bound to the current time in every evaluation.
  final String tName;

  @override
  bool operator ==(Object other) =>
      other is Rk4Options &&
      _listEquals(other.stateNames, stateNames) &&
      other.tName == tName;

  @override
  int get hashCode => Object.hash(
      stateNames == null ? null : Object.hashAll(stateNames!), tName);
}

bool _listEquals(List<String>? a, List<String>? b) {
  if (identical(a, b)) {
    return true;
  }
  if (a == null || b == null || a.length != b.length) {
    return false;
  }
  for (var i = 0; i < a.length; i++) {
    if (a[i] != b[i]) {
      return false;
    }
  }
  return true;
}

/// A variable binding supplied to the evaluator: [name] has [value].
class Binding {
  const Binding({required this.name, required this.value});

  final String name;
  final double value;

  @override
  bool operator ==(Object other) =>
      other is Binding && other.name == name && other.value == value;

  @override
  int get hashCode => Object.hash(name, value);
}

/// One trajectory sample: time [t] and the state vector.
class Rk4Point {
  const Rk4Point({required this.t, required this.state});

  final double t;
  final List<double> state;

  @override
  bool operator ==(Object other) =>
      other is Rk4Point && other.t == t && _doublesEqual(other.state, state);

  @override
  int get hashCode => Object.hash(t, Object.hashAll(state));
}

bool _doublesEqual(List<double> a, List<double> b) {
  if (a.length != b.length) {
    return false;
  }
  for (var i = 0; i < a.length; i++) {
    if (a[i] != b[i]) {
      return false;
    }
  }
  return true;
}

/// A failure of [rk4Solve].
///
/// Thrown (rather than returned) following the lane convention for
/// the reference's `Result<_, Rk4Error>`.
sealed class Rk4Error implements Exception {
  const Rk4Error();
}

/// `y0` has a different length than the RHS component list.
final class Y0LengthMismatch extends Rk4Error {
  const Y0LengthMismatch({required this.fComponents, required this.y0Entries});

  final int fComponents;
  final int y0Entries;

  @override
  bool operator ==(Object other) =>
      other is Y0LengthMismatch &&
      other.fComponents == fComponents &&
      other.y0Entries == y0Entries;

  @override
  int get hashCode => Object.hash(fComponents, y0Entries);

  @override
  String toString() =>
      'f_ir has $fComponents components but y0 has $y0Entries entries.';
}

/// Explicit `state_names` have a different length than the RHS
/// component list.
final class StateNamesLengthMismatch extends Rk4Error {
  const StateNamesLengthMismatch(
      {required this.stateNames, required this.fComponents});

  final int stateNames;
  final int fComponents;

  @override
  bool operator ==(Object other) =>
      other is StateNamesLengthMismatch &&
      other.stateNames == stateNames &&
      other.fComponents == fComponents;

  @override
  int get hashCode => Object.hash(stateNames, fComponents);

  @override
  String toString() =>
      'state_names has $stateNames entries but f_ir has $fComponents.';
}

/// The step size is not positive.
final class NonPositiveDt extends Rk4Error {
  const NonPositiveDt(this.dt);

  final double dt;

  @override
  bool operator ==(Object other) => other is NonPositiveDt && other.dt == dt;

  @override
  int get hashCode => dt.hashCode;

  /// Note: Dart's double spelling agrees with Rust's `{:?}` on
  /// ordinary values (the only ones tests pin); extreme exponents
  /// differ textually (`-1e+21` vs `-1e21`).
  @override
  String toString() => 'dt must be positive, got $dt.';
}

/// RHS component [index] failed to evaluate with [message].
final class Eval extends Rk4Error {
  const Eval({required this.index, required this.message});

  final int index;
  final String message;

  @override
  bool operator ==(Object other) =>
      other is Eval && other.index == index && other.message == message;

  @override
  int get hashCode => Object.hash(index, message);

  @override
  String toString() => 'RK4: failed to evaluate RHS component $index: $message';
}

/// Failure of the user-supplied evaluator.
///
/// Throw this (with a message) from the `evalFn` passed to
/// [rk4Solve] to report an evaluation failure; it is caught and
/// wrapped in [Eval] with the failing component index. This is the
/// Dart mirror of the reference's `Result<f64, String>` evaluator.
class EvalError implements Exception {
  const EvalError(this.message);

  final String message;

  @override
  String toString() => 'EvalError: $message';
}

/// Read a numeric literal node as an `f64`.
///
/// Integers convert exactly when they fit (wider values round, as
/// in the reference's `as f64` cast); rationals divide; floats
/// pass through. Anything else yields null.
double? irToFloat(IRNode node) {
  switch (node) {
    case IntegerNode(:final value):
      return value.toDouble();
    case RationalNode(:final numer, :final denom):
      return numer.toDouble() / denom.toDouble();
    case FloatNode(:final value):
      return value;
    default:
      return null;
  }
}

/// Default state names `y0, y1, …` for an `n`-component system.
List<String> defaultStateNames(int n) => [for (var i = 0; i < n; i++) 'y$i'];

/// Fixed-step classical RK4 integration of `dy/dt = f(t, y)`.
///
/// - [fIr]: one IR node per state component (the RHS expressions).
/// - [y0]: the initial state vector (must match [fIr] in length).
/// - [tSpan]: `(tStart, tEnd)`; integration runs forward from
///   `tStart` while `t < tEnd` (up to float fuzz).
/// - [dt]: the step size (must be positive; the final step is
///   clamped to land exactly on `tEnd`).
/// - [evalFn]: evaluates one RHS node under the current bindings
///   (`t_name` first, then the state names); throws [EvalError]
///   on failure.
/// - [options]: state names (default `y0, …`) and the time name.
///
/// Returns the trajectory including the initial point. Throws
/// [Rk4Error] on any failure.
List<Rk4Point> rk4Solve({
  required List<IRNode> fIr,
  required List<double> y0,
  required (double, double) tSpan,
  required double dt,
  required double Function(IRNode node, List<Binding> bindings) evalFn,
  Rk4Options options = const Rk4Options(),
}) {
  final n = fIr.length;
  if (y0.length != n) {
    throw Y0LengthMismatch(fComponents: n, y0Entries: y0.length);
  }
  if (dt <= 0.0) {
    throw NonPositiveDt(dt);
  }

  final stateNames = options.stateNames ?? defaultStateNames(n);
  if (stateNames.length != n) {
    throw StateNamesLengthMismatch(
        stateNames: stateNames.length, fComponents: n);
  }

  final (tStart, tEnd) = tSpan;
  final trajectory = <Rk4Point>[];
  var tCur = tStart;
  var yCur = List.of(y0);
  trajectory.add(Rk4Point(t: tCur, state: List.of(yCur)));

  while (tCur < tEnd - dt * 1e-10) {
    final h = math.min(dt, tEnd - tCur);
    final k1 = _evalRhs(fIr, tCur, yCur, stateNames, options.tName, evalFn);

    final yMid1 = [for (var i = 0; i < n; i++) yCur[i] + 0.5 * h * k1[i]];
    final k2 =
        _evalRhs(fIr, tCur + 0.5 * h, yMid1, stateNames, options.tName, evalFn);

    final yMid2 = [for (var i = 0; i < n; i++) yCur[i] + 0.5 * h * k2[i]];
    final k3 =
        _evalRhs(fIr, tCur + 0.5 * h, yMid2, stateNames, options.tName, evalFn);

    final yEndStage = [for (var i = 0; i < n; i++) yCur[i] + h * k3[i]];
    final k4 =
        _evalRhs(fIr, tCur + h, yEndStage, stateNames, options.tName, evalFn);

    final yNext = [
      for (var i = 0; i < n; i++)
        yCur[i] + (h / 6.0) * (k1[i] + 2.0 * k2[i] + 2.0 * k3[i] + k4[i])
    ];

    tCur += h;
    yCur = yNext;
    trajectory.add(Rk4Point(t: tCur, state: List.of(yCur)));
  }

  return trajectory;
}

List<double> _evalRhs(
  List<IRNode> fIr,
  double tValue,
  List<double> yValues,
  List<String> stateNames,
  String tName,
  double Function(IRNode node, List<Binding> bindings) evalFn,
) {
  final bindings = <Binding>[Binding(name: tName, value: tValue)];
  for (var i = 0; i < stateNames.length; i++) {
    bindings.add(Binding(name: stateNames[i], value: yValues[i]));
  }

  final result = <double>[];
  for (var index = 0; index < fIr.length; index++) {
    try {
      result.add(evalFn(fIr[index], bindings));
    } on EvalError catch (e) {
      throw Eval(index: index, message: e.message);
    }
  }
  return result;
}
