/// Documentation tests for
/// `coding_adventures_tls13_record_protection_state`: the README
/// snippet, exactly as written.
library;

import 'dart:typed_data';

import 'package:coding_adventures_hkdf/hkdf.dart';
import 'package:coding_adventures_tls13_cipher_suite_policy/tls13_cipher_suite_policy.dart';
import 'package:coding_adventures_tls13_record_protection_state/tls13_record_protection_state.dart';
import 'package:coding_adventures_tls13_traffic_key_material/tls13_traffic_key_material.dart';
import 'package:test/test.dart';

void main() {
  group('docs', () {
    test('readme snippet', () {
      final entry = CipherSuitePolicyEntry(
        CipherSuite.tlsAes128GcmSha256,
        BigInt.from(1024),
      );
      final selected = CipherSuitePolicy([entry]).select(0x1301);
      final prk = HkdfPrk.importExact(
        FixedHkdfHash.sha256,
        Uint8List.fromList(List<int>.filled(32, 0x42)),
      );
      final storage = TrafficKeyMaterialStorage(selected);
      final material = deriveTrafficKeyMaterial(prk, storage);

      final state = RecordProtectionState(material);
      final reservation = state.reserveNext();
      final nonce = reservation.nonce;
      expect(nonce.length, 12);
      expect(reservation.sequenceNumber, 0);
    });
  });
}
