/// Fuzz campaign for `coding_adventures_vis_geometric_estimation`,
/// using the in-lane `fuzz` package: hostile bytes build point
/// correspondences, and the model asserts the estimators only
/// ever throw [EstimationError], stay deterministic, and keep
/// accepted matrices well-shaped. Fixed seed, so the campaign
/// reproduces exactly.
library;

import 'dart:typed_data';

import 'package:coding_adventures_fuzz/coding_adventures_fuzz.dart';
import 'package:coding_adventures_vis_geometric_estimation/vis_geometric_estimation.dart';
import 'package:test/test.dart';

int _at(Uint8List input, int k) => input[k % input.length];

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

  double coord() {
    switch (b() % 6) {
      case 0:
        return ((b() % 41) - 20).toDouble() / 2.0;
      case 1:
        return (b() % 200 - 100).toDouble();
      case 2:
        return [0.0, 1.0, -1.0, 10.0][b() % 4];
      case 3:
        return [1e-12, -1e-12, 1e-9, 1e12][b() % 4];
      case 4:
        return [double.infinity, double.negativeInfinity][b() % 2];
      default:
        return double.nan;
    }
  }

  try {
    List<(double, double)> points() =>
        [for (var i = 0, n = b() % 7; i < n; i++) (coord(), coord())];
    final fromA = points();
    final toA = points();
    final fromH = points();
    final toH = points();
    cov.recordEdge(
        40 + (fromA.length + toA.length + fromH.length + toH.length) % 32);

    Object runAffine() {
      try {
        return estimateAffine(fromA, toA);
      } on EstimationError catch (e) {
        return e;
      }
    }

    Object runHomography() {
      try {
        return estimateHomography(fromH, toH);
      } on EstimationError catch (e) {
        return e;
      }
    }

    final a1 = runAffine();
    final h1 = runHomography();
    cov.recordEdge(a1 is List ? 80 : 81);
    cov.recordEdge(h1 is List ? 90 : 91);
    // Determinism across identical runs: compare structurally
    // (NaN matrix entries never equal themselves, so render
    // through a NaN-aware encoding first).
    String encode(Object o) {
      if (o is! List) {
        return '$o';
      }
      final buf = StringBuffer();
      for (final row in o.cast<List<double>>()) {
        for (final v in row) {
          buf.write(v.isNaN ? 'NaN' : '$v');
          buf.write(',');
        }
      }
      return buf.toString();
    }

    if (encode(runAffine()) != encode(a1) ||
        encode(runHomography()) != encode(h1)) {
      return OutcomeCrash('flaky-estimate', ['determinism']);
    }
    for (final m in [a1, h1]) {
      if (m is List) {
        final mat = m.cast<List<double>>();
        if (mat.length != 3 || mat.any((row) => row.length != 3)) {
          return OutcomeCrash('bad-shape', ['matrix']);
        }
      }
    }
    return const OutcomePass();
  } on EstimationError {
    // Unreachable: both runners catch EstimationError. Any
    // escape is a real bug.
    return OutcomeCrash('error-escape', ['plumbing']);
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
/// 687); longer ad-hoc runs import this file and pass bigger budgets.
FuzzReport runCampaign({int maxIterations = 2000, BigInt? seed}) => fuzzTarget(
      _corpus,
      FuzzOptions(
          maxIterations: maxIterations,
          maxInputLen: 96,
          seed: seed ?? BigInt.from(687)),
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
