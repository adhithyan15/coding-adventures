/// Behavioral mirrors of the Rust `tls13_traffic_key_material` unit
/// tests: each `test` below matches one `#[test]` in the `tests`
/// module of `src/lib.rs`. (The integration `optimized_ir.rs`
/// gate inspects Rust/LLVM codegen and has no Dart behavior to
/// mirror; its wiping guarantee is covered behaviorally by the
/// wipe tests here.) Hex vectors are decoded at runtime; every
/// literal below was extracted programmatically from the
/// reference source and byte-verified against it.
library;

import 'dart:typed_data';

import 'package:coding_adventures_hkdf/hkdf.dart';
import 'package:coding_adventures_tls13_cipher_suite_policy/tls13_cipher_suite_policy.dart';
import 'package:coding_adventures_tls13_traffic_key_material/tls13_traffic_key_material.dart';
import 'package:test/test.dart';

// 32 bytes
const String kSecret128 =
    'b3eddb126e067f35a780b3abf45e2d8f3b1a950738f52e9600746a0e27a55a21';

// 16 bytes
const String kKey128 = 'dbfaa693d1762c5b666af5d950258d01';

// 12 bytes
const String kIv128 = '5bd3c71b836e0b76bb73265f';

// 32 bytes
const String kKey384 =
    '6877d022f1c61d24ebb7487c16752d9a4798e40431c75b39320e537c90e23225';

// 12 bytes
const String kIv384 = '42822531a0fe88648fc09e9f';

// 32 bytes
const String kSecretChacha =
    'b3eddb126e067f35a780b3abf45e2d8f3b1a950738f52e9600746a0e27a55a21';

// 32 bytes
const String kKeyChacha =
    '73bfffe9212112f34b54106f2be9617a394d95c8f360452bd4ef2be66b9d8392';

// 12 bytes
const String kIvChacha = '5bd3c71b836e0b76bb73265f';

Uint8List _hex(String hex) {
  final bytes = <int>[];
  for (var i = 0; i < hex.length; i += 2) {
    bytes.add(int.parse(hex.substring(i, i + 2), radix: 16));
  }
  return Uint8List.fromList(bytes);
}

String _hexOf(Uint8List bytes) =>
    bytes.map((b) => b.toRadixString(16).padLeft(2, '0')).join();

SelectedCipherSuite _selected(CipherSuite suite, int recordLimit) {
  final entry = CipherSuitePolicyEntry(suite, BigInt.from(recordLimit));
  return CipherSuitePolicy([entry]).select(suite.wireId);
}

void main() {
  group('mirrors', () {
    test('derives rfc8448 aes128 handshake key and iv', () {
      final prk = HkdfPrk.importExact(
        FixedHkdfHash.sha256,
        _hex(kSecret128),
      );
      final suite = _selected(CipherSuite.tlsAes128GcmSha256, 4096);
      final storage = TrafficKeyMaterialStorage(suite);

      final material = deriveTrafficKeyMaterial(prk, storage);

      expect(material.key, _hex(kKey128));
      expect(material.iv, _hex(kIv128));
      expect(material.selectedSuite, suite);
      expect(material.recordLimit, BigInt.from(4096));
      expect(material.aead, AeadAlgorithm.aes128Gcm);
      // The reference also asserts the unwritten storage tail
      // stays zero; that white-box peek has no accessor by
      // design (success views cover only the exact prefix),
      // so the assertion is unobservable here. The wipe tests
      // below prove clearing behaviorally instead.
    });

    test('derives independent aes256 sha384 key and iv', () {
      final secret = Uint8List.fromList(
        List<int>.generate(48, (index) => index),
      );
      final prk = HkdfPrk.importExact(FixedHkdfHash.sha384, secret);
      final suite = _selected(CipherSuite.tlsAes256GcmSha384, 2048);
      final storage = TrafficKeyMaterialStorage(suite);

      final material = deriveTrafficKeyMaterial(prk, storage);

      expect(material.key, _hex(kKey384));
      expect(material.iv, _hex(kIv384));
      expect(material.aead, AeadAlgorithm.aes256Gcm);
      expect(material.parameters.hkdfHash, HkdfHash.sha384);
    });

    test('derives chacha key with suite selected length', () {
      final prk = HkdfPrk.importExact(
        FixedHkdfHash.sha256,
        _hex(kSecretChacha),
      );
      final suite = _selected(CipherSuite.tlsChacha20Poly1305Sha256, 8192);
      final storage = TrafficKeyMaterialStorage(suite);

      final material = deriveTrafficKeyMaterial(prk, storage);

      expect(material.key, _hex(kKeyChacha));
      expect(material.iv, _hex(kIvChacha));
      expect(material.aead, AeadAlgorithm.chacha20Poly1305);
    });

    test('rejects suite and secret hash mismatches', () {
      final sha256 = HkdfPrk.importExact(
        FixedHkdfHash.sha256,
        Uint8List.fromList(List<int>.filled(32, 0x11)),
      );
      final sha384 = HkdfPrk.importExact(
        FixedHkdfHash.sha384,
        Uint8List.fromList(List<int>.filled(48, 0x22)),
      );
      final sha384Storage = TrafficKeyMaterialStorage(
        _selected(CipherSuite.tlsAes256GcmSha384, 1),
      );
      final sha256Storage = TrafficKeyMaterialStorage(
        _selected(CipherSuite.tlsAes128GcmSha256, 1),
      );

      try {
        deriveTrafficKeyMaterial(sha256, sha384Storage);
        fail('expected an error');
      } on TrafficKeyMaterialError catch (error) {
        expect(error, const TrafficHashMismatch());
      }
      try {
        deriveTrafficKeyMaterial(sha384, sha256Storage);
        fail('expected an error');
      } on TrafficKeyMaterialError catch (error) {
        expect(error, const TrafficHashMismatch());
      }
    });

    test('failed rederivation wipes older key material', () {
      final suite = _selected(CipherSuite.tlsAes128GcmSha256, 2);
      final storage = TrafficKeyMaterialStorage(suite);
      final matching = HkdfPrk.importExact(
        FixedHkdfHash.sha256,
        Uint8List.fromList(List<int>.filled(32, 0x33)),
      );
      final mismatch = HkdfPrk.importExact(
        FixedHkdfHash.sha384,
        Uint8List.fromList(List<int>.filled(48, 0x44)),
      );

      final first = deriveTrafficKeyMaterial(matching, storage);
      expect(first.key.any((byte) => byte != 0), isTrue);
      expect(first.iv.any((byte) => byte != 0), isTrue);

      try {
        deriveTrafficKeyMaterial(mismatch, storage);
        fail('expected an error');
      } on TrafficKeyMaterialError catch (error) {
        expect(error, const TrafficHashMismatch());
      }
      // The reference peeks at the private arrays; the
      // retained views observe the same wipe.
      expect(first.key.every((byte) => byte == 0), isTrue);
      expect(first.iv.every((byte) => byte == 0), isTrue);
    });

    test('debug and errors disclose only public metadata', () {
      final secret = Uint8List.fromList(List<int>.filled(32, 0xa5));
      final prk = HkdfPrk.importExact(FixedHkdfHash.sha256, secret);
      final suite = _selected(CipherSuite.tlsAes128GcmSha256, 77);
      final storage = TrafficKeyMaterialStorage(suite);
      final storageDebug = '$storage';
      expect(storageDebug.contains('key_material: "[REDACTED]"'), isTrue);
      final material = deriveTrafficKeyMaterial(prk, storage);
      final debug = '$material';

      expect(debug.contains('TlsAes128GcmSha256'), isTrue);
      expect(debug.contains('record_limit: 77'), isTrue);
      expect(debug.contains(_hexOf(secret)), isFalse);
      expect(debug.contains(_hexOf(material.key)), isFalse);
      expect(debug.contains(_hexOf(material.iv)), isFalse);
      expect(
        '${const TrafficHashMismatch()}',
        'TLS 1.3 traffic secret hash does not match the selected cipher suite',
      );
      expect(
        '${const TrafficUnsupportedParameters()}',
        'TLS 1.3 cipher-suite parameters exceed reviewed bounds',
      );
    });
  });
}
