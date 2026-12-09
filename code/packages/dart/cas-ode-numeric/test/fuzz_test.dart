/// Fuzz campaign for `coding_adventures_cas_ode_numeric`,
/// using the in-lane `fuzz` package: hostile bytes build small ODE
/// systems (bounded components, depth, and step counts), and the
/// model asserts the solver only ever throws [Rk4Error], stays
/// deterministic, and keeps every trajectory well-formed. Fixed
/// seed, so the campaign reproduces exactly.
library;

import 'dart:typed_data';

import 'package:coding_adventures_cas_ode_numeric/cas_ode_numeric.dart';
import 'package:coding_adventures_fuzz/coding_adventures_fuzz.dart';
import 'package:coding_adventures_symbolic_ir/symbolic_ir.dart' as sir;
import 'package:test/test.dart';

import 'mirror_test.dart' show evalNumeric;

int _at(Uint8List input, int k) => input[k % input.length];

const _stateNames = ['a', 'b', 'c'];

sir.IRNode _leaf(int b1, int b2, List<String> bound) {
  switch (b1 % 8) {
    case 0:
      return sir.intNode((b2 - 128) * 3);
    case 1:
      return sir.FloatNode(((b2 % 17) - 8).toDouble() / 2.0);
    case 2:
      return sir.RationalNode((b2 % 9) - 4, (b2 % 5) + 1);
    case 3:
      return sir.sym(bound[b2 % bound.length]);
    case 4:
      // The time variable.
      return sir.sym('t');
    case 5:
      // Unbound: forces Eval failures down some paths.
      return sir.sym('zz$b2');
    case 6:
      return sir.strNode('s$b2');
    default:
      return sir.intNode(0);
  }
}

sir.IRNode _tree(List<String> bound, int Function() b, int depth) {
  if (depth > 2 || b() % 3 == 0) {
    return _leaf(b(), b(), bound);
  }
  const heads = [sir.add, sir.sub, sir.mul, sir.neg, sir.pow];
  final name = heads[b() % heads.length];
  final n = name == sir.neg ? 1 : 2;
  return sir.apply(
      sir.sym(name), [for (var i = 0; i < n; i++) _tree(bound, b, depth + 1)]);
}

/// Bitwise trajectory equality: [Rk4Point.==] mirrors the
/// reference's derived `PartialEq`, so NaN states compare unequal
/// even across identical runs. The model compares bits instead.
bool _sameDouble(double a, double b) => a == b || (a.isNaN && b.isNaN);

bool _samePoint(Rk4Point a, Rk4Point b) {
  if (!_sameDouble(a.t, b.t) || a.state.length != b.state.length) {
    return false;
  }
  for (var i = 0; i < a.state.length; i++) {
    if (!_sameDouble(a.state[i], b.state[i])) {
      return false;
    }
  }
  return true;
}

bool _wellFormed(List<Rk4Point> traj, int n, double yFirst, double tEnd) {
  if (traj.isEmpty || traj[0].t != 0.0) {
    return false;
  }
  if (traj[0].state.length != n || traj[0].state[0] != yFirst) {
    return false;
  }
  for (final point in traj) {
    if (point.state.length != n) {
      return false;
    }
  }
  for (var i = 1; i < traj.length; i++) {
    if (traj[i].t <= traj[i - 1].t) {
      return false;
    }
  }
  return (traj.last.t - tEnd).abs() < 1e-9;
}

FuzzOutcome _target(Uint8List input, CoverageBitmap cov) {
  if (input.isEmpty) {
    return const OutcomePass();
  }
  cov.recordEdge(input[0] % 32);
  var j = 0;
  int b() {
    final v = _at(input, j);
    j++;
    return v;
  }

  try {
    final n = 1 + b() % 3;
    final names = _stateNames.sublist(0, n);
    final fIr = [for (var i = 0; i < n; i++) _tree(names, b, 0)];
    cov.recordEdge(40 + j % 32);
    final y0 = [for (var i = 0; i < n; i++) ((b() % 21) - 10).toDouble()];
    final tEnd = 0.5 + (b() % 8) * 0.25;
    final dt = 0.02 + (b() % 10) * 0.02;
    List<Rk4Point> run() => rk4Solve(
          fIr: fIr,
          y0: y0,
          tSpan: (0.0, tEnd),
          dt: dt,
          evalFn: evalNumeric,
          options: Rk4Options(stateNames: names),
        );

    List<Rk4Point>? r1;
    Rk4Error? e1;
    try {
      r1 = run();
    } on Rk4Error catch (e) {
      e1 = e;
    }
    cov.recordEdge(80 + (r1 == null ? 0 : r1.length) % 64);

    // Determinism across identical runs, success or failure.
    List<Rk4Point>? r2;
    Rk4Error? e2;
    try {
      r2 = run();
    } on Rk4Error catch (e) {
      e2 = e;
    }
    if ((r1 == null) != (r2 == null)) {
      return OutcomeCrash('flaky-success', ['determinism']);
    }
    if (e1 != e2) {
      return OutcomeCrash('flaky-error', ['determinism']);
    }
    if (r1 != null && r2 != null) {
      if (r1.length != r2.length) {
        return OutcomeCrash('flaky-length', ['determinism']);
      }
      for (var i = 0; i < r1.length; i++) {
        if (!_samePoint(r1[i], r2[i])) {
          return OutcomeCrash('nondeterministic', ['solve']);
        }
      }
      if (!_wellFormed(r1, n, y0[0], tEnd)) {
        return OutcomeCrash('malformed', ['trajectory']);
      }
    }
    return const OutcomePass();
  } on Rk4Error {
    // Unreachable: both runs catch Rk4Error above. Any escape is a
    // real bug, but this arm also documents the total contract.
    return OutcomeCrash('rk4error-escape', ['plumbing']);
  } catch (e) {
    return OutcomeCrash(e.runtimeType.toString(), ['fuzz-target']);
  }
}

List<Uint8List> get _corpus => [
      Uint8List(0),
      Uint8List.fromList(List<int>.filled(16, 0x00)),
      Uint8List.fromList(List<int>.filled(32, 0xff)),
      Uint8List.fromList(List<int>.generate(48, (i) => (i * 7 + 3) & 0xff)),
    ];

/// Runs the campaign over [_corpus] with [_target].
///
/// The committed test uses the defaults (2,000 iterations, seed
/// 662); longer ad-hoc runs import this file and pass bigger budgets.
FuzzReport runCampaign({int maxIterations = 2000, BigInt? seed}) => fuzzTarget(
      _corpus,
      FuzzOptions(
          maxIterations: maxIterations,
          maxInputLen: 96,
          seed: seed ?? BigInt.from(662)),
      _target,
    );

void main() {
  group('fuzz campaign', () {
    test('bounded run: total, deterministic, well-formed', () {
      final report = runCampaign();
      expect(report.crashes, isEmpty,
          reason: report.crashes
              .map((c) =>
                  '${c.signature} ${c.kind} ${c.frames} input=${c.minimalInput}')
              .join('; '));
      expect(report.iterations, greaterThan(100));
      expect(report.totalEdges, greaterThan(5));
    });
  });
}
