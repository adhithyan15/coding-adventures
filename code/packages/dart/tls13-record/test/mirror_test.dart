/// Behavioral mirrors of the Rust `tls13_record` test suite.
/// Each `test` below matches one `#[test]` in
/// `tests/tls13_record.rs`, except
/// `validated_records_remain_compact_borrowed_evidence`,
/// which asserts Rust `size_of` bounds with no Dart
/// counterpart; it is ported as a borrow-aliasing proof
/// instead (mutation through the input is visible in the
/// retained fragment views).
library;

import 'dart:typed_data';

import 'package:coding_adventures_tls13_record/tls13_record.dart';
import 'package:test/test.dart';

Tls13PlaintextPolicy _plaintextPolicy(
  List<TlsContentType> types,
  int maximumFragmentLength,
) =>
    Tls13PlaintextPolicy(types, maximumFragmentLength);

Tls13CiphertextPolicy _ciphertextPolicy(int maximumFragmentLength) =>
    Tls13CiphertextPolicy(maximumFragmentLength);

void main() {
  group('mirrors', () {
    test('constants match rfc 8446 record limits', () {
      expect(tlsRecordHeaderLength, 5);
      expect(tls13LegacyRecordVersion, 0x0303);
      expect(tls13MaxPlaintextFragmentLength, 1 << 14);
      expect(tls13MaxCiphertextFragmentLength, (1 << 14) + 256);
    });

    test('plaintext policy is explicit non empty and duplicate free', () {
      try {
        Tls13PlaintextPolicy([], 1);
        fail('expected an error');
      } on RecordError catch (error) {
        expect(error.kind, RecordErrorKind.emptyContentTypePolicy);
      }
      try {
        Tls13PlaintextPolicy(
          [TlsContentType.handshake, TlsContentType.handshake],
          1,
        );
        fail('expected an error');
      } on RecordError catch (error) {
        expect(error.kind, RecordErrorKind.duplicateContentType);
      }
      for (final maximum in [0, tls13MaxPlaintextFragmentLength + 1]) {
        try {
          Tls13PlaintextPolicy([TlsContentType.handshake], maximum);
          fail('expected an error for $maximum');
        } on RecordError catch (error) {
          expect(error.kind, RecordErrorKind.fragmentLimitOutOfRange);
        }
      }
    });

    test('ciphertext policy enforces the protocol ceiling', () {
      for (final maximum in [0, tls13MaxCiphertextFragmentLength + 1]) {
        try {
          Tls13CiphertextPolicy(maximum);
          fail('expected an error for $maximum');
        } on RecordError catch (error) {
          expect(error.kind, RecordErrorKind.fragmentLimitOutOfRange);
        }
      }
    });

    test('plaintext round trips each known content type', () {
      final types = [
        TlsContentType.changeCipherSpec,
        TlsContentType.alert,
        TlsContentType.handshake,
        TlsContentType.applicationData,
      ];
      final policy = _plaintextPolicy(types, 64);

      for (final contentType in types) {
        final fragment = contentType == TlsContentType.applicationData
            ? Uint8List(0)
            : Uint8List.fromList('record'.codeUnits);
        final encoded = Uint8List.fromList(List<int>.filled(64, 0xa5));
        final encodedLength = encodeTls13Plaintext(
          policy,
          contentType,
          fragment,
          encoded,
        );
        final decoded = decodeTls13Plaintext(
          policy,
          Uint8List.sublistView(encoded, 0, encodedLength),
        );

        expect(decoded.contentType, contentType);
        expect(
          decoded.legacyRecordVersion,
          tls13LegacyRecordVersion,
        );
        expect(decoded.fragment, fragment);
      }
    });

    test('plaintext prefix decode returns the exact stream tail', () {
      final policy = _plaintextPolicy([TlsContentType.handshake], 16);
      final bytes = Uint8List.fromList([22, 3, 3, 0, 3, 1, 2, 3, 21, 3, 3]);
      final (record, remainder) = decodeTls13PlaintextPrefix(policy, bytes);

      expect(record.fragment, [1, 2, 3]);
      expect(remainder, [21, 3, 3]);
      try {
        decodeTls13Plaintext(policy, bytes);
        fail('expected an error');
      } on RecordError catch (error) {
        expect(error.kind, RecordErrorKind.trailingData);
      }
    });

    test('plaintext ignores and retains every legacy version value', () {
      final policy = _plaintextPolicy([TlsContentType.handshake], 16);

      for (final legacyVersion in [0x0301, 0x0303, 0xffff]) {
        final bytes = Uint8List.fromList([
          22,
          (legacyVersion >> 8) & 0xff,
          legacyVersion & 0xff,
          0,
          1,
          1,
        ]);
        final record = decodeTls13Plaintext(policy, bytes);
        expect(record.legacyRecordVersion, legacyVersion);
        expect(record.fragment, [1]);
      }
    });

    test('plaintext rejects bad headers lengths and empty control records', () {
      final policy = _plaintextPolicy([TlsContentType.handshake], 3);
      final cases = <List<int>, RecordErrorKind>{
        [22, 3, 3, 0]: RecordErrorKind.truncatedHeader,
        [19, 3, 3, 0, 1, 0]: RecordErrorKind.unknownContentType,
        [21, 3, 3, 0, 1, 0]: RecordErrorKind.disallowedContentType,
        [22, 3, 3, 0, 4, 0, 0, 0, 0]: RecordErrorKind.fragmentTooLong,
        [22, 3, 3, 0, 2, 0]: RecordErrorKind.truncatedFragment,
        [22, 3, 3, 0, 0]: RecordErrorKind.emptyControlFragment,
      };

      cases.forEach((bytes, expected) {
        try {
          decodeTls13Plaintext(policy, Uint8List.fromList(bytes));
          fail('expected an error for $bytes');
        } on RecordError catch (error) {
          expect(error.kind, expected);
        }
      });
    });

    test('ciphertext round trips and prefix decode preserves remainder', () {
      final policy = _ciphertextPolicy(32);
      final fragment = Uint8List.fromList([0x11, 0x22, 0x33, 0x44]);
      final encoded = Uint8List.fromList(List<int>.filled(32, 0xa5));
      final encodedLength = encodeTls13Ciphertext(policy, fragment, encoded);
      encoded[encodedLength] = 0xee;

      final (decoded, remainder) = decodeTls13CiphertextPrefix(
        policy,
        Uint8List.sublistView(encoded, 0, encodedLength + 1),
      );
      expect(
        decoded.outerContentType,
        TlsContentType.applicationData,
      );
      expect(
        decoded.legacyRecordVersion,
        tls13LegacyRecordVersion,
      );
      expect(decoded.fragment, fragment);
      expect(remainder, [0xee]);
      try {
        decodeTls13Ciphertext(
          policy,
          Uint8List.sublistView(encoded, 0, encodedLength + 1),
        );
        fail('expected an error');
      } on RecordError catch (error) {
        expect(error.kind, RecordErrorKind.trailingData);
      }
    });

    test('ciphertext rejects bad outer framing', () {
      final policy = _ciphertextPolicy(3);
      final cases = <List<int>, RecordErrorKind>{
        [23, 3, 3, 0]: RecordErrorKind.truncatedHeader,
        [22, 3, 3, 0, 1, 0]: RecordErrorKind.invalidCiphertextContentType,
        [23, 3, 1, 0, 1, 0]: RecordErrorKind.invalidLegacyRecordVersion,
        [23, 3, 3, 0, 0]: RecordErrorKind.emptyCiphertextFragment,
        [23, 3, 3, 0, 4, 0, 0, 0, 0]: RecordErrorKind.fragmentTooLong,
        [23, 3, 3, 0, 2, 0]: RecordErrorKind.truncatedFragment,
      };

      cases.forEach((bytes, expected) {
        try {
          decodeTls13Ciphertext(policy, Uint8List.fromList(bytes));
          fail('expected an error for $bytes');
        } on RecordError catch (error) {
          expect(error.kind, expected);
        }
      });
    });

    test('protocol maximum fragments round trip with exact u16 lengths', () {
      final plaintextPolicy = _plaintextPolicy(
        [TlsContentType.applicationData],
        tls13MaxPlaintextFragmentLength,
      );
      final plaintextFragment = Uint8List.fromList(
          List<int>.filled(tls13MaxPlaintextFragmentLength, 0x5a));
      final plaintextRecord = Uint8List.fromList(
        List<int>.filled(
          tlsRecordHeaderLength + tls13MaxPlaintextFragmentLength,
          0xa5,
        ),
      );
      final plaintextLength = encodeTls13Plaintext(
        plaintextPolicy,
        TlsContentType.applicationData,
        plaintextFragment,
        plaintextRecord,
      );
      expect(plaintextRecord.sublist(3, 5), [0x40, 0x00]);
      expect(
        decodeTls13Plaintext(
          plaintextPolicy,
          Uint8List.sublistView(plaintextRecord, 0, plaintextLength),
        ).fragment,
        plaintextFragment,
      );

      final ciphertextPolicy =
          _ciphertextPolicy(tls13MaxCiphertextFragmentLength);
      final ciphertextFragment = Uint8List.fromList(
        List<int>.filled(tls13MaxCiphertextFragmentLength, 0x6b),
      );
      final ciphertextRecord = Uint8List.fromList(
        List<int>.filled(
          tlsRecordHeaderLength + tls13MaxCiphertextFragmentLength,
          0xa5,
        ),
      );
      final ciphertextLength = encodeTls13Ciphertext(
        ciphertextPolicy,
        ciphertextFragment,
        ciphertextRecord,
      );
      expect(ciphertextRecord.sublist(3, 5), [0x41, 0x00]);
      expect(
        decodeTls13Ciphertext(
          ciphertextPolicy,
          Uint8List.sublistView(ciphertextRecord, 0, ciphertextLength),
        ).fragment,
        ciphertextFragment,
      );
    });

    test('encoders preflight every failure before mutating output', () {
      final plaintextPolicy = _plaintextPolicy([TlsContentType.handshake], 3);
      final ciphertextPolicy = _ciphertextPolicy(3);
      final output = Uint8List.fromList(List<int>.filled(8, 0xa5));

      String run(void Function() encode) {
        try {
          encode();
          fail('expected an error');
        } on RecordError catch (error) {
          return error.kind.debugName;
        }
      }

      final failures = [
        run(() => encodeTls13Plaintext(
              plaintextPolicy,
              TlsContentType.alert,
              Uint8List.fromList([1]),
              output,
            )),
        run(() => encodeTls13Plaintext(
              plaintextPolicy,
              TlsContentType.handshake,
              Uint8List(0),
              output,
            )),
        run(() => encodeTls13Plaintext(
              plaintextPolicy,
              TlsContentType.handshake,
              Uint8List.fromList([1, 2, 3, 4]),
              output,
            )),
        run(() => encodeTls13Ciphertext(
              ciphertextPolicy,
              Uint8List(0),
              output,
            )),
        run(() => encodeTls13Ciphertext(
              ciphertextPolicy,
              Uint8List.fromList([1, 2, 3, 4]),
              output,
            )),
      ];
      expect(failures, [
        'DisallowedContentType',
        'EmptyControlFragment',
        'FragmentTooLong',
        'EmptyCiphertextFragment',
        'FragmentTooLong',
      ]);
      expect(output, List<int>.filled(8, 0xa5));

      final short =
          Uint8List.fromList(List<int>.filled(tlsRecordHeaderLength, 0xa5));
      try {
        encodeTls13Plaintext(
          plaintextPolicy,
          TlsContentType.handshake,
          Uint8List.fromList([1]),
          short,
        );
        fail('expected an error');
      } on RecordError catch (error) {
        expect(error.kind, RecordErrorKind.outputTooSmall);
      }
      expect(short, List<int>.filled(tlsRecordHeaderLength, 0xa5));
    });

    test('validated records retain borrowed evidence without copying', () {
      // Borrow-aliasing proof standing in for the reference
      // `size_of` assertions, which have no Dart counterpart.
      final plaintextPolicy = _plaintextPolicy([TlsContentType.handshake], 16);
      final bytes = Uint8List.fromList([22, 3, 3, 0, 2, 9, 9]);
      final record = decodeTls13Plaintext(plaintextPolicy, bytes);
      bytes[5] = 0x00;
      expect(record.fragment[0], 0x00);

      final ciphertextPolicy = _ciphertextPolicy(16);
      final cipherBytes = Uint8List.fromList([23, 3, 3, 0, 1, 8]);
      final cipherRecord = decodeTls13Ciphertext(ciphertextPolicy, cipherBytes);
      cipherBytes[5] = 0x00;
      expect(cipherRecord.fragment[0], 0x00);
    });
  });
}
