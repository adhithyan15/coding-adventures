/// Fuzz campaign for `coding_adventures_tls13_retry_key_schedule_binding`
/// over the in-lane `fuzz` package: hostile scalars and storage
/// suites must only fail in declared channels (binding failures
/// or the secret lane's mismatch; a raw error would be a crash)
/// and must be deterministic.
library;

import 'dart:typed_data';

import 'package:coding_adventures_fuzz/coding_adventures_fuzz.dart';
import 'package:coding_adventures_tls13_cipher_suite_policy/tls13_cipher_suite_policy.dart';
import 'package:coding_adventures_tls13_key_schedule/tls13_key_schedule.dart';
import 'package:coding_adventures_tls13_retry_key_schedule_binding/tls13_retry_key_schedule_binding.dart';
import 'package:coding_adventures_tls13_retry_transcript_binding/tls13_retry_transcript_binding.dart';
import 'package:coding_adventures_tls13_transcript/tls13_transcript.dart';
import 'package:coding_adventures_tls13_x25519_key_share_binding/tls13_x25519_key_share_binding.dart';
import 'package:test/test.dart';

import 'retry_fixture.dart';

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
    // Scalar: Alice's (bind path) or hostile bytes.
    final useAlice = b() % 2 == 0;
    final scalar = useAlice
        ? Uint8List.fromList(alicePrivate)
        : Uint8List.fromList([for (var i = 0; i < 32; i++) b()]);
    // Storage suite: transcript's 128 (bind path) or another.
    final suite = [
      CipherSuite.tlsAes128GcmSha256,
      CipherSuite.tlsAes256GcmSha384,
      CipherSuite.tlsChacha20Poly1305Sha256,
    ][b() % 3];

    String run() {
      try {
        return withRetryX25519Messages<String>((messages) {
          final output = Uint8List(32);
          try {
            final secret = deriveMessageBoundRetryX25519SharedSecret(
              messages,
              Uint8List.fromList(scalar),
              output,
            );
            final transcript = bindRetryTranscript(
              messages.messages.selection,
              TranscriptPolicy(4096),
            );
            final entry = CipherSuitePolicyEntry(
              suite,
              BigInt.from(1000),
            );
            final storage = BaseSecretStorage(
              CipherSuitePolicy([entry]).select(suite.wireId),
            );
            try {
              final bound = bindRetryKeySchedule(
                secret,
                transcript,
                storage,
              );
              return 'ok:${bound.baseSecrets.masterSecret[0]}';
            } on RetryKeyScheduleBindingError catch (e) {
              return 'bind:${e.debugName}';
            }
          } on KeyShareBindingError catch (e) {
            return 'secret:${e.debugName}';
          }
        });
      } on RetryKeyScheduleBindingError catch (e) {
        return 'outer:${e.debugName}';
      }
    }

    final a = run();
    cov.recordEdge(a.startsWith('ok:') ? 128 : 129);
    cov.recordEdge(140 + (a.hashCode & 7));
    final c = run();
    if (a != c) {
      return OutcomeCrash('flaky-bind', ['determinism']);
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
/// 1816); longer ad-hoc runs import this file and pass bigger budgets.
FuzzReport runCampaign({int maxIterations = 2000, BigInt? seed}) => fuzzTarget(
      _corpus,
      FuzzOptions(
          maxIterations: maxIterations,
          maxInputLen: 96,
          seed: seed ?? BigInt.from(1816)),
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
