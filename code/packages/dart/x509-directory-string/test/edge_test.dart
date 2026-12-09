/// Edge tests for `coding_adventures_x509_directory_string`:
/// the probed UTF-8 validity table, BOM preservation, one-sided
/// Teletex refusal, scalar boundaries, and accessor domains.
library;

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
  group('utf8 shapes', () {
    test('valid sequences decode with exact scalars', () {
      final cases = <List<int>, List<int>>{
        [0x41]: [0x41],
        [0xc2, 0x80]: [0x80],
        [0xdf, 0xbf]: [0x7ff],
        [0xe0, 0xa0, 0x80]: [0x800],
        [0xe2, 0x82, 0xac]: [0x20ac],
        [0xed, 0x9f, 0xbf]: [0xd7ff],
        [0xee, 0x80, 0x80]: [0xe000],
        [0xf0, 0x90, 0x80, 0x80]: [0x10000],
        [0xf2, 0x90, 0x80, 0x80]: [0x90000],
        [0xf4, 0x8f, 0xbf, 0xbd]: [0x10fffd],
      };
      cases.forEach((bytes, scalars) {
        final decoded = _decode(_der(0x0c, bytes));
        expect(decoded.unicodeScalars()!.toList(), scalars);
      });
    });

    test('invalid sequences report the sequence start', () {
      // Every offset below was probed against the Rust standard
      // library's `valid_up_to` (`/tmp/utf8probe`); the rule is
      // uniform: the start of the first invalid sequence.
      final cases = <List<int>, int>{
        [0x41, 0xff, 0x42]: 1,
        [0x80]: 0,
        [0x41, 0x80]: 1,
        [0xc0, 0xaf]: 0,
        [0xc2, 0x28]: 0,
        [0xe0, 0x80, 0xaf]: 0,
        [0xe0, 0x9f, 0xbf]: 0,
        [0xe2, 0x82]: 0,
        [0xe2, 0x28, 0x82]: 0,
        [0xe2, 0x82, 0x28]: 0,
        [0x41, 0xe2, 0x82]: 1,
        [0xed, 0xa0, 0x80]: 0,
        [0xed, 0xa0, 0xbd, 0xed, 0xb8, 0x80]: 0,
        [0xf0, 0x80, 0x80, 0xaf]: 0,
        [0xf0, 0x8f, 0xbf, 0xbd]: 0,
        [0xf0, 0x9f, 0x98]: 0,
        [0xf0, 0x90, 0x28, 0x80]: 0,
        [0xf0, 0x90, 0x80, 0x28]: 0,
        [0xf4, 0x90, 0x80, 0x80]: 0,
        [0xf5, 0x80, 0x80, 0x80]: 0,
      };
      cases.forEach((bytes, index) {
        final error = _fails(_der(0x0c, bytes));
        expect(error.kind, const DirectoryInvalidUtf8());
        expect(error.offset, 2 + index);
      });
    });

    test('a leading bom is preserved as u+feff', () {
      final decoded = _decode(_der(0x0c, [0xef, 0xbb, 0xbf, 0x41]));
      expect(decoded.unicodeScalars()!.toList(), [0xfeff, 0x41]);
      final bomOnly = _decode(_der(0x0c, [0xef, 0xbb, 0xbf]));
      expect(bomOnly.unicodeScalars()!.toList(), [0xfeff]);
      // Near-misses take the plain decode path.
      expect(_decode(_der(0x0c, [0xef, 0xbb, 0x80])).unicodeScalars()!.toList(),
          [0xfec0]);
      expect(_decode(_der(0x0c, [0xef, 0x80, 0x80])).unicodeScalars()!.toList(),
          [0xf000]);
    });
  });

  group('printable edges', () {
    test('boundary octets around the charset fail', () {
      // 0x21 `!` and 0x40 `@` sit just outside ` ` and `?` runs.
      for (final byte in [
        0x00,
        0x1f,
        0x21,
        0x40,
        0x5b,
        0x60,
        0x7b,
        0x7f,
        0x80
      ]) {
        final error = _fails(_der(0x13, [0x41, byte]));
        expect(error.kind, const DirectoryInvalidPrintableCharacter());
        expect(error.offset, 3);
      }
    });

    test('printable scalars are the raw octets', () {
      final decoded = _decode(_der(0x13, 'Az09 ?'.codeUnits));
      expect(decoded.unicodeScalars()!.toList(),
          [0x41, 0x7a, 0x30, 0x39, 0x20, 0x3f]);
    });
  });

  group('fixed width edges', () {
    test('universal boundary scalars validate', () {
      for (final bytes in [
        [0x00, 0x00, 0x00, 0x00],
        [0x00, 0x00, 0xd7, 0xff],
        [0x00, 0x00, 0xe0, 0x00],
        [0x00, 0x10, 0xff, 0xfd],
      ]) {
        expect(_decode(_der(0x1c, bytes)).encoding,
            X509DirectoryStringEncoding.universal);
      }
      final lowEnd = _fails(_der(0x1c, [0x00, 0x00, 0xdf, 0xff]));
      expect(lowEnd.kind, const DirectoryInvalidUniversalScalar());
      expect(lowEnd.offset, 2);
    });

    test('bmp boundary scalars validate', () {
      for (final bytes in [
        [0x00, 0x00],
        [0x00, 0x41],
        [0xd7, 0xff],
        [0xe0, 0x00],
        [0xff, 0xfd],
      ]) {
        expect(_decode(_der(0x1e, bytes)).encoding,
            X509DirectoryStringEncoding.bmp);
      }
      for (final bytes in [
        [0xd8, 0x00],
        [0xdb, 0xff],
        [0xdc, 0x00],
        [0xdf, 0xff],
      ]) {
        final error = _fails(_der(0x1e, bytes));
        expect(error.kind, const DirectoryInvalidBmpScalar());
        expect(error.offset, 2);
      }
    });

    test('fixed width scalars iterate in order', () {
      final universal =
          _decode(_der(0x1c, [0x00, 0x01, 0xf6, 0x00, 0x00, 0x00, 0x00, 0x41]));
      expect(universal.unicodeScalars()!.toList(), [0x1f600, 0x41]);
      final bmp = _decode(_der(0x1e, [0x00, 0x41, 0x00, 0xe9]));
      expect(bmp.unicodeScalars()!.toList(), [0x41, 0xe9]);
    });
  });

  group('comparison edges', () {
    test('right side teletex refuses too', () {
      final utf8 = _decode(_der(0x0c, 'Alpha'.codeUnits));
      final teletex = _decode(_der(0x14, 'Alpha'.codeUnits));
      expect(() => compareX509DirectoryStringsByScalar(utf8, teletex),
          throwsA(const X509DirectoryStringComparisonError()));
    });

    test('first scalar decides without reading the rest', () {
      final left = _decode(_der(0x0c, 'B'.codeUnits));
      final right = _decode(_der(0x0c, 'Ax'.codeUnits));
      expect(compareX509DirectoryStringsByScalar(left, right), isFalse);
      expect(compareX509DirectoryStringsByScalar(right, left), isFalse);
    });
  });
}
