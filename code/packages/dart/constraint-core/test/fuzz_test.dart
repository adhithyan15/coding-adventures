/// Fuzz campaign for `coding_adventures_constraint_core`, using
/// the in-lane `fuzz` package: hostile byte strings decode into
/// bounded predicates driving every pass, and the model asserts that
/// only [FormatException] (CNF budget) and [SortError] ever escape
/// and that every result is deterministic. Fixed seed, so the
/// campaign reproduces exactly.
library;

import 'dart:typed_data';

import 'package:coding_adventures_constraint_core/constraint_core.dart';
import 'package:coding_adventures_fuzz/coding_adventures_fuzz.dart';
import 'package:test/test.dart';

/// Builds a bounded predicate from bytes starting at [k].
(Predicate, int) _buildPred(Uint8List input, int k, int depth) {
  Predicate atom(int b) {
    switch (b % 5) {
      case 0:
        return PBool(b & 1 == 1);
      case 1:
        return PVar('x${b % 4}');
      case 2:
        return PInt(BigInt.from(b) - BigInt.from(128));
      case 3:
        return PReal(Rational.of(
            BigInt.from(b) - BigInt.from(128), BigInt.from((b % 7) + 1)));
      default:
        return PVar('y${b % 3}');
    }
  }

  final b = input[k % input.length];
  k += 1;
  if (depth <= 0) {
    return (atom(b), k);
  }
  switch (b % 20) {
    case 0:
    case 1:
      return (atom(input[k % input.length]), k + 1);
    case 2:
      final parts = <Predicate>[];
      for (var i = 0, n = b % 4; i < n; i++) {
        final (p, nk) = _buildPred(input, k, depth - 1);
        parts.add(p);
        k = nk;
      }
      return (Predicate.and(parts), k);
    case 3:
      final parts = <Predicate>[];
      for (var i = 0, n = b % 4; i < n; i++) {
        final (p, nk) = _buildPred(input, k, depth - 1);
        parts.add(p);
        k = nk;
      }
      return (Predicate.or(parts), k);
    case 4:
      final (p, nk) = _buildPred(input, k, depth - 1);
      return (Predicate.not(p), nk);
    case 5:
    case 6:
    case 7:
    case 8:
    case 9:
      final (a, k1) = _buildPred(input, k, depth - 1);
      final (bb, k2) = _buildPred(input, k1, depth - 1);
      final p = switch (b % 5) {
        0 => PImplies(a, bb),
        1 => PIff(a, bb),
        2 => PEq(a, bb),
        3 => PLe(a, bb),
        _ => PGt(a, bb),
      };
      return (p, k2);
    case 10:
      final parts = <Predicate>[];
      for (var i = 0, n = b % 4; i < n; i++) {
        final (p, nk) = _buildPred(input, k, depth - 1);
        parts.add(p);
        k = nk;
      }
      return (PAdd(parts), k);
    case 11:
      final (a, k1) = _buildPred(input, k, depth - 1);
      final (bb, k2) = _buildPred(input, k1, depth - 1);
      return (PSub(a, bb), k2);
    case 12:
      final (t, nk) = _buildPred(input, k, depth - 1);
      return (PMul(coef: BigInt.from(b) - BigInt.from(128), term: t), nk);
    case 13:
      final (c, k1) = _buildPred(input, k, depth - 1);
      final (t, k2) = _buildPred(input, k1, depth - 1);
      final (e, k3) = _buildPred(input, k2, depth - 1);
      return (PIte(c, t, e), k3);
    case 14:
    case 15:
      final (body, nk) = _buildPred(input, k, depth - 1);
      final v = 'x${b % 4}';
      final s = b & 1 == 1 ? const SortInt() : const SortBool();
      return (
        b & 2 == 0
            ? PForall(variable: v, sort: s, body: body)
            : PExists(variable: v, sort: s, body: body),
        nk
      );
    case 16:
      final (arr, k1) = _buildPred(input, k, depth - 1);
      final (idx, k2) = _buildPred(input, k1, depth - 1);
      return (PSelect(arr: arr, idx: idx), k2);
    case 17:
      final (arr, k1) = _buildPred(input, k, depth - 1);
      final (idx, k2) = _buildPred(input, k1, depth - 1);
      final (val, k3) = _buildPred(input, k2, depth - 1);
      return (PStore(arr: arr, idx: idx, val: val), k3);
    case 18:
      final args = <Predicate>[];
      for (var i = 0, n = b % 3; i < n; i++) {
        final (p, nk) = _buildPred(input, k, depth - 1);
        args.add(p);
        k = nk;
      }
      return (PApply(f: 'f${b % 3}', args: args), k);
    default:
      final (a, k1) = _buildPred(input, k, depth - 1);
      final (bb, k2) = _buildPred(input, k1, depth - 1);
      return (b & 1 == 0 ? PNEq(a, bb) : PLt(a, bb), k2);
  }
}

FuzzOutcome _target(Uint8List input, CoverageBitmap cov) {
  try {
    if (input.length < 4) {
      return const OutcomePass();
    }
    final (p, _) = _buildPred(input, 0, 4);
    cov.recordEdge(depthOf(p) % 32);

    // Every pass runs; only the two documented errors escape.
    String? cnfText;
    try {
      cnfText = '${p.toCnf()}';
    } on FormatException {
      cnfText = null; // budget refusal is honest
    }
    cov.recordEdge(cnfText == null ? 40 : 41);
    final first = (
      '${p.toNnf()}',
      '${p.simplify()}',
      p.freeVars().join(','),
      depthOf(p),
      '$p',
      cnfText ?? '',
    );

    Sort? sort;
    try {
      final env = SortEnv();
      for (final v in p.freeVars()) {
        env[v] = input[v.hashCode % input.length] & 1 == 1
            ? const SortInt()
            : const SortBool();
      }
      sort = inferSort(p, env);
    } on SortError {
      sort = null; // documented inference failure
    }
    cov.recordEdge(sort == null ? 50 : 51);

    // Determinism: rebuild from the same bytes and compare text.
    final (p2, _) = _buildPred(input, 0, 4);
    String? cnf2;
    try {
      cnf2 = '${p2.toCnf()}';
    } on FormatException {
      cnf2 = null;
    }
    final second = (
      '${p2.toNnf()}',
      '${p2.simplify()}',
      p2.freeVars().join(','),
      depthOf(p2),
      '$p2',
      cnf2 ?? '',
    );
    if (first.$1 != second.$1 ||
        first.$2 != second.$2 ||
        first.$3 != second.$3 ||
        first.$4 != second.$4 ||
        first.$5 != second.$5 ||
        first.$6 != second.$6) {
      return const OutcomeCrash('model-divergence', ['determinism']);
    }
    return const OutcomePass();
  } catch (e) {
    // Anything but FormatException/SortError (caught above, at each
    // call site) is a crash.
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
/// 628); longer ad-hoc runs import this file and pass bigger budgets.
FuzzReport runCampaign({int maxIterations = 2000, BigInt? seed}) => fuzzTarget(
      _corpus,
      FuzzOptions(
          maxIterations: maxIterations,
          maxInputLen: 128,
          seed: seed ?? BigInt.from(628)),
      _target,
    );

void main() {
  group('fuzz campaign', () {
    test('bounded run: only documented errors, results deterministic', () {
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
