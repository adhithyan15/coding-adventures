/// Edge tests for `coding_adventures_tls13_record`:
/// exact renderings, equality, policy truth tables,
/// boundaries, and check order.
library;

import 'dart:typed_data';

import 'package:coding_adventures_tls13_record/tls13_record.dart';
import 'package:test/test.dart';

void main() {
  group('edges', () {
    test('content types pin wire values and names', () {
      const wires = <TlsContentType, int>{
        TlsContentType.changeCipherSpec: 20,
        TlsContentType.alert: 21,
        TlsContentType.handshake: 22,
        TlsContentType.applicationData: 23,
      };
      wires.forEach((type, wire) {
        expect(type.wireValue, wire);
      });
      const names = <TlsContentType, String>{
        TlsContentType.changeCipherSpec: 'ChangeCipherSpec',
        TlsContentType.alert: 'Alert',
        TlsContentType.handshake: 'Handshake',
        TlsContentType.applicationData: 'ApplicationData',
      };
      names.forEach((type, name) {
        expect(type.debugName, name);
      });
    });

    test('diagnostics render exactly', () {
      final policy = Tls13PlaintextPolicy(
        [TlsContentType.handshake, TlsContentType.alert],
        64,
      );
      expect(
        '$policy',
        'Tls13PlaintextPolicy { allowed_content_types: 6, '
            'maximum_fragment_length: 64 }',
      );
      expect(
        '${Tls13CiphertextPolicy(16640)}',
        'Tls13CiphertextPolicy { maximum_fragment_length: 16640 }',
      );
      final record = decodeTls13Plaintext(
        Tls13PlaintextPolicy([TlsContentType.handshake], 16),
        Uint8List.fromList([22, 3, 3, 0, 2, 1, 2]),
      );
      expect(
        '$record',
        'Tls13PlaintextRecord { content_type: Handshake, '
            'legacy_record_version: 771, fragment: [1, 2] }',
      );
      final cipher = decodeTls13Ciphertext(
        Tls13CiphertextPolicy(16),
        Uint8List.fromList([23, 3, 3, 0, 1, 9]),
      );
      expect('$cipher', 'Tls13CiphertextRecord { fragment: [9] }');
      try {
        decodeTls13Plaintext(
          Tls13PlaintextPolicy([TlsContentType.handshake], 16),
          Uint8List.fromList([22, 3, 3]),
        );
        fail('expected an error');
      } on RecordError catch (error) {
        expect(
          error.debugName,
          'RecordError { kind: TruncatedHeader }',
        );
        expect('$error', 'TLS 1.3 record error TruncatedHeader');
      }
    });

    test('debug names cover every kind', () {
      const names = <RecordErrorKind, String>{
        RecordErrorKind.emptyContentTypePolicy: 'EmptyContentTypePolicy',
        RecordErrorKind.duplicateContentType: 'DuplicateContentType',
        RecordErrorKind.fragmentLimitOutOfRange: 'FragmentLimitOutOfRange',
        RecordErrorKind.truncatedHeader: 'TruncatedHeader',
        RecordErrorKind.unknownContentType: 'UnknownContentType',
        RecordErrorKind.disallowedContentType: 'DisallowedContentType',
        RecordErrorKind.invalidCiphertextContentType:
            'InvalidCiphertextContentType',
        RecordErrorKind.invalidLegacyRecordVersion:
            'InvalidLegacyRecordVersion',
        RecordErrorKind.fragmentTooLong: 'FragmentTooLong',
        RecordErrorKind.truncatedFragment: 'TruncatedFragment',
        RecordErrorKind.trailingData: 'TrailingData',
        RecordErrorKind.emptyControlFragment: 'EmptyControlFragment',
        RecordErrorKind.emptyCiphertextFragment: 'EmptyCiphertextFragment',
        RecordErrorKind.outputTooSmall: 'OutputTooSmall',
      };
      names.forEach((kind, name) {
        expect(kind.debugName, name);
      });
    });

    test('values compare by value', () {
      Tls13PlaintextPolicy plain() => Tls13PlaintextPolicy(
            [TlsContentType.handshake, TlsContentType.alert],
            64,
          );
      expect(plain(), plain());
      expect(plain().hashCode, plain().hashCode);
      expect(
        plain() == Tls13PlaintextPolicy([TlsContentType.handshake], 64),
        isFalse,
      );
      expect(
        plain() ==
            Tls13PlaintextPolicy(
              [TlsContentType.handshake, TlsContentType.alert],
              63,
            ),
        isFalse,
      );
      expect(plain() == 'nope', isFalse);

      expect(Tls13CiphertextPolicy(32), Tls13CiphertextPolicy(32));
      expect(
        Tls13CiphertextPolicy(32).hashCode,
        Tls13CiphertextPolicy(32).hashCode,
      );
      expect(
        Tls13CiphertextPolicy(32) == Tls13CiphertextPolicy(31),
        isFalse,
      );

      Tls13PlaintextRecord decode(List<int> bytes) => decodeTls13Plaintext(
            Tls13PlaintextPolicy(TlsContentType.values, 16),
            Uint8List.fromList(bytes),
          );
      expect(
        decode([22, 3, 3, 0, 1, 7]),
        decode([22, 3, 3, 0, 1, 7]),
      );
      expect(
        decode([22, 3, 3, 0, 1, 7]).hashCode,
        decode([22, 3, 3, 0, 1, 7]).hashCode,
      );
      expect(
        decode([22, 3, 3, 0, 1, 7]) == decode([21, 3, 3, 0, 1, 7]),
        isFalse,
      );
      expect(
        decode([22, 3, 3, 0, 1, 7]) == decode([22, 3, 4, 0, 1, 7]),
        isFalse,
      );
      expect(
        decode([22, 3, 3, 0, 1, 7]) == decode([22, 3, 3, 0, 1, 8]),
        isFalse,
      );
      expect(
        decode([22, 3, 3, 0, 1, 7]) == decode([22, 3, 3, 0, 2, 7, 8]),
        isFalse,
      );
      expect(decode([22, 3, 3, 0, 1, 7]) == 'nope', isFalse);

      Tls13CiphertextRecord decodeCipher(List<int> bytes) =>
          decodeTls13Ciphertext(
            Tls13CiphertextPolicy(16),
            Uint8List.fromList(bytes),
          );
      expect(
        decodeCipher([23, 3, 3, 0, 1, 7]),
        decodeCipher([23, 3, 3, 0, 1, 7]),
      );
      expect(
        decodeCipher([23, 3, 3, 0, 1, 7]) == decodeCipher([23, 3, 3, 0, 1, 8]),
        isFalse,
      );
      expect(
        decodeCipher([23, 3, 3, 0, 1, 7]) ==
            decodeCipher([23, 3, 3, 0, 2, 7, 8]),
        isFalse,
      );
      expect(
        decodeCipher([23, 3, 3, 0, 1, 7]).hashCode,
        decodeCipher([23, 3, 3, 0, 1, 7]).hashCode,
      );
      expect(decodeCipher([23, 3, 3, 0, 1, 7]) == 'nope', isFalse);

      RecordError fails() {
        try {
          decodeTls13Plaintext(
            Tls13PlaintextPolicy([TlsContentType.handshake], 16),
            Uint8List(0),
          );
          throw StateError('unreachable');
        } on RecordError catch (error) {
          return error;
        }
      }

      expect(fails(), fails());
      expect(fails().hashCode, fails().hashCode);
      expect(fails() == 'nope', isFalse);
    });

    test('policy truth table over subsets', () {
      final policy = Tls13PlaintextPolicy(
        [TlsContentType.alert, TlsContentType.applicationData],
        64,
      );
      expect(policy.allows(TlsContentType.changeCipherSpec), isFalse);
      expect(policy.allows(TlsContentType.alert), isTrue);
      expect(policy.allows(TlsContentType.handshake), isFalse);
      expect(policy.allows(TlsContentType.applicationData), isTrue);
      expect(policy.maximumFragmentLength, 64);
      expect(Tls13CiphertextPolicy(9).maximumFragmentLength, 9);
    });

    test('policy construction order matches the reference', () {
      // Empty beats an invalid ceiling.
      try {
        Tls13PlaintextPolicy([], 0);
        fail('expected an error');
      } on RecordError catch (error) {
        expect(error.kind, RecordErrorKind.emptyContentTypePolicy);
      }
      // Ceiling beats duplicates.
      try {
        Tls13PlaintextPolicy(
          [TlsContentType.handshake, TlsContentType.handshake],
          0,
        );
        fail('expected an error');
      } on RecordError catch (error) {
        expect(error.kind, RecordErrorKind.fragmentLimitOutOfRange);
      }
      // Negative ceilings join the out-of-range channel.
      for (final bad in [-1, -(1 << 40)]) {
        try {
          Tls13PlaintextPolicy([TlsContentType.handshake], bad);
          fail('expected an error for $bad');
        } on RecordError catch (error) {
          expect(error.kind, RecordErrorKind.fragmentLimitOutOfRange);
        }
        try {
          Tls13CiphertextPolicy(bad);
          fail('expected an error for $bad');
        } on RecordError catch (error) {
          expect(error.kind, RecordErrorKind.fragmentLimitOutOfRange);
        }
      }
      // Boundaries hold.
      expect(
          Tls13PlaintextPolicy([TlsContentType.handshake], 1)
              .maximumFragmentLength,
          1);
      expect(
        Tls13PlaintextPolicy(
          [TlsContentType.handshake],
          tls13MaxPlaintextFragmentLength,
        ).maximumFragmentLength,
        tls13MaxPlaintextFragmentLength,
      );
      expect(
        Tls13CiphertextPolicy(
          tls13MaxCiphertextFragmentLength,
        ).maximumFragmentLength,
        tls13MaxCiphertextFragmentLength,
      );
    });

    test('unknown content types span the unrecognized range', () {
      final policy = Tls13PlaintextPolicy(TlsContentType.values, 16);
      for (final type in [0, 19, 24, 255]) {
        try {
          decodeTls13Plaintext(
            policy,
            Uint8List.fromList([type, 3, 3, 0, 1, 0]),
          );
          fail('expected an error for $type');
        } on RecordError catch (error) {
          expect(error.kind, RecordErrorKind.unknownContentType);
        }
      }
    });

    test('plaintext decode order matches the reference', () {
      final policy = Tls13PlaintextPolicy([TlsContentType.handshake], 3);
      // Declared-over-maximum beats truncation.
      try {
        decodeTls13Plaintext(policy, Uint8List.fromList([22, 3, 3, 0, 9]));
        fail('expected an error');
      } on RecordError catch (error) {
        expect(error.kind, RecordErrorKind.fragmentTooLong);
      }
      // Unknown beats disallowed.
      try {
        decodeTls13Plaintext(policy, Uint8List.fromList([19, 3, 3, 0, 1, 0]));
        fail('expected an error');
      } on RecordError catch (error) {
        expect(error.kind, RecordErrorKind.unknownContentType);
      }
      // Authorization beats length once the prefix passed:
      // encode has no prefix, so a disallowed overlong
      // fragment reports disallowed, not too-long.
      try {
        encodeTls13Plaintext(
          policy,
          TlsContentType.alert,
          Uint8List.fromList([1, 2, 3, 4]),
          Uint8List(16),
        );
        fail('expected an error');
      } on RecordError catch (error) {
        expect(error.kind, RecordErrorKind.disallowedContentType);
      }
    });

    test('ciphertext decode order matches the reference', () {
      final policy = Tls13CiphertextPolicy(3);
      // Content type beats version.
      try {
        decodeTls13Ciphertext(policy, Uint8List.fromList([22, 3, 1, 0, 1, 0]));
        fail('expected an error');
      } on RecordError catch (error) {
        expect(error.kind, RecordErrorKind.invalidCiphertextContentType);
      }
      // Version beats empty.
      try {
        decodeTls13Ciphertext(policy, Uint8List.fromList([23, 3, 1, 0, 0]));
        fail('expected an error');
      } on RecordError catch (error) {
        expect(error.kind, RecordErrorKind.invalidLegacyRecordVersion);
      }
    });

    test('encode validation beats capacity', () {
      final policy = Tls13PlaintextPolicy([TlsContentType.handshake], 16);
      final output = Uint8List(5);
      try {
        encodeTls13Plaintext(
          policy,
          TlsContentType.alert,
          Uint8List.fromList([1]),
          output,
        );
        fail('expected an error');
      } on RecordError catch (error) {
        expect(error.kind, RecordErrorKind.disallowedContentType);
      }
      expect(output, List<int>.filled(5, 0));
    });

    test('remainders alias the decoded input', () {
      final policy = Tls13PlaintextPolicy([TlsContentType.handshake], 16);
      final bytes = Uint8List.fromList([22, 3, 3, 0, 1, 9, 8, 7]);
      final (record, remainder) = decodeTls13PlaintextPrefix(policy, bytes);
      expect(record.fragment, [9]);
      bytes[6] = 0x00;
      expect(remainder[0], 0x00);
      bytes[5] = 0x00;
      expect(record.fragment[0], 0x00);
    });
  });
}
