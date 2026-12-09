/// Edge tests: value semantics, exact ceiling bounds, seed
/// validation, counter-block boundaries, and failure atomicity.
library;

import 'dart:typed_data';

import 'package:coding_adventures_rsa_pss_mgf1_sha256/rsa_pss_mgf1_sha256.dart';
import 'package:test/test.dart';

final Uint8List seed = Uint8List.fromList([for (var i = 0; i < 32; i++) i]);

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
    expect(const Mgf1Sha256LimitsError(ZeroMaximumMaskBytes()),
        const Mgf1Sha256LimitsError(ZeroMaximumMaskBytes()));
    expect(const Mgf1Sha256LimitsError(ZeroMaximumMaskBytes()).hashCode,
        const Mgf1Sha256LimitsError(ZeroMaximumMaskBytes()).hashCode);
    expect(const Mgf1Sha256LimitsError(ZeroMaximumMaskBytes()),
        isNot(const Mgf1Sha256LimitsError(MaximumMaskTooLong())));
    expect(const Mgf1Sha256Error(MaskTooLongForPolicy()),
        const Mgf1Sha256Error(MaskTooLongForPolicy()));
    expect(const Mgf1Sha256Error(MaskTooLongForPolicy()).hashCode,
        const Mgf1Sha256Error(MaskTooLongForPolicy()).hashCode);
    expect(
        const Mgf1Sha256LimitsError(ZeroMaximumMaskBytes()), isNot('an error'));
  });

  test('limits_value_semantics', () {
    expect(Mgf1Sha256Limits(32), Mgf1Sha256Limits(32));
    expect(Mgf1Sha256Limits(32).hashCode, Mgf1Sha256Limits(32).hashCode);
    expect(Mgf1Sha256Limits(32), isNot(Mgf1Sha256Limits(33)));
    expect(Mgf1Sha256Limits(32), isNot('limits'));
  });

  test('limits_rendering_is_byte_exact', () {
    expect(Mgf1Sha256Limits(32).toString(),
        'Mgf1Sha256Limits { maximum_mask_bytes: 32 }');
  });

  test('ceiling_bounds', () {
    // Exactly at the RFC domain edge: accepted.
    expect(Mgf1Sha256Limits(maximumMgf1MaskLength).maximumMaskBytes,
        maximumMgf1MaskLength);
    // One past: rejected.
    try {
      Mgf1Sha256Limits(maximumMgf1MaskLength + 1);
      fail('expected MaximumMaskTooLong');
    } on Mgf1Sha256LimitsError catch (e) {
      expect(e.kind, const MaximumMaskTooLong());
      expect(e.toString(), 'SHA-256 MGF1 limits error MaximumMaskTooLong');
    }
    // Negative: outside the usize domain entirely.
    expect(() => Mgf1Sha256Limits(-1), throwsA(isArgumentError));
  });

  test('seed_must_be_exactly_32_bytes', () {
    // The reference's `[u8; 32]` type guarantees this statically;
    // the lane checks it, since Dart slices carry no length.
    final limits = Mgf1Sha256Limits(32);
    for (final bad in [31, 33, 0, 64]) {
      expect(
          () => generateMgf1Sha256Mask(Uint8List(bad), Uint8List(32), limits),
          throwsA(isArgumentError));
    }
  });

  test('output_at_exactly_the_ceiling_succeeds', () {
    final limits = Mgf1Sha256Limits(33);
    final output = Uint8List(33);
    generateMgf1Sha256Mask(seed, output, limits);
    expect(output.length, 33);
  });

  test('block_boundary_lengths', () {
    final limits = Mgf1Sha256Limits(128);
    for (final length in [31, 32, 33, 63, 64, 65, 96, 128]) {
      final output = Uint8List(length);
      generateMgf1Sha256Mask(seed, output, limits);
      // Prefix-consistency across the boundary sweep.
      final longer = Uint8List(128);
      generateMgf1Sha256Mask(seed, longer, limits);
      expect(output, longer.sublist(0, length));
    }
  });

  test('different_seeds_differ', () {
    final limits = Mgf1Sha256Limits(32);
    final other = Uint8List.fromList([for (var i = 0; i < 32; i++) 31 - i]);
    final a = Uint8List(32);
    final b = Uint8List(32);
    generateMgf1Sha256Mask(seed, a, limits);
    generateMgf1Sha256Mask(other, b, limits);
    expect(a, isNot(b));
  });

  test('all_zero_seed_vector', () {
    // A second pinned vector, evaluated against the reference
    // crate (two full blocks).
    final limits = Mgf1Sha256Limits(64);
    final output = Uint8List(64);
    generateMgf1Sha256Mask(Uint8List(32), output, limits);
    expect(output, [
      0x6d,
      0xb6,
      0x5f,
      0xd5,
      0x9f,
      0xd3,
      0x56,
      0xf6,
      0x72,
      0x91,
      0x40,
      0x57,
      0x1b,
      0x5b,
      0xcd,
      0x6b,
      0xb3,
      0xb8,
      0x34,
      0x92,
      0xa1,
      0x6e,
      0x1b,
      0xf0,
      0xa3,
      0x88,
      0x44,
      0x42,
      0xfc,
      0x3c,
      0x8a,
      0x0e,
      0x21,
      0x58,
      0xa8,
      0x90,
      0x6d,
      0x5e,
      0x2c,
      0x2b,
      0xe0,
      0x01,
      0xba,
      0xc9,
      0x43,
      0xab,
      0x9c,
      0xab,
      0x40,
      0x63,
      0x53,
      0x6e,
      0x1c,
      0x54,
      0x6b,
      0x40,
      0x22,
      0x1f,
      0xdf,
      0x8d,
      0xb0,
      0x31,
      0xa4,
      0xbb,
    ]);
  });

  test('policy_failure_is_atomic_at_any_overrun', () {
    final limits = Mgf1Sha256Limits(32);
    for (final length in [33, 64, 1000]) {
      final output = Uint8List.fromList(List.filled(length, 0xa5));
      expect(() => generateMgf1Sha256Mask(seed, output, limits),
          throwsA(const Mgf1Sha256Error(MaskTooLongForPolicy())));
      expect(output, List.filled(length, 0xa5));
    }
  });
}
