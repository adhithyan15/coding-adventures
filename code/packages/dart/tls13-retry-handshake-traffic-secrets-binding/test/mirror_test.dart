/// Behavioral mirrors of the Rust
/// `tls13_retry_handshake_traffic_secrets_binding` integration
/// suite: each `test` below matches one `#[test]` in
/// `tests/tls13_retry_handshake_traffic_secrets_binding.rs`.
/// (The reference `Error::source` assertions have no Dart
/// counterpart: these lanes do not chain errors.)
library;

import 'dart:typed_data';

import 'package:coding_adventures_hkdf/hkdf.dart';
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

void main() {
  group('mirrors', () {
    test('derives from and retains the exact retry base schedule', () {
      final output = Uint8List.fromList(List<int>.filled(32, 0xa5));
      withRetryX25519Messages<void>((messages) {
        final secret = deriveMessageBoundRetryX25519SharedSecret(
          messages,
          Uint8List.fromList(alicePrivate),
          output,
        );
        final transcript = bindRetryTranscript(
          messages.messages.selection,
          TranscriptPolicy(4096),
        );
        final suite = transcript.transcript.selectedSuite;
        final baseStorage = BaseSecretStorage(suite);
        final base = bindRetryKeySchedule(secret, transcript, baseStorage);

        final snapshot = transcript.transcript.snapshot();
        final expectedStorage = HandshakeTrafficSecretStorage(suite);
        final expected = deriveHandshakeTrafficSecrets(
          base.baseSecrets,
          snapshot,
          expectedStorage,
        );
        final expectedClient = Uint8List.fromList(expected.clientSecret);
        final expectedServer = Uint8List.fromList(expected.serverSecret);

        final outputStorage = HandshakeTrafficSecretStorage(suite);
        final evidence = ExactRetryBaseSecrets.fromBound(base);
        final bound = bindRetryHandshakeTrafficSecrets(
          evidence,
          outputStorage,
        );

        expect(identical(bound.evidence, evidence), isTrue);
        expect(bound.trafficSecrets.clientSecret, expectedClient);
        expect(bound.trafficSecrets.serverSecret, expectedServer);

        final expectedPrk = HkdfPrk.importExact(
          FixedHkdfHash.sha256,
          expectedServer,
        );
        final expectedFinishedStorage = FinishedKeyStorage(
          suite,
          FinishedRole.server,
        );
        final expectedFinishedKey = deriveFinishedKey(
          expectedPrk,
          expectedFinishedStorage,
        );
        final finishedStorage = FinishedKeyStorage(suite, FinishedRole.server);
        final serverFinished = bindRetryServerFinishedKey(
          bound,
          finishedStorage,
        );
        final transcriptHash = Uint8List.fromList(
          List<int>.filled(32, 0x42),
        );
        final expectedVerifyData = Uint8List(32);
        final actualVerifyData = Uint8List(32);
        expectedFinishedKey.writeVerifyData(
          transcriptHash,
          expectedVerifyData,
        );
        serverFinished.finishedKey.writeVerifyData(
          transcriptHash,
          actualVerifyData,
        );

        expect(
          identical(
            serverFinished.handshakeTrafficSecrets,
            bound,
          ),
          isTrue,
        );
        expect(serverFinished.finishedKey.role, FinishedRole.server);
        expect(
          serverFinished.finishedKey.selectedSuite,
          bound.trafficSecrets.selectedSuite,
        );
        expect(actualVerifyData, expectedVerifyData);
        final continuation = bindRetryServerTranscriptContinuation(
          serverFinished,
        );
        expect(
          identical(continuation.serverFinishedKey, serverFinished),
          isTrue,
        );
        expect(
          continuation.transcript.selectedSuite,
          transcript.transcript.selectedSuite,
        );
        expect(
          continuation.transcript.snapshot(),
          transcript.transcript.snapshot(),
        );
        expect(
          continuation.transcript.policy,
          transcript.transcript.policy,
        );
        expect(
          continuation.transcript.observedBytes,
          transcript.transcript.observedBytes,
        );
        expect(continuation.transcript.helloRetryRequestApplied, isTrue);
        final continuationDebug = '$continuation';
        expect(continuationDebug.contains('[RETAINED]'), isTrue);
        for (final disclosed in ['retry-traffic', '8520f009', 'de9edb7d']) {
          expect(continuationDebug.contains(disclosed), isFalse);
        }
        final finishedDebug = '$serverFinished';
        expect(finishedDebug.contains('[RETAINED]'), isTrue);
        expect(finishedDebug.contains('[SECRET]'), isTrue);
        for (final disclosed in ['retry-traffic', '8520f009', 'de9edb7d']) {
          expect(finishedDebug.contains(disclosed), isFalse);
        }
        final debug = '$bound';
        expect(debug.contains('[RETAINED]'), isTrue);
        expect(debug.contains('[SECRET]'), isTrue);
        for (final disclosed in ['retry-traffic', '8520f009', 'de9edb7d']) {
          expect(debug.contains(disclosed), isFalse);
        }
        // `intoParts` has no reference test; cover the
        // decomposition here where the full chain exists.
        final (finishedProof, continuedTranscript) = continuation.intoParts();
        expect(identical(finishedProof, serverFinished), isTrue);
        expect(
          continuedTranscript.snapshot(),
          continuation.transcript.snapshot(),
        );
      });
    });

    test('rejects output storage for another suite before derivation', () {
      final output = Uint8List.fromList(List<int>.filled(32, 0xa5));
      withRetryX25519Messages<void>((messages) {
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
        final outputStorage = HandshakeTrafficSecretStorage(
          selectedSuite(CipherSuite.tlsAes256GcmSha384),
        );

        try {
          bindRetryHandshakeTrafficSecrets(
            ExactRetryBaseSecrets.fromBound(base),
            outputStorage,
          );
          fail('expected an error');
        } on RetryHandshakeTrafficSecretBindingError catch (error) {
          expect(error, const TrafficBindingCipherSuiteMismatch());
        }
      });
    });

    test('finished key binding rejects role and suite substitution', () {
      final output = Uint8List.fromList(List<int>.filled(32, 0xa5));
      withRetryX25519Messages<void>((messages) {
        final secret = deriveMessageBoundRetryX25519SharedSecret(
          messages,
          Uint8List.fromList(alicePrivate),
          output,
        );
        final transcript = bindRetryTranscript(
          messages.messages.selection,
          TranscriptPolicy(4096),
        );
        final suite = transcript.transcript.selectedSuite;
        final baseStorage = BaseSecretStorage(suite);
        final base = bindRetryKeySchedule(secret, transcript, baseStorage);
        final trafficStorage = HandshakeTrafficSecretStorage(suite);
        final traffic = bindRetryHandshakeTrafficSecrets(
          ExactRetryBaseSecrets.fromBound(base),
          trafficStorage,
        );

        final clientStorage = FinishedKeyStorage(suite, FinishedRole.client);
        try {
          bindRetryServerFinishedKey(traffic, clientStorage);
          fail('expected an error');
        } on RetryServerFinishedKeyBindingError catch (error) {
          expect(error, const WrongEndpointRole());
        }

        final otherSuite = selectedSuite(CipherSuite.tlsAes256GcmSha384);
        final otherSuiteStorage = FinishedKeyStorage(
          otherSuite,
          FinishedRole.server,
        );
        try {
          bindRetryServerFinishedKey(traffic, otherSuiteStorage);
          fail('expected an error');
        } on RetryServerFinishedKeyBindingError catch (error) {
          expect(error, const FinishedBindingCipherSuiteMismatch());
        }
      });
    });

    test('errors are stable and payload free', () {
      const mismatch = TrafficBindingCipherSuiteMismatch();
      expect(
        '$mismatch',
        'TLS 1.3 retry transcript and traffic-secret storage use different cipher suites',
      );

      const derivation = TrafficSecretFailure(
        HandshakeTrafficSecretError.derivationFailed,
      );
      expect(
        '$derivation',
        'TLS 1.3 retry handshake traffic-secret derivation failed',
      );
      expect('$derivation'.contains('retry-traffic'), isFalse);
      expect(derivation.debugName.contains('retry-traffic'), isFalse);

      for (final error in [
        const WrongEndpointRole(),
        const FinishedBindingCipherSuiteMismatch(),
        const SecretImport(),
      ]) {
        final display = '$error';
        final debug = error.debugName;
        expect(display.contains('retry-traffic'), isFalse);
        expect(debug.contains('retry-traffic'), isFalse);
      }

      for (final error in [
        const TranscriptFailure(TranscriptErrorKind.hashMessageTooLong),
        const ContinuationCipherSuiteMismatch(),
        const SnapshotMismatch(),
      ]) {
        final display = '$error';
        final debug = error.debugName;
        expect(display.contains('retry-traffic'), isFalse);
        expect(debug.contains('retry-traffic'), isFalse);
      }
    });
  });
}
