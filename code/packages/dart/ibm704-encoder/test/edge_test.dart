/// Edge tests: exact diagnostics, value semantics, masking
/// boundaries, pack/unpack corners, and the negative-input
/// adaptations.
library;

import 'dart:typed_data';

import 'package:coding_adventures_ibm704_encoder/ibm704_encoder.dart';
import 'package:test/test.dart';

void main() {
  test('error_message_text', () {
    expect(const InvalidTypeAPrefix(0).toString(),
        'IBM 704 Type A prefix must fit in three bits and have its low two bits non-zero, got 0b000');
    expect(const InvalidTypeAPrefix(4).toString(),
        'IBM 704 Type A prefix must fit in three bits and have its low two bits non-zero, got 0b100');
    expect(const InvalidTypeAPrefix(8).toString(),
        'IBM 704 Type A prefix must fit in three bits and have its low two bits non-zero, got 0b1000');
    expect(const InvalidTypeAPrefix(255).toString(),
        'IBM 704 Type A prefix must fit in three bits and have its low two bits non-zero, got 0b11111111');
    expect(const InvalidLength(14).toString(),
        'IBM 704 byte stream length must be a multiple of 5, got 14');
    expect(const ReservedNibble(0x80).toString(),
        'IBM 704 word has non-zero reserved high nibble in first byte 0x80');
    expect(const ReservedNibble(0x0F).toString(),
        'IBM 704 word has non-zero reserved high nibble in first byte 0x0F');
  });

  test('error_value_semantics', () {
    expect(const InvalidTypeAPrefix(4), const InvalidTypeAPrefix(4));
    expect(const InvalidTypeAPrefix(4).hashCode,
        const InvalidTypeAPrefix(4).hashCode);
    expect(const InvalidTypeAPrefix(4), isNot(const InvalidTypeAPrefix(8)));
    expect(const InvalidLength(14), const InvalidLength(14));
    expect(const InvalidLength(14).hashCode, const InvalidLength(14).hashCode);
    expect(const InvalidLength(14), isNot(const InvalidLength(15)));
    expect(const ReservedNibble(0x80), const ReservedNibble(0x80));
    expect(const ReservedNibble(0x80).hashCode,
        const ReservedNibble(0x80).hashCode);
    expect(const ReservedNibble(0x80), isNot(const ReservedNibble(0x10)));
    expect(const InvalidLength(14), isNot('an error'));
  });

  test('type_a_prefix_sweep', () {
    // Valid prefixes: 1, 2, 3, 5, 6, 7 (low two bits non-zero).
    for (final prefix in [1, 2, 3, 5, 6, 7]) {
      final word = encodeTypeA(prefix, 0, 0, 0);
      expect((word >> 33) & 0x7, prefix);
    }
    for (final prefix in [0, 4]) {
      expect(() => encodeTypeA(prefix, 0, 0, 0),
          throwsA(InvalidTypeAPrefix(prefix)));
    }
  });

  test('negative_prefix_is_a_contract_violation', () {
    // Unrepresentable as `u8`; the error message renders the
    // rejected byte in binary, which has no defined spelling for
    // negatives, so this is an ArgumentError instead.
    expect(() => encodeTypeA(-1, 0, 0, 0), throwsA(isArgumentError));
  });

  test('type_b_field_sweeps', () {
    for (var opcode = 0; opcode < 512; opcode += 17) {
      final word = encodeTypeB(false, opcode, 0, 0);
      expect((word >> opcodeShift) & opcodeMask, opcode);
    }
    for (var tag = 0; tag < 8; tag++) {
      expect((encodeTypeB(false, 0, tag, 0) >> tagShift) & tagMask, tag);
    }
    for (var address = 0; address < 0x8000; address += 997) {
      expect(encodeTypeB(false, 0, 0, address) & addrMask, address);
    }
  });

  test('negative_operands_mask_like_bit_patterns', () {
    // Dart `&` on negatives is two's-complement infinite, so -1
    // masks to all low bits set — matching `(x as uN) & mask`
    // wrapping on the reference side.
    expect(
        encodeTypeB(false, -1, -1, -1), encodeTypeB(false, 0x1FF, 0x7, 0x7FFF));
    expect(encodeTypeA(7, -1, -1, -1), encodeTypeA(7, 0x7FFF, 0x7, 0x7FFF));
  });

  test('pack_word_masks_wide_and_negative_words', () {
    expect(packWord(wordMask + 1), [0, 0, 0, 0, 0]);
    expect(packWord(-2), packWord(wordMask - 1));
    expect(packWord(signBit), [0x08, 0, 0, 0, 0]);
  });

  test('unpack_word_rejects_wrong_lengths', () {
    // The reference's `[u8; 5]` type guarantees the length
    // statically; the lane checks it, since Dart slices carry no
    // length.
    for (final bad in [0, 4, 6, 10]) {
      expect(() => unpackWord(Uint8List(bad)), throwsA(isArgumentError));
    }
  });

  test('unpack_words_short_circuits_on_first_failure', () {
    // Two bad words: the first one's error wins.
    final program = Uint8List.fromList([
      0x80, 0, 0, 0, 0, //
      0x90, 0, 0, 0, 0, //
    ]);
    try {
      unpackWords(program);
      fail('expected ReservedNibble');
    } on ReservedNibble catch (e) {
      expect(e, const ReservedNibble(0x80));
    }
  });

  test('empty_program_unpacks_to_empty', () {
    expect(unpackWords(Uint8List(0)), isEmpty);
  });

  test('doc_comment_examples', () {
    // The quick-start examples from the crate docs.
    expect(packWord(encodeCla(2)), [0x01, 0x40, 0, 0, 2]);
    expect(packWord(encodeHtr(0)), [0, 0, 0, 0, 0]);
  });
}
