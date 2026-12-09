/// Fuzz campaign for
/// `coding_adventures_tls13_traffic_secret_update`, using the
/// in-lane `fuzz` package: hostile bytes choose a hash,
/// secret, and output length, and the model asserts only
/// [TrafficSecretUpdateError] ever escapes, verdicts stay
/// deterministic, and failures preserve the sentinel. Fixed
/// seed, so the campaign reproduces exactly.
library;

import 'dart:typed_data';

import 'package:coding_adventures_fuzz/coding_adventures_fuzz.dart';
import 'package:coding_adventures_hkdf/hkdf.dart';
import 'package:coding_adventures_tls13_traffic_secret_update/tls13_traffic_secret_update.dart';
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
    final algorithm =
        b() % 2 == 0 ? FixedHkdfHash.sha256 : FixedHkdfHash.sha384;
    cov.recordEdge(32 + (algorithm == FixedHkdfHash.sha256 ? 0 : 1));
    final secret = HkdfPrk.importExact(
      algorithm,
      Uint8List.fromList(
        [for (var i = 0; i < algorithm.hashLen; i++) b()],
      ),
    );
    try {
      final outLength = [0, 31, 32, 33, 47, 48, 49, 64][b() % 8];
      cov.recordEdge(64 + (outLength % 16));

      String run(Uint8List output) {
        try {
          deriveNextTrafficSecret(secret, output);
          return 'ok:${output.map((byte) => byte.toRadixString(16).padLeft(2, '0')).join()}';
        } on TrafficSecretUpdateError catch (e) {
          return 'err:$e';
        }
      }

      final first = Uint8List.fromList(List.filled(outLength, 0xa5));
      final second = Uint8List.fromList(List.filled(outLength, 0xa5));
      final a = run(first);
      cov.recordEdge(a.startsWith('ok:') ? 128 : 129);
      final c = run(second);
      if (a != c) {
        return OutcomeCrash('flaky-derive', ['determinism']);
      }
      if (!a.startsWith('ok:')) {
        if (first.any((byte) => byte != 0xa5) ||
            second.any((byte) => byte != 0xa5)) {
          return OutcomeCrash('failure-mutated-output', ['model']);
        }
      }
      return const OutcomePass();
    } finally {
      secret.dispose();
    }
  } catch (e) {
    return OutcomeCrash(e.runtimeType.toString(), ['fuzz-target']);
  }
}

List<Uint8List> get _corpus => [
      Uint8List(0),
      Uint8List.fromList(List<int>.generate(32, (i) => i)),
      Uint8List.fromList(List<int>.filled(20, 0xff)),
      Uint8List.fromList(List<int>.generate(48, (i) => i * 5)),
      Uint8List.fromList([1, 32, 0x42, 0x42, 0x42]),
    ];

/// Runs the campaign over [_corpus] with [_target].
///
/// The committed test uses the defaults (2,000 iterations, seed
/// 1386); longer ad-hoc runs import this file and pass bigger budgets.
FuzzReport runCampaign({int maxIterations = 2000, BigInt? seed}) => fuzzTarget(
      _corpus,
      FuzzOptions(
          maxIterations: maxIterations,
          maxInputLen: 96,
          seed: seed ?? BigInt.from(1386)),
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
