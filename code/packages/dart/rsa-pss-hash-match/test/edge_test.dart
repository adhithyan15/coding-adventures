/// Edge tests: exact diagnostics, value semantics, policy
/// boundaries, borrowed evidence, and check ordering.
library;

import 'dart:typed_data';

import 'package:coding_adventures_rsa_pss_hash_match/rsa_pss_hash_match.dart';
import 'package:test/test.dart';

void main() {
  test('error_message_text', () {
    expect(const RsaPssHashMatchPolicyError(ZeroHashLength()).toString(),
        'RSA-PSS hash-match policy error ZeroHashLength');
    expect(const RsaPssHashMatchPolicyError(ZeroMaximumHashBytes()).toString(),
        'RSA-PSS hash-match policy error ZeroMaximumHashBytes');
    expect(
        const RsaPssHashMatchPolicyError(HashLengthExceedsMaximum()).toString(),
        'RSA-PSS hash-match policy error HashLengthExceedsMaximum');
    expect(const RsaPssHashMatchError(ComputedHashLengthMismatch()).toString(),
        'RSA-PSS hash-match error ComputedHashLengthMismatch');
    expect(const RsaPssHashMatchError(EncodedHashLengthMismatch()).toString(),
        'RSA-PSS hash-match error EncodedHashLengthMismatch');
    expect(const RsaPssHashMatchError(HashMismatch()).toString(),
        'RSA-PSS hash-match error HashMismatch');
  });

  test('kind_value_semantics', () {
    expect(const ZeroHashLength(), const ZeroHashLength());
    expect(const ZeroMaximumHashBytes(), const ZeroMaximumHashBytes());
    expect(const HashLengthExceedsMaximum(), const HashLengthExceedsMaximum());
    expect(
        const ComputedHashLengthMismatch(), const ComputedHashLengthMismatch());
    expect(
        const EncodedHashLengthMismatch(), const EncodedHashLengthMismatch());
    expect(const HashMismatch(), const HashMismatch());
    expect(const ZeroHashLength(), isNot(const ZeroMaximumHashBytes()));
    expect(const ComputedHashLengthMismatch(),
        isNot(const EncodedHashLengthMismatch()));
    expect(const ZeroHashLength().hashCode, const ZeroHashLength().hashCode);
    expect(const ZeroMaximumHashBytes().hashCode,
        const ZeroMaximumHashBytes().hashCode);
    expect(const HashLengthExceedsMaximum().hashCode,
        const HashLengthExceedsMaximum().hashCode);
    expect(const ComputedHashLengthMismatch().hashCode,
        const ComputedHashLengthMismatch().hashCode);
    expect(const EncodedHashLengthMismatch().hashCode,
        const EncodedHashLengthMismatch().hashCode);
    expect(const HashMismatch().hashCode, const HashMismatch().hashCode);
  });

  test('error_value_semantics', () {
    expect(const RsaPssHashMatchPolicyError(ZeroHashLength()),
        const RsaPssHashMatchPolicyError(ZeroHashLength()));
    expect(const RsaPssHashMatchPolicyError(ZeroHashLength()).hashCode,
        const RsaPssHashMatchPolicyError(ZeroHashLength()).hashCode);
    expect(const RsaPssHashMatchPolicyError(ZeroHashLength()),
        isNot(const RsaPssHashMatchPolicyError(ZeroMaximumHashBytes())));
    expect(const RsaPssHashMatchError(HashMismatch()),
        const RsaPssHashMatchError(HashMismatch()));
    expect(const RsaPssHashMatchError(HashMismatch()).hashCode,
        const RsaPssHashMatchError(HashMismatch()).hashCode);
    expect(const RsaPssHashMatchError(HashMismatch()),
        isNot(const RsaPssHashMatchError(ComputedHashLengthMismatch())));
    expect(
        const RsaPssHashMatchPolicyError(ZeroHashLength()), isNot('an error'));
  });

  test('policy_value_semantics', () {
    expect(RsaPssHashMatchPolicy(32, 64), RsaPssHashMatchPolicy(32, 64));
    expect(RsaPssHashMatchPolicy(32, 64).hashCode,
        RsaPssHashMatchPolicy(32, 64).hashCode);
    expect(RsaPssHashMatchPolicy(32, 64), isNot(RsaPssHashMatchPolicy(32, 65)));
    expect(RsaPssHashMatchPolicy(32, 64), isNot(RsaPssHashMatchPolicy(31, 64)));
    expect(RsaPssHashMatchPolicy(32, 64), isNot('a policy'));
  });

  test('policy_rendering_is_byte_exact', () {
    expect(RsaPssHashMatchPolicy(48, 128).toString(),
        'RsaPssHashMatchPolicy { hash_length: 48, maximum_hash_bytes: 128 }');
  });

  test('negative_policy_inputs_rejected', () {
    // Unrepresentable in the reference's `usize`; the zero
    // variants name zero specifically, so negatives are contract
    // violations.
    expect(() => RsaPssHashMatchPolicy(-1, 8), throwsA(isArgumentError));
    expect(() => RsaPssHashMatchPolicy(8, -1), throwsA(isArgumentError));
  });

  test('check_order_zero_hash_before_zero_maximum', () {
    // Both zero: the hash-length check fires first.
    try {
      RsaPssHashMatchPolicy(0, 0);
      fail('expected ZeroHashLength');
    } on RsaPssHashMatchPolicyError catch (e) {
      expect(e.kind, const ZeroHashLength());
    }
  });

  test('evidence_borrows_both_inputs', () {
    final computed = Uint8List.fromList([1, 2, 3, 4]);
    final encoded = Uint8List.fromList([1, 2, 3, 4]);
    final matched =
        validateRsaPssHashMatch(computed, encoded, RsaPssHashMatchPolicy(4, 8));
    // No copy: mutating a source is visible, exactly like the
    // reference's borrows.
    computed[0] = 0xFF;
    encoded[3] = 0xFF;
    expect(matched.computedHash[0], 0xFF);
    expect(matched.encodedHash[3], 0xFF);
  });

  test('single_byte_hashes', () {
    final policy = RsaPssHashMatchPolicy(1, 1);
    final matched = validateRsaPssHashMatch(
        Uint8List.fromList([0xAA]), Uint8List.fromList([0xAA]), policy);
    expect(matched.hashLength, 1);
    expect(
        () => validateRsaPssHashMatch(
            Uint8List.fromList([0xAA]), Uint8List.fromList([0xAB]), policy),
        throwsA(const RsaPssHashMatchError(HashMismatch())));
  });

  test('empty_inputs_always_mismatch_lengths', () {
    // hash_length >= 1 always, so empty inputs fail the computed
    // check first.
    final policy = RsaPssHashMatchPolicy(4, 8);
    expect(() => validateRsaPssHashMatch(Uint8List(0), Uint8List(0), policy),
        throwsA(const RsaPssHashMatchError(ComputedHashLengthMismatch())));
  });

  test('all_zero_vs_all_zero_matches', () {
    final policy = RsaPssHashMatchPolicy(64, 64);
    final matched =
        validateRsaPssHashMatch(Uint8List(64), Uint8List(64), policy);
    expect(matched.hashLength, 64);
  });
}
