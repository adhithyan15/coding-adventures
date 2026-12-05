/// Coverage-closing extras: domain errors, u32 edges, short
/// streams, and extreme single bits.
library;

import 'dart:typed_data';

import 'package:coding_adventures_range_coder/range_coder.dart';
import 'package:test/test.dart';

void main() {
  group('domain errors', () {
    test('prob outside byte rejected', () {
      expect(() => BoolEncoder().writeBit(true, -1), throwsRangeError);
      expect(() => BoolEncoder().writeBit(true, 256), throwsRangeError);
      final dec = BoolDecoder(Uint8List.fromList([0, 0]));
      expect(() => dec.readBit(-1), throwsRangeError);
      expect(() => dec.readBit(256), throwsRangeError);
    });

    test('write bits domain', () {
      expect(() => BoolEncoder().writeBits(0, -1), throwsRangeError);
      expect(() => BoolEncoder().writeBits(0, 256), throwsRangeError);
      expect(() => BoolEncoder().writeBits(-1, 8), throwsRangeError);
      expect(() => BoolEncoder().writeBits(0x100000000, 8), throwsRangeError);
    });

    test('read bits domain', () {
      final dec = BoolDecoder(Uint8List.fromList([0, 0]));
      expect(() => dec.readBits(-1), throwsRangeError);
      expect(() => dec.readBits(33), throwsRangeError);
    });
  });

  group('edges', () {
    test('u32 extremes round-trip', () {
      for (final value in [0, 1, 0x80000000, 0xFFFFFFFF]) {
        final enc = BoolEncoder();
        enc.writeBits(value, 32);
        final dec = BoolDecoder(enc.finish());
        expect(dec.readBits(32), equals(value));
      }
    });

    test('single bits at extreme probs', () {
      for (final prob in [0, 1, 127, 128, 254, 255]) {
        for (final bit in [false, true]) {
          final enc = BoolEncoder();
          enc.writeBit(bit, prob);
          final dec = BoolDecoder(enc.finish());
          expect(dec.readBit(prob), equals(bit), reason: 'bit=$bit prob=$prob');
        }
      }
    });

    test('short streams never throw', () {
      for (final data in [
        <int>[],
        [0x00],
        [0xFF],
        [0x01],
      ]) {
        final dec = BoolDecoder(Uint8List.fromList(data));
        expect(dec.isExhausted(), isTrue);
        // Garbage out, but total.
        dec.readBit(0);
        dec.readBit(128);
        dec.readBit(255);
        dec.readBits(17);
      }
    });

    test('over-read pads zeros without throwing', () {
      final enc = BoolEncoder();
      enc.writeBit(true, 128);
      final dec = BoolDecoder(enc.finish());
      expect(dec.readBit(128), isTrue);
      for (var i = 0; i < 64; i++) {
        dec.readBit(i % 256);
      }
      expect(dec.isExhausted(), isTrue);
    });

    test('empty round-trip', () {
      final enc = BoolEncoder();
      final bytes = enc.finish();
      expect(bytes.length, equals(1)); // single flush byte
      final dec = BoolDecoder(bytes);
      // Cursor starts at 2, already past the 1-byte stream.
      expect(dec.isExhausted(), isTrue);
    });
  });
}
