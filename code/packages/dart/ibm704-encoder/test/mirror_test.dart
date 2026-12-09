/// Mirror tests for `coding_adventures_ibm704_encoder`: the
/// reference `ibm704-encoder/tests/test_encoder.rs` suite, ported
/// 1:1. (Dart has no octal literals, so reference octal pins
/// appear as their hex values with the octal spelling beside
/// them.)
library;

import 'dart:typed_data';

import 'package:coding_adventures_ibm704_encoder/ibm704_encoder.dart';
import 'package:test/test.dart';

void main() {
  test('canonical_opcode_constants_distinguish_halt_variants', () {
    expect(htr, 0x000); // 0o000
    expect(hpr, 0x110); // 0o420
    expect(cla, 0x140); // 0o500
  });

  test('word_geometry_matches_the_704_manual', () {
    expect(wordBits, 36);
    expect(wordMask, 0xFFFFFFFFF);
    expect(bytesPerWord, 5);
    expect(addrMask, 0x7FFF);
    expect(opcodeMask, 0x1FF); // 0o777
    expect(tagMask, 0x7); // 0b111
    expect(opcodeShift, 24);
    expect(decrementShift, 18);
    expect(tagShift, 15);
  });

  test('type_b_places_positive_operation_tag_and_address', () {
    final word = encodeTypeB(false, cla, 5, 0x1234);

    expect(word >> 35, 0);
    expect((word >> 33) & 0x3, 0);
    expect((word >> opcodeShift) & opcodeMask, cla);
    expect((word >> 18) & 0x3F, 0);
    expect((word >> tagShift) & tagMask, 5);
    expect(word & addrMask, 0x1234);
  });

  test('type_b_sign_bit_represents_negative_operation_code', () {
    final positive = encodeTypeB(false, cla, 0, 0);
    final negative = encodeTypeB(true, cla, 0, 0);

    expect(positive, 0x140000000);
    expect(negative, 0x940000000);
    expect(positive ^ negative, 1 << 35);
  });

  test('type_a_places_prefix_decrement_tag_and_address', () {
    final word = encodeTypeA(6, 0x4567, 3, 0x2345); // 0b110

    expect((word >> 33) & 0x7, 6); // 0b110
    expect((word >> decrementShift) & addrMask, 0x4567);
    expect((word >> tagShift) & tagMask, 3);
    expect(word & addrMask, 0x2345);
  });

  test('field_builders_mask_oversized_inputs', () {
    expect(
      encodeTypeB(true, 0xFFFF, 0xFF, 0xFFFF),
      (1 << 35) |
          (opcodeMask << opcodeShift) |
          (tagMask << tagShift) |
          addrMask,
    );
    expect(
      encodeTypeA(7, 0xFFFF, 0xFF, 0xFFFF), // 0b111
      (7 << 33) |
          (addrMask << decrementShift) |
          (tagMask << tagShift) |
          addrMask,
    );
  });

  test('type_a_rejects_type_b_and_oversized_prefixes', () {
    for (final prefix in [0, 4, 8, 255]) {
      // 0b000, 0b100, 0b1000, u8::MAX
      try {
        encodeTypeA(prefix, 0, 0, 0);
        fail('expected InvalidTypeAPrefix');
      } on InvalidTypeAPrefix catch (e) {
        expect(e, InvalidTypeAPrefix(prefix));
      }
    }
  });

  test('convenience_encoders_use_canonical_type_b_words', () {
    expect(
      encodeInstruction(cla, 42),
      encodeTypeB(false, cla, 0, 42),
    );
    expect(encodeCla(42), 0x14000002A);
    expect(encodeHtr(0), 0);
    expect(encodeHpr(0), 0x110000000);
  });

  test('pack_word_is_five_byte_big_endian', () {
    expect(packWord(encodeCla(42)), [0x01, 0x40, 0x00, 0x00, 0x2A]);
    expect(packWord(wordMask), [0x0F, 0xFF, 0xFF, 0xFF, 0xFF]);
    // The reference passes `u64::MAX` (unrepresentable as a Dart
    // int literal); -1 carries the same all-ones bit pattern.
    expect(packWord(-1), [0x0F, 0xFF, 0xFF, 0xFF, 0xFF]);
  });

  test('unpack_word_round_trips_and_rejects_reserved_nibble', () {
    final word = encodeTypeA(5, 0x4567, 6, 0x1234); // 0b101
    expect(unpackWord(Uint8List.fromList(packWord(word))), word);
    try {
      unpackWord(Uint8List.fromList([0x10, 0, 0, 0, 0]));
      fail('expected ReservedNibble');
    } on ReservedNibble catch (e) {
      expect(e, const ReservedNibble(0x10));
    }
  });

  test('unpack_words_validates_length_and_each_word', () {
    final bytes = [
      ...packWord(encodeCla(2)),
      ...htrHaltBytes,
      ...packWord(42),
    ];

    expect(unpackWords(Uint8List.fromList(bytes)), [encodeCla(2), 0, 42]);
    try {
      unpackWords(Uint8List.fromList(bytes.sublist(0, bytes.length - 1)));
      fail('expected InvalidLength');
    } on InvalidLength catch (e) {
      expect(e, const InvalidLength(14));
    }

    bytes[5] = 0x80;
    try {
      unpackWords(Uint8List.fromList(bytes));
      fail('expected ReservedNibble');
    } on ReservedNibble catch (e) {
      expect(e, const ReservedNibble(0x80));
    }
  });

  test('canonical_htr_bytes_are_all_zero', () {
    expect(htrHaltBytes, [0, 0, 0, 0, 0]);
    expect(htrHaltBytes, packWord(encodeHtr(0)));
  });
}
