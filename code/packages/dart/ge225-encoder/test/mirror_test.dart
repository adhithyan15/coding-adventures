/// Mirror tests for `coding_adventures_ge225_encoder`:
/// every reference test transcribed.
library;

import 'dart:typed_data';

import 'package:coding_adventures_ge225_encoder/ge225_encoder.dart';
import 'package:test/test.dart';

Uint8List _w(int a, int b, int c) => Uint8List.fromList([a, b, c]);

void main() {
  group('mirrors', () {
    test('opcode nibbles pinned', () {
      expect(ldaOpcodeNibble, 0x1);
      expect(staOpcodeNibble, 0x2);
      expect(ldOpcodeNibble, 0x3);
      expect(addOpcodeNibble, 0x4);
      expect(subOpcodeNibble, 0x5);
      expect(brOpcodeNibble, 0x6);
      expect(bnzOpcodeNibble, 0x7);
      expect(bzOpcodeNibble, 0x8);
      expect(jsrOpcodeNibble, 0x9);
      expect(rtsOpcodeNibble, 0xa);
      expect(bmiOpcodeNibble, 0xb);
    });

    test('halt word pinned to zeros', () {
      expect(haltWord, _w(0x00, 0x00, 0x00));
    });

    test('rts word pinned', () {
      expect(rtsWord, _w(0x0a, 0x00, 0x00));
    });

    test('capacity constants pinned', () {
      expect(gpRegisterCount, 16);
      expect(ldaMaxSigned, 32767);
      expect(ldaMinSigned, -32768);
      expect(ldaMaxUnsigned, 65535);
    });

    test('encode lda zero', () {
      // LDA 0 must still surface the LDA opcode nibble.
      expect(encodeLda(0), _w(0x01, 0x00, 0x00));
    });

    test('encode lda small positive', () {
      expect(encodeLda(5), _w(0x01, 0x00, 0x05));
      expect(encodeLda(42), _w(0x01, 0x00, 0x2a));
    });

    test('encode lda byte boundary', () {
      expect(encodeLda(0x00ff), _w(0x01, 0x00, 0xff));
      expect(encodeLda(0x0100), _w(0x01, 0x01, 0x00));
    });

    test('encode lda max positive i16', () {
      // i16::MAX = 32767 = 0x7FFF
      expect(encodeLda(32767), _w(0x01, 0x7f, 0xff));
    });

    test('encode lda min negative twos complement', () {
      // i16::MIN = -32768 = 0x8000 via two's complement
      expect(encodeLda(0x8000), _w(0x01, 0x80, 0x00));
    });

    test('encode lda negative one', () {
      expect(encodeLda(0xffff), _w(0x01, 0xff, 0xff));
    });

    test('encode lda max unsigned', () {
      expect(encodeLda(65535), _w(0x01, 0xff, 0xff));
    });

    test('encode register ops simple', () {
      expect(encodeSta(0), _w(0x02, 0x00, 0x00));
      expect(encodeSta(5), _w(0x02, 0x00, 0x05));
      expect(encodeSta(15), _w(0x02, 0x00, 0x0f));

      expect(encodeLd(0), _w(0x03, 0x00, 0x00));
      expect(encodeLd(15), _w(0x03, 0x00, 0x0f));

      expect(encodeAdd(0), _w(0x04, 0x00, 0x00));
      expect(encodeAdd(15), _w(0x04, 0x00, 0x0f));

      expect(encodeSub(0), _w(0x05, 0x00, 0x00));
      expect(encodeSub(15), _w(0x05, 0x00, 0x0f));
    });

    test('encode register ops mask high bits', () {
      // Registers are 4 bits; the encoders mask anything above
      // to guarantee a well-formed 3-byte word even on caller bugs.
      expect(encodeSta(0xff), _w(0x02, 0x00, 0x0f));
      expect(encodeLd(0xff), _w(0x03, 0x00, 0x0f));
      expect(encodeAdd(0xff), _w(0x04, 0x00, 0x0f));
      expect(encodeSub(0xff), _w(0x05, 0x00, 0x0f));
    });

    test('encode branches at zero address', () {
      expect(encodeBr(0), _w(0x06, 0x00, 0x00));
      expect(encodeBnz(0), _w(0x07, 0x00, 0x00));
      expect(encodeBz(0), _w(0x08, 0x00, 0x00));
      expect(encodeBmi(0), _w(0x0b, 0x00, 0x00));
      expect(encodeJsr(0), _w(0x09, 0x00, 0x00));
    });

    test('encode branches at small address', () {
      // Address 3 (just past a single 3-byte instruction).
      expect(encodeBr(3), _w(0x06, 0x00, 0x03));
      expect(encodeBnz(3), _w(0x07, 0x00, 0x03));
      expect(encodeBz(3), _w(0x08, 0x00, 0x03));
    });

    test('encode branches at max address', () {
      // u16::MAX = 0xFFFF
      expect(encodeBr(0xffff), _w(0x06, 0xff, 0xff));
      expect(encodeBnz(0xffff), _w(0x07, 0xff, 0xff));
      expect(encodeBz(0xffff), _w(0x08, 0xff, 0xff));
      expect(encodeBmi(0xffff), _w(0x0b, 0xff, 0xff));
      expect(encodeJsr(0xffff), _w(0x09, 0xff, 0xff));
    });

    test('encode branches byte boundary', () {
      // Address 0x0100 — boundary between low and high address bytes.
      expect(encodeBr(0x0100), _w(0x06, 0x01, 0x00));
      expect(encodeBnz(0x0100), _w(0x07, 0x01, 0x00));
    });

    test('decode word round trips every encode helper', () {
      // LDA
      var decoded = decodeWord(encodeLda(0x1234));
      expect(decoded.opcode, ldaOpcodeNibble);
      expect(decoded.payload, 0x1234);

      // STA r5
      decoded = decodeWord(encodeSta(5));
      expect(decoded.opcode, staOpcodeNibble);
      expect(decoded.payload, 0x0005);

      // BR 0x7FFF
      decoded = decodeWord(encodeBr(0x7fff));
      expect(decoded.opcode, brOpcodeNibble);
      expect(decoded.payload, 0x7fff);

      // RTS
      decoded = decodeWord(rtsWord);
      expect(decoded.opcode, rtsOpcodeNibble);
      expect(decoded.payload, 0);

      // HLT
      decoded = decodeWord(haltWord);
      expect(decoded.opcode, 0x0);
      expect(decoded.payload, 0);
    });

    test('decode word strips top 4 bits of byte 0', () {
      // The decoder should ignore the top 4 bits of byte 0
      // (always zero on real GE-225 words but defensive coding
      // still applies).
      final decoded = decodeWord(_w(0xf1, 0x00, 0x00));
      expect(decoded.opcode, 0x1,
          reason: 'top 4 bits of byte 0 must be ignored');
    });
  });
}
