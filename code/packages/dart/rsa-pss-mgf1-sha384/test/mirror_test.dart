/// Mirror tests for `coding_adventures_rsa_pss_mgf1_sha384`: the
/// reference `rsa-pss-mgf1-sha384/tests/rsa_pss_mgf1_sha384.rs`
/// suite, ported 1:1.
///
/// One adaptation: the reference pins both `Debug` and `Display`
/// for its error types, but Dart has a single rendering channel,
/// so [Mgf1Sha384LimitsError.toString] and
/// [Mgf1Sha384Error.toString] carry the `Display` text (the
/// user-facing one, per lane convention); both renderings carry
/// exactly the kind.
library;

import 'dart:typed_data';

import 'package:coding_adventures_rsa_pss_mgf1_sha384/rsa_pss_mgf1_sha384.dart';
import 'package:test/test.dart';

final Uint8List seed = Uint8List.fromList([for (var i = 0; i < 48; i++) i]);

// Independent RFC 8017 evaluation for seed 00..2f and maskLen 143.
final List<int> expectedMask = [
  0xe4,
  0x5a,
  0xc6,
  0xc0,
  0xca,
  0xff,
  0xf3,
  0x43,
  0xb2,
  0x68,
  0xd4,
  0xcb,
  0xd7,
  0x73,
  0x32,
  0x84,
  0x13,
  0x67,
  0x2a,
  0x76,
  0x4d,
  0xf9,
  0x9a,
  0xb8,
  0x23,
  0xb5,
  0x30,
  0x74,
  0xd9,
  0x41,
  0x52,
  0xbd,
  0x27,
  0xfc,
  0x38,
  0xbc,
  0xff,
  0xdb,
  0x7c,
  0x1d,
  0xc1,
  0xb6,
  0xa3,
  0x65,
  0x6b,
  0x2d,
  0x48,
  0x19,
  0x35,
  0x2c,
  0x48,
  0x2d,
  0xa4,
  0x0a,
  0xad,
  0x3b,
  0x37,
  0xf3,
  0x33,
  0xc7,
  0xaf,
  0xa8,
  0x1a,
  0x92,
  0xb7,
  0xb5,
  0x45,
  0x51,
  0xf3,
  0x00,
  0x9e,
  0xfa,
  0x4b,
  0xdb,
  0x89,
  0x37,
  0x49,
  0x2c,
  0x5a,
  0xfc,
  0xa1,
  0xb1,
  0x41,
  0xc9,
  0x91,
  0x59,
  0xb4,
  0xf0,
  0xf8,
  0x19,
  0x97,
  0x7a,
  0x4e,
  0x10,
  0xeb,
  0x51,
  0x61,
  0xed,
  0xd4,
  0xb1,
  0x73,
  0x47,
  0x17,
  0xde,
  0x41,
  0x06,
  0xf9,
  0xc1,
  0x84,
  0xa1,
  0x7a,
  0x9b,
  0x5e,
  0xe6,
  0x1a,
  0x43,
  0x99,
  0xdd,
  0x75,
  0x5f,
  0x32,
  0x2f,
  0x5d,
  0x70,
  0x7a,
  0x58,
  0x1c,
  0xc1,
  0x40,
  0x3b,
  0x41,
  0x14,
  0x30,
  0x4b,
  0x97,
  0xf6,
  0xf7,
  0x94,
  0xca,
  0xca,
  0xa4,
  0xcf,
  0xcc,
];

void main() {
  test('expands_multiple_blocks_and_a_partial_final_block', () {
    final limits = Mgf1Sha384Limits(expectedMask.length);
    final output = Uint8List(expectedMask.length);
    generateMgf1Sha384Mask(seed, output, limits);
    expect(output, expectedMask);
  });

  test('every_prefix_matches_the_complete_expansion', () {
    final limits = Mgf1Sha384Limits(expectedMask.length);
    for (final length in [1, 47, 48, 49, 96, 143]) {
      final output = Uint8List(length);
      generateMgf1Sha384Mask(seed, output, limits);
      expect(output, expectedMask.sublist(0, length));
    }
  });

  test('empty_output_is_valid_under_a_nonzero_policy', () {
    final limits = Mgf1Sha384Limits(1);
    final output = Uint8List(0);
    generateMgf1Sha384Mask(seed, output, limits);
    expect(output, isEmpty);
  });

  test('policy_failure_leaves_the_complete_output_unchanged', () {
    final limits = Mgf1Sha384Limits(48);
    final output = Uint8List.fromList(List.filled(49, 0xa5));
    try {
      generateMgf1Sha384Mask(seed, output, limits);
      fail('expected MaskTooLongForPolicy');
    } on Mgf1Sha384Error catch (e) {
      expect(e.kind, const MaskTooLongForPolicy());
    }
    expect(output, List.filled(49, 0xa5));
  });

  test('limit_policy_rejects_zero_and_reports_its_bound', () {
    try {
      Mgf1Sha384Limits(0);
      fail('expected ZeroMaximumMaskBytes');
    } on Mgf1Sha384LimitsError catch (e) {
      expect(e.kind, const ZeroMaximumMaskBytes());
    }
    final limits = Mgf1Sha384Limits(4096);
    expect(limits.maximumMaskBytes, 4096);
  });

  test('limit_policy_rejects_lengths_beyond_the_rfc_domain', () {
    // The reference gates this on 64-bit targets; Dart ints are
    // always 64-bit, so the lane runs it unconditionally.
    try {
      Mgf1Sha384Limits(maximumMgf1MaskLength + 1);
      fail('expected MaximumMaskTooLong');
    } on Mgf1Sha384LimitsError catch (e) {
      expect(e.kind, const MaximumMaskTooLong());
    }
  });

  test('public_constants_match_rfc_8017_sha384_mgf1', () {
    expect(sha384DigestLength, 48);
    expect(mgf1CounterLength, 4);
    expect(maximumMgf1MaskLength, 206158430208);
  });

  test('errors_are_stable_and_redacted', () {
    Mgf1Sha384LimitsError limitsError;
    try {
      Mgf1Sha384Limits(0);
      throw StateError('unreachable');
    } on Mgf1Sha384LimitsError catch (e) {
      limitsError = e;
    }
    expect(limitsError.toString(),
        'SHA-384 MGF1 limits error ZeroMaximumMaskBytes');

    final limits = Mgf1Sha384Limits(1);
    final output = Uint8List.fromList([0x7d, 0x7d]);
    try {
      generateMgf1Sha384Mask(seed, output, limits);
      fail('expected MaskTooLongForPolicy');
    } on Mgf1Sha384Error catch (e) {
      expect(e.toString(), 'SHA-384 MGF1 error MaskTooLongForPolicy');
      expect(e.toString(), isNot(contains('125')));
    }
  });
}
