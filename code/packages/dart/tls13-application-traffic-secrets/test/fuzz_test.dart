/// Fuzz campaign for `coding_adventures_tls13_application_traffic_secrets`
/// over the in-lane `fuzz` package: hostile inputs must only fail
/// in declared channels (traffic, schedule, or transcript errors;
/// a raw error would be a crash) and must be deterministic.
library;

import 'dart:typed_data';

import 'package:coding_adventures_fuzz/coding_adventures_fuzz.dart';
import 'package:coding_adventures_tls13_application_traffic_secrets/tls13_application_traffic_secrets.dart';
import 'package:coding_adventures_tls13_cipher_suite_policy/tls13_cipher_suite_policy.dart';
import 'package:coding_adventures_tls13_key_schedule/tls13_key_schedule.dart';
import 'package:coding_adventures_tls13_transcript/tls13_transcript.dart';
import 'package:test/test.dart';

int _at(Uint8List input, int k) => input[k % input.length];

const _suites = [
  CipherSuite.tlsAes128GcmSha256,
  CipherSuite.tlsAes256GcmSha384,
  CipherSuite.tlsChacha20Poly1305Sha256,
];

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
    final suite = _suites[b() % 3];
    final mode = b() % 4;
    final outputSuite = mode == 1 ? _suites[(suite.index + 1) % 3] : suite;
    // Small lengths usually, long ones sometimes (schedule bound probes).
    final secretLength = b() % 4 == 0 ? 900 + (b() % 200) : b() % 49;
    final secret =
        Uint8List.fromList([for (var i = 0; i < secretLength; i++) b()]);
    final beforeLength = b() % 24;
    final before =
        Uint8List.fromList([for (var i = 0; i < beforeLength; i++) b()]);
    final afterLength = b() % 24;
    final after =
        Uint8List.fromList([for (var i = 0; i < afterLength; i++) b()]);

    String run() {
      try {
        SelectedCipherSuite selected(CipherSuite s) {
          final entry = CipherSuitePolicyEntry(s, BigInt.from(4096));
          return CipherSuitePolicy([entry]).select(s.wireId);
        }

        final baseSelected = selected(suite);
        final baseSecrets = deriveEphemeralBaseSecrets(
          secret,
          BaseSecretStorage(baseSelected),
        );
        final hashSuite = mode == 2 ? _suites[(suite.index + 1) % 3] : suite;
        final pending = PendingTls13Transcript(
          TranscriptPolicy(before.length + after.length + 1),
        );
        pending.update(before);
        final transcript = pending.select(selected(hashSuite));
        transcript.update(after);
        final snapshot = transcript.snapshot();
        final storage = ApplicationTrafficSecretStorage(selected(outputSuite));
        final secrets = deriveApplicationTrafficSecrets(
          baseSecrets,
          snapshot,
          storage,
        );
        var checksum =
            secrets.clientSecret.length + secrets.serverSecret.length;
        checksum += secrets.clientSecret[0] + secrets.serverSecret[0];
        // Re-derive with the swapped output suite, then dispose.
        try {
          final again = deriveApplicationTrafficSecrets(
            baseSecrets,
            snapshot,
            ApplicationTrafficSecretStorage(
              selected(_suites[(outputSuite.index + 1) % 3]),
            ),
          );
          checksum += again.clientSecret[0];
        } on ApplicationTrafficSecretError catch (e) {
          checksum += e.debugName.length;
        }
        storage.dispose();
        return 'ok:$checksum';
      } on ApplicationTrafficSecretError catch (e) {
        return 'traffic:${e.debugName}';
      } on KeyScheduleError catch (e) {
        return 'schedule:${e.debugName}';
      } on TranscriptError catch (e) {
        return 'transcript:${e.kind}';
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
      Uint8List.fromList(List<int>.filled(48, 0xff)),
      Uint8List.fromList(List<int>.generate(64, (i) => (i * 5) & 0xff)),
    ];

/// Runs the campaign over [_corpus] with [_target].
///
/// The committed test uses the defaults (2,000 iterations, seed
/// 1736); longer ad-hoc runs import this file and pass bigger budgets.
FuzzReport runCampaign({int maxIterations = 2000, BigInt? seed}) => fuzzTarget(
      _corpus,
      FuzzOptions(
          maxIterations: maxIterations,
          maxInputLen: 96,
          seed: seed ?? BigInt.from(1736)),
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
