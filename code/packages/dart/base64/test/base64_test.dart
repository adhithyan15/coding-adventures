import 'dart:typed_data';

import 'package:coding_adventures_base64/base64.dart';
import 'package:test/test.dart';

/// RFC 4648 §10, exactly as printed.
///
/// These seven cover every length modulo 3, which is where the padding
/// rules differ and where hand-written base64 goes wrong.
const rfc4648Vectors = [
  ('', ''),
  ('f', 'Zg=='),
  ('fo', 'Zm8='),
  ('foo', 'Zm9v'),
  ('foob', 'Zm9vYg=='),
  ('fooba', 'Zm9vYmE='),
  ('foobar', 'Zm9vYmFy'),
];

Uint8List bytes(String s) => Uint8List.fromList(s.codeUnits);

DecodeError decodeErr(String input, Alphabet alphabet) {
  try {
    decode(input, alphabet);
  } on DecodeError catch (e) {
    return e;
  }
  fail('expected DecodeError for $input');
}

void main() {
  group('reference behaviour (mirrors the Rust suite)', () {
    test('matches the rfc 4648 test vectors', () {
      for (final (plain, encoded) in rfc4648Vectors) {
        expect(encode(bytes(plain), standard), encoded,
            reason: 'encoding $plain');
        expect(decode(encoded, standard), bytes(plain),
            reason: 'decoding $encoded');
      }
    });

    test('the unpadded variant is the padded one without the equals', () {
      for (final (plain, encoded) in rfc4648Vectors) {
        final expected = encoded.replaceAll(RegExp(r'=+$'), '');
        expect(encode(bytes(plain), standardNoPad), expected);
        expect(decode(expected, standardNoPad), bytes(plain));
      }
    });

    test('url safe swaps the last two symbols', () {
      final input = Uint8List.fromList([0xfb, 0xff, 0xbf]);
      final std = encode(input, standard);
      final safe = encode(input, urlSafe);

      // The fixture must exercise symbols 62 and 63.
      expect(std.contains('+') && std.contains('/'), isTrue,
          reason: 'fixture must exercise symbols 62 and 63: $std');
      expect(safe.contains('+') || safe.contains('/'), isFalse);
      expect(safe, std.replaceAll('+', '-').replaceAll('/', '_'));

      expect(decode(safe, urlSafe), input);
    });

    test('round trips every length up to 1024', () {
      for (final alphabet in [standard, standardNoPad, urlSafe, urlSafeNoPad]) {
        for (var length = 0; length <= 1024; length++) {
          // A varied byte pattern rather than zeros: all-zero input
          // encodes to all-`A`, which would not exercise the symbol table.
          final input = Uint8List.fromList(
              List.generate(length, (i) => (i * 37 + i ~/ 3) & 0xFF));
          final encoded = encode(input, alphabet);
          expect(encoded.length, encodedLen(length, alphabet),
              reason: 'encodedLen disagreed with encode at length $length');
          expect(decode(encoded, alphabet), input,
              reason: 'round trip failed at length $length');
        }
      }
    });

    test('encode into appends rather than replacing', () {
      final buffer = StringBuffer('prefix:');
      encodeInto(bytes('foobar'), standard, buffer);
      expect(buffer.toString(), 'prefix:Zm9vYmFy');
    });

    test('rejects a byte outside the alphabet', () {
      expect(decodeErr('Zm9v*mFy', standard),
          const InvalidByte(offset: 4, byte: 0x2a));
    });

    test('rejects whitespace including newlines', () {
      // Rejection is the property. WHICH error depends on where the
      // whitespace lands: at a length that is already impossible the
      // length check fires first, and only a well-formed length reaches
      // the symbol scan.
      for (final input in [
        'Zm9v YmFy',
        'Zm9v\nYmFy',
        'Zm9vYmFy\n',
        ' Zm9vYmFy'
      ]) {
        expect(() => decode(input, standard), throwsA(isA<DecodeError>()),
            reason: 'whitespace should be rejected: $input');
      }

      // Length 8 -- a valid base64 length -- so this one reaches the scan
      // and names the offending byte, which is the diagnostic a caller
      // wants.
      expect(decodeErr('Zm9vYm y', standard),
          const InvalidByte(offset: 6, byte: 0x20));
    });

    test('each alphabet rejects the others symbols', () {
      final urlSafeText =
          encode(Uint8List.fromList([0xfb, 0xff, 0xbf]), urlSafe);
      expect(urlSafeText.contains('-') || urlSafeText.contains('_'), isTrue);
      expect(decodeErr(urlSafeText, standard), isA<InvalidByte>());

      final standardText =
          encode(Uint8List.fromList([0xfb, 0xff, 0xbf]), standard);
      expect(decodeErr(standardText, urlSafe), isA<InvalidByte>());
    });

    test('rejects an impossible length', () {
      // 5 symbols: 4 make three bytes, and a lone 5th carries 6 bits that
      // no byte count can need.
      expect(decodeErr('Zm9vY', standardNoPad), const InvalidLength(length: 5));
    });

    test('rejects padding on an unpadded alphabet', () {
      expect(decodeErr('Zg==', standardNoPad), isA<InvalidPadding>());
    });

    test('rejects wrong and missing padding', () {
      for (final input in [
        'Zg=', // needs two
        'Zm8==', // needs one
        'Zg===', // three is never right
        'Zg', // padded alphabet, no padding
        'Zm9vYg', // ditto, longer
      ]) {
        expect(decodeErr(input, standard),
            anyOf(isA<InvalidPadding>(), isA<InvalidLength>()),
            reason: 'should have rejected $input');
      }
    });

    test('rejects non canonical trailing bits', () {
      expect(decode('Zg==', standard), bytes('f'));
      expect(decodeErr('Zh==', standard), const NonCanonical(offset: 1));

      // Three-symbol tail: the low two bits of the third symbol are
      // discarded.
      expect(decode('Zm8=', standard), bytes('fo'));
      expect(decodeErr('Zm9=', standard), const NonCanonical(offset: 2));
    });

    test('errors describe themselves', () {
      final rendered = '${const InvalidByte(offset: 4, byte: 0x2a)}';
      expect(rendered, contains('offset 4'));
      expect(rendered, contains('0x2a'));

      for (final error in [
        const InvalidLength(length: 5),
        const InvalidPadding(offset: 2),
        const NonCanonical(offset: 1),
      ]) {
        expect('$error', isNotEmpty);
      }
    });

    test('length helpers agree with reality', () {
      for (var length = 0; length <= 64; length++) {
        final input = Uint8List.fromList(List.filled(length, 0xa5));
        for (final alphabet in [
          standard,
          standardNoPad,
          urlSafe,
          urlSafeNoPad
        ]) {
          final encoded = encode(input, alphabet);
          expect(encoded.length, encodedLen(length, alphabet));
          expect(
              decodedLenEstimate(encoded.length), greaterThanOrEqualTo(length),
              reason: 'estimate must not undercount at length $length');
        }
      }
    });

    test('is padded reports the variant', () {
      expect(standard.isPadded && urlSafe.isPadded, isTrue);
      expect(standardNoPad.isPadded || urlSafeNoPad.isPadded, isFalse);
    });

    test('every byte value round trips in every position', () {
      for (var offset = 0; offset < 3; offset++) {
        final input = Uint8List.fromList(
            [...List.filled(offset, 0), ...List.generate(256, (i) => i)]);
        final encoded = encode(input, standard);
        expect(decode(encoded, standard), input);
      }
    });
  });

  group('port specifics (spellings, snapshots, unicode)', () {
    test('error display spellings match the reference exactly', () {
      expect('${const InvalidByte(offset: 4, byte: 0x2a)}',
          'byte 0x2a at offset 4 is not in this base64 alphabet');
      expect('${const InvalidByte(offset: 0, byte: 0)}',
          'byte 0x00 at offset 0 is not in this base64 alphabet');
      expect('${const InvalidLength(length: 5)}',
          'length 5 is not a valid base64 length (length % 4 == 1)');
      expect(
          '${const InvalidPadding(offset: 2)}', 'invalid padding at offset 2');
      expect('${const NonCanonical(offset: 1)}',
          'the symbol at offset 1 sets bits that decoding discards');
    });

    test('error debug spellings match the reference', () {
      expect(const InvalidByte(offset: 4, byte: 0x2a).debugName,
          'InvalidByte { offset: 4, byte: 42 }');
      expect(const InvalidLength(length: 5).debugName,
          'InvalidLength { length: 5 }');
      expect(const InvalidPadding(offset: 2).debugName,
          'InvalidPadding { offset: 2 }');
      expect(const NonCanonical(offset: 1).debugName,
          'NonCanonical { offset: 1 }');
    });

    test('errors compare and hash by value', () {
      expect(const InvalidByte(offset: 4, byte: 0x2a),
          const InvalidByte(offset: 4, byte: 0x2a));
      expect(const InvalidByte(offset: 4, byte: 0x2a).hashCode,
          const InvalidByte(offset: 4, byte: 0x2a).hashCode);
      expect(
          const InvalidByte(offset: 4, byte: 0x2a) ==
              const InvalidByte(offset: 4, byte: 0x2b),
          isFalse);
      expect(const InvalidLength(length: 5) == const InvalidLength(length: 6),
          isFalse);
      expect(const InvalidLength(length: 5).hashCode,
          const InvalidLength(length: 5).hashCode);
      expect(const InvalidPadding(offset: 1) == const NonCanonical(offset: 1),
          isFalse);
      expect(const InvalidPadding(offset: 1).hashCode,
          const InvalidPadding(offset: 1).hashCode);
      expect(const NonCanonical(offset: 1).hashCode,
          const NonCanonical(offset: 1).hashCode);
    });

    test('non-ascii input reports utf-8 byte offsets like the reference', () {
      // 'é' is two UTF-8 bytes (0xC3 0xA9); the first fails the scan.
      expect(decodeErr('Zm9vé', standardNoPad),
          const InvalidByte(offset: 4, byte: 0xC3));
    });

    test('lone surrogates fail closed with a typed error', () {
      final lone = String.fromCharCode(0xD800);
      // U+FFFD replacement bytes (0xEF 0xBF 0xBD); the first fails.
      expect(decodeErr('Zm9v$lone', standardNoPad), isA<InvalidByte>());
    });

    test('decoded bytes are fresh snapshots', () {
      final first = decode('TWFu', standard);
      first[0] = 0;
      expect(decode('TWFu', standard), bytes('Man'));
    });

    test('alphabets expose their padding flag and tables', () {
      expect(standard.values[0x41], 0); // 'A' -> 0
      expect(standard.values[0x2B], 62); // '+' -> 62
      expect(standard.values[0x2D], 255); // '-' invalid here
      expect(urlSafe.values[0x2D], 62); // '-' -> 62
      expect(urlSafe.values[0x2B], 255); // '+' invalid here
    });
  });
}
