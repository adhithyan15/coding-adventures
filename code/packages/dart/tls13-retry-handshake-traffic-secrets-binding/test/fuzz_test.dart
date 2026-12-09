/// Fuzz campaign for
/// `coding_adventures_tls13_retry_handshake_traffic_secrets_binding`
/// over the in-lane `fuzz` package: hostile storage suites,
/// roles, and transcript advancement must only fail in declared
/// channels (a raw error would be a crash) and must be
/// deterministic.
library;

import 'dart:typed_data';

import 'package:coding_adventures_fuzz/coding_adventures_fuzz.dart';
import 'package:coding_adventures_tls13_cipher_suite_policy/tls13_cipher_suite_policy.dart';
import 'package:coding_adventures_tls13_finished/tls13_finished.dart';
import 'package:coding_adventures_tls13_handshake_traffic_secrets/tls13_handshake_traffic_secrets.dart';
import 'package:coding_adventures_tls13_key_schedule/tls13_key_schedule.dart';
import 'package:coding_adventures_tls13_retry_handshake_traffic_secrets_binding/tls13_retry_handshake_traffic_secrets_binding.dart';
import 'package:coding_adventures_tls13_retry_key_schedule_binding/tls13_retry_key_schedule_binding.dart';
import 'package:coding_adventures_tls13_retry_transcript_binding/tls13_retry_transcript_binding.dart';
import 'package:coding_adventures_tls13_transcript/tls13_transcript.dart';
import 'package:coding_adventures_tls13_x25519_key_share_binding/tls13_x25519_key_share_binding.dart';
import 'package:test/test.dart';

import 'retry_fixture.dart';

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
    final trafficSuite = _suites[b() % 3];
    final finishedSuite = _suites[b() % 3];
    final role = b() % 2 == 0 ? FinishedRole.server : FinishedRole.client;
    final advanceLen = b() % 24;
    final advanceByte = b();

    String run() {
      return withRetryX25519Messages<String>((messages) {
        final output = Uint8List(32);
        final secret = deriveMessageBoundRetryX25519SharedSecret(
          messages,
          Uint8List.fromList(alicePrivate),
          output,
        );
        final transcript = bindRetryTranscript(
          messages.messages.selection,
          TranscriptPolicy(4096),
        );
        final baseStorage = BaseSecretStorage(
          transcript.transcript.selectedSuite,
        );
        final base = bindRetryKeySchedule(secret, transcript, baseStorage);
        final evidence = ExactRetryBaseSecrets.fromBound(base);
        SelectedCipherSuite select(CipherSuite suite) => selectedSuite(suite);
        try {
          final traffic = bindRetryHandshakeTrafficSecrets(
            evidence,
            HandshakeTrafficSecretStorage(select(trafficSuite)),
          );
          try {
            final finished = bindRetryServerFinishedKey(
              traffic,
              FinishedKeyStorage(select(finishedSuite), role),
            );
            if (advanceLen > 0) {
              transcript.transcript.update(
                Uint8List.fromList(
                  List<int>.filled(advanceLen, advanceByte),
                ),
              );
            }
            try {
              final continuation =
                  bindRetryServerTranscriptContinuation(finished);
              return 'ok:${continuation.transcript.observedBytes}';
            } on RetryServerTranscriptContinuationError catch (e) {
              return 'cont:${e.debugName}';
            }
          } on RetryServerFinishedKeyBindingError catch (e) {
            return 'fin:${e.debugName}';
          }
        } on RetryHandshakeTrafficSecretBindingError catch (e) {
          return 'bind:${e.debugName}';
        }
      });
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
/// 1826); longer ad-hoc runs import this file and pass bigger budgets.
FuzzReport runCampaign({int maxIterations = 2000, BigInt? seed}) => fuzzTarget(
      _corpus,
      FuzzOptions(
          maxIterations: maxIterations,
          maxInputLen: 96,
          seed: seed ?? BigInt.from(1826)),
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
