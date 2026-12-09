/// Property tests for
/// `coding_adventures_tls13_retry_handshake_traffic_secrets_binding`
/// over the in-lane `pbt` package: the full outcome matrix
/// (storage suites, endpoint role, transcript advancement)
/// with independent-oracle agreement on the success path.
/// Fixed seeds.
library;

import 'dart:typed_data';

import 'package:coding_adventures_hkdf/hkdf.dart';
import 'package:coding_adventures_pbt/coding_adventures_pbt.dart';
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

void _check(String name, Verdict verdict) {
  if (verdict is Fail) {
    fail('$name falsified: [${verdict.failureId}] ${verdict.message}');
  }
}

BigInt _b(int v) => BigInt.from(v);

const _suites = [
  CipherSuite.tlsAes128GcmSha256,
  CipherSuite.tlsAes256GcmSha384,
  CipherSuite.tlsChacha20Poly1305Sha256,
];

void main() {
  group('properties', () {
    test('outcome matrix matches the reference order', () {
      // ((trafficSuite, finishedSuite, role), advanceLen).
      final gen = Gen.tuple2(
        Gen.tuple2(
          Gen.tuple2(
            Gen.integer(_b(0), _b(2)),
            Gen.integer(_b(0), _b(2)),
          ),
          Gen.integer(_b(0), _b(1)),
        ),
        Gen.integer(_b(0), _b(8)),
      );
      _check(
        'outcome matrix',
        checkProperty<(((BigInt, BigInt), BigInt), BigInt)>(
          _b(18201),
          PbtOptions(numTests: 120, seed: _b(18201)),
          (rng) => gen.sample(rng),
          (t) {
            final trafficSuite = _suites[t.$1.$1.$1.toInt() % 3];
            final finishedSuite = _suites[t.$1.$1.$2.toInt() % 3];
            final role = t.$1.$2.toInt() == 0
                ? FinishedRole.server
                : FinishedRole.client;
            final advanceLen = t.$2.toInt();
            return withRetryX25519Messages<bool>((messages) {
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
              SelectedCipherSuite select(CipherSuite suite) =>
                  selectedSuite(suite);
              final baseStorage = BaseSecretStorage(
                transcript.transcript.selectedSuite,
              );
              final base = bindRetryKeySchedule(
                secret,
                transcript,
                baseStorage,
              );
              final evidence = ExactRetryBaseSecrets.fromBound(base);

              // Stage 1: traffic bind.
              final BoundRetryHandshakeTrafficSecrets traffic;
              try {
                traffic = bindRetryHandshakeTrafficSecrets(
                  evidence,
                  HandshakeTrafficSecretStorage(select(trafficSuite)),
                );
              } on RetryHandshakeTrafficSecretBindingError catch (error) {
                return trafficSuite != CipherSuite.tlsAes128GcmSha256 &&
                    error == const TrafficBindingCipherSuiteMismatch();
              }
              if (trafficSuite != CipherSuite.tlsAes128GcmSha256) {
                return false;
              }

              // Stage 2: finished bind.
              final BoundRetryServerFinishedKey finished;
              try {
                finished = bindRetryServerFinishedKey(
                  traffic,
                  FinishedKeyStorage(select(finishedSuite), role),
                );
              } on RetryServerFinishedKeyBindingError catch (error) {
                if (role != FinishedRole.server) {
                  return error == const WrongEndpointRole();
                }
                return finishedSuite != CipherSuite.tlsAes128GcmSha256 &&
                    error == const FinishedBindingCipherSuiteMismatch();
              }
              if (role != FinishedRole.server ||
                  finishedSuite != CipherSuite.tlsAes128GcmSha256) {
                return false;
              }

              // Stage 3: continuation, after optional advancement.
              if (advanceLen > 0) {
                transcript.transcript.update(
                  Uint8List.fromList(
                    List<int>.filled(advanceLen, 0xAA),
                  ),
                );
              }
              try {
                final continuation =
                    bindRetryServerTranscriptContinuation(finished);
                if (advanceLen > 0) return false;
                // Independent oracle agreement on success.
                final snapshot = transcript.transcript.snapshot();
                final oracleStorage = HandshakeTrafficSecretStorage(
                  select(CipherSuite.tlsAes128GcmSha256),
                );
                final oracle = deriveHandshakeTrafficSecrets(
                  base.baseSecrets,
                  snapshot,
                  oracleStorage,
                );
                if (traffic.trafficSecrets.clientSecret.join(',') !=
                    oracle.clientSecret.join(',')) {
                  return false;
                }
                final oraclePrk = HkdfPrk.importExact(
                  FixedHkdfHash.sha256,
                  oracle.serverSecret,
                );
                final oracleFinishedStorage = FinishedKeyStorage(
                  select(CipherSuite.tlsAes128GcmSha256),
                  FinishedRole.server,
                );
                final oracleFinished = deriveFinishedKey(
                  oraclePrk,
                  oracleFinishedStorage,
                );
                final wantVerify = Uint8List(32);
                final gotVerify = Uint8List(32);
                final probeHash = Uint8List.fromList(
                  List<int>.filled(32, 0x42),
                );
                oracleFinished.writeVerifyData(probeHash, wantVerify);
                finished.finishedKey.writeVerifyData(probeHash, gotVerify);
                return wantVerify.join(',') == gotVerify.join(',') &&
                    continuation.transcript.snapshot() == snapshot;
              } on RetryServerTranscriptContinuationError catch (error) {
                return advanceLen > 0 && error == const SnapshotMismatch();
              }
            });
          },
        ),
      );
    });
  });
}
