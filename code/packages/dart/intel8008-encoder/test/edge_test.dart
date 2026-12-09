/// Edge tests: address-shape sweeps, masking boundaries, byte
/// ranges, and the u8-boundary adaptation for MVI.
library;

import 'package:coding_adventures_intel8008_encoder/intel8008_encoder.dart';
import 'package:test/test.dart';

void main() {
  test('mvi_immediate_sweep', () {
    for (var n = 0; n < 256; n++) {
      expect(encodeMviA(n), [mviA, n]);
    }
  });

  test('jmp_address_round_trip', () {
    for (var addr = 0; addr < 0x4000; addr++) {
      final bytes = encodeJmp(addr);
      expect(bytes[0], jmp);
      expect(bytes[1] | (bytes[2] << 8), addr);
    }
  });

  test('cal_address_round_trip', () {
    for (var addr = 0; addr < 0x4000; addr += 7) {
      final bytes = encodeCal(addr);
      expect(bytes[0], cal);
      expect(bytes[1] | (bytes[2] << 8), addr);
    }
  });

  test('address_masking_is_mod_14_bits', () {
    expect(encodeJmp(0x4000), encodeJmp(0x0000));
    expect(encodeJmp(0xFFFF), encodeJmp(0x3FFF));
    expect(encodeCal(0x8000), encodeCal(0x0000));
    expect(encodeCal(0x1FFFF), encodeCal(0x3FFF));
  });

  test('high_address_byte_never_sets_top_bits', () {
    for (var addr = 0; addr < 0x10000; addr += 13) {
      expect(encodeJmp(addr)[2] & 0xC0, 0);
      expect(encodeCal(addr)[2] & 0xC0, 0);
    }
  });

  test('all_output_bytes_are_u8', () {
    for (var n = 0; n < 0x10000; n += 11) {
      for (final byte in [...encodeMviA(n), ...encodeJmp(n), ...encodeCal(n)]) {
        expect(byte, greaterThanOrEqualTo(0));
        expect(byte, lessThan(256));
      }
    }
  });

  test('jmp_and_cal_share_address_shape', () {
    for (var addr = 0; addr < 0x4000; addr += 17) {
      final j = encodeJmp(addr);
      final c = encodeCal(addr);
      expect(c.sublist(1), j.sublist(1));
    }
  });

  test('large_dart_ints_mask_to_type_boundaries', () {
    // The reference takes u8/u16, so these inputs are
    // unrepresentable there; the lane masks them onto the type
    // boundaries instead of throwing, keeping encoding total.
    expect(encodeMviA(0x1FF), encodeMviA(0xFF));
    expect(encodeJmp(0x1C000), encodeJmp(0x0000));
    expect(encodeCal(0x13FFF), encodeCal(0x3FFF));
  });

  test('doc_comment_example', () {
    // The quick-start example from the crate docs.
    expect(encodeMviA(42), [0x3E, 0x2A]);
    expect(hlt, 0x76);
    expect(ret, 0x07);
  });
}
