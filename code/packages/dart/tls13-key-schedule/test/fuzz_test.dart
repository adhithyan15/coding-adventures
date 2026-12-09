/// Fuzz campaign for `coding_adventures_tls13_key_schedule`
/// over the in-lane `fuzz` package: hostile shared secrets
/// must only fail in the declared channel (a raw dependency
/// error would be a crash) and must be deterministic.
library;

import 'dart:typed_data';

import 'package:coding_adventures_fuzz/coding_adventures_fuzz.dart';
import 'package:coding_adventures_tls13_cipher_suite_policy/tls13_cipher_suite_policy.dart';
import 'package:coding_adventures_tls13_key_schedule/tls13_key_schedule.dart';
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
    final suite = [
      CipherSuite.tlsAes128GcmSha256,
      CipherSuite.tlsAes256GcmSha384,
      CipherSuite.tlsChacha20Poly1305Sha256,
    ][b() % 3];
    final secretLength = b() % 2 == 0 ? b() % 100 : 1000 + (b() % 60);
    final secret =
        Uint8List.fromList([for (var i = 0; i < secretLength; i++) b()]);
    final secondLength = b() % 40;
    final second =
        Uint8List.fromList([for (var i = 0; i < secondLength; i++) b()]);

    String run() {
      try {
        final entry = CipherSuitePolicyEntry(suite, BigInt.from(4096));
        final selected = CipherSuitePolicy([entry]).select(suite.wireId);
        final storage = BaseSecretStorage(selected);
        final first = deriveEphemeralBaseSecrets(secret, storage);
        var checksum = first.earlySecret.length;
        checksum += first.handshakeSecret.length;
        checksum += first.masterSecret.length;
        // Re-derive over the same storage, then dispose.
        try {
          final again = deriveEphemeralBaseSecrets(second, storage);
          checksum += again.masterSecret[0];
        } on KeyScheduleError catch (e) {
          checksum += e.debugName.length;
        }
        storage.dispose();
        return 'ok:$checksum';
      } on KeyScheduleError catch (e) {
        return 'schedule:${e.debugName}';
      }
    }

    final a = run();
    cov.recordEdge(a.startsWith('ok:') ? 128 : 129);
    cov.recordEdge(140 + (a.hashCode & 7));
    final c = run();
    if (a != c) {
      return OutcomeCrash('flaky-derive', ['determinism']);
    }
    return const OutcomePass();
  } catch (e) {
    return OutcomeCrash(e.runtimeType.toString(), ['fuzz-target']);
  }
}

List<Uint8List> get _corpus => [
      Uint8List(0),
      Uint8List.fromList([1]),
      Uint8List.fromList(List<int>.filled(32, 0x42)),
      Uint8List.fromList(List<int>.filled(20, 0xff)),
      Uint8List.fromList(List<int>.generate(32, (i) => i * 5)),
    ];

/// Runs the campaign over [_corpus] with [_target].
///
/// The committed test uses the defaults (2,000 iterations, seed
/// 1726); longer ad-hoc runs import this file and pass bigger budgets.
FuzzReport runCampaign({int maxIterations = 2000, BigInt? seed}) => fuzzTarget(
      _corpus,
      FuzzOptions(
          maxIterations: maxIterations,
          maxInputLen: 96,
          seed: seed ?? BigInt.from(1726)),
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
