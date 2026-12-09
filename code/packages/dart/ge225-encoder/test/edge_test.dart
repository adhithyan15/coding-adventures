/// Edge tests for `coding_adventures_ge225_encoder`:
/// out-of-range inputs, the register-mask extension,
/// decode length checks, value semantics, and exhaustive
/// shared-domain sweeps.
library;

import 'dart:typed_data';

import 'package:coding_adventures_ge225_encoder/ge225_encoder.dart';
import 'package:test/test.dart';

Uint8List _w(int a, int b, int c) => Uint8List.fromList([a, b, c]);

void main() {
  group('edges', () {
    test('out-of-range immediates and addresses throw', () {
      final immediates = <Uint8List Function(int)>[
        encodeLda,
        encodeBr,
        encodeBnz,
        encodeBz,
        encodeBmi,
        encodeJsr,
      ];
      for (final encode in immediates) {
        for (final bad in [-1, 65536, 1 << 40, -(1 << 40)]) {
          expect(() => encode(bad), throwsA(isA<ArgumentError>()));
        }
        // Boundary values still encode.
        expect(encode(0)[0] & 0xf0, 0);
        expect(encode(65535)[1], 0xff);
        expect(encode(65535)[2], 0xff);
      }
    });

    test('register mask extends to every integer', () {
      final registerOps = <Uint8List Function(int)>[
        encodeSta,
        encodeLd,
        encodeAdd,
        encodeSub,
      ];
      final nibbles = [
        staOpcodeNibble,
        ldOpcodeNibble,
        addOpcodeNibble,
        subOpcodeNibble,
      ];
      for (var i = 0; i < registerOps.length; i++) {
        final encode = registerOps[i];
        final nibble = nibbles[i];
        // Just over 4 bits, full bytes, huge magnitudes, negatives.
        expect(encode(16), _w(nibble, 0x00, 0x00));
        expect(encode(0x1ff), _w(nibble, 0x00, 0x0f));
        expect(encode(-1), _w(nibble, 0x00, 0x0f));
        expect(encode(1 << 40), _w(nibble, 0x00, 0x00));
        expect(encode(-(1 << 40)), _w(nibble, 0x00, 0x00));
        expect(encode(-2), _w(nibble, 0x00, 0x0e));
      }
    });

    test('decode rejects words of any other length', () {
      for (final length in [0, 1, 2, 4, 5, 96]) {
        expect(
          () => decodeWord(Uint8List(length)),
          throwsA(isA<ArgumentError>()),
        );
      }
    });

    test('decode strips every byte0 high nibble', () {
      for (var byte0 = 0; byte0 < 256; byte0++) {
        final decoded = decodeWord(_w(byte0, 0xab, 0xcd));
        expect(decoded.opcode, byte0 & 0x0f);
        expect(decoded.payload, 0xabcd);
      }
    });

    test('word constants are fresh copies', () {
      final first = haltWord;
      first[0] = 0xff;
      expect(haltWord, _w(0x00, 0x00, 0x00));
      expect(identical(first, haltWord), isFalse);
      final rts = rtsWord;
      rts[2] = 0xff;
      expect(rtsWord, _w(0x0a, 0x00, 0x00));
      expect(identical(rts, rtsWord), isFalse);
    });

    test('encoded words are fresh buffers', () {
      final first = encodeLda(0x1234);
      first[1] = 0x00;
      expect(encodeLda(0x1234), _w(0x01, 0x12, 0x34));
    });

    test('every u16 round-trips through lda and br', () {
      for (var value = 0; value < 65536; value++) {
        final lda = decodeWord(encodeLda(value));
        expect(lda.opcode, ldaOpcodeNibble);
        expect(lda.payload, value);
        final br = decodeWord(encodeBr(value));
        expect(br.opcode, brOpcodeNibble);
        expect(br.payload, value);
      }
    });

    test('every u8 round-trips through the register ops', () {
      final cases = <(Uint8List Function(int), int)>[
        (encodeSta, staOpcodeNibble),
        (encodeLd, ldOpcodeNibble),
        (encodeAdd, addOpcodeNibble),
        (encodeSub, subOpcodeNibble),
      ];
      for (final (encode, nibble) in cases) {
        for (var r = 0; r < 256; r++) {
          final word = encode(r);
          expect(word[1], 0x00);
          expect(word[2], r & 0x0f);
          final decoded = decodeWord(word);
          expect(decoded.opcode, nibble);
          expect(decoded.payload, r & 0x0f);
        }
      }
    });

    test('bmi and jsr pin small and boundary addresses', () {
      expect(encodeBmi(3), _w(0x0b, 0x00, 0x03));
      expect(encodeJsr(3), _w(0x09, 0x00, 0x03));
      expect(encodeBmi(0x0100), _w(0x0b, 0x01, 0x00));
      expect(encodeJsr(0x0100), _w(0x09, 0x01, 0x00));
      expect(encodeLd(7), _w(0x03, 0x00, 0x07));
      expect(encodeAdd(9), _w(0x04, 0x00, 0x09));
      expect(encodeSub(11), _w(0x05, 0x00, 0x0b));
    });

    test('nibbles are distinct and words surface them', () {
      final nibbles = {
        ldaOpcodeNibble,
        staOpcodeNibble,
        ldOpcodeNibble,
        addOpcodeNibble,
        subOpcodeNibble,
        brOpcodeNibble,
        bnzOpcodeNibble,
        bzOpcodeNibble,
        jsrOpcodeNibble,
        rtsOpcodeNibble,
        bmiOpcodeNibble,
      };
      expect(nibbles, hasLength(11));
      expect(rtsWord[0], rtsOpcodeNibble);
      // HLT has no nibble constant: the halt word is all zeros.
      expect(haltWord[0] & 0x0f, 0x0);
    });
  });
}
