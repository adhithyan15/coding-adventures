/// Edge tests for `coding_adventures_x509_extensions`: check
/// ordering at capacity, read-stage limit errors, extension-level
/// failure translation, duplicate placement, and accessor domain
/// edges.
library;

import 'dart:typed_data';

import 'package:coding_adventures_der_asn1/der_asn1.dart';
import 'package:coding_adventures_x509_extension/x509_extension.dart';
import 'package:coding_adventures_x509_extensions/x509_extensions.dart';
import 'package:test/test.dart';

Uint8List _derLength(int length) {
  if (length < 128) {
    return Uint8List.fromList([length]);
  }
  final significant = <int>[];
  var n = length;
  while (n > 0) {
    significant.insert(0, n & 0xff);
    n >>= 8;
  }
  return Uint8List.fromList([0x80 | significant.length, ...significant]);
}

Uint8List _element(int tag, List<int> value) =>
    Uint8List.fromList([tag, ..._derLength(value.length), ...value]);

Uint8List _extension(int lastArc, bool critical, List<int> value) {
  final fields = <int>[
    ..._element(0x06, [0x55, 0x1d, lastArc])
  ];
  if (critical) {
    fields.addAll([0x01, 0x01, 0xff]);
  }
  fields.addAll(_element(0x04, value));
  return _element(0x30, fields);
}

Uint8List _extensions(List<Uint8List> values) =>
    _element(0x30, [for (final v in values) ...v]);

X509ExtensionsError _failsWith(Uint8List encoded, [Asn1Limits? limits]) {
  final decoder = Asn1Decoder(limits);
  final root = decoder.decodeExact(encoded);
  try {
    decodeX509Extensions(decoder, root);
  } on X509ExtensionsError catch (e) {
    return e;
  }
  fail('expected X509ExtensionsError');
}

void main() {
  group('capacity ordering', () {
    test('the 65th child is read before the count trips', () {
      // Truncated would-be 65th child: framing fires first.
      final contents = <int>[
        for (var index = 0; index < maxX509Extensions; index++)
          ..._extension(index, false, []),
        0x30,
        0x02,
        0x06,
      ];
      final encoded = _element(0x30, contents);
      final error = _failsWith(encoded);
      final kind = error.kind;
      expect(kind is Structure, isTrue);
      expect((kind as Structure).kind, Asn1ErrorKind.framing);
      expect(error.offset, encoded.length);
    });

    test('the count trips before duplicate detection', () {
      final values = [
        for (var index = 0; index < maxX509Extensions; index++)
          _extension(index, false, [])
      ];
      // A duplicate OID in 65th position still reports capacity.
      values.add(_extension(0, false, []));
      final encoded = _extensions(values);
      final error = _failsWith(encoded);
      expect(error.kind, const TooManyExtensions());
      expect(error.offset, encoded.length - values.last.length);
    });
  });

  group('read-stage limits', () {
    test('element budget exhausts at a child boundary', () {
      final first = _extension(15, false, []);
      final second = _extension(17, false, []);
      final encoded = _extensions([first, second]);
      // Root + first child + its id + its value consume 4
      // elements, so the second child read trips the budget with
      // the non-framing child-offset base.
      final error = _failsWith(encoded, Asn1Limits(maxTotalElements: 4));
      expect(error.kind, const Structure(Asn1ErrorKind.elementLimitExceeded));
      expect(error.offset, 2 + first.length);
    });
  });

  group('extension-level translation', () {
    test('encoded default critical reports the boolean offset', () {
      final fields = <int>[
        ..._element(0x06, [0x55, 0x1d, 15]),
        0x01, 0x01, 0x00, // critical = false, explicitly encoded.
        ..._element(0x04, []),
      ];
      final error = _failsWith(_extensions([_element(0x30, fields)]));
      expect(
          error.kind,
          const InvalidExtension(
              X509ExtensionErrorKind.encodedDefaultCritical));
      expect(error.offset, 2 + 2 + 5);
    });

    test('missing value reports the absent field offset', () {
      final fields = _element(0x06, [0x55, 0x1d, 15]).toList();
      final error = _failsWith(_extensions([_element(0x30, fields)]));
      expect(error.kind,
          const InvalidExtension(X509ExtensionErrorKind.missingExtensionValue));
      expect(error.offset, 2 + 2 + 5);
    });

    test('non-octet value mistypes at the value offset', () {
      final fields = <int>[
        ..._element(0x06, [0x55, 0x1d, 15]),
        ..._element(0x05, []),
      ];
      final error = _failsWith(_extensions([_element(0x30, fields)]));
      expect(
          error.kind,
          const InvalidExtension(
            X509ExtensionErrorKind.invalidExtensionValue,
            Asn1ErrorKind.unexpectedTag,
          ));
      expect(error.offset, 2 + 2 + 5);
    });

    test('trailing fields report the trailing offset', () {
      final fields = <int>[
        ..._element(0x06, [0x55, 0x1d, 15]),
        ..._element(0x04, []),
        ..._element(0x05, []),
      ];
      final error = _failsWith(_extensions([_element(0x30, fields)]));
      expect(error.kind,
          const InvalidExtension(X509ExtensionErrorKind.trailingElement));
      expect(error.offset, 2 + 2 + 5 + 2);
    });
  });

  group('duplicates', () {
    test('later duplicates report their own child offset', () {
      final first = _extension(15, false, []);
      final second = _extension(17, false, []);
      final third = _extension(15, true, [0x30, 0x00]);
      final error = _failsWith(_extensions([first, second, third]));
      expect(error.kind, const DuplicateExtensionId());
      expect(error.offset, 2 + first.length + second.length);
    });

    test('adjacent OIDs are distinct identifiers', () {
      final decoded = _extensions([
        _extension(15, false, []),
        _extension(16, false, []),
      ]);
      final decoder = Asn1Decoder();
      final root = decoder.decodeExact(decoded);
      expect(decodeX509Extensions(decoder, root).length, 2);
    });
  });

  group('accessor domains', () {
    test('out-of-domain indices miss without throwing', () {
      final decoder = Asn1Decoder();
      final root =
          decoder.decodeExact(_extensions([_extension(15, false, [])]));
      final list = decodeX509Extensions(decoder, root);
      expect(list.get(-1), isNull);
      expect(list.get(1), isNull);
      expect(list.get(64), isNull);
      expect(list.get(9223372036854775807), isNull);
    });
  });

  group('constants', () {
    test('capacity matches the reference', () {
      expect(maxX509Extensions, 64);
    });
  });
}
