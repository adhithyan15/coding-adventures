/// Port of the reference `range-coder` suite (26 tests).
library;

import 'dart:typed_data';

import 'package:coding_adventures_range_coder/range_coder.dart';
import 'package:test/test.dart';

/// Encodes [bits] then decodes with the same probs, asserting equality.
void roundTrip(List<(bool, int)> bits) {
  final enc = BoolEncoder();
  for (final entry in bits) {
    enc.writeBit(entry.$1, entry.$2);
  }
  final bytes = enc.finish();

  final dec = BoolDecoder(bytes);
  for (var i = 0; i < bits.length; i++) {
    final got = dec.readBit(bits[i].$2);
    expect(got, equals(bits[i].$1),
        reason:
            'bit $i: expected ${bits[i].$1}, got $got (prob=${bits[i].$2})');
  }
}

void main() {
  group('encoder', () {
    test('new state', () {
      // Private fields pinned behaviorally: a fresh encoder flushes
      // to exactly one zero byte (dump-verified against the Rust
      // encoder, whose own test pins bottom=0/range=255/bitCount=-24
      // and empty output).
      final bytes = BoolEncoder().finish();
      expect(bytes, equals(Uint8List.fromList([0])));
    });

    test('finish produces output', () {
      // Finish on a fresh encoder emits output (flush zeros drive
      // bytes out through the normalization pipeline).
      final bytes = BoolEncoder().finish();
      expect(bytes, isNotEmpty);
    });

    test('deterministic output', () {
      final seq = [(true, 128), (false, 200), (true, 64), (false, 128)];
      Uint8List encode() {
        final enc = BoolEncoder();
        for (final entry in seq) {
          enc.writeBit(entry.$1, entry.$2);
        }
        return enc.finish();
      }

      expect(encode(), equals(encode()));
    });
  });

  group('decoder', () {
    test('new seeds correctly', () {
      // Private seed state pinned behaviorally (dump-verified
      // against Rust: value=0xABCD, range=255, pos=2, bitPos=0).
      final dec = BoolDecoder(Uint8List.fromList([0xAB, 0xCD]));
      expect(dec.readBit(128), isTrue);
      expect(dec.readBit(200), isFalse);
      expect(dec.isExhausted(), isTrue);
    });

    test('new empty data does not panic', () {
      final dec = BoolDecoder(Uint8List(0));
      expect(dec.readBit(128), isFalse);
      expect(dec.readBit(200), isFalse);
      expect(dec.isExhausted(), isTrue);
    });

    test('new single byte does not panic', () {
      final dec = BoolDecoder(Uint8List.fromList([0xFF]));
      expect(dec.readBit(128), isTrue);
      expect(dec.readBit(200), isTrue);
      expect(dec.isExhausted(), isTrue);
    });

    test('is exhausted after seed', () {
      final dec = BoolDecoder(Uint8List.fromList([0x00, 0x00]));
      expect(dec.isExhausted(), isTrue);
    });

    test('is exhausted false with extra bytes', () {
      final dec = BoolDecoder(Uint8List.fromList([0x00, 0x00, 0xFF]));
      expect(dec.isExhausted(), isFalse);
    });

    test('round trip single true', () {
      final enc = BoolEncoder();
      enc.writeBit(true, 128);
      final dec = BoolDecoder(enc.finish());
      expect(dec.readBit(128), isTrue);
    });

    test('round trip single false', () {
      final enc = BoolEncoder();
      enc.writeBit(false, 128);
      final dec = BoolDecoder(enc.finish());
      expect(dec.readBit(128), isFalse);
    });

    test('read bits zero len', () {
      final dec = BoolDecoder(Uint8List.fromList([0x00, 0x00, 0x00, 0x00]));
      expect(dec.readBits(0), equals(0));
    });
  });

  group('integration', () {
    test('version is correct', () {
      expect(version, equals('0.1.0'));
    });

    test('round trip uniform', () {
      // 32 bits at p=128 (uniform distribution).
      final bits = [
        for (var i = 0; i < 32; i++) (i % 3 == 0, 128),
      ];
      roundTrip(bits);
    });

    test('round trip skewed', () {
      // 64 bits at p=200 (mostly-0 distribution); mix of true/false.
      final bits = [
        for (var i = 0; i < 64; i++) (i % 4 == 3, 200),
      ];
      roundTrip(bits);
    });

    test('round trip all zeros', () {
      // 32 bits all set to 0 with p=255 (almost-certainly-0 coder).
      final bits = List<(bool, int)>.filled(32, (false, 255));
      roundTrip(bits);
    });

    test('round trip all ones', () {
      // 32 bits all set to 1 with p=0 (almost-certainly-1 coder).
      final bits = List<(bool, int)>.filled(32, (true, 0));
      roundTrip(bits);
    });

    test('round trip mixed probs', () {
      final bits = [
        (true, 0),
        (false, 255),
        (true, 1),
        (false, 254),
        (true, 64),
        (false, 192),
        (true, 128),
        (false, 128),
      ];
      roundTrip(bits);
    });

    test('write read bits u8', () {
      final enc = BoolEncoder();
      enc.writeBits(0xAB, 8);
      final dec = BoolDecoder(enc.finish());
      expect(dec.readBits(8), equals(0xAB));
    });

    test('write read bits u16', () {
      final enc = BoolEncoder();
      enc.writeBits(0xDEAD, 16);
      final dec = BoolDecoder(enc.finish());
      expect(dec.readBits(16), equals(0xDEAD));
    });

    test('write read bits u32', () {
      final enc = BoolEncoder();
      enc.writeBits(0xCAFEBABE, 32);
      final dec = BoolDecoder(enc.finish());
      expect(dec.readBits(32), equals(0xCAFEBABE));
    });

    test('write bits zero n', () {
      final enc = BoolEncoder();
      enc.writeBits(0xFF, 0); // should write nothing
      final bytes = enc.finish();

      // Decoder should be able to read 0 bits without issues.
      final dec = BoolDecoder(bytes);
      expect(dec.readBits(0), equals(0));
    });

    test('deterministic output', () {
      Uint8List encode() {
        final enc = BoolEncoder();
        enc.writeBit(true, 128);
        enc.writeBit(false, 200);
        enc.writeBit(true, 64);
        enc.writeBit(false, 128);
        return enc.finish();
      }

      expect(encode(), equals(encode()));
    });

    test('is exhausted triggers correctly', () {
      // A full encoder run always emits at least 2 bytes (decoder
      // needs 2 seed bytes). With one bit + flush, exactly 2 bytes
      // are emitted.
      final enc = BoolEncoder();
      enc.writeBit(true, 128);
      final bytes = enc.finish();
      expect(bytes.length, greaterThanOrEqualTo(2),
          reason: 'sanity: encoder must emit at least 2 bytes');

      final dec = BoolDecoder(bytes);
      // Read all the way through until exhausted.
      for (var i = 0; i < (bytes.length - 2) * 8; i++) {
        dec.readBit(128);
        if (dec.isExhausted()) {
          break;
        }
      }
      expect(dec.isExhausted(), isTrue);
    });

    test('round trip long sequence', () {
      // 128 bits -- verifies no drift or carry bugs.
      final bits = [
        for (var i = 0; i < 128; i++)
          ((i * 7 + 3) % 5 < 3, (i * 13 + 100) % 256),
      ];
      roundTrip(bits);
    });

    test('round trip near boundary probs', () {
      final bits = [
        (false, 1), // almost always 1, but actually 0
        (true, 1), // almost always 1, and is 1
        (false, 254), // almost always 0, and is 0
        (true, 254), // almost always 0, but actually 1
      ];
      roundTrip(bits);
    });

    test('spec test vector three bits', () {
      // Three bits [1, 0, 1] with uniform probability (p=128).
      // This is the worked example from CMP10 section 11.
      final bits = [(true, 128), (false, 128), (true, 128)];
      roundTrip(bits);
    });
  });
}
