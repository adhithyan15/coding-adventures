/// Documentation tests for
/// `coding_adventures_tls13_retry_handshake_traffic_secrets_binding`:
/// the README snippet, exactly as written.
library;

import 'dart:typed_data';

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
  group('docs', () {
    test('readme snippet', () {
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
        final evidence = ExactRetryBaseSecrets.fromBound(base);
        final storage = HandshakeTrafficSecretStorage(suite);
        final finishedStorage = FinishedKeyStorage(suite, FinishedRole.server);

        final traffic = bindRetryHandshakeTrafficSecrets(evidence, storage);
        final finished = bindRetryServerFinishedKey(traffic, finishedStorage);
        final continuation = bindRetryServerTranscriptContinuation(finished);
        expect(traffic.trafficSecrets.clientSecret.length, 32);
        expect(continuation.transcript.helloRetryRequestApplied, isTrue);
      });
    });
  });
}
