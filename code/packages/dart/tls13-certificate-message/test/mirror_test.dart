/// Behavioral mirrors of the Rust `tls13_certificate_message`
/// test suite: each `test` below matches one `#[test]` in
/// `tests/tls13_certificate_message.rs`.
library;

import 'dart:typed_data';

import 'package:coding_adventures_tls13_certificate_message/tls13_certificate_message.dart';
import 'package:test/test.dart';

List<int> _u24(int value) => [
      (value >> 16) & 0xff,
      (value >> 8) & 0xff,
      value & 0xff,
    ];

Uint8List _entry(List<int> certificate, List<int> extensions) =>
    Uint8List.fromList([
      ..._u24(certificate.length),
      ...certificate,
      (extensions.length >> 8) & 0xff,
      extensions.length & 0xff,
      ...extensions,
    ]);

Uint8List _message(List<int> context, List<Uint8List> entries) {
  var listLength = 0;
  for (final entry in entries) {
    listLength += entry.length;
  }
  return Uint8List.fromList([
    context.length,
    ...context,
    ..._u24(listLength),
    for (final entry in entries) ...entry,
  ]);
}

Tls13CertificateMessageLimits _limits() =>
    const Tls13CertificateMessageLimits(1024, 32, 900, 4, 512, 128);

void main() {
  group('mirrors', () {
    test('decodes borrowed context and entries', () {
      final encoded = _message(
        [0xaa, 0xbb],
        [
          _entry([0x30, 0x01, 0x00], []),
          _entry([0x30, 0x00], [0, 1, 0, 0]),
        ],
      );
      final decoded = decodeTls13CertificateMessage(encoded, _limits());
      expect(decoded.encoded, encoded);
      expect(decoded.requestContext, [0xaa, 0xbb]);
      expect(decoded.certificateCount, 2);
      final entries = decoded.entries.toList();
      expect(entries[0].index, 0);
      expect(entries[0].certificateData, [0x30, 0x01, 0x00]);
      expect(entries[0].extensions, isEmpty);
      expect(entries[0].encodedExtensions, [0, 0]);
      expect(entries[1].index, 1);
      expect(entries[1].certificateData, [0x30, 0x00]);
      expect(entries[1].extensions, [0, 1, 0, 0]);
      expect(entries[1].encodedExtensions, [0, 4, 0, 1, 0, 0]);
    });

    test('accepts structural empty list and full limit boundaries', () {
      final empty = _message([7], []);
      final decoded = decodeTls13CertificateMessage(
        empty,
        Tls13CertificateMessageLimits(empty.length, 1, 0, 0, 0, 0),
      );
      expect(decoded.requestContext, [7]);
      expect(decoded.certificateCount, 0);
      expect(decoded.entries.moveNext(), isFalse);

      final oneEntry = _entry([1, 2], [3]);
      final encoded = _message([], [oneEntry]);
      final tight = decodeTls13CertificateMessage(
        encoded,
        Tls13CertificateMessageLimits(
          encoded.length,
          0,
          oneEntry.length,
          1,
          2,
          1,
        ),
      );
      expect(tight.certificateCount, 1);
    });

    test('enforces all caller owned limits', () {
      final encoded = _message(
        [1, 2],
        [
          _entry([3, 4], [5, 6])
        ],
      );
      final cases = [
        (
          Tls13CertificateMessageLimits(encoded.length - 1, 2, 20, 1, 2, 2),
          const MessageTooLarge(),
        ),
        (
          const Tls13CertificateMessageLimits(100, 1, 20, 1, 2, 2),
          const RequestContextTooLarge(),
        ),
        (
          const Tls13CertificateMessageLimits(100, 2, 8, 1, 2, 2),
          const CertificateListTooLarge(),
        ),
        (
          const Tls13CertificateMessageLimits(100, 2, 20, 0, 2, 2),
          const TooManyCertificates(),
        ),
        (
          const Tls13CertificateMessageLimits(100, 2, 20, 1, 1, 2),
          const CertificateTooLarge(),
        ),
        (
          const Tls13CertificateMessageLimits(100, 2, 20, 1, 2, 1),
          const ExtensionsTooLarge(),
        ),
      ];
      for (final (limit, expected) in cases) {
        try {
          decodeTls13CertificateMessage(encoded, limit);
          fail('expected an error for $expected');
        } on Tls13CertificateMessageError catch (error) {
          expect(error.kind, expected);
        }
      }
    });

    test('rejects empty certificate and trailing data', () {
      final emptyCertificate = _message([], [_entry([], [])]);
      try {
        decodeTls13CertificateMessage(emptyCertificate, _limits());
        fail('expected an error');
      } on Tls13CertificateMessageError catch (error) {
        expect(error.kind, const EmptyCertificate());
      }

      final trailing = Uint8List.fromList([..._message([], []), 9]);
      try {
        decodeTls13CertificateMessage(trailing, _limits());
        fail('expected an error');
      } on Tls13CertificateMessageError catch (error) {
        expect(error.kind, const TrailingData());
      }
    });

    test('rejects each truncated field', () {
      final cases = <List<int>, Tls13CertificateMessageField>{
        []: Tls13CertificateMessageField.requestContext,
        [2, 1]: Tls13CertificateMessageField.requestContext,
        [0, 0, 0]: Tls13CertificateMessageField.certificateListLength,
        [0, 0, 0, 1]: Tls13CertificateMessageField.certificateList,
        [0, 0, 0, 2, 0, 0]: Tls13CertificateMessageField.certificateLength,
        [0, 0, 0, 5, 0, 0, 3, 1, 0]: Tls13CertificateMessageField.certificate,
        [0, 0, 0, 4, 0, 0, 1, 1]: Tls13CertificateMessageField.extensionsLength,
        [0, 0, 0, 7, 0, 0, 1, 1, 0, 2, 9]:
            Tls13CertificateMessageField.extensions,
      };
      cases.forEach((bytes, field) {
        try {
          decodeTls13CertificateMessage(
            Uint8List.fromList(bytes),
            _limits(),
          );
          fail('expected an error for $bytes');
        } on Tls13CertificateMessageError catch (error) {
          expect(error.kind, Truncated(field));
        }
      });
    });

    test('failures are payload redacted', () {
      final encoded = _message([], [_entry([], [])]);
      try {
        decodeTls13CertificateMessage(encoded, _limits());
        fail('expected an error');
      } on Tls13CertificateMessageError catch (error) {
        expect(error.offset > 0, isTrue);
        expect(error.debugName.contains('0000000000'), isFalse);
        expect('$error'.contains('0000000000'), isFalse);
      }
    });

    test('successful debug is payload redacted', () {
      final encoded = _message(
        [222],
        [
          _entry([221], [220])
        ],
      );
      final decoded = decodeTls13CertificateMessage(encoded, _limits());
      final messageDebug = '$decoded';
      final iteratorDebug = '${decoded.entries}';
      final entries = decoded.entries;
      entries.moveNext();
      final entryDebug = '${entries.current}';
      for (final debug in [messageDebug, iteratorDebug, entryDebug]) {
        expect(debug.contains('222'), isFalse);
        expect(debug.contains('221'), isFalse);
        expect(debug.contains('220'), isFalse);
      }
    });
  });
}
