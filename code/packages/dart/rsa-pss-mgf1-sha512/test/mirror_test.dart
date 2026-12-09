/// Mirror tests for `coding_adventures_rsa_pss_mgf1_sha512`: the
/// reference `rsa-pss-mgf1-sha512/tests/rsa_pss_mgf1_sha512.rs`
/// suite, ported 1:1.
///
/// One adaptation: the reference pins both `Debug` and `Display`
/// for its error types, but Dart has a single rendering channel,
/// so [Mgf1Sha512LimitsError.toString] and
/// [Mgf1Sha512Error.toString] carry the `Display` text (the
/// user-facing one, per lane convention); both renderings carry
/// exactly the kind.
library;

import 'dart:typed_data';

import 'package:coding_adventures_rsa_pss_mgf1_sha512/rsa_pss_mgf1_sha512.dart';
import 'package:test/test.dart';

final Uint8List seed = Uint8List.fromList([for (var i = 0; i < 64; i++) i]);

// Independent RFC 8017 evaluation for seed 00..3f and maskLen 191.
final List<int> expectedMask = [
  0x97,
  0x90,
  0x43,
  0x77,
  0x10,
  0x43,
  0xf4,
  0xf8,
  0xe0,
  0xa2,
  0xa1,
  0x9b,
  0x1f,
  0xbf,
  0xbe,
  0x5a,
  0x8f,
  0x07,
  0x6c,
  0x2b,
  0x5a,
  0xc0,
  0x03,
  0xe0,
  0xb9,
  0x61,
  0x9e,
  0x0c,
  0x45,
  0xfa,
  0xf7,
  0x67,
  0x47,
  0x29,
  0x57,
  0x34,
  0x98,
  0x06,
  0x02,
  0xec,
  0x1d,
  0x8d,
  0x3c,
  0xd2,
  0x49,
  0xc1,
  0x65,
  0xb7,
  0xdb,
  0x62,
  0xc9,
  0x76,
  0xcb,
  0x90,
  0x75,
  0xe3,
  0x5d,
  0x94,
  0x19,
  0x7c,
  0x0f,
  0x06,
  0xe1,
  0xf3,
  0x97,
  0xa4,
  0x50,
  0x17,
  0xc5,
  0x08,
  0x40,
  0x1d,
  0x37,
  0x5a,
  0xd0,
  0xfa,
  0x85,
  0x6d,
  0xa3,
  0xdf,
  0xed,
  0x20,
  0x84,
  0x77,
  0x16,
  0x75,
  0x5c,
  0x6b,
  0x03,
  0x16,
  0x3a,
  0xec,
  0x2d,
  0x9f,
  0x43,
  0xeb,
  0xc2,
  0x90,
  0x4f,
  0x6e,
  0x2c,
  0xf6,
  0x0d,
  0x3b,
  0x76,
  0x37,
  0xf6,
  0x56,
  0x14,
  0x5a,
  0x2d,
  0x32,
  0xa6,
  0x02,
  0x9f,
  0xbd,
  0xa9,
  0x63,
  0x61,
  0xe1,
  0xb8,
  0x09,
  0x0c,
  0x97,
  0x12,
  0xa4,
  0x89,
  0x38,
  0xe6,
  0x26,
  0x01,
  0x50,
  0x64,
  0xe3,
  0x87,
  0xf9,
  0x7c,
  0x24,
  0x60,
  0xc2,
  0x0c,
  0x1b,
  0xc8,
  0x74,
  0xd8,
  0x5a,
  0xea,
  0xf2,
  0x49,
  0xc4,
  0x4c,
  0x98,
  0x54,
  0x05,
  0x8f,
  0xbe,
  0xd7,
  0xbd,
  0x69,
  0x14,
  0xa9,
  0xb5,
  0xa2,
  0x79,
  0x6d,
  0xbc,
  0xe8,
  0xf0,
  0xdd,
  0xd1,
  0x8c,
  0xe5,
  0xb7,
  0x97,
  0x39,
  0xf2,
  0x70,
  0x17,
  0x1a,
  0x1f,
  0x65,
  0xcf,
  0x0b,
  0x1d,
  0x68,
  0xac,
  0xf9,
  0x9d,
  0xdc,
  0xa6,
  0x1c,
];

void main() {
  test('expands_multiple_blocks_and_a_partial_final_block', () {
    final limits = Mgf1Sha512Limits(expectedMask.length);
    final output = Uint8List(expectedMask.length);
    generateMgf1Sha512Mask(seed, output, limits);
    expect(output, expectedMask);
  });

  test('every_prefix_matches_the_complete_expansion', () {
    final limits = Mgf1Sha512Limits(expectedMask.length);
    for (final length in [1, 63, 64, 65, 128, 191]) {
      final output = Uint8List(length);
      generateMgf1Sha512Mask(seed, output, limits);
      expect(output, expectedMask.sublist(0, length));
    }
  });

  test('empty_output_is_valid_under_a_nonzero_policy', () {
    final limits = Mgf1Sha512Limits(1);
    final output = Uint8List(0);
    generateMgf1Sha512Mask(seed, output, limits);
    expect(output, isEmpty);
  });

  test('policy_failure_leaves_the_complete_output_unchanged', () {
    final limits = Mgf1Sha512Limits(64);
    final output = Uint8List.fromList(List.filled(65, 0xa5));
    try {
      generateMgf1Sha512Mask(seed, output, limits);
      fail('expected MaskTooLongForPolicy');
    } on Mgf1Sha512Error catch (e) {
      expect(e.kind, const MaskTooLongForPolicy());
    }
    expect(output, List.filled(65, 0xa5));
  });

  test('limit_policy_rejects_zero_and_reports_its_bound', () {
    try {
      Mgf1Sha512Limits(0);
      fail('expected ZeroMaximumMaskBytes');
    } on Mgf1Sha512LimitsError catch (e) {
      expect(e.kind, const ZeroMaximumMaskBytes());
    }
    final limits = Mgf1Sha512Limits(4096);
    expect(limits.maximumMaskBytes, 4096);
  });

  test('limit_policy_rejects_lengths_beyond_the_rfc_domain', () {
    // The reference gates this on 64-bit targets; Dart ints are
    // always 64-bit, so the lane runs it unconditionally.
    try {
      Mgf1Sha512Limits(maximumMgf1MaskLength + 1);
      fail('expected MaximumMaskTooLong');
    } on Mgf1Sha512LimitsError catch (e) {
      expect(e.kind, const MaximumMaskTooLong());
    }
  });

  test('public_constants_match_rfc_8017_sha512_mgf1', () {
    expect(sha512DigestLength, 64);
    expect(mgf1CounterLength, 4);
    expect(maximumMgf1MaskLength, 274877906944);
  });

  test('errors_are_stable_and_redacted', () {
    Mgf1Sha512LimitsError limitsError;
    try {
      Mgf1Sha512Limits(0);
      throw StateError('unreachable');
    } on Mgf1Sha512LimitsError catch (e) {
      limitsError = e;
    }
    expect(limitsError.toString(),
        'SHA-512 MGF1 limits error ZeroMaximumMaskBytes');

    final limits = Mgf1Sha512Limits(1);
    final output = Uint8List.fromList([0x7d, 0x7d]);
    try {
      generateMgf1Sha512Mask(seed, output, limits);
      fail('expected MaskTooLongForPolicy');
    } on Mgf1Sha512Error catch (e) {
      expect(e.toString(), 'SHA-512 MGF1 error MaskTooLongForPolicy');
      expect(e.toString(), isNot(contains('125')));
    }
  });
}
