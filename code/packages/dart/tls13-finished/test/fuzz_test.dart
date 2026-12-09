/// Fuzz campaign for `coding_adventures_tls13_finished`,
/// using the in-lane `fuzz` package: hostile bytes choose a
/// suite, base key, transcript, and outputs, and the model
/// asserts only [FinishedError] ever escapes, verdicts stay
/// deterministic, and failures preserve outputs. Fixed seed,
/// so the campaign reproduces exactly.
library;

import 'dart:typed_data';

import 'package:coding_adventures_fuzz/coding_adventures_fuzz.dart';
import 'package:coding_adventures_hkdf/hkdf.dart';
import 'package:coding_adventures_tls13_cipher_suite_policy/tls13_cipher_suite_policy.dart';
import 'package:coding_adventures_tls13_finished/tls13_finished.dart';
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
    final suite = CipherSuite.values[b() % CipherSuite.values.length];
    cov.recordEdge(32 + suite.index);
    final hashLen = suite.parameters.hkdfHash.outputLength;
    final prk = HkdfPrk.importExact(
      hashLen == 32 ? FixedHkdfHash.sha256 : FixedHkdfHash.sha384,
      Uint8List.fromList([for (var i = 0; i < hashLen; i++) b()]),
    );
    final storage = FinishedKeyStorage(
      CipherSuitePolicy([
        CipherSuitePolicyEntry(suite, BigInt.from(1024)),
      ]).select(suite.wireId),
      b() % 2 == 0 ? FinishedRole.client : FinishedRole.server,
    );
    try {
      final key = deriveFinishedKey(prk, storage);
      final transcriptLength = [0, 31, 32, 33, 47, 48, 49][b() % 7];
      final outputLength = [0, 31, 32, 33, 47, 48, 49][b() % 7];
      cov.recordEdge(64 + (transcriptLength % 16));
      final transcriptHash = Uint8List.fromList([
        for (var i = 0; i < transcriptLength; i++) b(),
      ]);
      final flip = b() % 3 == 0;

      String run(Uint8List output) {
        try {
          key.writeVerifyData(transcriptHash, output);
          final peer = Uint8List.fromList(output);
          if (flip && peer.isNotEmpty) {
            peer[peer.length - 1] ^= 0xff;
          }
          try {
            key.verifyPeer(transcriptHash, peer);
            return 'ok:${output.length}';
          } on FinishedError catch (e) {
            return 'ver:$e';
          }
        } on FinishedError catch (e) {
          return 'err:$e';
        }
      }

      final first = Uint8List.fromList(List.filled(outputLength, 0xa5));
      final second = Uint8List.fromList(List.filled(outputLength, 0xa5));
      final a = run(first);
      cov.recordEdge(a.startsWith('ok:') ? 128 : 129);
      final c = run(second);
      if (a != c) {
        return OutcomeCrash('flaky-finished', ['determinism']);
      }
      if (a.startsWith('err:')) {
        if (first.any((byte) => byte != 0xa5) ||
            second.any((byte) => byte != 0xa5)) {
          return OutcomeCrash('failure-mutated-output', ['model']);
        }
      }
      if (flip && a.startsWith('ok:')) {
        return OutcomeCrash('flipped-peer-verified', ['model']);
      }
      return const OutcomePass();
    } finally {
      prk.dispose();
      storage.dispose();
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
  Uint8List.fromList([0, 32, 32, 0, 0]),
];

/// Runs the campaign over [_corpus] with [_target].
///
/// The committed test uses the defaults (2,000 iterations, seed
/// 1416); longer ad-hoc runs import this file and pass bigger budgets.
FuzzReport runCampaign({int maxIterations = 2000, BigInt? seed}) => fuzzTarget(
  _corpus,
  FuzzOptions(
    maxIterations: maxIterations,
    maxInputLen: 96,
    seed: seed ?? BigInt.from(1416),
  ),
  _target,
);

void main() {
  group('fuzz campaign', () {
    test('bounded run: total, deterministic, well-formed', () {
      final report = runCampaign();
      expect(
        report.crashes,
        isEmpty,
        reason: report.crashes
            .map(
              (c) =>
                  '${c.signature} ${c.kind} ${c.frames} input=${c.minimalInput}',
            )
            .join('; '),
      );
      expect(report.iterations, greaterThan(100));
      expect(report.totalEdges, greaterThan(5));
    });
  });
}
