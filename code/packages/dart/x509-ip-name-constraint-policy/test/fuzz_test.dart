/// Fuzz campaign for
/// `coding_adventures_x509_ip_name_constraint_policy`, using
/// the in-lane `fuzz` package: hostile bytes choose
/// constraints and addresses, and the model asserts
/// evaluation only ever throws [IpNameConstraintError],
/// stays deterministic, and keeps accepted verdicts
/// consistent. Fixed seed, so the campaign reproduces
/// exactly.
library;

import 'dart:typed_data';

import 'package:coding_adventures_fuzz/coding_adventures_fuzz.dart';
import 'package:coding_adventures_x509_ip_name_constraint_policy/x509_ip_name_constraint_policy.dart';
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

  try {
    List<Uint8List> collection(int maxCount, List<int> Function() lens) {
      final count = b() % (maxCount + 1);
      return [
        for (var i = 0; i < count; i++)
          Uint8List.fromList([for (final _ in lens()) b()])
      ];
    }

    // Shapes cluster on 4/8/16/32 with hostile outliers.
    List<int> shape() {
      final pick = b() % 10;
      final length = [4, 8, 16, 32][pick % 4] + (pick >= 4 ? b() % 3 - 1 : 0);
      return List.filled(length < 0 ? 0 : length, 0);
    }

    final permitted = collection(5, shape);
    final excluded = collection(5, shape);
    final presented = collection(5, shape);
    cov.recordEdge(32 + ((permitted.length + excluded.length) % 32));
    cov.recordEdge(64 + (presented.length % 32));

    String run() {
      try {
        final evidence =
            evaluateIpNameConstraints(permitted, excluded, presented);
        if (evidence.count != presented.length ||
            evidence.isEmpty != presented.isEmpty) {
          throw StateError('count drift');
        }
        return 'ok:${evidence.count}';
      } on IpNameConstraintError catch (e) {
        return 'err:$e';
      }
    }

    final a = run();
    cov.recordEdge(a.startsWith('ok:') ? 128 : 129);
    final c = run();
    if (a != c) {
      return OutcomeCrash('flaky-evaluate', ['determinism']);
    }
    return const OutcomePass();
  } on StateError catch (e) {
    return OutcomeCrash(e.message, ['model']);
  } catch (e) {
    return OutcomeCrash(e.runtimeType.toString(), ['fuzz-target']);
  }
}

List<Uint8List> get _corpus => [
      Uint8List(0),
      Uint8List.fromList([1, 0, 8, 192, 0, 2, 0, 255, 255, 255, 0]),
      Uint8List.fromList(List<int>.filled(20, 0xff)),
      Uint8List.fromList(List<int>.generate(32, (i) => i * 5)),
      Uint8List.fromList([3, 3, 3, 4, 4, 4, 16, 16, 32, 32]),
    ];

/// Runs the campaign over [_corpus] with [_target].
///
/// The committed test uses the defaults (2,000 iterations, seed
/// 1286); longer ad-hoc runs import this file and pass bigger budgets.
FuzzReport runCampaign({int maxIterations = 2000, BigInt? seed}) => fuzzTarget(
      _corpus,
      FuzzOptions(
          maxIterations: maxIterations,
          maxInputLen: 96,
          seed: seed ?? BigInt.from(1286)),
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
