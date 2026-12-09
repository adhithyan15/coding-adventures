/// Documentation tests for `coding_adventures_tls13_key_schedule`:
/// the README snippet, exactly as written.
library;

import 'dart:typed_data';

import 'package:coding_adventures_tls13_cipher_suite_policy/tls13_cipher_suite_policy.dart';
import 'package:coding_adventures_tls13_key_schedule/tls13_key_schedule.dart';
import 'package:test/test.dart';

void main() {
  group('docs', () {
    test('readme snippet', () {
      final entry = CipherSuitePolicyEntry(
        CipherSuite.tlsAes128GcmSha256,
        BigInt.from(4096),
      );
      final selectedSuite = CipherSuitePolicy([entry]).select(0x1301);
      final sharedSecret = Uint8List.fromList(List<int>.filled(32, 0x42));

      final storage = BaseSecretStorage(selectedSuite);
      final secrets = deriveEphemeralBaseSecrets(sharedSecret, storage);
      final handshake = secrets.handshakeSecret;
      expect(handshake.length, 32);
    });
  });
}
