/// Edge tests for `coding_adventures_tls13_inner_plaintext`:
/// exact renderings, equality, policy order, arithmetic
/// boundaries, and check order.
library;

import 'dart:typed_data';

import 'package:coding_adventures_tls13_inner_plaintext/tls13_inner_plaintext.dart';
import 'package:test/test.dart';

void main() {
  group('edges', () {
    test('content type re-export resolves', () {
      // TlsContentType is used unqualified throughout this
      // file through the lane's own export only.
      expect(TlsContentType.handshake.wireValue, 22);
    });

    test('diagnostics render exactly', () {
      final policy = Tls13InnerPlaintextPolicy(
        [TlsContentType.handshake, TlsContentType.applicationData],
        64,
      );
      expect(
        '$policy',
        'Tls13InnerPlaintextPolicy { allowed_content_types: 12, '
            'maximum_encoded_length: 64 }',
      );
      final value = decodeTls13InnerPlaintext(
        policy,
        Uint8List.fromList([1, 2, 22, 0]),
      );
      expect(
        '$value',
        'Tls13InnerPlaintext { content_type: Handshake, '
            'content: [1, 2], padding_length: 1 }',
      );
      try {
        decodeTls13InnerPlaintext(policy, Uint8List(0));
        fail('expected an error');
      } on InnerPlaintextError catch (error) {
        expect(
          error.debugName,
          'InnerPlaintextError { kind: EmptyInnerPlaintext }',
        );
        expect(
          '$error',
          'TLS 1.3 inner plaintext error EmptyInnerPlaintext',
        );
      }
    });

    test('debug names cover every kind', () {
      const names = <InnerPlaintextErrorKind, String>{
        InnerPlaintextErrorKind.emptyContentTypePolicy:
            'EmptyContentTypePolicy',
        InnerPlaintextErrorKind.duplicateContentType: 'DuplicateContentType',
        InnerPlaintextErrorKind.protectedChangeCipherSpec:
            'ProtectedChangeCipherSpec',
        InnerPlaintextErrorKind.encodedLengthLimitOutOfRange:
            'EncodedLengthLimitOutOfRange',
        InnerPlaintextErrorKind.emptyInnerPlaintext: 'EmptyInnerPlaintext',
        InnerPlaintextErrorKind.innerPlaintextTooLong: 'InnerPlaintextTooLong',
        InnerPlaintextErrorKind.missingContentType: 'MissingContentType',
        InnerPlaintextErrorKind.unknownContentType: 'UnknownContentType',
        InnerPlaintextErrorKind.disallowedContentType: 'DisallowedContentType',
        InnerPlaintextErrorKind.emptyControlContent: 'EmptyControlContent',
        InnerPlaintextErrorKind.encodedLengthOverflow: 'EncodedLengthOverflow',
        InnerPlaintextErrorKind.outputTooSmall: 'OutputTooSmall',
      };
      names.forEach((kind, name) {
        expect(kind.debugName, name);
      });
    });

    test('values compare by value', () {
      Tls13InnerPlaintextPolicy policy() => Tls13InnerPlaintextPolicy(
            [TlsContentType.handshake],
            64,
          );
      expect(policy(), policy());
      expect(policy().hashCode, policy().hashCode);
      expect(
        policy() ==
            Tls13InnerPlaintextPolicy(
              [TlsContentType.alert],
              64,
            ),
        isFalse,
      );
      expect(
        policy() == Tls13InnerPlaintextPolicy([TlsContentType.handshake], 63),
        isFalse,
      );
      expect(policy() == 'nope', isFalse);
      expect(policy().maximumEncodedLength, 64);

      Tls13InnerPlaintext decode(List<int> bytes) => decodeTls13InnerPlaintext(
            Tls13InnerPlaintextPolicy(
              [TlsContentType.handshake, TlsContentType.applicationData],
              64,
            ),
            Uint8List.fromList(bytes),
          );
      expect(decode([1, 22, 0]), decode([1, 22, 0]));
      expect(
        decode([1, 22, 0]).hashCode,
        decode([1, 22, 0]).hashCode,
      );
      expect(
        decode([1, 22, 0]) == decode([2, 22, 0]),
        isFalse,
      );
      expect(
        decode([1, 22, 0]) == decode([1, 2, 22, 0]),
        isFalse,
      );
      expect(
        decode([1, 22, 0]) == decode([1, 22, 0, 0]),
        isFalse,
      );
      expect(decode([1, 22, 0]) == 'nope', isFalse);

      InnerPlaintextError fails() {
        try {
          decodeTls13InnerPlaintext(policy(), Uint8List(0));
          throw StateError('unreachable');
        } on InnerPlaintextError catch (error) {
          return error;
        }
      }

      expect(fails(), fails());
      expect(fails().hashCode, fails().hashCode);
      expect(fails() == 'nope', isFalse);
    });

    test('policy construction order matches the reference', () {
      // Empty beats an invalid ceiling.
      try {
        Tls13InnerPlaintextPolicy([], 0);
        fail('expected an error');
      } on InnerPlaintextError catch (error) {
        expect(error.kind, InnerPlaintextErrorKind.emptyContentTypePolicy);
      }
      // Ceiling beats per-entry checks.
      try {
        Tls13InnerPlaintextPolicy([TlsContentType.changeCipherSpec], 0);
        fail('expected an error');
      } on InnerPlaintextError catch (error) {
        expect(
          error.kind,
          InnerPlaintextErrorKind.encodedLengthLimitOutOfRange,
        );
      }
      // ChangeCipherSpec beats duplicates at the same index.
      try {
        Tls13InnerPlaintextPolicy(
          [TlsContentType.changeCipherSpec, TlsContentType.changeCipherSpec],
          16,
        );
        fail('expected an error');
      } on InnerPlaintextError catch (error) {
        expect(error.kind, InnerPlaintextErrorKind.protectedChangeCipherSpec);
      }
      // Negative ceilings join the out-of-range channel.
      for (final bad in [-1, -(1 << 40)]) {
        try {
          Tls13InnerPlaintextPolicy(
            [TlsContentType.applicationData],
            bad,
          );
          fail('expected an error for $bad');
        } on InnerPlaintextError catch (error) {
          expect(
            error.kind,
            InnerPlaintextErrorKind.encodedLengthLimitOutOfRange,
          );
        }
      }
      expect(
        Tls13InnerPlaintextPolicy(
          [TlsContentType.applicationData],
          1,
        ).maximumEncodedLength,
        1,
      );
      expect(
        Tls13InnerPlaintextPolicy(
          [TlsContentType.applicationData],
          tls13MaxInnerPlaintextLength,
        ).maximumEncodedLength,
        tls13MaxInnerPlaintextLength,
      );
    });

    test('content views alias the decoded input', () {
      final policy = Tls13InnerPlaintextPolicy(
        [TlsContentType.handshake],
        16,
      );
      final bytes = Uint8List.fromList([9, 22, 0, 0]);
      final value = decodeTls13InnerPlaintext(policy, bytes);
      bytes[0] = 0x00;
      expect(value.content[0], 0x00);
    });

    test('length arithmetic boundaries match checked addition', () {
      final policy = Tls13InnerPlaintextPolicy(
        [TlsContentType.applicationData],
        tls13MaxInnerPlaintextLength,
      );
      final output = Uint8List(8);
      // Negative padding is unrepresentable as `usize`.
      try {
        encodeTls13InnerPlaintext(
          policy,
          TlsContentType.applicationData,
          Uint8List(0),
          -1,
          output,
        );
        fail('expected an error');
      } on InnerPlaintextError catch (error) {
        expect(error.kind, InnerPlaintextErrorKind.encodedLengthOverflow);
      }
      expect(output, List<int>.filled(8, 0));
      // Exact boundary: no overflow, then the ceiling fires.
      const maxInt64 = 0x7FFFFFFFFFFFFFFF;
      try {
        encodeTls13InnerPlaintext(
          policy,
          TlsContentType.applicationData,
          Uint8List(0),
          maxInt64 - 1,
          output,
        );
        fail('expected an error');
      } on InnerPlaintextError catch (error) {
        expect(error.kind, InnerPlaintextErrorKind.innerPlaintextTooLong);
      }
      // One past the boundary: Dart cannot represent the
      // total, which the reference computes exactly and
      // rejects against its ceiling.
      try {
        encodeTls13InnerPlaintext(
          policy,
          TlsContentType.applicationData,
          Uint8List.fromList([1]),
          maxInt64 - 1,
          output,
        );
        fail('expected an error');
      } on InnerPlaintextError catch (error) {
        expect(error.kind, InnerPlaintextErrorKind.innerPlaintextTooLong);
      }
    });

    test('minimal shapes decode', () {
      final policy = Tls13InnerPlaintextPolicy(
        [TlsContentType.applicationData],
        16,
      );
      final bare = decodeTls13InnerPlaintext(
        policy,
        Uint8List.fromList([23]),
      );
      expect(bare.content, isEmpty);
      expect(bare.paddingLength, 0);
      try {
        decodeTls13InnerPlaintext(policy, Uint8List.fromList([0]));
        fail('expected an error');
      } on InnerPlaintextError catch (error) {
        expect(error.kind, InnerPlaintextErrorKind.missingContentType);
      }
      try {
        decodeTls13InnerPlaintext(policy, Uint8List.fromList([20]));
        fail('expected an error');
      } on InnerPlaintextError catch (error) {
        expect(error.kind, InnerPlaintextErrorKind.protectedChangeCipherSpec);
      }
    });

    test('encode order is policy then math then ceiling then capacity', () {
      final policy = Tls13InnerPlaintextPolicy(
        [TlsContentType.applicationData],
        4,
      );
      // Disallowed beats empty content.
      try {
        encodeTls13InnerPlaintext(
          policy,
          TlsContentType.alert,
          Uint8List(0),
          0,
          Uint8List(8),
        );
        fail('expected an error');
      } on InnerPlaintextError catch (error) {
        expect(error.kind, InnerPlaintextErrorKind.disallowedContentType);
      }
      // Empty control beats length math.
      final handshake = Tls13InnerPlaintextPolicy(
        [TlsContentType.handshake],
        tls13MaxInnerPlaintextLength,
      );
      try {
        encodeTls13InnerPlaintext(
          handshake,
          TlsContentType.handshake,
          Uint8List(0),
          0x7FFFFFFFFFFFFFFF,
          Uint8List(8),
        );
        fail('expected an error');
      } on InnerPlaintextError catch (error) {
        expect(error.kind, InnerPlaintextErrorKind.emptyControlContent);
      }
      // Ceiling beats capacity.
      try {
        encodeTls13InnerPlaintext(
          policy,
          TlsContentType.applicationData,
          Uint8List.fromList([1]),
          5,
          Uint8List(2),
        );
        fail('expected an error');
      } on InnerPlaintextError catch (error) {
        expect(error.kind, InnerPlaintextErrorKind.innerPlaintextTooLong);
      }
    });
  });
}
