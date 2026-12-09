/// Edge tests: error message text, default names, value
/// semantics, evaluator-error plumbing, and trajectory corners.
library;

import 'package:coding_adventures_cas_ode_numeric/cas_ode_numeric.dart';
import 'package:coding_adventures_symbolic_ir/symbolic_ir.dart' as sir;
import 'package:test/test.dart';

import 'mirror_test.dart' show evalNumeric;

double _constZero(sir.IRNode _, List<Binding> __) => 0.0;

void main() {
  test('rk4_solve_head_spelling', () {
    expect(rk4SolveHead, 'RK4Solve');
  });

  test('default_state_names', () {
    expect(defaultStateNames(0), isEmpty);
    expect(defaultStateNames(3), ['y0', 'y1', 'y2']);
  });

  test('default_options_use_t_and_generated_names', () {
    const options = Rk4Options();
    expect(options.tName, 't');
    expect(options.stateNames, isNull);
    // The generated names actually drive the bindings: y0 is bound.
    final traj = rk4Solve(
      fIr: [sir.sym('y0')],
      y0: [2.0],
      tSpan: (0.0, 0.2),
      dt: 0.1,
      evalFn: evalNumeric,
    );
    expect(traj.length, 3);
    expect(traj[1].state[0], greaterThan(2.0));
  });

  test('error_message_text', () {
    expect(
      const Y0LengthMismatch(fComponents: 1, y0Entries: 2).toString(),
      'f_ir has 1 components but y0 has 2 entries.',
    );
    expect(
      const StateNamesLengthMismatch(stateNames: 2, fComponents: 1).toString(),
      'state_names has 2 entries but f_ir has 1.',
    );
    expect(
        const NonPositiveDt(0.0).toString(), 'dt must be positive, got 0.0.');
    expect(
        const NonPositiveDt(-2.5).toString(), 'dt must be positive, got -2.5.');
    expect(
      const Eval(index: 3, message: 'boom').toString(),
      'RK4: failed to evaluate RHS component 3: boom',
    );
    expect(const EvalError('boom').toString(), 'EvalError: boom');
  });

  test('value_semantics', () {
    expect(const Binding(name: 'a', value: 1.0),
        const Binding(name: 'a', value: 1.0));
    expect(const Binding(name: 'a', value: 1.0).hashCode,
        const Binding(name: 'a', value: 1.0).hashCode);
    expect(const Binding(name: 'a', value: 1.0),
        isNot(const Binding(name: 'b', value: 1.0)));

    expect(const Rk4Point(t: 0.0, state: [1.0, 2.0]),
        const Rk4Point(t: 0.0, state: [1.0, 2.0]));
    expect(const Rk4Point(t: 0.0, state: [1.0]),
        isNot(const Rk4Point(t: 0.0, state: [1.0, 2.0])));
    expect(const Rk4Point(t: 0.0, state: [1.0]),
        isNot(const Rk4Point(t: 0.0, state: [2.0])));
    expect(const Rk4Point(t: 0.0, state: [1.0]),
        isNot(const Rk4Point(t: 1.0, state: [1.0])));
    expect(const Rk4Point(t: 0.0, state: [1.0]).hashCode,
        const Rk4Point(t: 0.0, state: [1.0]).hashCode);

    expect(const Rk4Options(), const Rk4Options());
    expect(const Rk4Options(), isNot(const Rk4Options(tName: 'time')));
    expect(const Rk4Options(stateNames: ['a']),
        const Rk4Options(stateNames: ['a']));
    expect(const Rk4Options(stateNames: ['a']),
        isNot(const Rk4Options(stateNames: ['a', 'b'])));
    expect(const Rk4Options(stateNames: ['a']),
        isNot(const Rk4Options(stateNames: ['b'])));
    expect(const Rk4Options(stateNames: ['a']).hashCode,
        const Rk4Options(stateNames: ['a']).hashCode);
    expect(const Rk4Options(stateNames: ['a']), isNot(const Rk4Options()));
    expect(const Rk4Options().hashCode, const Rk4Options().hashCode);

    expect(const Y0LengthMismatch(fComponents: 1, y0Entries: 2),
        const Y0LengthMismatch(fComponents: 1, y0Entries: 2));
    expect(const Y0LengthMismatch(fComponents: 1, y0Entries: 2),
        isNot(const Y0LengthMismatch(fComponents: 1, y0Entries: 3)));
    expect(const StateNamesLengthMismatch(stateNames: 2, fComponents: 1),
        const StateNamesLengthMismatch(stateNames: 2, fComponents: 1));
    expect(const StateNamesLengthMismatch(stateNames: 2, fComponents: 1),
        isNot(const StateNamesLengthMismatch(stateNames: 1, fComponents: 1)));
    expect(const NonPositiveDt(0.0), const NonPositiveDt(0.0));
    expect(const NonPositiveDt(0.0), isNot(const NonPositiveDt(-1.0)));
    expect(
        const Eval(index: 0, message: 'm'), const Eval(index: 0, message: 'm'));
    expect(const Eval(index: 0, message: 'm'),
        isNot(const Eval(index: 1, message: 'm')));
    expect(const Y0LengthMismatch(fComponents: 1, y0Entries: 2).hashCode,
        const Y0LengthMismatch(fComponents: 1, y0Entries: 2).hashCode);
    expect(
        const StateNamesLengthMismatch(stateNames: 2, fComponents: 1).hashCode,
        const StateNamesLengthMismatch(stateNames: 2, fComponents: 1).hashCode);
    expect(
        const NonPositiveDt(0.0).hashCode, const NonPositiveDt(0.0).hashCode);
    expect(const Eval(index: 0, message: 'm').hashCode,
        const Eval(index: 0, message: 'm').hashCode);
  });

  test('ir_to_float_corners', () {
    expect(irToFloat(sir.sym('x')), isNull);
    expect(irToFloat(sir.strNode('s')), isNull);
    expect(
        irToFloat(
            sir.apply(sir.sym(sir.add), [sir.intNode(1), sir.intNode(2)])),
        isNull);
    expect(irToFloat(sir.intNode(-7)), -7.0);
    expect(irToFloat(sir.rat(-3, 4)), -0.75);
    expect(irToFloat(const sir.FloatNode(-0.0)), -0.0);
    // i64-min rounds to f64 exactly like the reference's `as` cast
    // (-2^63 is exactly representable).
    expect(
        irToFloat(sir.intNode(-9223372036854775808)), -9223372036854775808.0);
  });

  test('zero_length_span_returns_initial_point_only', () {
    final traj = rk4Solve(
      fIr: [sir.intNode(1)],
      y0: [4.0],
      tSpan: (1.0, 1.0),
      dt: 0.1,
      evalFn: evalNumeric,
    );
    expect(traj.length, 1);
    expect(traj[0], const Rk4Point(t: 1.0, state: [4.0]));
  });

  test('oversize_dt_takes_one_clamped_step', () {
    final traj = rk4Solve(
      fIr: [sir.intNode(1)],
      y0: [0.0],
      tSpan: (0.0, 1.0),
      dt: 10.0,
      evalFn: evalNumeric,
      options: const Rk4Options(stateNames: ['y']),
    );
    expect(traj.length, 2);
    expect(traj[1].t, 1.0);
    // dy/dt = 1 exactly, so one RK4 step lands on the exact answer.
    expect((traj[1].state[0] - 1.0).abs(), lessThan(1e-12));
  });

  test('negative_dt_rejected_before_any_evaluation', () {
    var calls = 0;
    double counting(sir.IRNode node, List<Binding> bindings) {
      calls++;
      return _constZero(node, bindings);
    }

    expect(
      () => rk4Solve(
        fIr: [sir.intNode(0)],
        y0: [1.0],
        tSpan: (0.0, 1.0),
        dt: -0.5,
        evalFn: counting,
      ),
      throwsA(const NonPositiveDt(-0.5)),
    );
    expect(calls, 0);
  });

  test('eval_error_carries_message_and_first_failing_index', () {
    try {
      rk4Solve(
        fIr: [sir.sym('y'), sir.sym('missing')],
        y0: [1.0, 1.0],
        tSpan: (0.0, 0.1),
        dt: 0.1,
        evalFn: evalNumeric,
        options: const Rk4Options(stateNames: ['y', 'z']),
      );
      fail('expected an Eval error');
    } on Eval catch (e) {
      expect(e.index, 1);
      expect(e.message, contains('missing'));
    }
  });

  test('non_eval_errors_propagate_unwrapped', () {
    Object? seen;
    try {
      rk4Solve(
        fIr: [sir.sym('y')],
        y0: [1.0],
        tSpan: (0.0, 0.1),
        dt: 0.1,
        evalFn: (_, __) => throw StateError('solver bug'),
        options: const Rk4Options(stateNames: ['y']),
      );
    } catch (e) {
      seen = e;
    }
    expect(seen, isStateError);
  });

  test('time_binding_comes_first_then_states', () {
    List<Binding>? seen;
    rk4Solve(
      fIr: [sir.intNode(0), sir.intNode(0)],
      y0: [1.0, 2.0],
      tSpan: (0.0, 0.1),
      dt: 0.1,
      evalFn: (node, bindings) {
        seen ??= bindings;
        return 0.0;
      },
      options: const Rk4Options(stateNames: ['a', 'b'], tName: 'tt'),
    );
    expect(
      seen,
      const [
        Binding(name: 'tt', value: 0.0),
        Binding(name: 'a', value: 1.0),
        Binding(name: 'b', value: 2.0),
      ],
    );
  });
}
