/// Mirror tests for `coding_adventures_intel8008_encoder`: the
/// reference `intel8008-encoder/tests/test_encoder.rs` suite,
/// ported 1:1.
library;

import 'package:coding_adventures_intel8008_encoder/intel8008_encoder.dart';
import 'package:test/test.dart';

void main() {
  test('opcode_constants_pinned', () {
    expect(hlt, 0x76);
    expect(ret, 0x07);
    expect(mviA, 0x3E);
    expect(jmp, 0x7C);
    expect(cal, 0x7E);
  });

  test('capacity_constants_pinned', () {
    expect(gpRegisterCount, 7);
    expect(mviMax, 255);
  });

  test('encode_mvi_a_canonical_42', () {
    // The bytes the existing intel8008 e2e test pins.
    expect(encodeMviA(42), [0x3E, 0x2A]);
  });

  test('encode_mvi_a_zero', () {
    expect(encodeMviA(0), [0x3E, 0x00]);
  });

  test('encode_mvi_a_max', () {
    expect(encodeMviA(255), [0x3E, 0xFF]);
  });

  test('encode_jmp_simple', () {
    expect(encodeJmp(0x000), [0x7C, 0x00, 0x00]);
    expect(encodeJmp(0x001), [0x7C, 0x01, 0x00]);
    expect(encodeJmp(0x100), [0x7C, 0x00, 0x01]);
    expect(encodeJmp(0x3FFF), [0x7C, 0xFF, 0x3F]);
  });

  test('encode_jmp_masks_high_bits', () {
    // 14-bit address; anything above bit 13 should mask off.
    expect(encodeJmp(0xC000), [0x7C, 0x00, 0x00]);
  });

  test('encode_cal_simple', () {
    expect(encodeCal(0x123), [0x7E, 0x23, 0x01]);
  });

  test('hlt_versus_jmp_versus_cal_distinct', () {
    // Group-01 jump/call/return family-bit hazards documented
    // in iir-to-intel8008's comments.
    expect(hlt, isNot(jmp));
    expect(jmp, isNot(cal));
    expect(jmp & 0x80, 0x00, reason: 'JMP is in group 01');
    expect(cal & 0x80, 0x00, reason: 'CAL is in group 01');
    expect(hlt & 0x80, 0x00, reason: 'HLT is in group 01');
  });
}
