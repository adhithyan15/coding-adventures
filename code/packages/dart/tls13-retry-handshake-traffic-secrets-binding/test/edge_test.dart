/// Edge tests for `tls13_retry_handshake_traffic_secrets_binding`:
/// byte-exact renderings (the differential re-verifies the full
/// spellings against the reference binary), error equality, the
/// sealed-evidence accessors, and snapshot divergence through
/// transcript advancement.
library;

import 'dart:typed_data';

import 'package:coding_adventures_hkdf/hkdf.dart';
import 'package:coding_adventures_hmac/hmac.dart';
import 'package:coding_adventures_tls13_cipher_suite_policy/tls13_cipher_suite_policy.dart';
import 'package:coding_adventures_tls13_finished/tls13_finished.dart';
import 'package:coding_adventures_tls13_handshake_traffic_secrets/tls13_handshake_traffic_secrets.dart';
import 'package:coding_adventures_tls13_hkdf_label/tls13_hkdf_label.dart';
import 'package:coding_adventures_tls13_key_schedule/tls13_key_schedule.dart';
import 'package:coding_adventures_tls13_retry_handshake_traffic_secrets_binding/tls13_retry_handshake_traffic_secrets_binding.dart';
import 'package:coding_adventures_tls13_retry_key_schedule_binding/tls13_retry_key_schedule_binding.dart';
import 'package:coding_adventures_tls13_retry_transcript_binding/tls13_retry_transcript_binding.dart';
import 'package:coding_adventures_tls13_transcript/tls13_transcript.dart';
import 'package:coding_adventures_tls13_x25519_key_share_binding/tls13_x25519_key_share_binding.dart';
import 'package:test/test.dart';

import 'retry_fixture.dart';

void main() {
  group('edges', () {
    test('errors carry reference spellings', () {
      final traffic = <RetryHandshakeTrafficSecretBindingError, String>{
        const TrafficBindingCipherSuiteMismatch(): 'CipherSuiteMismatch',
        const TrafficSecretFailure(
          HandshakeTrafficSecretError.cipherSuiteMismatch,
        ): 'TrafficSecret(CipherSuiteMismatch)',
        const TrafficSecretFailure(
          HandshakeTrafficSecretError.derivationFailed,
        ): 'TrafficSecret(DerivationFailed)',
      };
      for (final entry in traffic.entries) {
        expect(entry.key.debugName, entry.value);
      }
      expect(
        '${const TrafficBindingCipherSuiteMismatch()}',
        'TLS 1.3 retry transcript and traffic-secret storage use different cipher suites',
      );
      expect(
        '${const TrafficSecretFailure(HandshakeTrafficSecretError.transcriptHashMismatch)}',
        'TLS 1.3 retry handshake traffic-secret derivation failed',
      );

      final finished = <RetryServerFinishedKeyBindingError, String>{
        const WrongEndpointRole(): 'WrongEndpointRole',
        const FinishedBindingCipherSuiteMismatch(): 'CipherSuiteMismatch',
        const SecretImport(): 'SecretImport',
        const FinishedFailure(HashMismatch()): 'Finished(HashMismatch)',
        const FinishedFailure(FinishedTranscriptHashLengthMismatch()):
            'Finished(TranscriptHashLengthMismatch)',
        const FinishedFailure(FinishedOutputLengthMismatch()):
            'Finished(OutputLengthMismatch)',
        const FinishedFailure(PeerVerifyDataLengthMismatch()):
            'Finished(PeerVerifyDataLengthMismatch)',
        const FinishedFailure(VerifyDataMismatch()):
            'Finished(VerifyDataMismatch)',
        const FinishedFailure(
          KeyDerivationError(OutputLengthTooLarge()),
        ): 'Finished(KeyDerivation(OutputLengthTooLarge))',
        const FinishedFailure(
          KeyDerivationError(FramingError(HkdfLabelError.emptyLabel)),
        ): 'Finished(KeyDerivation(Framing(EmptyLabel)))',
        const FinishedFailure(
          KeyDerivationError(FramingError(HkdfLabelError.labelTooLong)),
        ): 'Finished(KeyDerivation(Framing(LabelTooLong)))',
        const FinishedFailure(
          KeyDerivationError(FramingError(HkdfLabelError.contextTooLong)),
        ): 'Finished(KeyDerivation(Framing(ContextTooLong)))',
        const FinishedFailure(
          KeyDerivationError(FramingError(HkdfLabelError.outputTooSmall)),
        ): 'Finished(KeyDerivation(Framing(OutputTooSmall)))',
        const FinishedFailure(
          KeyDerivationError(
            ExpandError(HkdfOutputTooLong(requested: 7, maximum: 9)),
          ),
        ): 'Finished(KeyDerivation(Expand(OutputTooLong { requested: 7, maximum: 9 })))',
        const FinishedFailure(
          KeyDerivationError(ExpandError(HkdfOutputTooShort())),
        ): 'Finished(KeyDerivation(Expand(OutputTooShort)))',
        const FinishedFailure(
          KeyDerivationError(ExpandError(HkdfInputTooLong())),
        ): 'Finished(KeyDerivation(Expand(InputTooLong)))',
        const FinishedFailure(
          KeyDerivationError(ExpandError(HkdfPrfRejectedKey())),
        ): 'Finished(KeyDerivation(Expand(PrfRejectedKey)))',
        const FinishedFailure(MacError(HmacEmptyKey())):
            'Finished(Mac(EmptyKey))',
        const FinishedFailure(MacError(HmacInputTooLong())):
            'Finished(Mac(InputTooLong))',
      };
      for (final entry in finished.entries) {
        expect(entry.key.debugName, entry.value);
      }
      expect(
        '${const WrongEndpointRole()}',
        'TLS 1.3 retry Finished-key storage selected the wrong endpoint role',
      );
      expect(
        '${const FinishedBindingCipherSuiteMismatch()}',
        'TLS 1.3 retry traffic secrets and Finished-key storage use different cipher suites',
      );
      expect(
        '${const SecretImport()}',
        'TLS 1.3 retry server handshake traffic secret import failed',
      );
      expect(
        '${const FinishedFailure(VerifyDataMismatch())}',
        'TLS 1.3 retry server Finished-key derivation failed',
      );

      final continuation = <RetryServerTranscriptContinuationError, String>{
        const TranscriptFailure(TranscriptErrorKind.transcriptLimitOutOfRange):
            'Transcript(TranscriptLimitOutOfRange)',
        const TranscriptFailure(TranscriptErrorKind.transcriptLimitExceeded):
            'Transcript(TranscriptLimitExceeded)',
        const TranscriptFailure(TranscriptErrorKind.hashMessageTooLong):
            'Transcript(HashMessageTooLong)',
        const TranscriptFailure(
          TranscriptErrorKind.helloRetryRequestAlreadyApplied,
        ): 'Transcript(HelloRetryRequestAlreadyApplied)',
        const ContinuationCipherSuiteMismatch(): 'CipherSuiteMismatch',
        const SnapshotMismatch(): 'SnapshotMismatch',
      };
      for (final entry in continuation.entries) {
        expect(entry.key.debugName, entry.value);
      }
      expect(
        '${const TranscriptFailure(TranscriptErrorKind.hashMessageTooLong)}',
        'TLS 1.3 retry transcript reconstruction failed',
      );
      expect(
        '${const ContinuationCipherSuiteMismatch()}',
        'TLS 1.3 reconstructed retry transcript selected a different cipher suite',
      );
      expect(
        '${const SnapshotMismatch()}',
        'TLS 1.3 reconstructed retry transcript did not reproduce the retained snapshot',
      );
    });

    test('errors compare by category and payload', () {
      expect(
        const TrafficBindingCipherSuiteMismatch(),
        const TrafficBindingCipherSuiteMismatch(),
      );
      expect(
        const TrafficBindingCipherSuiteMismatch() ==
            const TrafficSecretFailure(
              HandshakeTrafficSecretError.derivationFailed,
            ),
        isFalse,
      );
      expect(
        const TrafficSecretFailure(
              HandshakeTrafficSecretError.cipherSuiteMismatch,
            ) ==
            const TrafficSecretFailure(
              HandshakeTrafficSecretError.cipherSuiteMismatch,
            ),
        isTrue,
      );
      expect(
        const TrafficSecretFailure(
              HandshakeTrafficSecretError.cipherSuiteMismatch,
            ) ==
            const TrafficSecretFailure(
              HandshakeTrafficSecretError.derivationFailed,
            ),
        isFalse,
      );

      expect(const WrongEndpointRole(), const WrongEndpointRole());
      expect(
        const WrongEndpointRole() == const SecretImport(),
        isFalse,
      );
      expect(
        const FinishedBindingCipherSuiteMismatch(),
        const FinishedBindingCipherSuiteMismatch(),
      );
      expect(
        const FinishedBindingCipherSuiteMismatch() == const WrongEndpointRole(),
        isFalse,
      );
      expect(const SecretImport(), const SecretImport());
      expect(
        const SecretImport() == const WrongEndpointRole(),
        isFalse,
      );
      const finishedLeft = FinishedFailure(HashMismatch());
      const finishedRight = FinishedFailure(HashMismatch());
      const finishedOther = FinishedFailure(VerifyDataMismatch());
      expect(finishedLeft, finishedRight);
      expect(finishedLeft.hashCode, finishedRight.hashCode);
      expect(finishedLeft == finishedOther, isFalse);
      expect(finishedLeft == const WrongEndpointRole(), isFalse);

      expect(
        const TranscriptFailure(TranscriptErrorKind.hashMessageTooLong),
        const TranscriptFailure(TranscriptErrorKind.hashMessageTooLong),
      );
      expect(
        const TranscriptFailure(TranscriptErrorKind.hashMessageTooLong) ==
            const TranscriptFailure(
              TranscriptErrorKind.transcriptLimitExceeded,
            ),
        isFalse,
      );
      expect(
        const ContinuationCipherSuiteMismatch(),
        const ContinuationCipherSuiteMismatch(),
      );
      expect(
        const ContinuationCipherSuiteMismatch() == const SnapshotMismatch(),
        isFalse,
      );
      expect(const SnapshotMismatch(), const SnapshotMismatch());
      expect(
        const SnapshotMismatch() ==
            const TranscriptFailure(
              TranscriptErrorKind.hashMessageTooLong,
            ),
        isFalse,
      );
    });

    test('sealed evidence exposes the retained proof pieces', () {
      withRetryX25519Messages<void>((messages) {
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
        final storage = BaseSecretStorage(
          transcript.transcript.selectedSuite,
        );
        final base = bindRetryKeySchedule(secret, transcript, storage);
        final evidence = ExactRetryBaseSecrets.fromBound(base);

        expect(evidence.selectedSuite, transcript.transcript.selectedSuite);
        expect(evidence.transcriptHash(), transcript.transcript.snapshot());
        expect(identical(evidence.baseSecrets, base.baseSecrets), isTrue);
        expect(
          identical(
            evidence.finalClientHelloExtensions,
            transcript.messages.serverHello.selection.clientHello.extensions,
          ),
          isTrue,
        );
        expect(
          identical(
            evidence.extensionContextPolicy(),
            transcript.messages.serverHello.extensionPolicy,
          ),
          isTrue,
        );
        final rebuilt = evidence.reconstructTranscript();
        expect(rebuilt.snapshot(), transcript.transcript.snapshot());
      });
    });

    test('advancing the live transcript breaks snapshot equality', () {
      withRetryX25519Messages<void>((messages) {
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
        final suite = transcript.transcript.selectedSuite;
        final baseStorage = BaseSecretStorage(suite);
        final base = bindRetryKeySchedule(secret, transcript, baseStorage);
        final trafficStorage = HandshakeTrafficSecretStorage(suite);
        final traffic = bindRetryHandshakeTrafficSecrets(
          ExactRetryBaseSecrets.fromBound(base),
          trafficStorage,
        );
        final finishedStorage = FinishedKeyStorage(suite, FinishedRole.server);
        final finished = bindRetryServerFinishedKey(traffic, finishedStorage);

        // The live transcript stays mutable behind the proof:
        // advancing it diverges the snapshot the continuation
        // checks.
        transcript.transcript.update(Uint8List.fromList([0xAA]));
        try {
          bindRetryServerTranscriptContinuation(finished);
          fail('expected an error');
        } on RetryServerTranscriptContinuationError catch (error) {
          expect(error, const SnapshotMismatch());
        }
      });
    });

    test('sha384 chain binds 48-byte secrets end to end', () {
      withRetryX25519Messages<void>((messages) {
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
        final suite = transcript.transcript.selectedSuite;
        expect(suite.parameters.hkdfHash, HkdfHash.sha384);
        final baseStorage = BaseSecretStorage(suite);
        final base = bindRetryKeySchedule(secret, transcript, baseStorage);
        final trafficStorage = HandshakeTrafficSecretStorage(suite);
        final traffic = bindRetryHandshakeTrafficSecrets(
          ExactRetryBaseSecrets.fromBound(base),
          trafficStorage,
        );
        expect(traffic.trafficSecrets.clientSecret.length, 48);
        expect(traffic.trafficSecrets.serverSecret.length, 48);

        // Independent oracle: direct lane derives agree.
        final snapshot = transcript.transcript.snapshot();
        final oracleStorage = HandshakeTrafficSecretStorage(suite);
        final oracle = deriveHandshakeTrafficSecrets(
          base.baseSecrets,
          snapshot,
          oracleStorage,
        );
        expect(
          traffic.trafficSecrets.serverSecret,
          oracle.serverSecret,
        );
        final finishedStorage = FinishedKeyStorage(suite, FinishedRole.server);
        final finished = bindRetryServerFinishedKey(traffic, finishedStorage);
        final oraclePrk = HkdfPrk.importExact(
          FixedHkdfHash.sha384,
          oracle.serverSecret,
        );
        final oracleFinishedStorage = FinishedKeyStorage(
          suite,
          FinishedRole.server,
        );
        final oracleFinished = deriveFinishedKey(
          oraclePrk,
          oracleFinishedStorage,
        );
        final probeHash = Uint8List.fromList(
          List<int>.filled(48, 0x42),
        );
        final wantVerify = Uint8List(48);
        final gotVerify = Uint8List(48);
        oracleFinished.writeVerifyData(probeHash, wantVerify);
        finished.finishedKey.writeVerifyData(probeHash, gotVerify);
        expect(gotVerify, wantVerify);

        final continuation = bindRetryServerTranscriptContinuation(finished);
        expect(
          continuation.transcript.snapshot(),
          transcript.transcript.snapshot(),
        );
      }, CipherSuite.tlsAes256GcmSha384);
    });

    test('wrapper renderings are byte-exact', () {
      withRetryX25519Messages<void>((messages) {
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
        final suite = transcript.transcript.selectedSuite;
        final baseStorage = BaseSecretStorage(suite);
        final base = bindRetryKeySchedule(secret, transcript, baseStorage);
        final trafficStorage = HandshakeTrafficSecretStorage(suite);
        final traffic = bindRetryHandshakeTrafficSecrets(
          ExactRetryBaseSecrets.fromBound(base),
          trafficStorage,
        );
        expect(
          '$traffic',
          'BoundRetryHandshakeTrafficSecrets { evidence: "[RETAINED]", '
              'traffic_secrets: "[SECRET]" }',
        );
        final finishedStorage = FinishedKeyStorage(suite, FinishedRole.server);
        final finished = bindRetryServerFinishedKey(traffic, finishedStorage);
        expect(
          '$finished',
          'BoundRetryServerFinishedKey { handshake_traffic_secrets: "[RETAINED]", '
              'finished_key: "[SECRET]" }',
        );
        final continuation = bindRetryServerTranscriptContinuation(finished);
        expect(
          '$continuation',
          'BoundRetryServerTranscriptContinuation { server_finished_key: "[RETAINED]", '
              'transcript: "[RETAINED]" }',
        );
      });
    });
  });
}
