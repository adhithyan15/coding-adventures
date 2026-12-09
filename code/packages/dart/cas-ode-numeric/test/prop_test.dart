/// Property tests for `coding_adventures_cas_ode_numeric`,
/// using the in-lane `pbt` package: solver determinism, constant-
/// RHS exactness, trajectory shape invariants, and error
/// determinism — all with fixed seeds.
library;

import 'package:coding_adventures_cas_ode_numeric/cas_ode_numeric.dart';
import 'package:coding_adventures_pbt/coding_adventures_pbt.dart';
import 'package:coding_adventures_symbolic_ir/symbolic_ir.dart' as sir;
import 'package:test/test.dart';

import 'mirror_test.dart' show evalNumeric;

void _check(String name, Verdict verdict) {
  if (verdict is Fail) {
    fail('$name falsified: [${verdict.failureId}] ${verdict.message}');
  }
}

List<Rk4Point> _solveConst(
        double c, double y0, double tEnd, double dt, String name) =>
    rk4Solve(
      fIr: [sir.FloatNode(c)],
      y0: [y0],
      tSpan: (0.0, tEnd),
      dt: dt,
      evalFn: evalNumeric,
      options: Rk4Options(stateNames: [name]),
    );

void main() {
  group('properties', () {
    test('solving is deterministic', () {
      final gen = Gen.tuple2(
        Gen.integer(BigInt.zero, BigInt.from(2000)),
        Gen.integer(BigInt.from(-500), BigInt.from(500)),
      );
      _check(
        'determinism',
        checkProperty<(BigInt, BigInt)>(
          BigInt.from(6201),
          PbtOptions(numTests: 200, seed: BigInt.from(6201)),
          (rng) => gen.sample(rng),
          (t) {
            final slope = (t.$1.toInt() % 41 - 20).toDouble() / 4.0;
            final y0 = (t.$2.toInt() % 41 - 20).toDouble() / 4.0;
            final f = sir
                .apply(sir.sym(sir.mul), [sir.FloatNode(slope), sir.sym('y')]);
            List<Rk4Point> run() => rk4Solve(
                  fIr: [f],
                  y0: [y0],
                  tSpan: (0.0, 2.0),
                  dt: 0.05,
                  evalFn: evalNumeric,
                  options: const Rk4Options(stateNames: ['y']),
                );
            final a = run();
            final b = run();
            if (a.length != b.length) {
              return false;
            }
            for (var i = 0; i < a.length; i++) {
              if (a[i] != b[i]) {
                return false;
              }
            }
            return true;
          },
        ),
      );
    });

    test('constant rhs integrates exactly', () {
      final gen = Gen.tuple2(
        Gen.integer(BigInt.from(-1000), BigInt.from(1000)),
        Gen.integer(BigInt.from(1), BigInt.from(200)),
      );
      _check(
        'const-exact',
        checkProperty<(BigInt, BigInt)>(
          BigInt.from(6202),
          PbtOptions(numTests: 200, seed: BigInt.from(6202)),
          (rng) => gen.sample(rng),
          (t) {
            final c = t.$1.toInt().toDouble() / 100.0;
            final dt = t.$2.toInt().toDouble() / 1000.0 + 0.001;
            final traj = _solveConst(c, 1.5, 3.0, dt, 'y');
            // RK4 is exact on constant (and linear) RHS up to float
            // rounding; the tolerance scales with step count.
            final tol = 1e-9 * traj.length + 1e-12;
            if ((traj.last.state[0] - (1.5 + c * 3.0)).abs() > tol) {
              return false;
            }
            // Times strictly increase and land on tEnd.
            for (var i = 1; i < traj.length; i++) {
              if (traj[i].t <= traj[i - 1].t) {
                return false;
              }
            }
            return (traj.last.t - 3.0).abs() < 1e-9;
          },
        ),
      );
    });

    test('trajectory shape invariants', () {
      final gen = Gen.tuple2(
        Gen.integer(BigInt.from(1), BigInt.from(3)),
        Gen.integer(BigInt.from(1), BigInt.from(50)),
      );
      _check(
        'shape',
        checkProperty<(BigInt, BigInt)>(
          BigInt.from(6203),
          PbtOptions(numTests: 200, seed: BigInt.from(6203)),
          (rng) => gen.sample(rng),
          (t) {
            final n = t.$1.toInt();
            final dt = t.$2.toInt().toDouble() / 100.0;
            final names = [for (var i = 0; i < n; i++) 's$i'];
            final traj = rk4Solve(
              fIr: [for (var i = 0; i < n; i++) sir.intNode(i - 1)],
              y0: [for (var i = 0; i < n; i++) i.toDouble()],
              tSpan: (0.0, 1.0),
              dt: dt,
              evalFn: evalNumeric,
              options: Rk4Options(stateNames: names),
            );
            if (traj.isEmpty) {
              return false;
            }
            if (traj[0].t != 0.0) {
              return false;
            }
            for (var i = 0; i < n; i++) {
              if (traj[0].state[i] != i.toDouble()) {
                return false;
              }
            }
            for (final point in traj) {
              if (point.state.length != n) {
                return false;
              }
            }
            return true;
          },
        ),
      );
    });

    test('argument errors are deterministic', () {
      final gen = Gen.integer(BigInt.zero, BigInt.from(5));
      _check(
        'error-determinism',
        checkProperty<BigInt>(
          BigInt.from(6204),
          PbtOptions(numTests: 100, seed: BigInt.from(6204)),
          (rng) => gen.sample(rng),
          (k) {
            final m = k.toInt();
            Object? run() {
              try {
                rk4Solve(
                  fIr: [sir.intNode(0)],
                  y0: [for (var i = 0; i < m; i++) 0.0],
                  tSpan: (0.0, 1.0),
                  dt: 0.1,
                  evalFn: evalNumeric,
                );
              } on Rk4Error catch (e) {
                return e;
              }
              return null;
            }

            final a = run();
            final b = run();
            if (m == 1) {
              // No error here: both runs succeed identically.
              return a == null && b == null;
            }
            return a == b &&
                a == Y0LengthMismatch(fComponents: 1, y0Entries: m);
          },
        ),
      );
    });
  });
}
