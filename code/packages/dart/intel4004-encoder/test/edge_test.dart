/// Edge tests: opcode pins, field sweeps, masking boundaries,
/// and the u8-boundary adaptation for FIM data.
library;

import 'package:coding_adventures_intel4004_encoder/intel4004_encoder.dart';
import 'package:test/test.dart';

void main() {
  test('ram_opcode_constants_pinned', () {
    expect(fimOpcode, 0x20);
    expect(wrmOpcode, 0xE0);
    expect(rdmOpcode, 0xE9);
    expect(wrStatusOpcode, 0xE4);
    expect(rdStatusOpcode, 0xEC);
    expect(dclOpcode, 0xFD);
  });

  test('nibble_field_sweep', () {
    for (var n = 0; n < 16; n++) {
      expect(encodeLdm(n), 0xD0 | n);
      expect(encodeLd(n), 0xA0 | n);
      expect(encodeXch(n), 0xB0 | n);
    }
  });

  test('masking_is_mod_16_on_nibbles', () {
    expect(encodeLdm(16), encodeLdm(0));
    expect(encodeLd(31), encodeLd(15));
    expect(encodeXch(256), encodeXch(0));
    expect(encodeXch(0x1FF), encodeXch(15));
  });

  test('jun_address_round_trip', () {
    for (var addr = 0; addr < 0x1000; addr++) {
      final bytes = encodeJun(addr);
      expect(bytes[0] & 0xF0, junOpcode);
      expect(((bytes[0] & 0x0F) << 8) | bytes[1], addr);
    }
  });

  test('jun_masking_is_mod_12_bits', () {
    expect(encodeJun(0x1000), encodeJun(0x000));
    expect(encodeJun(0xFFFF), encodeJun(0x0FFF));
    expect(encodeJun(0x12345), encodeJun(0x345));
  });

  test('fim_pair_sweep', () {
    for (var pair = 0; pair < 8; pair++) {
      expect(encodeFim(pair, 0), [0x20 | (pair << 1), 0]);
      expect(encodeSrc(pair), 0x21 | (pair << 1));
    }
  });

  test('fim_pair_masking_is_mod_8', () {
    expect(encodeFim(8, 0xAA), encodeFim(0, 0xAA));
    expect(encodeFim(15, 0), encodeFim(7, 0));
    expect(encodeSrc(8), encodeSrc(0));
    expect(encodeSrc(255), encodeSrc(7));
  });

  test('fim_data_byte_sweep', () {
    for (var data = 0; data < 256; data++) {
      expect(encodeFim(0, data), [0x20, data]);
    }
  });

  test('large_data_masks_to_u8_boundary', () {
    // The reference takes u8, so these inputs are unrepresentable
    // there; the lane masks them onto the u8 boundary instead of
    // throwing, keeping the function total.
    expect(encodeFim(0, 0x1FF), encodeFim(0, 0xFF));
    expect(encodeFim(3, 0x100), encodeFim(3, 0x00));
  });

  test('status_index_sweep', () {
    for (var index = 0; index < 4; index++) {
      expect(encodeWrStatus(index), 0xE4 | index);
      expect(encodeRdStatus(index), 0xEC | index);
    }
  });

  test('status_index_masking_is_mod_4', () {
    expect(encodeWrStatus(4), encodeWrStatus(0));
    expect(encodeWrStatus(255), encodeWrStatus(3));
    expect(encodeRdStatus(5), encodeRdStatus(1));
    expect(encodeRdStatus(256), encodeRdStatus(0));
  });

  test('fixed_opcodes_are_constant', () {
    expect(encodeWrm(), wrmOpcode);
    expect(encodeRdm(), rdmOpcode);
    expect(encodeDcl(), dclOpcode);
  });

  test('all_outputs_are_u8_bytes', () {
    for (var n = 0; n < 512; n++) {
      for (final byte in [
        encodeLdm(n),
        encodeLd(n),
        encodeXch(n),
        encodeSrc(n),
        encodeWrStatus(n),
        encodeRdStatus(n),
        ...encodeJun(n),
        ...encodeFim(n, n),
      ]) {
        expect(byte, greaterThanOrEqualTo(0));
        expect(byte, lessThan(256));
      }
    }
  });

  test('doc_comment_examples', () {
    // The quick-start examples from the crate docs.
    expect(encodeLdm(5), 0xD5);
    expect(encodeXch(3), 0xB3);
    expect(haltLoop, [0x40, 0x00]);
  });
}
