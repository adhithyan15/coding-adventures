/// Behavioral mirrors of the Rust `tls13_record_protection_state`
/// unit tests: each `test` below matches one `#[test]` in the
/// `tests` module of `src/lib.rs`. Hex vectors are decoded at
/// runtime; every literal below was extracted programmatically
/// from the reference source and byte-verified against it.
library;

import 'dart:typed_data';

import 'package:coding_adventures_hkdf/hkdf.dart';
import 'package:coding_adventures_tls13_cipher_suite_policy/tls13_cipher_suite_policy.dart';
import 'package:coding_adventures_tls13_record_protection_state/tls13_record_protection_state.dart';
import 'package:coding_adventures_tls13_traffic_key_material/tls13_traffic_key_material.dart';
import 'package:test/test.dart';

// 32 bytes
const String kSecret =
    'b3eddb126e067f35a780b3abf45e2d8f3b1a950738f52e9600746a0e27a55a21';

// 16 bytes
const String kKey = 'dbfaa693d1762c5b666af5d950258d01';

// 12 bytes
const String kNonceFirst = '5bd3c71b836e0b76bb73265f';

// 12 bytes
const String kNonceSecond = '5bd3c71b836e0b76bb73265e';

Uint8List _hex(String hex) {
  final bytes = <int>[];
  for (var i = 0; i < hex.length; i += 2) {
    bytes.add(int.parse(hex.substring(i, i + 2), radix: 16));
  }
  return Uint8List.fromList(bytes);
}

SelectedCipherSuite _selected(CipherSuite suite, int recordLimit) {
  final entry = CipherSuitePolicyEntry(suite, BigInt.from(recordLimit));
  return CipherSuitePolicy([entry]).select(suite.wireId);
}

TrafficKeyMaterial _material(
  SelectedCipherSuite suite,
  FixedHkdfHash hash,
  Uint8List secret,
  TrafficKeyMaterialStorage storage,
) {
  final prk = HkdfPrk.importExact(hash, secret);
  return deriveTrafficKeyMaterial(prk, storage);
}

void main() {
  group('mirrors', () {
    test('rfc8448 key and iv remain bound to consumed sequences', () {
      final suite = _selected(CipherSuite.tlsAes128GcmSha256, 2);
      final storage = TrafficKeyMaterialStorage(suite);
      final material = _material(
        suite,
        FixedHkdfHash.sha256,
        _hex(kSecret),
        storage,
      );
      final state = RecordProtectionState(material);

      final first = state.reserveNext();
      expect(first.sequenceNumber, 0);
      expect(first.key, _hex(kKey));
      expect(first.nonce, _hex(kNonceFirst));
      expect(first.aead, AeadAlgorithm.aes128Gcm);
      expect(first.tagLength, 16);
      expect(first.selectedSuite, suite);

      final second = state.reserveNext();
      expect(second.sequenceNumber, 1);
      expect(second.nonce, _hex(kNonceSecond));
    });

    test('exhaustion consumes no additional sequence', () {
      final suite = _selected(CipherSuite.tlsChacha20Poly1305Sha256, 1);
      final storage = TrafficKeyMaterialStorage(suite);
      final material = _material(
        suite,
        FixedHkdfHash.sha256,
        Uint8List.fromList(List<int>.filled(32, 0x42)),
        storage,
      );
      final state = RecordProtectionState(material);

      expect(state.reserveNext().sequenceNumber, 0);
      expect(state.recordsUsed, 1);
      expect(state.remainingRecords, 0);
      try {
        state.reserveNext();
        fail('expected an error');
      } on RecordProtectionStateError catch (error) {
        expect(error, RecordProtectionStateError.sequenceExhausted);
      }
      expect(state.recordsUsed, 1);
    });

    test('suite is the only source of routing and lengths', () {
      final cases = [
        (
          CipherSuite.tlsAes128GcmSha256,
          FixedHkdfHash.sha256,
          AeadAlgorithm.aes128Gcm,
          16,
        ),
        (
          CipherSuite.tlsAes256GcmSha384,
          FixedHkdfHash.sha384,
          AeadAlgorithm.aes256Gcm,
          32,
        ),
        (
          CipherSuite.tlsChacha20Poly1305Sha256,
          FixedHkdfHash.sha256,
          AeadAlgorithm.chacha20Poly1305,
          32,
        ),
      ];

      for (final (suiteId, hash, aead, keyLength) in cases) {
        final suite = _selected(suiteId, 3);
        final secret = Uint8List.fromList(List<int>.filled(48, 0x5a));
        final hashLength = hash == FixedHkdfHash.sha256 ? 32 : 48;
        final storage = TrafficKeyMaterialStorage(suite);
        final material = _material(
          suite,
          hash,
          Uint8List.sublistView(secret, 0, hashLength),
          storage,
        );
        final state = RecordProtectionState(material);
        final reservation = state.reserveNext();

        expect(reservation.selectedSuite, suite);
        expect(reservation.aead, aead);
        expect(reservation.key.length, keyLength);
        expect(reservation.nonce.length, 12);
        expect(reservation.tagLength, 16);
      }
    });

    test('diagnostics reveal only public metadata', () {
      final suite = _selected(CipherSuite.tlsAes128GcmSha256, 2);
      final storage = TrafficKeyMaterialStorage(suite);
      final material = _material(
        suite,
        FixedHkdfHash.sha256,
        Uint8List.fromList(List<int>.filled(32, 0x42)),
        storage,
      );
      final state = RecordProtectionState(material);

      final stateDebug = '$state';
      expect(stateDebug.contains('[REDACTED]'), isTrue);
      expect(stateDebug.contains('42424242'), isFalse);

      final reservationDebug = '${state.reserveNext()}';
      expect(reservationDebug.contains('[REDACTED]'), isTrue);
      expect(reservationDebug.contains('42424242'), isFalse);
    });

    test('error categories are stable and payload free', () {
      final errors = [
        RecordProtectionStateError.unsupportedSuiteParameters,
        RecordProtectionStateError.sequenceExhausted,
        RecordProtectionStateError.invariantViolation,
      ];

      for (final error in errors) {
        final debug = error.debugName;
        final display = '$error';
        expect(debug.contains('['), isFalse);
        expect(display.contains('['), isFalse);
        expect(display.contains('key'), isFalse);
        expect(display.contains('nonce'), isFalse);
      }
    });
  });
}
