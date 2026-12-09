/// Edge tests for `tls13_record_protection_state`: byte-exact
/// `Debug` renderings (the differential re-verifies the full
/// spellings against the reference binary), the int64 ceiling
/// gate, exhaustion walks, reservation snapshot semantics, and
/// error renderings.
library;

import 'dart:typed_data';

import 'package:coding_adventures_hkdf/hkdf.dart';
import 'package:coding_adventures_tls13_cipher_suite_policy/tls13_cipher_suite_policy.dart';
import 'package:coding_adventures_tls13_record_protection_state/tls13_record_protection_state.dart';
import 'package:coding_adventures_tls13_traffic_key_material/tls13_traffic_key_material.dart';
import 'package:test/test.dart';

SelectedCipherSuite _selected(CipherSuite suite, BigInt recordLimit) {
  final entry = CipherSuitePolicyEntry(suite, recordLimit);
  return CipherSuitePolicy([entry]).select(suite.wireId);
}

TrafficKeyMaterial _material(
  SelectedCipherSuite suite,
  TrafficKeyMaterialStorage storage,
  int fill,
) {
  final hash = suite.parameters.hkdfHash == HkdfHash.sha384
      ? FixedHkdfHash.sha384
      : FixedHkdfHash.sha256;
  final prk = HkdfPrk.importExact(
    hash,
    Uint8List.fromList(List<int>.filled(hash.hashLen, fill)),
  );
  return deriveTrafficKeyMaterial(prk, storage);
}

void main() {
  group('edges', () {
    test('debug renderings are byte-exact', () {
      final cases = [
        (
          CipherSuite.tlsAes128GcmSha256,
          'TlsAes128GcmSha256',
          'Aes128Gcm',
          16,
        ),
        (
          CipherSuite.tlsAes256GcmSha384,
          'TlsAes256GcmSha384',
          'Aes256Gcm',
          32,
        ),
        (
          CipherSuite.tlsChacha20Poly1305Sha256,
          'TlsChacha20Poly1305Sha256',
          'Chacha20Poly1305',
          32,
        ),
      ];
      for (final (suite, suiteDebug, aeadDebug, keyLength) in cases) {
        final selected = _selected(suite, BigInt.from(5));
        final storage = TrafficKeyMaterialStorage(selected);
        final state = RecordProtectionState(
          _material(selected, storage, 0xa5),
        );
        expect(state.selectedSuite, selected);
        expect(state.recordsUsed, 0);
        expect(state.remainingRecords, 5);
        expect(
          '$state',
          'RecordProtectionState { '
              'suite: $suiteDebug, '
              'aead: $aeadDebug, '
              'records_used: 0, '
              'record_limit: 5, '
              'key_material: "[REDACTED]", .. }',
        );
        final reservation = state.reserveNext();
        expect(reservation.sequenceNumber, 0);
        expect(reservation.tagLength, 16);
        expect(
          '$reservation',
          'RecordProtectionReservation { '
              'suite: $suiteDebug, '
              'aead: $aeadDebug, '
              'sequence_number: 0, '
              'key_length: $keyLength, '
              'nonce_length: 12, '
              'tag_length: 16, '
              'key_material: "[REDACTED]", .. }',
        );
        // The state rendering tracks consumption.
        expect(
          '$state',
          'RecordProtectionState { '
              'suite: $suiteDebug, '
              'aead: $aeadDebug, '
              'records_used: 1, '
              'record_limit: 5, '
              'key_material: "[REDACTED]", .. }',
        );
      }
    });

    test('int64 ceiling gates state construction', () {
      expect(maxSequencedRecords, 9223372036854775807);
      // The ceiling itself is accepted.
      final atCeiling = _selected(
        CipherSuite.tlsChacha20Poly1305Sha256,
        BigInt.from(maxSequencedRecords),
      );
      final storage = TrafficKeyMaterialStorage(atCeiling);
      final state = RecordProtectionState(
        _material(atCeiling, storage, 0x11),
      );
      expect(state.remainingRecords, maxSequencedRecords);
      expect(
        '$state'.contains('record_limit: 9223372036854775807'),
        isTrue,
      );

      // One past the ceiling fails closed (chacha authorizes
      // through u64::MAX, so only this gate rejects).
      for (final over in [
        BigInt.from(maxSequencedRecords) + BigInt.one,
        BigInt.parse('18446744073709551615'),
      ]) {
        final selected = _selected(
          CipherSuite.tlsChacha20Poly1305Sha256,
          over,
        );
        final overStorage = TrafficKeyMaterialStorage(selected);
        final material = _material(selected, overStorage, 0x11);
        try {
          RecordProtectionState(material);
          fail('expected an error');
        } on RecordProtectionStateError catch (error) {
          expect(
            error,
            RecordProtectionStateError.unsupportedSuiteParameters,
          );
        }
      }
    });

    test('exhaustion walk consumes exactly the ceiling', () {
      final selected = _selected(
        CipherSuite.tlsAes128GcmSha256,
        BigInt.from(3),
      );
      final storage = TrafficKeyMaterialStorage(selected);
      final state = RecordProtectionState(
        _material(selected, storage, 0x33),
      );
      for (var sequence = 0; sequence < 3; sequence++) {
        expect(state.recordsUsed, sequence);
        expect(state.remainingRecords, 3 - sequence);
        final reservation = state.reserveNext();
        expect(reservation.sequenceNumber, sequence);
        expect(reservation.nonce.length, 12);
      }
      expect(state.recordsUsed, 3);
      expect(state.remainingRecords, 0);
      try {
        state.reserveNext();
        fail('expected an error');
      } on RecordProtectionStateError catch (error) {
        expect(error, RecordProtectionStateError.sequenceExhausted);
      }
      // The failed reservation consumed nothing.
      expect(state.recordsUsed, 3);
      expect(state.remainingRecords, 0);
      // Exhaustion is sticky.
      try {
        state.reserveNext();
        fail('expected an error');
      } on RecordProtectionStateError catch (error) {
        expect(error, RecordProtectionStateError.sequenceExhausted);
      }
    });

    test('retained reservations keep their own nonces', () {
      final selected = _selected(
        CipherSuite.tlsAes128GcmSha256,
        BigInt.from(4),
      );
      final storage = TrafficKeyMaterialStorage(selected);
      final state = RecordProtectionState(
        _material(selected, storage, 0x44),
      );
      final first = state.reserveNext();
      final firstNonce = Uint8List.fromList(first.nonce);
      final second = state.reserveNext();
      expect(second.nonce, isNot(firstNonce));
      // The reference forbids a second reservation while one
      // lives; Dart cannot express that, so each reservation
      // snapshots its nonce instead of aliasing the scratch
      // buffer.
      expect(first.nonce, firstNonce);
      expect(first.sequenceNumber, 0);
      expect(second.sequenceNumber, 1);
    });

    test('key views alias the backing storage', () {
      final selected = _selected(
        CipherSuite.tlsAes128GcmSha256,
        BigInt.from(4),
      );
      final storage = TrafficKeyMaterialStorage(selected);
      final state = RecordProtectionState(
        _material(selected, storage, 0x11),
      );
      final reservation = state.reserveNext();
      final before = Uint8List.fromList(reservation.key);
      // Re-deriving the backing storage is the documented
      // lane-175 aliasing hazard; it reaches through the
      // reservation's key view unchanged.
      _material(selected, storage, 0x22);
      expect(reservation.key, isNot(before));
    });

    test('error kinds carry reference spellings', () {
      expect(
        RecordProtectionStateError.unsupportedSuiteParameters.debugName,
        'UnsupportedSuiteParameters',
      );
      expect(
        RecordProtectionStateError.sequenceExhausted.debugName,
        'SequenceExhausted',
      );
      expect(
        RecordProtectionStateError.invariantViolation.debugName,
        'InvariantViolation',
      );
      expect(
        '${RecordProtectionStateError.unsupportedSuiteParameters}',
        'TLS 1.3 suite parameters exceed record-protection bounds',
      );
      expect(
        '${RecordProtectionStateError.sequenceExhausted}',
        'TLS 1.3 record sequence exhausted',
      );
      expect(
        '${RecordProtectionStateError.invariantViolation}',
        'TLS 1.3 record-protection invariant failed',
      );
    });
  });
}
