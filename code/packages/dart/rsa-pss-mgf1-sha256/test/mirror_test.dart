/// Mirror tests for `coding_adventures_rsa_pss_mgf1_sha256`: the
/// reference `rsa-pss-mgf1-sha256/tests/rsa_pss_mgf1_sha256.rs`
/// suite, ported 1:1.
///
/// One adaptation: the reference pins both `Debug` and `Display`
/// for its error types, but Dart has a single rendering channel,
/// so [Mgf1Sha256LimitsError.toString] and
/// [Mgf1Sha256Error.toString] carry the `Display` text (the
/// user-facing one, per lane convention); both renderings carry
/// exactly the kind.
library;

import 'dart:typed_data';

import 'package:coding_adventures_rsa_pss_mgf1_sha256/rsa_pss_mgf1_sha256.dart';
import 'package:test/test.dart';

final Uint8List seed = Uint8List.fromList([for (var i = 0; i < 32; i++) i]);

// Independent RFC 8017 MGF1 evaluation for seed 00..1f and maskLen 95.
final List<int> expectedMask = [
  0x70,
  0xf4,
  0x00,
  0x3d,
  0x52,
  0xb6,
  0xeb,
  0x03,
  0xda,
  0x85,
  0x2e,
  0x93,
  0x25,
  0x6b,
  0x59,
  0x86,
  0xb5,
  0xd4,
  0x88,
  0x30,
  0x98,
  0xbb,
  0x79,
  0x73,
  0xbc,
  0x53,
  0x18,
  0xcc,
  0x66,
  0x63,
  0x7a,
  0x84,
  0x04,
  0xa6,
  0x95,
  0x0a,
  0x06,
  0xd3,
  0xe3,
  0x30,
  0x8a,
  0xd7,
  0xd3,
  0x60,
  0x6e,
  0xf8,
  0x10,
  0xeb,
  0x12,
  0x4e,
  0x39,
  0x43,
  0x40,
  0x4c,
  0xa7,
  0x46,
  0xa1,
  0x2c,
  0x51,
  0xc7,
  0xbf,
  0x77,
  0x68,
  0x39,
  0x0f,
  0x8d,
  0x84,
  0x2a,
  0xc9,
  0xcb,
  0x62,
  0x34,
  0x97,
  0x79,
  0xa7,
  0x53,
  0x7a,
  0x78,
  0x32,
  0x7d,
  0x54,
  0x5a,
  0xae,
  0xb3,
  0x3b,
  0x2d,
  0x42,
  0xc7,
  0xd1,
  0xdc,
  0x36,
  0x80,
  0xa4,
  0xb2,
  0x36,
];

void main() {
  test('expands_multiple_blocks_and_a_partial_final_block', () {
    final limits = Mgf1Sha256Limits(expectedMask.length);
    final output = Uint8List(expectedMask.length);
    generateMgf1Sha256Mask(seed, output, limits);
    expect(output, expectedMask);
  });

  test('every_prefix_matches_the_complete_expansion', () {
    final limits = Mgf1Sha256Limits(expectedMask.length);
    for (final length in [1, 31, 32, 33, 64, 95]) {
      final output = Uint8List(length);
      generateMgf1Sha256Mask(seed, output, limits);
      expect(output, expectedMask.sublist(0, length));
    }
  });

  test('empty_output_is_valid_under_a_nonzero_policy', () {
    final limits = Mgf1Sha256Limits(1);
    final output = Uint8List(0);
    generateMgf1Sha256Mask(seed, output, limits);
    expect(output, isEmpty);
  });

  test('policy_failure_leaves_the_complete_output_unchanged', () {
    final limits = Mgf1Sha256Limits(32);
    final output = Uint8List.fromList(List.filled(33, 0xa5));
    try {
      generateMgf1Sha256Mask(seed, output, limits);
      fail('expected MaskTooLongForPolicy');
    } on Mgf1Sha256Error catch (e) {
      expect(e.kind, const MaskTooLongForPolicy());
    }
    expect(output, List.filled(33, 0xa5));
  });

  test('limit_policy_rejects_zero_and_reports_its_bound', () {
    try {
      Mgf1Sha256Limits(0);
      fail('expected ZeroMaximumMaskBytes');
    } on Mgf1Sha256LimitsError catch (e) {
      expect(e.kind, const ZeroMaximumMaskBytes());
    }
    final limits = Mgf1Sha256Limits(4096);
    expect(limits.maximumMaskBytes, 4096);
  });

  test('limit_policy_rejects_lengths_beyond_the_rfc_domain', () {
    // The reference gates this on 64-bit targets; Dart ints are
    // always 64-bit, so the lane runs it unconditionally.
    try {
      Mgf1Sha256Limits(maximumMgf1MaskLength + 1);
      fail('expected MaximumMaskTooLong');
    } on Mgf1Sha256LimitsError catch (e) {
      expect(e.kind, const MaximumMaskTooLong());
    }
  });

  test('public_constants_match_rfc_8017_sha256_mgf1', () {
    expect(sha256DigestLength, 32);
    expect(mgf1CounterLength, 4);
    expect(maximumMgf1MaskLength, 137438953472);
  });

  test('errors_are_stable_and_redacted', () {
    Mgf1Sha256LimitsError limitsError;
    try {
      Mgf1Sha256Limits(0);
      throw StateError('unreachable');
    } on Mgf1Sha256LimitsError catch (e) {
      limitsError = e;
    }
    expect(limitsError.toString(),
        'SHA-256 MGF1 limits error ZeroMaximumMaskBytes');

    final limits = Mgf1Sha256Limits(1);
    final output = Uint8List.fromList([0x7d, 0x7d]);
    try {
      generateMgf1Sha256Mask(seed, output, limits);
      fail('expected MaskTooLongForPolicy');
    } on Mgf1Sha256Error catch (e) {
      expect(e.toString(), 'SHA-256 MGF1 error MaskTooLongForPolicy');
      expect(e.toString(), isNot(contains('125')));
    }
  });
}
