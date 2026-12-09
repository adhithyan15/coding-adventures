/// Documentation tests for
/// `coding_adventures_tls13_traffic_key_material`: the README
/// snippet, exactly as written (the crate doctest's shape).
library;

import 'dart:typed_data';

import 'package:coding_adventures_hkdf/hkdf.dart';
import 'package:coding_adventures_tls13_cipher_suite_policy/tls13_cipher_suite_policy.dart';
import 'package:coding_adventures_tls13_traffic_key_material/tls13_traffic_key_material.dart';
import 'package:test/test.dart';

void main() {
  group('docs', () {
    test('readme snippet', () {
      final entry = CipherSuitePolicyEntry(
        CipherSuite.tlsAes128GcmSha256,
        BigInt.from(1024),
      );
      final selectedSuite = CipherSuitePolicy([entry]).select(0x1301);
      final trafficSecret = HkdfPrk.importExact(
        FixedHkdfHash.sha256,
        Uint8List.fromList(List<int>.filled(32, 0x42)),
      );

      final storage = TrafficKeyMaterialStorage(selectedSuite);
      final material = deriveTrafficKeyMaterial(trafficSecret, storage);
      final key = material.key;
      expect(key.length, 16);
      expect(material.iv.length, 12);
    });
  });
}
