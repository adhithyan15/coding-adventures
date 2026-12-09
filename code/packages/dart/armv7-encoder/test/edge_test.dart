/// Edge tests: masking boundaries, field isolation, and the
/// u8-boundary adaptation for out-of-range Dart ints.
library;

import 'package:coding_adventures_armv7_encoder/armv7_encoder.dart';
import 'package:test/test.dart';

void main() {
  test('register_field_sweep', () {
    for (var rd = 0; rd < 16; rd++) {
      expect(encodeMovImm(rd, 0), movImmR0Base | (rd << 12));
      expect(encodeMovReg(rd, 0), movRegBase | (rd << 12));
    }
  });

  test('source_field_sweep', () {
    for (var rm = 0; rm < 16; rm++) {
      expect(encodeMovReg(0, rm), movRegBase | rm);
    }
  });

  test('immediate_field_sweep', () {
    for (var imm = 0; imm < 256; imm++) {
      expect(encodeMovImm(0, imm), movImmR0Base | imm);
    }
  });

  test('fields_do_not_interfere', () {
    // Every (rd, rm) pair round-trips through its field.
    for (var rd = 0; rd < 16; rd++) {
      for (var rm = 0; rm < 16; rm++) {
        final word = encodeMovReg(rd, rm);
        expect((word >> 12) & 0xF, rd);
        expect(word & 0xF, rm);
        expect(word & 0xFFFF0FF0, movRegBase & 0xFFFF0FF0);
      }
    }
  });

  test('outputs_stay_in_u32', () {
    for (var rd = 0; rd < 256; rd++) {
      for (var imm = 0; imm < 256; imm += 17) {
        final word = encodeMovImm(rd, imm);
        expect(word, greaterThanOrEqualTo(0));
        expect(word, lessThan(0x100000000));
      }
    }
  });

  test('masking_is_mod_16_on_registers', () {
    expect(encodeMovImm(16, 7), encodeMovImm(0, 7));
    expect(encodeMovImm(31, 7), encodeMovImm(15, 7));
    expect(encodeMovReg(16, 17), encodeMovReg(0, 1));
    expect(encodeMovReg(255, 255), encodeMovReg(15, 15));
  });

  test('large_dart_ints_mask_to_u8_boundary', () {
    // The reference takes u8, so these inputs are unrepresentable
    // there; the lane masks them onto the u8 boundary instead of
    // throwing, keeping the function total.
    expect(encodeMovImm(0, 0x1FF), encodeMovImm(0, 0xFF));
    expect(encodeMovImm(0x1F0, 0), encodeMovImm(0, 0));
    expect(encodeMovReg(0x110, 0x101), encodeMovReg(0, 1));
  });

  test('negative_ints_mask_like_bit_patterns', () {
    // Dart ints are infinite-precision two's complement for `&`,
    // so -1 masks to all low bits set.
    expect(encodeMovImm(-1, -1), encodeMovImm(15, 255));
    expect(encodeMovReg(-1, -2), encodeMovReg(15, 14));
  });

  test('doc_comment_example', () {
    // The quick-start example from the crate docs.
    expect(encodeMovImm(0, 42), 0xE3A0002A);
    expect(bxLr, 0xE12FFF1E);
  });
}
