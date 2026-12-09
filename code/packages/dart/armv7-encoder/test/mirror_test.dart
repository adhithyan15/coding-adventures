/// Mirror tests for `coding_adventures_armv7_encoder`: the
/// reference `armv7-encoder/tests/test_encoder.rs` suite, ported 1:1.
library;

import 'package:coding_adventures_armv7_encoder/armv7_encoder.dart';
import 'package:test/test.dart';

void main() {
  test('canonical_word_constants_pinned', () {
    expect(bxLr, 0xE12FFF1E);
    expect(bkpt, 0xE12FFF7F);
    expect(movImmR0Base, 0xE3A00000);
    expect(movRegBase, 0xE1A00000);
  });

  test('capacity_constants_pinned', () {
    expect(gpRegisterCount, 12);
    expect(movImmMax, 255);
  });

  test('encode_mov_imm_zero', () {
    expect(encodeMovImm(0, 0), 0xE3A00000);
  });

  test('encode_mov_imm_canonical_42', () {
    // The bytes the existing armv7 e2e test pins.
    expect(encodeMovImm(0, 42), 0xE3A0002A);
  });

  test('encode_mov_imm_max_imm_max_reg', () {
    expect(encodeMovImm(15, 255), 0xE3A0F0FF);
  });

  test('encode_mov_imm_masks_register', () {
    // Anything above 4 bits gets masked.
    expect(encodeMovImm(0xFF, 0), 0xE3A0F000);
  });

  test('encode_mov_reg_simple', () {
    expect(encodeMovReg(0, 0), 0xE1A00000);
    expect(encodeMovReg(1, 0), 0xE1A01000);
    expect(encodeMovReg(0, 1), 0xE1A00001);
    expect(encodeMovReg(15, 15), 0xE1A0F00F);
  });

  test('bx_lr_versus_bkpt_distinct', () {
    // These two share the `12F_FF` family bits but encode very
    // different operations. The diff is in the low byte.
    expect(bxLr & 0xFFFFFF00, bkpt & 0xFFFFFF00);
    expect(bxLr & 0xFF, isNot(bkpt & 0xFF));
  });
}
