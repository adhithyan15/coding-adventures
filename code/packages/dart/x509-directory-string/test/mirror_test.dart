/// Mirror tests for `coding_adventures_x509_directory_string`:
/// every reference test transcribed, plus equality and exact
/// rendering coverage for each kind, the error wrappers, and
/// the value.
library;

import 'dart:convert';
import 'dart:typed_data';

import 'package:coding_adventures_der_asn1/der_asn1.dart';
import 'package:coding_adventures_x509_directory_string/x509_directory_string.dart';
import 'package:test/test.dart';

Uint8List _der(int tag, List<int> value) {
  assert(value.length < 128);
  return Uint8List.fromList([tag, value.length, ...value]);
}

X509DirectoryString _decode(Uint8List encoded) {
  final decoder = Asn1Decoder();
  return decodeX509DirectoryString(decoder.decodeExact(encoded));
}

X509DirectoryStringError _fails(Uint8List encoded) {
  try {
    _decode(encoded);
  } on X509DirectoryStringError catch (e) {
    return e;
  }
  fail('expected X509DirectoryStringError');
}

void main() {
  group('reference mirrors', () {
    test('decodes all five directory string alternatives', () {
      final cases = <Uint8List, X509DirectoryStringEncoding>{
        // `codeUnits` is UTF-16; non-ASCII vectors need real UTF-8 bytes.
        _der(0x0c, utf8.encode('café')): X509DirectoryStringEncoding.utf8,
        _der(0x13, 'Alpha 42'.codeUnits): X509DirectoryStringEncoding.printable,
        _der(0x14, [0x80, 0x41]): X509DirectoryStringEncoding.teletex,
        _der(0x1c, [0x00, 0x00, 0x00, 0x41, 0x00, 0x01, 0xf6, 0x00]):
            X509DirectoryStringEncoding.universal,
        _der(0x1e, [0x00, 0x41, 0x00, 0xe9]): X509DirectoryStringEncoding.bmp,
      };
      cases.forEach((encoded, expected) {
        final decoded = _decode(encoded);
        expect(decoded.encoding, expected);
        expect(decoded.contents, encoded.sublist(2));
      });
    });

    test('rejects non directory constructed and empty values', () {
      expect(_fails(_der(0x16, 'not-directory'.codeUnits)).kind,
          const DirectoryUnexpectedTag());
      expect(_fails(_der(0x2c, 'constructed'.codeUnits)).kind,
          const DirectoryUnexpectedTag());
      expect(_fails(_der(0x8c, 'context-specific'.codeUnits)).kind,
          const DirectoryUnexpectedTag());

      for (final tag in [0x0c, 0x13, 0x14, 0x1c, 0x1e]) {
        final error = _fails(_der(tag, []));
        expect(error.kind, const DirectoryEmptyValue());
        expect(error.offset, 2);
      }
    });

    test('validates utf8 and printable string contents with redacted offsets',
        () {
      final utf8 = _fails(_der(0x0c, [0x41, 0xff, 0x42]));
      expect(utf8.kind, const DirectoryInvalidUtf8());
      expect(utf8.offset, 3);

      final printable = _fails(_der(0x13, 'OK@NO'.codeUnits));
      expect(printable.kind, const DirectoryInvalidPrintableCharacter());
      expect(printable.offset, 4);
      expect(printable.toString(), isNot(contains('OK@NO')));

      final allowed = 'AZaz09 \'()+,-./:=?'.codeUnits;
      expect(_decode(_der(0x13, allowed)).contents, allowed);
    });

    test('validates universal string width and unicode scalars', () {
      final length = _fails(_der(0x1c, [0x00, 0x00, 0x41]));
      expect(length.kind, const DirectoryInvalidUniversalLength());
      expect(length.offset, 5);

      for (final invalid in [
        [0x00, 0x00, 0xd8, 0x00],
        [0x00, 0x11, 0x00, 0x00],
      ]) {
        final error = _fails(_der(0x1c, invalid));
        expect(error.kind, const DirectoryInvalidUniversalScalar());
        expect(error.offset, 2);
      }

      final secondInvalid =
          _fails(_der(0x1c, [0x00, 0x00, 0x00, 0x41, 0x00, 0x00, 0xd8, 0x00]));
      expect(secondInvalid.offset, 6);
    });

    test('validates bmp string width and rejects surrogates', () {
      final length = _fails(_der(0x1e, [0x00]));
      expect(length.kind, const DirectoryInvalidBmpLength());
      expect(length.offset, 3);

      final surrogate = _fails(_der(0x1e, [0xd8, 0x00]));
      expect(surrogate.kind, const DirectoryInvalidBmpScalar());
      expect(surrogate.offset, 2);
    });

    test('iterates and compares exact scalars across supported encodings', () {
      final utf8Encoding = _der(0x0c, utf8.encode('Aé'));
      final universalEncoding =
          _der(0x1c, [0x00, 0x00, 0x00, 0x41, 0x00, 0x00, 0x00, 0xe9]);
      final bmpEncoding = _der(0x1e, [0x00, 0x41, 0x00, 0xe9]);
      final utf8Value = _decode(utf8Encoding);
      final universal = _decode(universalEncoding);
      final bmp = _decode(bmpEncoding);

      expect(String.fromCharCodes(utf8Value.unicodeScalars()!), 'Aé');
      expect(
          compareX509DirectoryStringsByScalar(utf8Value, universal), isTrue);
      expect(compareX509DirectoryStringsByScalar(universal, bmp), isTrue);

      final printableEncoding = _der(0x13, 'Alpha'.codeUnits);
      final utf8AlphaEncoding = _der(0x0c, 'Alpha'.codeUnits);
      expect(
          compareX509DirectoryStringsByScalar(
            _decode(printableEncoding),
            _decode(utf8AlphaEncoding),
          ),
          isTrue);
    });

    test('exact scalar comparison is case and space sensitive', () {
      final upperEncoding = _der(0x0c, 'Alpha  Beta'.codeUnits);
      final lowerEncoding = _der(0x0c, 'alpha beta'.codeUnits);
      expect(
          compareX509DirectoryStringsByScalar(
            _decode(upperEncoding),
            _decode(lowerEncoding),
          ),
          isFalse);

      final shortEncoding = _der(0x13, 'A'.codeUnits);
      final longEncoding = _der(0x0c, 'AB'.codeUnits);
      expect(
          compareX509DirectoryStringsByScalar(
            _decode(shortEncoding),
            _decode(longEncoding),
          ),
          isFalse);
    });

    test('refuses teletex comparison without inventing a mapping', () {
      final teletexEncoding = _der(0x14, 'Alpha'.codeUnits);
      final utf8Encoding = _der(0x0c, 'Alpha'.codeUnits);
      final teletex = _decode(teletexEncoding);
      expect(teletex.unicodeScalars(), isNull);
      expect(
          () => compareX509DirectoryStringsByScalar(
              teletex, _decode(utf8Encoding)),
          throwsA(const X509DirectoryStringComparisonError()));
      expect(() => compareX509DirectoryStringsByScalar(teletex, teletex),
          throwsA(const X509DirectoryStringComparisonError()));
      expect(const X509DirectoryStringComparisonError().toString(),
          'TeletexString has no configured character mapping');
    });

    test('handles supplementary universal scalars without allocation', () {
      final universalEncoding = _der(0x1c, [0x00, 0x01, 0xf6, 0x00]);
      final utf8Encoding = _der(0x0c, utf8.encode('😀'));
      expect(
          compareX509DirectoryStringsByScalar(
            _decode(universalEncoding),
            _decode(utf8Encoding),
          ),
          isTrue);
    });
  });

  group('kinds', () {
    test('renderings carry the reference Display text', () {
      final cases = <X509DirectoryStringErrorKind, String>{
        const DirectoryUnexpectedTag(): 'UnexpectedTag',
        const DirectoryEmptyValue(): 'EmptyValue',
        const DirectoryInvalidUtf8(): 'InvalidUtf8',
        const DirectoryInvalidPrintableCharacter(): 'InvalidPrintableCharacter',
        const DirectoryInvalidUniversalLength(): 'InvalidUniversalLength',
        const DirectoryInvalidUniversalScalar(): 'InvalidUniversalScalar',
        const DirectoryInvalidBmpLength(): 'InvalidBmpLength',
        const DirectoryInvalidBmpScalar(): 'InvalidBmpScalar',
      };
      cases.forEach((kind, name) {
        expect(X509DirectoryStringError(kind, 3).toString(),
            'X.509 DirectoryString error $name at byte 3');
      });
    });

    test('equality and hash codes follow the variant', () {
      const all = [
        DirectoryUnexpectedTag(),
        DirectoryEmptyValue(),
        DirectoryInvalidUtf8(),
        DirectoryInvalidPrintableCharacter(),
        DirectoryInvalidUniversalLength(),
        DirectoryInvalidUniversalScalar(),
        DirectoryInvalidBmpLength(),
        DirectoryInvalidBmpScalar(),
      ];
      for (var i = 0; i < all.length; i++) {
        for (var j = 0; j < all.length; j++) {
          expect(all[i] == all[j], i == j);
        }
        expect(all[i].hashCode, all[i].hashCode);
      }
      for (final kind in all) {
        expect(kind == 'x', isFalse);
      }
      expect({for (final kind in all) kind.hashCode}.length, 8);
      expect(
          X509DirectoryStringError(const DirectoryInvalidUtf8(), 3) ==
              X509DirectoryStringError(const DirectoryInvalidUtf8(), 3),
          isTrue);
      expect(X509DirectoryStringError(const DirectoryInvalidUtf8(), 3).hashCode,
          X509DirectoryStringError(const DirectoryInvalidUtf8(), 3).hashCode);
      expect(
          X509DirectoryStringError(const DirectoryInvalidUtf8(), 3) ==
              X509DirectoryStringError(const DirectoryInvalidUtf8(), 4),
          isFalse);
      expect(
          X509DirectoryStringError(const DirectoryInvalidUtf8(), 3) ==
              X509DirectoryStringError(const DirectoryEmptyValue(), 3),
          isFalse);
      expect(X509DirectoryStringError(const DirectoryInvalidUtf8(), 3) == 'x',
          isFalse);
    });
  });

  group('values', () {
    test('equality follows the encoding and content bytes', () {
      final utf8 = _decode(_der(0x0c, 'Alpha'.codeUnits));
      final printable = _decode(_der(0x13, 'Alpha'.codeUnits));
      expect(utf8, _decode(_der(0x0c, 'Alpha'.codeUnits)));
      expect(utf8.hashCode, _decode(_der(0x0c, 'Alpha'.codeUnits)).hashCode);
      // Same bytes, different alternative: unequal.
      expect(utf8, isNot(printable));
      expect(utf8, isNot(_decode(_der(0x0c, 'Alpha '.codeUnits))));
      expect(utf8, isNot(_decode(_der(0x0c, 'AlphaX'.codeUnits))));
      expect(utf8, isNot(_decode(_der(0x0c, 'Alphb'.codeUnits))));
      expect(utf8, isNot(_decode(_der(0x1e, [0x00, 0x41]))));
      expect(utf8 == 'x', isFalse);
    });

    test('comparison errors compare and hash stably', () {
      expect(const X509DirectoryStringComparisonError(),
          const X509DirectoryStringComparisonError());
      expect(const X509DirectoryStringComparisonError().hashCode,
          const X509DirectoryStringComparisonError().hashCode);
      expect(const X509DirectoryStringComparisonError() == 'x', isFalse);
    });
  });
}
