/// Edge tests: value semantics, exact ceiling bounds, seed
/// validation, counter-block boundaries, and failure atomicity.
library;

import 'dart:typed_data';

import 'package:coding_adventures_rsa_pss_mgf1_sha512/rsa_pss_mgf1_sha512.dart';
import 'package:test/test.dart';

final Uint8List seed = Uint8List.fromList([for (var i = 0; i < 64; i++) i]);

void main() {
  test('kind_value_semantics', () {
    expect(const ZeroMaximumMaskBytes(), const ZeroMaximumMaskBytes());
    expect(const MaximumMaskTooLong(), const MaximumMaskTooLong());
    expect(const MaskTooLongForPolicy(), const MaskTooLongForPolicy());
    expect(const ZeroMaximumMaskBytes(), isNot(const MaximumMaskTooLong()));
    expect(const ZeroMaximumMaskBytes().hashCode,
        const ZeroMaximumMaskBytes().hashCode);
    expect(const MaximumMaskTooLong().hashCode,
        const MaximumMaskTooLong().hashCode);
    expect(const MaskTooLongForPolicy().hashCode,
        const MaskTooLongForPolicy().hashCode);
  });

  test('error_value_semantics', () {
    expect(const Mgf1Sha512LimitsError(ZeroMaximumMaskBytes()),
        const Mgf1Sha512LimitsError(ZeroMaximumMaskBytes()));
    expect(const Mgf1Sha512LimitsError(ZeroMaximumMaskBytes()).hashCode,
        const Mgf1Sha512LimitsError(ZeroMaximumMaskBytes()).hashCode);
    expect(const Mgf1Sha512LimitsError(ZeroMaximumMaskBytes()),
        isNot(const Mgf1Sha512LimitsError(MaximumMaskTooLong())));
    expect(const Mgf1Sha512Error(MaskTooLongForPolicy()),
        const Mgf1Sha512Error(MaskTooLongForPolicy()));
    expect(const Mgf1Sha512Error(MaskTooLongForPolicy()).hashCode,
        const Mgf1Sha512Error(MaskTooLongForPolicy()).hashCode);
    expect(
        const Mgf1Sha512LimitsError(ZeroMaximumMaskBytes()), isNot('an error'));
  });

  test('limits_value_semantics', () {
    expect(Mgf1Sha512Limits(64), Mgf1Sha512Limits(64));
    expect(Mgf1Sha512Limits(64).hashCode, Mgf1Sha512Limits(64).hashCode);
    expect(Mgf1Sha512Limits(64), isNot(Mgf1Sha512Limits(65)));
    expect(Mgf1Sha512Limits(64), isNot('limits'));
  });

  test('limits_rendering_is_byte_exact', () {
    expect(Mgf1Sha512Limits(64).toString(),
        'Mgf1Sha512Limits { maximum_mask_bytes: 64 }');
  });

  test('ceiling_bounds', () {
    // Exactly at the RFC domain edge: accepted.
    expect(Mgf1Sha512Limits(maximumMgf1MaskLength).maximumMaskBytes,
        maximumMgf1MaskLength);
    // One past: rejected.
    try {
      Mgf1Sha512Limits(maximumMgf1MaskLength + 1);
      fail('expected MaximumMaskTooLong');
    } on Mgf1Sha512LimitsError catch (e) {
      expect(e.kind, const MaximumMaskTooLong());
      expect(e.toString(), 'SHA-512 MGF1 limits error MaximumMaskTooLong');
    }
    // Negative: outside the usize domain entirely.
    expect(() => Mgf1Sha512Limits(-1), throwsA(isArgumentError));
  });

  test('seed_must_be_exactly_64_bytes', () {
    // The reference's `[u8; 64]` type guarantees this statically;
    // the lane checks it, since Dart slices carry no length.
    final limits = Mgf1Sha512Limits(64);
    for (final bad in [63, 65, 0, 128]) {
      expect(
          () => generateMgf1Sha512Mask(Uint8List(bad), Uint8List(64), limits),
          throwsA(isArgumentError));
    }
  });

  test('output_at_exactly_the_ceiling_succeeds', () {
    final limits = Mgf1Sha512Limits(65);
    final output = Uint8List(65);
    generateMgf1Sha512Mask(seed, output, limits);
    expect(output.length, 65);
  });

  test('block_boundary_lengths', () {
    final limits = Mgf1Sha512Limits(256);
    for (final length in [63, 64, 65, 127, 128, 129, 192, 256]) {
      final output = Uint8List(length);
      generateMgf1Sha512Mask(seed, output, limits);
      // Prefix-consistency across the boundary sweep.
      final longer = Uint8List(256);
      generateMgf1Sha512Mask(seed, longer, limits);
      expect(output, longer.sublist(0, length));
    }
  });

  test('different_seeds_differ', () {
    final limits = Mgf1Sha512Limits(64);
    final other = Uint8List.fromList([for (var i = 0; i < 64; i++) 63 - i]);
    final a = Uint8List(64);
    final b = Uint8List(64);
    generateMgf1Sha512Mask(seed, a, limits);
    generateMgf1Sha512Mask(other, b, limits);
    expect(a, isNot(b));
  });

  test('all_zero_seed_vector', () {
    // A second pinned vector, evaluated against the reference
    // crate (two full blocks).
    final limits = Mgf1Sha512Limits(128);
    final output = Uint8List(128);
    generateMgf1Sha512Mask(Uint8List(64), output, limits);
    expect(output, [
      0x03,
      0x8e,
      0xbc,
      0xc2,
      0xb6,
      0x0d,
      0x7b,
      0xef,
      0xe5,
      0x06,
      0x17,
      0x2b,
      0x84,
      0x1f,
      0xe2,
      0x25,
      0xd7,
      0x18,
      0x49,
      0xaf,
      0x86,
      0xf4,
      0x08,
      0xea,
      0xeb,
      0xb3,
      0xb9,
      0xd7,
      0xc0,
      0x3d,
      0x6c,
      0xf0,
      0xc6,
      0xcc,
      0x30,
      0x20,
      0x3e,
      0x7b,
      0xb7,
      0xb3,
      0x9b,
      0xe6,
      0xd5,
      0xd0,
      0xe6,
      0x61,
      0x36,
      0x89,
      0x34,
      0x9c,
      0x24,
      0x5b,
      0x71,
      0xc5,
      0xf1,
      0x6f,
      0xf8,
      0x08,
      0x3d,
      0xbe,
      0x2e,
      0xbf,
      0x68,
      0x0d,
      0x3b,
      0xff,
      0x47,
      0xc0,
      0xd3,
      0x8d,
      0x90,
      0x9c,
      0xd2,
      0xe8,
      0xab,
      0xb8,
      0xd4,
      0xbb,
      0x27,
      0xbf,
      0xdf,
      0x4d,
      0x8f,
      0x63,
      0x7c,
      0xab,
      0x86,
      0x82,
      0xcb,
      0xd4,
      0x6e,
      0x62,
      0xfc,
      0x08,
      0x13,
      0x6e,
      0x54,
      0x82,
      0x4e,
      0x09,
      0x28,
      0x02,
      0xe4,
      0x6e,
      0x08,
      0xe8,
      0xc6,
      0x8e,
      0x01,
      0x8d,
      0x93,
      0x58,
      0x67,
      0x78,
      0x55,
      0xc3,
      0x4f,
      0x11,
      0x72,
      0x77,
      0x67,
      0xef,
      0xa7,
      0xea,
      0x4e,
      0xd0,
      0x8c,
      0xb0,
    ]);
  });

  test('policy_failure_is_atomic_at_any_overrun', () {
    final limits = Mgf1Sha512Limits(64);
    for (final length in [65, 128, 1000]) {
      final output = Uint8List.fromList(List.filled(length, 0xa5));
      expect(() => generateMgf1Sha512Mask(seed, output, limits),
          throwsA(const Mgf1Sha512Error(MaskTooLongForPolicy())));
      expect(output, List.filled(length, 0xa5));
    }
  });
}
