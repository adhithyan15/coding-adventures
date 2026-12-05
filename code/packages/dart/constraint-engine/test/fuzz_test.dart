/// Fuzz campaign for `coding_adventures_constraint_engine`, using
/// the in-lane `fuzz` package: hostile byte strings decode into
/// bounded constraint programs driving [Engine.checkSat], and the
/// model asserts that a verdict (never an exception) always comes
/// back, that SAT models satisfy every assertion, and that verdicts
/// (with models and reasons) are deterministic. Fixed seed, so the
/// campaign reproduces exactly.
library;

import 'dart:typed_data';

import 'package:coding_adventures_constraint_core/constraint_core.dart' as core;
import 'package:coding_adventures_constraint_engine/constraint_engine.dart';
import 'package:coding_adventures_fuzz/coding_adventures_fuzz.dart';
import 'package:test/test.dart';

/// Builds a bounded predicate from bytes starting at [k].
(core.Predicate, int) _buildPred(
    Uint8List input, int k, int depth, List<String> ints, List<String> bools) {
  core.Predicate atom(int b) {
    switch (b % 6) {
      case 0:
        return core.PBool(b & 1 == 1);
      case 1:
        return core.PVar(ints[b % ints.length]);
      case 2:
        return core.PVar(bools[b % bools.length]);
      case 3:
        return core.PInt(BigInt.from(b) - BigInt.from(128));
      case 4:
        return core.PInt(BigInt.from((b % 21) - 10));
      default:
        return core.PVar('zz${b % 3}'); // undeclared, sometimes
    }
  }

  final b = input[k % input.length];
  k += 1;
  if (depth <= 0) {
    return (atom(b), k);
  }
  switch (b % 14) {
    case 0:
    case 1:
      return (atom(input[k % input.length]), k + 1);
    case 2:
    case 3:
      final parts = <core.Predicate>[];
      for (var i = 0, n = b % 4; i < n; i++) {
        final (p, nk) = _buildPred(input, k, depth - 1, ints, bools);
        parts.add(p);
        k = nk;
      }
      return (
        b % 2 == 0 ? core.Predicate.and(parts) : core.Predicate.or(parts),
        k
      );
    case 4:
      final (p, nk) = _buildPred(input, k, depth - 1, ints, bools);
      return (core.Predicate.not(p), nk);
    case 5:
    case 6:
    case 7:
      final (a, k1) = _buildPred(input, k, depth - 1, ints, bools);
      final (bb, k2) = _buildPred(input, k1, depth - 1, ints, bools);
      final p = switch (b % 3) {
        0 => core.PImplies(a, bb),
        1 => core.PEq(a, bb),
        _ => core.PNEq(a, bb),
      };
      return (p, k2);
    case 8:
      final parts = <core.Predicate>[];
      for (var i = 0, n = b % 4; i < n; i++) {
        final (p, nk) = _buildPred(input, k, depth - 1, ints, bools);
        parts.add(p);
        k = nk;
      }
      return (core.PAdd(parts), k);
    case 9:
      final (a, k1) = _buildPred(input, k, depth - 1, ints, bools);
      final (bb, k2) = _buildPred(input, k1, depth - 1, ints, bools);
      return (
        switch (b & 3) {
          0 => core.PSub(a, bb),
          1 => core.PLe(a, bb),
          2 => core.PGe(a, bb),
          _ => core.PGt(a, bb),
        },
        k2
      );
    case 10:
      final (t, nk) = _buildPred(input, k, depth - 1, ints, bools);
      return (
        core.PMul(coef: BigInt.from(b % 7) - BigInt.from(3), term: t),
        nk
      );
    case 11:
      final (c, k1) = _buildPred(input, k, depth - 1, ints, bools);
      final (t, k2) = _buildPred(input, k1, depth - 1, ints, bools);
      final (e, k3) = _buildPred(input, k2, depth - 1, ints, bools);
      return (core.PIte(c, t, e), k3);
    case 12:
      final (body, nk) = _buildPred(input, k, depth - 1, ints, bools);
      return (
        core.PForall(
            variable: ints[b % ints.length],
            sort: const core.SortInt(),
            body: body),
        nk
      );
    default:
      final (a, k1) = _buildPred(input, k, depth - 1, ints, bools);
      final (bb, k2) = _buildPred(input, k1, depth - 1, ints, bools);
      return (core.PLt(a, bb), k2);
  }
}

FuzzOutcome _target(Uint8List input, CoverageBitmap cov) {
  try {
    if (input.length < 6) {
      return const OutcomePass();
    }
    final ints = input[2] & 1 == 1 ? ['x', 'y'] : <String>[];
    final bools = input[2] & 2 == 2 ? ['p', 'q'] : <String>[];
    final bvs = input[0] & 1 == 1 ? ['v'] : <String>[];
    // Predicates may name undeclared variables (the engine must
    // refuse gracefully, never throw).
    final inames = ['x', 'y'];
    final bnames = ['p', 'q'];
    Engine build() {
      final e = Engine();
      for (final n in ints) {
        e.declareVar(n, const core.SortInt());
      }
      for (final n in bools) {
        e.declareVar(n, const core.SortBool());
      }
      for (final n in bvs) {
        e.declareVar(n, core.SortBitVec(1 + (input[1] % 8)));
      }
      var kk = 3;
      for (var i = 0, n = input[1] % 5; i < n; i++) {
        final (p, nk) = _buildPred(input, kk, 3, inames, bnames);
        e.assertPred(p);
        kk = nk;
      }
      return e;
    }

    final r1 = build().checkSat();
    cov.recordEdge(r1 is Sat
        ? 10
        : r1 is Unsat
            ? 11
            : 12);
    cov.recordEdge(30 + ints.length + 2 * bools.length + 4 * bvs.length);
    cov.recordEdge(40 + (input[1] % 5));

    // SAT models satisfy every assertion over declared variables.
    // (Assertions may name undeclared variables: like the reference,
    // the SAT tactic then invents values the model cannot show, so
    // only declared-only assertions are checked.)
    if (r1 is Sat) {
      // Rebuild to fetch the same assertions (deterministic).
      final asserts = <core.Predicate>[];
      var kk = 3;
      for (var i = 0, n = input[1] % 5; i < n; i++) {
        final (p, nk) = _buildPred(input, kk, 3, inames, bnames);
        asserts.add(p);
        kk = nk;
      }
      final declared = {...ints, ...bools, ...bvs};
      for (final a in asserts) {
        if (!a.freeVars().every(declared.contains)) {
          continue;
        }
        if (!evalBool(a, r1.value)) {
          return const OutcomeCrash('model-divergence', ['bad-model']);
        }
      }
      // Models cover every declared variable.
      for (final n in [...ints, ...bools, ...bvs]) {
        if (r1.value.get(n) == null) {
          return const OutcomeCrash('model-divergence', ['missing-var']);
        }
      }
    }

    // Determinism: same verdict, same model, same reason.
    final r2 = build().checkSat();
    if (r1.runtimeType != r2.runtimeType) {
      return const OutcomeCrash('model-divergence', ['verdict']);
    }
    if (r1 is Sat && r2 is Sat) {
      for (final n in [...ints, ...bools, ...bvs]) {
        if (r1.value.get(n) != r2.value.get(n)) {
          return const OutcomeCrash('model-divergence', ['model']);
        }
      }
    }
    if (r1 is Unknown && r2 is Unknown && r1.reason != r2.reason) {
      return const OutcomeCrash('model-divergence', ['reason']);
    }
    cov.recordEdge(20 + (r1 is Unknown ? 1 : 0));
    return const OutcomePass();
  } catch (e) {
    // The engine must never throw: every refusal is a value.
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
/// 630); longer ad-hoc runs import this file and pass bigger budgets.
FuzzReport runCampaign({int maxIterations = 2000, BigInt? seed}) => fuzzTarget(
      _corpus,
      FuzzOptions(
          maxIterations: maxIterations,
          maxInputLen: 128,
          seed: seed ?? BigInt.from(630)),
      _target,
    );

void main() {
  group('fuzz campaign', () {
    test('bounded run: verdicts always, models valid, deterministic', () {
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
