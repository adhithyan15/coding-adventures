/// Documentation tests for
/// `coding_adventures_tls13_application_traffic_secrets`:
/// the README snippet, exactly as written.
library;

import 'dart:typed_data';

import 'package:coding_adventures_tls13_application_traffic_secrets/tls13_application_traffic_secrets.dart';
import 'package:coding_adventures_tls13_cipher_suite_policy/tls13_cipher_suite_policy.dart';
import 'package:coding_adventures_tls13_key_schedule/tls13_key_schedule.dart';
import 'package:coding_adventures_tls13_transcript/tls13_transcript.dart';
import 'package:test/test.dart';

void main() {
  group('docs', () {
    test('readme snippet', () {
      final entry = CipherSuitePolicyEntry(
        CipherSuite.tlsAes128GcmSha256,
        BigInt.from(4096),
      );
      final selectedSuite = CipherSuitePolicy([entry]).select(0x1301);
      final baseStorage = BaseSecretStorage(selectedSuite);
      final baseSecrets = deriveEphemeralBaseSecrets(
        Uint8List.fromList(List<int>.filled(32, 0x42)),
        baseStorage,
      );
      final pending = PendingTls13Transcript(TranscriptPolicy(8));
      pending.update(Uint8List.fromList([1, 2, 3]));
      final transcript = pending.select(selectedSuite);
      transcript.update(Uint8List.fromList([4, 5]));
      final snapshot = transcript.snapshot();

      final storage = ApplicationTrafficSecretStorage(selectedSuite);
      final secrets = deriveApplicationTrafficSecrets(
        baseSecrets,
        snapshot,
        storage,
      );
      final client = secrets.clientSecret;
      expect(client.length, 32);
      expect(secrets.serverSecret.length, 32);
    });
  });
}
