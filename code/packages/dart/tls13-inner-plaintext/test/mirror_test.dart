/// Behavioral mirrors of the Rust `tls13_inner_plaintext`
/// test suite: each `test` below matches one `#[test]` in
/// `tests/tls13_inner_plaintext.rs`, except the `size_of`
/// assertions in the last test, which have no Dart
/// counterpart (only its redaction checks are mirrored).
library;

import 'dart:typed_data';

import 'package:coding_adventures_tls13_inner_plaintext/tls13_inner_plaintext.dart';
import 'package:test/test.dart';

Tls13InnerPlaintextPolicy _policy(
  List<TlsContentType> types,
  int maximumEncodedLength,
) =>
    Tls13InnerPlaintextPolicy(types, maximumEncodedLength);

void main() {
  group('mirrors', () {
    test('protocol limit matches rfc 8446', () {
      expect(tls13MaxInnerPlaintextLength, (1 << 14) + 1);
    });

    test('policy is explicit bounded and duplicate free', () {
      try {
        Tls13InnerPlaintextPolicy([], 1);
        fail('expected an error');
      } on InnerPlaintextError catch (error) {
        expect(error.kind, InnerPlaintextErrorKind.emptyContentTypePolicy);
      }
      try {
        Tls13InnerPlaintextPolicy(
          [TlsContentType.handshake, TlsContentType.handshake],
          16,
        );
        fail('expected an error');
      } on InnerPlaintextError catch (error) {
        expect(error.kind, InnerPlaintextErrorKind.duplicateContentType);
      }
      try {
        Tls13InnerPlaintextPolicy([TlsContentType.changeCipherSpec], 16);
        fail('expected an error');
      } on InnerPlaintextError catch (error) {
        expect(error.kind, InnerPlaintextErrorKind.protectedChangeCipherSpec);
      }
      for (final maximum in [0, tls13MaxInnerPlaintextLength + 1]) {
        try {
          Tls13InnerPlaintextPolicy(
            [TlsContentType.applicationData],
            maximum,
          );
          fail('expected an error for $maximum');
        } on InnerPlaintextError catch (error) {
          expect(
            error.kind,
            InnerPlaintextErrorKind.encodedLengthLimitOutOfRange,
          );
        }
      }
    });

    test('each protected content type round trips with padding', () {
      final types = [
        TlsContentType.alert,
        TlsContentType.handshake,
        TlsContentType.applicationData,
      ];
      final policy = _policy(types, 64);

      for (final contentType in types) {
        final content = contentType == TlsContentType.applicationData
            ? Uint8List(0)
            : Uint8List.fromList('message'.codeUnits);
        final encoded = Uint8List.fromList(List<int>.filled(64, 0xa5));
        final used = encodeTls13InnerPlaintext(
          policy,
          contentType,
          content,
          5,
          encoded,
        );
        final decoded = decodeTls13InnerPlaintext(
          policy,
          Uint8List.sublistView(encoded, 0, used),
        );

        expect(decoded.contentType, contentType);
        expect(decoded.content, content);
        expect(decoded.paddingLength, 5);
        expect(encoded.sublist(used - 5, used), [0, 0, 0, 0, 0]);
      }
    });

    test('reverse scan preserves zero bytes at the end of content', () {
      final policy = _policy([TlsContentType.applicationData], 16);
      final encoded = Uint8List.fromList([0x41, 0x00, 23, 0, 0, 0]);
      final decoded = decodeTls13InnerPlaintext(policy, encoded);

      expect(decoded.content, [0x41, 0x00]);
      expect(decoded.contentType, TlsContentType.applicationData);
      expect(decoded.paddingLength, 3);
    });

    test('decoder rejects malformed or disallowed values', () {
      final handshake = _policy([TlsContentType.handshake], 8);
      final cases = <List<int>, InnerPlaintextErrorKind>{
        []: InnerPlaintextErrorKind.emptyInnerPlaintext,
        [0, 0, 0]: InnerPlaintextErrorKind.missingContentType,
        [1, 19, 0]: InnerPlaintextErrorKind.unknownContentType,
        [1, 20, 0]: InnerPlaintextErrorKind.protectedChangeCipherSpec,
        [1, 21, 0]: InnerPlaintextErrorKind.disallowedContentType,
        [22, 0]: InnerPlaintextErrorKind.emptyControlContent,
      };

      cases.forEach((encoded, expected) {
        try {
          decodeTls13InnerPlaintext(
            handshake,
            Uint8List.fromList(encoded),
          );
          fail('expected an error for $encoded');
        } on InnerPlaintextError catch (error) {
          expect(error.kind, expected);
        }
      });
    });

    test('length limit is checked before the reverse scan', () {
      final policy = _policy([TlsContentType.applicationData], 3);
      try {
        decodeTls13InnerPlaintext(policy, Uint8List.fromList([0, 0, 0, 0]));
        fail('expected an error');
      } on InnerPlaintextError catch (error) {
        expect(error.kind, InnerPlaintextErrorKind.innerPlaintextTooLong);
      }
    });

    test('empty handshake and alert content fail for decode and encode', () {
      for (final contentType in [
        TlsContentType.handshake,
        TlsContentType.alert,
      ]) {
        final policy = _policy([contentType], 8);
        final encoded = Uint8List.fromList([contentType.wireValue, 0]);
        try {
          decodeTls13InnerPlaintext(policy, encoded);
          fail('expected an error');
        } on InnerPlaintextError catch (error) {
          expect(error.kind, InnerPlaintextErrorKind.emptyControlContent);
        }

        final output = Uint8List.fromList(List<int>.filled(8, 0xa5));
        try {
          encodeTls13InnerPlaintext(
              policy, contentType, Uint8List(0), 0, output);
          fail('expected an error');
        } on InnerPlaintextError catch (error) {
          expect(error.kind, InnerPlaintextErrorKind.emptyControlContent);
        }
        expect(output, List<int>.filled(8, 0xa5));
      }
    });

    test('encoder preflights every failure before mutating output', () {
      final policy = _policy([TlsContentType.applicationData], 4);
      final output = Uint8List.fromList(List<int>.filled(8, 0xa5));

      String run(void Function() encode) {
        try {
          encode();
          fail('expected an error');
        } on InnerPlaintextError catch (error) {
          return error.kind.debugName;
        }
      }

      final failures = [
        run(() => encodeTls13InnerPlaintext(
              policy,
              TlsContentType.changeCipherSpec,
              Uint8List.fromList([1]),
              0,
              output,
            )),
        run(() => encodeTls13InnerPlaintext(
              policy,
              TlsContentType.handshake,
              Uint8List.fromList([1]),
              0,
              output,
            )),
        run(() => encodeTls13InnerPlaintext(
              policy,
              TlsContentType.applicationData,
              Uint8List.fromList([1, 2, 3, 4]),
              0,
              output,
            )),
        // NOTE: the reference passes `usize::MAX` (2^64-1)
        // here, which no Dart integer can name; the largest
        // Dart integer computes exactly on the reference and
        // exceeds the ceiling there, so both report TooLong.
        run(() => encodeTls13InnerPlaintext(
              policy,
              TlsContentType.applicationData,
              Uint8List(0),
              0x7FFFFFFFFFFFFFFF,
              output,
            )),
      ];
      expect(failures, [
        'ProtectedChangeCipherSpec',
        'DisallowedContentType',
        'InnerPlaintextTooLong',
        'InnerPlaintextTooLong',
      ]);
      expect(output, List<int>.filled(8, 0xa5));

      final short = Uint8List.fromList(List<int>.filled(3, 0xa5));
      try {
        encodeTls13InnerPlaintext(
          policy,
          TlsContentType.applicationData,
          Uint8List.fromList([1, 2, 3]),
          0,
          short,
        );
        fail('expected an error');
      } on InnerPlaintextError catch (error) {
        expect(error.kind, InnerPlaintextErrorKind.outputTooSmall);
      }
      expect(short, List<int>.filled(3, 0xa5));
    });

    test('protocol maximum round trips', () {
      final policy = _policy(
        [TlsContentType.applicationData],
        tls13MaxInnerPlaintextLength,
      );
      final content = Uint8List.fromList(List<int>.filled(1 << 14, 0x5a));
      final encoded = Uint8List.fromList(
        List<int>.filled(tls13MaxInnerPlaintextLength, 0xa5),
      );
      final used = encodeTls13InnerPlaintext(
        policy,
        TlsContentType.applicationData,
        content,
        0,
        encoded,
      );
      expect(used, tls13MaxInnerPlaintextLength);
      final decoded = decodeTls13InnerPlaintext(policy, encoded);
      expect(decoded.content, content);
      expect(decoded.paddingLength, 0);
    });

    test('validated values and errors remain redacted', () {
      final policy = _policy([TlsContentType.applicationData], 8);
      try {
        decodeTls13InnerPlaintext(
          policy,
          Uint8List.fromList([0x73, 0x65, 0x63, 0x72, 0x65, 0x74, 19]),
        );
        fail('expected an error');
      } on InnerPlaintextError catch (error) {
        final rendered = '${error.debugName} $error';
        expect(rendered.contains('secret'), isFalse);
        expect(rendered.contains('19'), isFalse);
      }
    });
  });
}
