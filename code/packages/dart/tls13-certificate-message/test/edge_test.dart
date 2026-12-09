/// Edge tests for
/// `coding_adventures_tls13_certificate_message`: aliasing,
/// exact renderings, equality, offsets, check order, and
/// iterator semantics.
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

Tls13CertificateMessageError _fails(
  Uint8List encoded,
  Tls13CertificateMessageLimits limits,
) {
  try {
    decodeTls13CertificateMessage(encoded, limits);
    fail('expected an error');
  } on Tls13CertificateMessageError catch (error) {
    return error;
  }
}

void main() {
  group('edges', () {
    test('borrowed bytes alias the decoded input', () {
      final encoded = _message(
        [0xaa, 0xbb],
        [
          _entry([0x30, 0x01], [0x05])
        ],
      );
      final decoded = decodeTls13CertificateMessage(encoded, _limits());
      encoded[1] = 0x00;
      expect(decoded.requestContext[0], 0x00);
      encoded[9] = 0x99;
      final entries = decoded.entries.toList();
      expect(entries[0].certificateData[0], 0x99);
      encoded[0] = 0x02;
      expect(decoded.encoded[0], 0x02);
    });

    test('diagnostics render exactly', () {
      expect(
        '${_limits()}',
        'Tls13CertificateMessageLimits { max_message_bytes: 1024, '
            'max_request_context_bytes: 32, max_certificate_list_bytes: 900, '
            'max_certificate_count: 4, max_certificate_bytes: 512, '
            'max_extensions_bytes: 128 }',
      );
      final decoded = decodeTls13CertificateMessage(
        _message(
          [0xaa, 0xbb],
          [
            _entry([0x30, 0x01, 0x00], [])
          ],
        ),
        _limits(),
      );
      expect(
        '$decoded',
        'Tls13CertificateMessage { encoded_length: 14, '
            'request_context_length: 2, certificate_list_length: 8, '
            'certificate_count: 1 }',
      );
      final entries = decoded.entries;
      expect(
        '$entries',
        'Tls13CertificateEntries { remaining_length: 8, next_index: 0 }',
      );
      expect(entries.moveNext(), isTrue);
      expect(
        '${entries.current}',
        'Tls13CertificateEntry { certificate_length: 3, '
            'extensions_length: 0, index: 0 }',
      );
      expect(
        '$entries',
        'Tls13CertificateEntries { remaining_length: 0, next_index: 1 }',
      );
      final error = _fails(Uint8List(0), _limits());
      expect(
        error.debugName,
        'Tls13CertificateMessageError { kind: Truncated(RequestContext), '
        'offset: 0 }',
      );
      expect(
        '$error',
        'TLS 1.3 Certificate message error Truncated(RequestContext) '
            'at byte 0',
      );
    });

    test('kind and field names cover every variant', () {
      final kinds = <Tls13CertificateMessageErrorKind, String>{
        MessageTooLarge(): 'MessageTooLarge',
        RequestContextTooLarge(): 'RequestContextTooLarge',
        CertificateListTooLarge(): 'CertificateListTooLarge',
        TooManyCertificates(): 'TooManyCertificates',
        EmptyCertificate(): 'EmptyCertificate',
        CertificateTooLarge(): 'CertificateTooLarge',
        ExtensionsTooLarge(): 'ExtensionsTooLarge',
        TrailingData(): 'TrailingData',
      };
      kinds.forEach((kind, name) {
        expect(kind.debugName, name);
      });
      for (final field in Tls13CertificateMessageField.values) {
        expect(
          Truncated(field).debugName,
          'Truncated(${field.debugName})',
        );
      }
      const fields = <Tls13CertificateMessageField, String>{
        Tls13CertificateMessageField.requestContext: 'RequestContext',
        Tls13CertificateMessageField.certificateListLength:
            'CertificateListLength',
        Tls13CertificateMessageField.certificateList: 'CertificateList',
        Tls13CertificateMessageField.certificateLength: 'CertificateLength',
        Tls13CertificateMessageField.certificate: 'Certificate',
        Tls13CertificateMessageField.extensionsLength: 'ExtensionsLength',
        Tls13CertificateMessageField.extensions: 'Extensions',
      };
      fields.forEach((field, name) {
        expect(field.debugName, name);
      });
    });

    test('values compare by value', () {
      expect(_limits(), _limits());
      expect(_limits().hashCode, _limits().hashCode);
      expect(
        _limits() ==
            const Tls13CertificateMessageLimits(1023, 32, 900, 4, 512, 128),
        isFalse,
      );
      expect(_limits() == 'nope', isFalse);

      expect(const MessageTooLarge(), const MessageTooLarge());
      expect(
        const MessageTooLarge().hashCode,
        const MessageTooLarge().hashCode,
      );
      expect(
        const MessageTooLarge() == const TrailingData(),
        isFalse,
      );
      expect(const MessageTooLarge() == 'nope', isFalse);
      expect(
        const Truncated(Tls13CertificateMessageField.certificate),
        const Truncated(Tls13CertificateMessageField.certificate),
      );
      expect(
        const Truncated(Tls13CertificateMessageField.certificate) ==
            const Truncated(Tls13CertificateMessageField.extensions),
        isFalse,
      );

      Tls13CertificateMessageError run() => _fails(Uint8List(0), _limits());
      expect(run(), run());
      expect(run().hashCode, run().hashCode);
      expect(run() == 'nope', isFalse);

      final decoded = decodeTls13CertificateMessage(
        _message([
          1
        ], [
          _entry([2], [3])
        ]),
        _limits(),
      );
      final twin = decodeTls13CertificateMessage(
        _message([
          1
        ], [
          _entry([2], [3])
        ]),
        _limits(),
      );
      expect(decoded, twin);
      expect(decoded.hashCode, twin.hashCode);
      expect(
        decoded ==
            decodeTls13CertificateMessage(
              _message([
                1
              ], [
                _entry([2], [4])
              ]),
              _limits(),
            ),
        isFalse,
      );
      expect(decoded == 'nope', isFalse);

      final entries = decoded.entries.toList();
      final twinEntries = twin.entries.toList();
      expect(entries[0], twinEntries[0]);
      expect(entries[0].hashCode, twinEntries[0].hashCode);
      // Index participates in equality.
      final two = decodeTls13CertificateMessage(
        _message([
          1
        ], [
          _entry([2], []),
          _entry([2], [])
        ]),
        _limits(),
      ).entries.toList();
      expect(two[0] == two[1], isFalse);
      expect(entries[0] == 'nope', isFalse);

      // Iterators compare remaining bytes and position.
      final a = decoded.entries;
      final b = decoded.entries;
      expect(a, b);
      expect(a.hashCode, b.hashCode);
      expect(a.moveNext(), isTrue);
      expect(a == b, isFalse);
      expect(a == 'nope', isFalse);
    });

    test('every failure reports its exact local offset', () {
      final cases = <Uint8List, (Tls13CertificateMessageErrorKind, int)>{
        Uint8List(0): (
          const Truncated(Tls13CertificateMessageField.requestContext),
          0
        ),
        // Truncated context reports the full input length.
        Uint8List.fromList([2, 1]): (
          const Truncated(Tls13CertificateMessageField.requestContext),
          2
        ),
        Uint8List.fromList([0, 0, 0]): (
          const Truncated(Tls13CertificateMessageField.certificateListLength),
          1
        ),
        // Truncated list reports the full input length.
        Uint8List.fromList([0, 0, 0, 1]): (
          const Truncated(Tls13CertificateMessageField.certificateList),
          4
        ),
        Uint8List.fromList([0, 0, 0, 2, 0, 0]): (
          const Truncated(Tls13CertificateMessageField.certificateLength),
          4
        ),
        Uint8List.fromList([0, 0, 0, 5, 0, 0, 3, 1, 0]): (
          const Truncated(Tls13CertificateMessageField.certificate),
          7
        ),
        Uint8List.fromList([0, 0, 0, 4, 0, 0, 1, 1]): (
          const Truncated(Tls13CertificateMessageField.extensionsLength),
          8
        ),
        Uint8List.fromList([0, 0, 0, 7, 0, 0, 1, 1, 0, 2, 9]): (
          const Truncated(Tls13CertificateMessageField.extensions),
          10
        ),
      };
      cases.forEach((bytes, record) {
        final (kind, offset) = record;
        final error = _fails(bytes, _limits());
        expect(error.kind, kind);
        expect(error.offset, offset);
      });

      // Limit offsets.
      final sized = _message([
        1,
        2
      ], [
        _entry([3, 4], [5, 6])
      ]);
      expect(
        _fails(
          sized,
          Tls13CertificateMessageLimits(sized.length - 1, 2, 20, 1, 2, 2),
        ).offset,
        0,
      );
      expect(
        _fails(
          sized,
          const Tls13CertificateMessageLimits(100, 1, 20, 1, 2, 2),
        ).offset,
        0,
      );
      // Context [1, 2] ends at 3; the list length sits at 3.
      expect(
        _fails(
          sized,
          const Tls13CertificateMessageLimits(100, 2, 8, 1, 2, 2),
        ).offset,
        3,
      );
      final trailing = Uint8List.fromList([..._message([], []), 9]);
      expect(_fails(trailing, _limits()).offset, 4);
      // Second entry starts after the first (3 + 2 + 2 + 2 = 9
      // bytes into the list at base 4).
      final pair = _message([
        1
      ], [
        _entry([2], []),
        _entry([3], [])
      ]);
      expect(
        _fails(
          pair,
          const Tls13CertificateMessageLimits(100, 32, 900, 1, 512, 128),
        ).offset,
        11,
      );
    });

    test('check order matches the reference', () {
      // Length beats truncation.
      final short = Uint8List.fromList([9, 9]);
      expect(
        _fails(
          short,
          const Tls13CertificateMessageLimits(1, 32, 900, 4, 512, 128),
        ).kind,
        const MessageTooLarge(),
      );
      // Declared lengths are policed before their bytes load.
      final overlongContext = Uint8List.fromList([33]);
      expect(
        _fails(
          overlongContext,
          const Tls13CertificateMessageLimits(100, 32, 900, 4, 512, 128),
        ).kind,
        const RequestContextTooLarge(),
      );
      final overlongList = Uint8List.fromList([0, 0x10, 0x00, 0x00]);
      expect(
        _fails(
          overlongList,
          const Tls13CertificateMessageLimits(100, 32, 10, 4, 512, 128),
        ).kind,
        const CertificateListTooLarge(),
      );
      // The count gate runs before the next entry is read.
      final garbage = Uint8List.fromList([0, 0, 0, 3, 9, 9, 9]);
      expect(
        _fails(
          garbage,
          const Tls13CertificateMessageLimits(100, 32, 900, 0, 512, 128),
        ).kind,
        const TooManyCertificates(),
      );
      // Empty beats too-large for a zero-length certificate.
      final emptyCert = _message([], [_entry([], [])]);
      expect(
        _fails(
          emptyCert,
          const Tls13CertificateMessageLimits(100, 32, 900, 4, 0, 128),
        ).kind,
        const EmptyCertificate(),
      );
      // Declared entry lengths are policed before loading.
      final bigCert = Uint8List.fromList([0, 0, 0, 6, 0, 2, 0, 9, 9, 9]);
      expect(
        _fails(
          bigCert,
          const Tls13CertificateMessageLimits(100, 32, 900, 4, 2, 128),
        ).kind,
        const CertificateTooLarge(),
      );
      final bigExt = Uint8List.fromList([0, 0, 0, 7, 0, 0, 1, 9, 0, 5, 9]);
      expect(
        _fails(
          bigExt,
          const Tls13CertificateMessageLimits(100, 32, 900, 4, 512, 1),
        ).kind,
        const ExtensionsTooLarge(),
      );
    });

    test('iteration is consuming fused and restartable', () {
      final decoded = decodeTls13CertificateMessage(
        _message([
          1
        ], [
          _entry([2], [3]),
          _entry([4], [])
        ]),
        _limits(),
      );
      final entries = decoded.entries;
      expect(entries.moveNext(), isTrue);
      expect(entries.current.index, 0);
      expect(entries.current.certificateData, [2]);
      // The iterable is the iterator: traversal consumes.
      final rest = entries.toList();
      expect(rest.length, 1);
      expect(rest[0].index, 1);
      expect(entries.moveNext(), isFalse);
      expect(entries.moveNext(), isFalse);
      // A fresh traversal restarts from the message.
      expect(decoded.entries.toList().length, 2);
      final collected = [for (final e in decoded.entries) e.index];
      expect(collected, [0, 1]);
    });

    test('current before moveNext throws', () {
      final decoded = decodeTls13CertificateMessage(
        _message([
          1
        ], [
          _entry([2], [])
        ]),
        _limits(),
      );
      expect(() => decoded.entries.current, throwsA(isA<Error>()));
    });
  });
}
