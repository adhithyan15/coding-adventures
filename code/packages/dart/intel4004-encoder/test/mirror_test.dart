/// Mirror tests for `coding_adventures_intel4004_encoder`: the
/// reference `intel4004-encoder/tests/test_encoder.rs` suite plus
/// the crate's unit test, ported 1:1.
library;

import 'package:coding_adventures_intel4004_encoder/intel4004_encoder.dart';
import 'package:test/test.dart';

void main() {
  test('opcode_high_nibbles_pinned', () {
    expect(ldmOpcode, 0xD0);
    expect(ldOpcode, 0xA0);
    expect(xchOpcode, 0xB0);
    expect(junOpcode, 0x40);
  });

  test('halt_loop_pinned', () {
    expect(haltLoop, [0x40, 0x00]);
  });

  test('capacity_constants_pinned', () {
    expect(gpRegisterCount, 16);
    expect(ldmMax, 15);
    expect(ldmMinSigned, -8);
  });

  test('encode_ldm_zero_keeps_opcode_visible', () {
    expect(encodeLdm(0), 0xD0);
  });

  test('encode_ldm_small_values', () {
    expect(encodeLdm(5), 0xD5);
    expect(encodeLdm(7), 0xD7);
  });

  test('encode_ldm_max_4bit', () {
    expect(encodeLdm(15), 0xDF);
  });

  test('encode_ldm_masks_overflow', () {
    // Anything above 4 bits gets masked.
    expect(encodeLdm(0xFF), 0xDF);
    expect(encodeLdm(0x10), 0xD0);
  });

  test('encode_ld_and_xch', () {
    expect(encodeLd(0), 0xA0);
    expect(encodeLd(7), 0xA7);
    expect(encodeLd(15), 0xAF);
    expect(encodeXch(0), 0xB0);
    expect(encodeXch(15), 0xBF);
    // Mask high bits.
    expect(encodeLd(0xFF), 0xAF);
    expect(encodeXch(0xFF), 0xBF);
  });

  test('encode_jun_addresses', () {
    expect(encodeJun(0x000), [0x40, 0x00]);
    expect(encodeJun(0x001), [0x40, 0x01]);
    expect(encodeJun(0x0FF), [0x40, 0xFF]);
    expect(encodeJun(0x100), [0x41, 0x00]);
    expect(encodeJun(0xFFF), [0x4F, 0xFF]);
    // Mask bits 12+.
    expect(encodeJun(0xF000), [0x40, 0x00]);
  });

  test('jun_round_trips_via_halt_loop', () {
    expect(encodeJun(0), haltLoop);
  });

  test('encodes_ram_address_and_data_instructions', () {
    // The crate's unit test, mirrored behaviorally.
    expect(encodeFim(0, 0x3f), [0x20, 0x3f]);
    expect(encodeFim(7, 0xff), [0x2e, 0xff]);
    expect(encodeSrc(0), 0x21);
    expect(encodeSrc(7), 0x2f);
    expect(encodeWrm(), 0xe0);
    expect(encodeRdm(), 0xe9);
    expect(encodeWrStatus(0), 0xe4);
    expect(encodeWrStatus(3), 0xe7);
    expect(encodeRdStatus(0), 0xec);
    expect(encodeRdStatus(3), 0xef);
    expect(encodeDcl(), 0xfd);
  });
}
