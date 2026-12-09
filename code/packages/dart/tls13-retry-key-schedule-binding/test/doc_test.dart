/// Documentation tests for
/// `coding_adventures_tls13_retry_key_schedule_binding`: the README
/// snippet, exactly as written.
library;

import 'dart:typed_data';

import 'package:coding_adventures_tls13_key_schedule/tls13_key_schedule.dart';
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
        final storage = BaseSecretStorage(
          transcript.transcript.selectedSuite,
        );

        final bound = bindRetryKeySchedule(secret, transcript, storage);
        final master = bound.baseSecrets.masterSecret;
        expect(master.length, 32);
      });
    });
  });
}
