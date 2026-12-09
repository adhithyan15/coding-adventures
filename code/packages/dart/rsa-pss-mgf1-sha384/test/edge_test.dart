/// Edge tests: value semantics, exact ceiling bounds, seed
/// validation, counter-block boundaries, and failure atomicity.
library;

import 'dart:typed_data';

import 'package:coding_adventures_rsa_pss_mgf1_sha384/rsa_pss_mgf1_sha384.dart';
import 'package:test/test.dart';

final Uint8List seed = Uint8List.fromList([for (var i = 0; i < 48; i++) i]);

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
    expect(const Mgf1Sha384LimitsError(ZeroMaximumMaskBytes()),
        const Mgf1Sha384LimitsError(ZeroMaximumMaskBytes()));
    expect(const Mgf1Sha384LimitsError(ZeroMaximumMaskBytes()).hashCode,
        const Mgf1Sha384LimitsError(ZeroMaximumMaskBytes()).hashCode);
    expect(const Mgf1Sha384LimitsError(ZeroMaximumMaskBytes()),
        isNot(const Mgf1Sha384LimitsError(MaximumMaskTooLong())));
    expect(const Mgf1Sha384Error(MaskTooLongForPolicy()),
        const Mgf1Sha384Error(MaskTooLongForPolicy()));
    expect(const Mgf1Sha384Error(MaskTooLongForPolicy()).hashCode,
        const Mgf1Sha384Error(MaskTooLongForPolicy()).hashCode);
    expect(
        const Mgf1Sha384LimitsError(ZeroMaximumMaskBytes()), isNot('an error'));
  });

  test('limits_value_semantics', () {
    expect(Mgf1Sha384Limits(48), Mgf1Sha384Limits(48));
    expect(Mgf1Sha384Limits(48).hashCode, Mgf1Sha384Limits(48).hashCode);
    expect(Mgf1Sha384Limits(48), isNot(Mgf1Sha384Limits(49)));
    expect(Mgf1Sha384Limits(48), isNot('limits'));
  });

  test('limits_rendering_is_byte_exact', () {
    expect(Mgf1Sha384Limits(48).toString(),
        'Mgf1Sha384Limits { maximum_mask_bytes: 48 }');
  });

  test('ceiling_bounds', () {
    // Exactly at the RFC domain edge: accepted.
    expect(Mgf1Sha384Limits(maximumMgf1MaskLength).maximumMaskBytes,
        maximumMgf1MaskLength);
    // One past: rejected.
    try {
      Mgf1Sha384Limits(maximumMgf1MaskLength + 1);
      fail('expected MaximumMaskTooLong');
    } on Mgf1Sha384LimitsError catch (e) {
      expect(e.kind, const MaximumMaskTooLong());
      expect(e.toString(), 'SHA-384 MGF1 limits error MaximumMaskTooLong');
    }
    // Negative: outside the usize domain entirely.
    expect(() => Mgf1Sha384Limits(-1), throwsA(isArgumentError));
  });

  test('seed_must_be_exactly_48_bytes', () {
    // The reference's `[u8; 48]` type guarantees this statically;
    // the lane checks it, since Dart slices carry no length.
    final limits = Mgf1Sha384Limits(48);
    for (final bad in [47, 49, 0, 96]) {
      expect(
          () => generateMgf1Sha384Mask(Uint8List(bad), Uint8List(48), limits),
          throwsA(isArgumentError));
    }
  });

  test('output_at_exactly_the_ceiling_succeeds', () {
    final limits = Mgf1Sha384Limits(49);
    final output = Uint8List(49);
    generateMgf1Sha384Mask(seed, output, limits);
    // Two blocks: one full, one single byte.
    expect(output.length, 49);
  });

  test('block_boundary_lengths', () {
    final limits = Mgf1Sha384Limits(200);
    for (final length in [47, 48, 49, 95, 96, 97, 144, 192]) {
      final output = Uint8List(length);
      generateMgf1Sha384Mask(seed, output, limits);
      // Prefix-consistency across the boundary sweep.
      final longer = Uint8List(192);
      generateMgf1Sha384Mask(seed, longer, limits);
      expect(output, longer.sublist(0, length));
    }
  });

  test('different_seeds_differ', () {
    final limits = Mgf1Sha384Limits(48);
    final other = Uint8List.fromList([for (var i = 0; i < 48; i++) 47 - i]);
    final a = Uint8List(48);
    final b = Uint8List(48);
    generateMgf1Sha384Mask(seed, a, limits);
    generateMgf1Sha384Mask(other, b, limits);
    expect(a, isNot(b));
  });

  test('all_zero_seed_vector', () {
    // A second pinned vector, evaluated against the reference
    // crate (two full blocks).
    final limits = Mgf1Sha384Limits(96);
    final output = Uint8List(96);
    generateMgf1Sha384Mask(Uint8List(48), output, limits);
    expect(output, [
      0x1a,
      0xe0,
      0x93,
      0xc2,
      0xc1,
      0x3b,
      0xbe,
      0xea,
      0x8a,
      0xbe,
      0x39,
      0xe0,
      0xfc,
      0x3a,
      0x03,
      0x40,
      0xbd,
      0xaf,
      0x0a,
      0x0b,
      0x55,
      0xf0,
      0x93,
      0x61,
      0x66,
      0xfd,
      0x32,
      0x5b,
      0x2d,
      0x4c,
      0xbf,
      0x7a,
      0x95,
      0x25,
      0xf9,
      0x3a,
      0x92,
      0x60,
      0x38,
      0xf7,
      0x0a,
      0x1a,
      0xc5,
      0x7d,
      0x32,
      0x86,
      0xff,
      0xab,
      0x4f,
      0xdc,
      0x11,
      0xa9,
      0xfd,
      0x4a,
      0xd4,
      0x16,
      0xfb,
      0x73,
      0xd8,
      0xcd,
      0x59,
      0xff,
      0x1b,
      0x4f,
      0x53,
      0x45,
      0x70,
      0xbb,
      0x40,
      0x83,
      0x84,
      0xf2,
      0x6b,
      0x16,
      0x34,
      0x6c,
      0xa1,
      0x58,
      0x18,
      0x35,
      0x5b,
      0xed,
      0x9e,
      0x64,
      0xd9,
      0x57,
      0x71,
      0x66,
      0xf5,
      0x79,
      0xfb,
      0xe7,
      0x7d,
      0x9f,
      0xc2,
      0x03,
    ]);
  });

  test('policy_failure_is_atomic_at_any_overrun', () {
    final limits = Mgf1Sha384Limits(48);
    for (final length in [49, 96, 1000]) {
      final output = Uint8List.fromList(List.filled(length, 0xa5));
      expect(() => generateMgf1Sha384Mask(seed, output, limits),
          throwsA(const Mgf1Sha384Error(MaskTooLongForPolicy())));
      expect(output, List.filled(length, 0xa5));
    }
  });
}
