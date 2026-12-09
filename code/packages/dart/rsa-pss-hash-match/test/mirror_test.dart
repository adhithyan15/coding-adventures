/// Mirror tests for `coding_adventures_rsa_pss_hash_match`: the
/// reference `rsa-pss-hash-match/tests/rsa_pss_hash_match.rs`
/// suite, ported 1:1.
///
/// One adaptation: the reference pins both `Debug` and `Display`
/// for its error types, but Dart has a single rendering channel,
/// so the error `toString`s carry the `Display` text (the
/// user-facing one, per lane convention); both renderings carry
/// exactly the kind.
library;

import 'dart:typed_data';

import 'package:coding_adventures_rsa_pss_hash_match/rsa_pss_hash_match.dart';
import 'package:test/test.dart';

void main() {
  test('validates_exact_sha256_hashes_and_borrows', () {
    final computed = Uint8List.fromList([for (var i = 0; i < 32; i++) i]);
    final encoded = Uint8List.fromList(computed);
    final policy = RsaPssHashMatchPolicy(32, 64);

    final matched = validateRsaPssHashMatch(computed, encoded, policy);
    expect(matched.computedHash, computed);
    expect(matched.encodedHash, encoded);
    expect(matched.hashLength, 32);
    expect(matched.toString(), 'ValidatedRsaPssHashMatch');
  });

  test('supports_data_driven_digest_lengths', () {
    for (final hashLength in [1, 28, 32, 48, 64]) {
      final hash = Uint8List.fromList(List.filled(hashLength, 0x5a));
      final policy = RsaPssHashMatchPolicy(hashLength, 128);
      final matched = validateRsaPssHashMatch(hash, hash, policy);
      expect(matched.hashLength, hashLength);
    }
  });

  test('policy_reports_public_bounds', () {
    final policy = RsaPssHashMatchPolicy(48, 128);
    expect(policy.hashLength, 48);
    expect(policy.maximumHashBytes, 128);
  });

  test('policy_rejects_zero_values_and_hash_over_ceiling', () {
    try {
      RsaPssHashMatchPolicy(0, 1);
      fail('expected ZeroHashLength');
    } on RsaPssHashMatchPolicyError catch (e) {
      expect(e.kind, const ZeroHashLength());
    }

    try {
      RsaPssHashMatchPolicy(1, 0);
      fail('expected ZeroMaximumHashBytes');
    } on RsaPssHashMatchPolicyError catch (e) {
      expect(e.kind, const ZeroMaximumHashBytes());
    }

    try {
      RsaPssHashMatchPolicy(65, 64);
      fail('expected HashLengthExceedsMaximum');
    } on RsaPssHashMatchPolicyError catch (e) {
      expect(e.kind, const HashLengthExceedsMaximum());
    }
  });

  test('rejects_computed_length_before_encoded_length', () {
    final policy = RsaPssHashMatchPolicy(4, 8);
    try {
      validateRsaPssHashMatch(
          Uint8List.fromList([1, 2, 3]), Uint8List.fromList([1, 2, 3]), policy);
      fail('expected ComputedHashLengthMismatch');
    } on RsaPssHashMatchError catch (e) {
      expect(e.kind, const ComputedHashLengthMismatch());
    }
  });

  test('rejects_encoded_length_after_computed_length_passes', () {
    final policy = RsaPssHashMatchPolicy(4, 8);
    for (final encoded in [
      <int>[],
      [1, 2, 3],
      [1, 2, 3, 4, 5]
    ]) {
      try {
        validateRsaPssHashMatch(Uint8List.fromList([1, 2, 3, 4]),
            Uint8List.fromList(encoded), policy);
        fail('expected EncodedHashLengthMismatch');
      } on RsaPssHashMatchError catch (e) {
        expect(e.kind, const EncodedHashLengthMismatch());
      }
    }
  });

  test('rejects_mismatch_at_every_position_without_reporting_position', () {
    final policy = RsaPssHashMatchPolicy(4, 8);
    for (var index = 0; index < 4; index++) {
      final computed = Uint8List.fromList([1, 2, 3, 4]);
      final encoded = Uint8List.fromList([1, 2, 3, 4]);
      encoded[index] ^= 0xff;
      try {
        validateRsaPssHashMatch(computed, encoded, policy);
        fail('expected HashMismatch');
      } on RsaPssHashMatchError catch (e) {
        expect(e.kind, const HashMismatch());
      }
    }
  });

  test('errors_are_stable_and_redacted', () {
    RsaPssHashMatchPolicyError policyError;
    try {
      RsaPssHashMatchPolicy(125, 64);
      throw StateError('unreachable');
    } on RsaPssHashMatchPolicyError catch (e) {
      policyError = e;
    }
    expect(policyError.toString(),
        'RSA-PSS hash-match policy error HashLengthExceedsMaximum');

    final policy = RsaPssHashMatchPolicy(4, 8);
    try {
      validateRsaPssHashMatch(Uint8List.fromList([0x7d, 0x7d, 0x7d, 0x7d]),
          Uint8List.fromList([0x7e, 0x7e, 0x7e, 0x7e]), policy);
      fail('expected HashMismatch');
    } on RsaPssHashMatchError catch (e) {
      expect(e.toString(), 'RSA-PSS hash-match error HashMismatch');
      for (final rendered in [policyError.toString(), e.toString()]) {
        expect(rendered, isNot(contains('125')));
        expect(rendered, isNot(contains('0x7d')));
        expect(rendered, isNot(contains('0x7e')));
      }
    }
  });
}
