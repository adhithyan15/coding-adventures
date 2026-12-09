/// Behavioral mirrors of the Rust `tls13_retry_key_schedule_binding`
/// integration suite: each `test` below matches one `#[test]` in
/// `tests/tls13_retry_key_schedule_binding.rs`.
library;

import 'dart:typed_data';

import 'package:coding_adventures_tls13_cipher_suite_policy/tls13_cipher_suite_policy.dart';
import 'package:coding_adventures_tls13_key_schedule/tls13_key_schedule.dart';
import 'package:coding_adventures_tls13_retry_key_schedule_binding/tls13_retry_key_schedule_binding.dart';
import 'package:coding_adventures_tls13_retry_transcript_binding/tls13_retry_transcript_binding.dart';
import 'package:coding_adventures_tls13_transcript/tls13_transcript.dart';
import 'package:coding_adventures_tls13_x25519_key_share_binding/tls13_x25519_key_share_binding.dart';
import 'package:test/test.dart';

import 'retry_fixture.dart';

void main() {
  group('mirrors', () {
    test(
        'exact retry evidence derives the existing base schedule and stays attached',
        () {
      final expectedStorage = BaseSecretStorage(
        selectedSuite(CipherSuite.tlsAes128GcmSha256),
      );
      final expected = deriveEphemeralBaseSecrets(
        Uint8List.fromList(sharedSecret),
        expectedStorage,
      );
      final expectedEarly = Uint8List.fromList(expected.earlySecret);
      final expectedHandshake = Uint8List.fromList(expected.handshakeSecret);
      final expectedMaster = Uint8List.fromList(expected.masterSecret);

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
        final storage = BaseSecretStorage(transcript.transcript.selectedSuite);

        final bound = bindRetryKeySchedule(secret, transcript, storage);

        expect(identical(bound.sharedSecret, secret), isTrue);
        expect(identical(bound.transcript, transcript), isTrue);
        expect(bound.baseSecrets.earlySecret, expectedEarly);
        expect(bound.baseSecrets.handshakeSecret, expectedHandshake);
        expect(bound.baseSecrets.masterSecret, expectedMaster);
        final debug = '$bound';
        expect(
          debug,
          'BoundRetryBaseSecrets { shared_secret: "[SECRET]", '
          'transcript: "[RETAINED]", base_secrets: "[SECRET]" }',
        );
        expect(debug.contains('[RETAINED]'), isTrue);
        expect('[SECRET]'.allMatches(debug).length, greaterThanOrEqualTo(2));
        for (final disclosed in ['retry-schedule', '4a5d9d5b', '8520f009']) {
          expect(debug.contains(disclosed), isFalse);
        }
      });
    });

    test('independently constructed retry proofs are rejected', () {
      final output = Uint8List.fromList(List<int>.filled(32, 0xa5));
      withRetryX25519Messages<void>((secretMessages) {
        final secret = deriveMessageBoundRetryX25519SharedSecret(
          secretMessages,
          Uint8List.fromList(alicePrivate),
          output,
        );
        withRetryX25519Messages<void>((transcriptMessages) {
          final transcript = bindRetryTranscript(
            transcriptMessages.messages.selection,
            TranscriptPolicy(4096),
          );
          final storage =
              BaseSecretStorage(transcript.transcript.selectedSuite);

          try {
            bindRetryKeySchedule(secret, transcript, storage);
            fail('expected an error');
          } on RetryKeyScheduleBindingError catch (error) {
            expect(error, const MessageProofMismatch());
          }
        });
      });
    });

    test('caller storage with a different suite is rejected', () {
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
        final storage = BaseSecretStorage(
          selectedSuite(CipherSuite.tlsAes256GcmSha384),
        );

        try {
          bindRetryKeySchedule(secret, transcript, storage);
          fail('expected an error');
        } on RetryKeyScheduleBindingError catch (error) {
          expect(error, const BindingCipherSuiteMismatch());
        }
      });
    });

    test('public errors are stable and payload free', () {
      expect(
        '${const MessageProofMismatch()}',
        'TLS 1.3 retry transcript and shared secret use different message proofs',
      );
      expect(
        '${const BindingCipherSuiteMismatch()}',
        'TLS 1.3 retry transcript and base-secret storage use different cipher suites',
      );
    });
  });
}
