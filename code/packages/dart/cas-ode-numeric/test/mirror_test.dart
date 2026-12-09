/// Mirror tests for `coding_adventures_cas_ode_numeric`: the
/// reference `cas-ode-numeric/tests/tests.rs` suite, ported 1:1.
///
/// The evaluator below mirrors the reference's `eval_numeric` /
/// `eval_node` scaffolding, including its operator table (Add, Sub,
/// Mul, Pow, Neg). One deliberate adaptation: the reference's
/// evaluator reports failures as `Err(String)` while Dart has no
/// `Result` convention, so this evaluator throws [EvalError] with
/// the same message text; [rk4Solve] wraps it in [Eval] with the
/// failing component index, exactly like the reference's
/// `.map_err(|message| Rk4Error::Eval { index, message })`.
library;

import 'dart:math' as math;

import 'package:coding_adventures_cas_ode_numeric/cas_ode_numeric.dart';
import 'package:coding_adventures_symbolic_ir/symbolic_ir.dart' as sir;
import 'package:test/test.dart';

double evalNumeric(sir.IRNode node, List<Binding> bindings) {
  final out = evalNode(node, bindings);
  final value = irToFloat(out);
  if (value == null) {
    throw EvalError('expected numeric IR node, got $out');
  }
  return value;
}

sir.IRNode evalNode(sir.IRNode node, List<Binding> bindings) {
  switch (node) {
    case sir.SymbolNode(:final name):
      for (final binding in bindings) {
        if (binding.name == name) {
          return sir.FloatNode(binding.value);
        }
      }
      return node;
    case sir.ApplyNode(:final apply):
      final head = apply.head;
      final args = [for (final arg in apply.args) evalNode(arg, bindings)];
      final name = head is sir.SymbolNode ? head.name : null;
      if (name == null) {
        return sir.ApplyNode(sir.IRApply(head: head, args: args));
      }
      final folded = _fold(name, args);
      return folded ?? sir.ApplyNode(sir.IRApply(head: head, args: args));
    default:
      return node;
  }
}

sir.IRNode? _fold(String name, List<sir.IRNode> args) {
  if (args.length == 2) {
    final a = irToFloat(args[0]);
    final b = irToFloat(args[1]);
    if (a != null && b != null) {
      return switch (name) {
        sir.add => sir.FloatNode(a + b),
        sir.sub => sir.FloatNode(a - b),
        sir.mul => sir.FloatNode(a * b),
        // Same IEEE-754 double `pow` the reference folds with; see
        // the differential notes on libm last-ulp drift.
        sir.pow => sir.FloatNode(math.pow(a, b).toDouble()),
        _ => null,
      };
    }
    return null;
  }
  if (args.length == 1 && name == sir.neg) {
    final v = irToFloat(args[0]);
    return v == null ? null : sir.FloatNode(-v);
  }
  return null;
}

List<Rk4Point> solve(
  List<sir.IRNode> fIr,
  List<double> y0,
  (double, double) tSpan,
  double dt,
  List<String> stateNames,
) =>
    rk4Solve(
      fIr: fIr,
      y0: y0,
      tSpan: tSpan,
      dt: dt,
      evalFn: evalNumeric,
      options: Rk4Options(stateNames: stateNames),
    );

void main() {
  test('ir_to_float_accepts_numeric_literals', () {
    expect(irToFloat(sir.intNode(3)), 3.0);
    expect(irToFloat(const sir.FloatNode(1.5)), 1.5);
    expect(irToFloat(sir.rat(1, 2)), 0.5);
    expect(irToFloat(sir.sym('x')), isNull);
  });

  test('integrates_scalar_decay', () {
    final y = sir.sym('y');
    final f = sir.apply(sir.sym(sir.mul), [sir.intNode(-2), y]);
    final traj = solve([f], [1.0], (0.0, 1.0), 0.001, ['y']);
    final end = traj.last;
    expect((end.t - 1.0).abs(), lessThan(1e-10));
    expect((end.state[0] - math.exp(-2.0)).abs(), lessThan(1e-4));
  });

  test('records_initial_condition_and_expected_length', () {
    final y = sir.sym('y');
    final f = sir.apply(sir.sym(sir.mul), [sir.intNode(-1), y]);
    final traj = solve([f], [2.5], (0.0, 1.0), 0.1, ['y']);
    expect(traj.length, 11);
    expect((traj[0].t - 0.0).abs(), lessThan(1e-12));
    expect((traj[0].state[0] - 2.5).abs(), lessThan(1e-12));
  });

  test('keeps_zero_rhs_constant', () {
    final traj = solve([sir.intNode(0)], [3.7], (0.0, 2.0), 0.5, ['y']);
    for (final point in traj) {
      expect((point.state[0] - 3.7).abs(), lessThan(1e-12));
    }
  });

  test('integrates_coupled_oscillator', () {
    final y = sir.sym('y');
    final v = sir.sym('v');
    final fV = sir.apply(sir.sym(sir.neg), [y]);
    final traj =
        solve([v, fV], [1.0, 0.0], (0.0, 2.0 * math.pi), 0.001, ['y', 'v']);
    final state = traj.last.state;
    expect((state[0] - 1.0).abs(), lessThan(0.01));
    expect(state[1].abs(), lessThan(0.01));
  });

  test('uses_time_binding_and_clamps_final_step', () {
    final traj = rk4Solve(
      fIr: [sir.sym('time')],
      y0: [0.0],
      tSpan: (0.0, 1.0),
      dt: 0.3,
      evalFn: evalNumeric,
      options: const Rk4Options(stateNames: ['y'], tName: 'time'),
    );

    final end = traj.last;
    expect((end.t - 1.0).abs(), lessThan(1e-12));
    expect(traj.length, 5);
    expect((end.state[0] - 0.5).abs(), lessThan(1e-8));
  });

  test('smaller_dt_gives_lower_error', () {
    final y = sir.sym('y');
    final f = sir.apply(sir.sym(sir.mul), [sir.intNode(-1), y]);
    final exact = math.exp(-1.0);
    final coarse = solve([f], [1.0], (0.0, 1.0), 0.1, ['y']);
    final fine = solve([f], [1.0], (0.0, 1.0), 0.05, ['y']);
    final coarseErr = (coarse.last.state[0] - exact).abs();
    final fineErr = (fine.last.state[0] - exact).abs();
    expect(coarseErr, greaterThan(fineErr));
  });

  test('reports_argument_errors', () {
    expect(
      () => rk4Solve(
        fIr: [sir.intNode(0)],
        y0: [1.0],
        tSpan: (0.0, 1.0),
        dt: 0.0,
        evalFn: evalNumeric,
      ),
      throwsA(const NonPositiveDt(0.0)),
    );
    expect(
      () => rk4Solve(
        fIr: [sir.intNode(0)],
        y0: [1.0, 2.0],
        tSpan: (0.0, 1.0),
        dt: 0.1,
        evalFn: evalNumeric,
      ),
      throwsA(const Y0LengthMismatch(fComponents: 1, y0Entries: 2)),
    );
    expect(
      () => rk4Solve(
        fIr: [sir.intNode(0)],
        y0: [1.0],
        tSpan: (0.0, 1.0),
        dt: 0.1,
        evalFn: evalNumeric,
        options: const Rk4Options(stateNames: ['a', 'b']),
      ),
      throwsA(const StateNamesLengthMismatch(stateNames: 2, fComponents: 1)),
    );
  });

  test('reports_non_numeric_rhs', () {
    try {
      rk4Solve(
        fIr: [sir.sym('unbound')],
        y0: [1.0],
        tSpan: (0.0, 0.1),
        dt: 0.05,
        evalFn: evalNumeric,
        options: const Rk4Options(stateNames: ['y']),
      );
      fail('expected an Eval error');
    } on Eval catch (e) {
      expect(e.index, 0);
    }
  });

  test('simulates_underdamped_rlc_transient', () {
    final q = sir.sym('q');
    final i = sir.sym('i');
    final halfI = sir.apply(sir.sym(sir.mul), [const sir.FloatNode(0.5), i]);
    final diDt = sir.apply(sir.sym(sir.sub), [
      sir.apply(sir.sym(sir.sub), [sir.intNode(1), halfI]),
      q,
    ]);
    final traj = solve([i, diDt], [0.0, 0.0], (0.0, 20.0), 0.01, ['q', 'i']);
    final qValues = [for (final point in traj) point.state[0]];
    expect(qValues.reduce(math.max), lessThan(3.0));
    expect(qValues.reduce(math.min), greaterThan(-1.0));
    expect((traj.last.state[0] - 1.0).abs(), lessThan(0.05));
  });
}
