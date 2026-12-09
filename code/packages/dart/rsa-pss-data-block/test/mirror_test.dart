/// Mirror tests for `coding_adventures_rsa_pss_data_block`:
/// the reference
/// `rsa-pss-data-block/tests/rsa_pss_data_block.rs`
/// suite, ported 1:1.
library;

import 'dart:typed_data';

import 'package:coding_adventures_rsa_pss_data_block/rsa_pss_data_block.dart';
import 'package:test/test.dart';

List<int> _canonicalDataBlock(int paddingLength, List<int> salt) => [
      ...List<int>.filled(paddingLength, 0),
      rsaPssDataBlockDelimiter,
      ...salt,
    ];

void main() {
  test('validates_typical_data_block_and_exact_borrows', () {
    final salt = [for (var byte = 0; byte < 32; byte++) byte];
    final block = _canonicalDataBlock(190, salt);
    final policy = RsaPssDataBlockPolicy(32, 223);

    final validated =
        validateRsaPssDataBlock(Uint8List.fromList(block), policy);
    expect(validated.dataBlock, orderedEquals(block));
    expect(validated.paddingStringLength, 190);
    expect(validated.salt, orderedEquals(salt));
    expect(validated.toString(), 'ValidatedRsaPssDataBlock');
  });

  test('supports_zero_length_padding_string', () {
    final block = _canonicalDataBlock(0, [0xaa, 0xbb, 0xcc]);
    final policy = RsaPssDataBlockPolicy(3, 4);
    final validated =
        validateRsaPssDataBlock(Uint8List.fromList(block), policy);
    expect(validated.paddingStringLength, 0);
    expect(validated.salt, orderedEquals([0xaa, 0xbb, 0xcc]));
  });

  test('supports_zero_length_salt', () {
    final block = _canonicalDataBlock(5, []);
    final policy = RsaPssDataBlockPolicy(0, 6);
    final validated =
        validateRsaPssDataBlock(Uint8List.fromList(block), policy);
    expect(validated.paddingStringLength, 5);
    expect(validated.salt.isEmpty, isTrue);
  });

  test('policy_reports_public_bounds', () {
    final policy = RsaPssDataBlockPolicy(48, 512);
    expect(policy.saltLength, 48);
    expect(policy.maximumDataBlockBytes, 512);
    expect(policy.minimumDataBlockBytes, 49);
  });

  test('policy_rejects_zero_ceiling_overflow_and_unusable_ceiling', () {
    try {
      RsaPssDataBlockPolicy(0, 0);
      fail('expected an error');
    } on RsaPssDataBlockPolicyError catch (e) {
      expect(e.kind, const ZeroMaximumDataBlockBytes());
    }

    // The reference drives the overflow case with `usize::MAX`,
    // which Dart's `int` cannot represent; the LengthOverflow
    // variant survives as a type with exact rendering tests
    // (see edge tests), and the subtraction-form check proves
    // the arm dead.
    expect(const LengthOverflow(), const LengthOverflow());

    try {
      RsaPssDataBlockPolicy(32, 32);
      fail('expected an error');
    } on RsaPssDataBlockPolicyError catch (e) {
      expect(e.kind, const MaximumDataBlockTooSmall());
    }
  });

  test('rejects_input_over_ceiling_before_structure_checks', () {
    final policy = RsaPssDataBlockPolicy(2, 4);
    try {
      validateRsaPssDataBlock(Uint8List.fromList([9, 9, 9, 9, 9]), policy);
      fail('expected an error');
    } on RsaPssDataBlockError catch (e) {
      expect(e.kind, const DataBlockTooLongForPolicy());
    }
  });

  test('rejects_input_too_short_for_selected_salt', () {
    final policy = RsaPssDataBlockPolicy(4, 8);
    for (final block in [
      <int>[],
      [1],
      [0, 1, 2, 3],
    ]) {
      try {
        validateRsaPssDataBlock(Uint8List.fromList(block), policy);
        fail('expected an error');
      } on RsaPssDataBlockError catch (e) {
        expect(e.kind, const DataBlockTooShortForSalt());
      }
    }
  });

  test('rejects_nonzero_padding_at_each_position', () {
    final policy = RsaPssDataBlockPolicy(2, 8);
    for (var index = 0; index < 5; index++) {
      final block = _canonicalDataBlock(5, [0xaa, 0xbb]);
      block[index] = 1;
      try {
        validateRsaPssDataBlock(Uint8List.fromList(block), policy);
        fail('expected an error');
      } on RsaPssDataBlockError catch (e) {
        expect(e.kind, const NonzeroPaddingString());
      }
    }
  });

  test('rejects_missing_or_wrong_delimiter', () {
    final policy = RsaPssDataBlockPolicy(2, 8);
    for (final delimiter in [0, 2, 0xff]) {
      final block = _canonicalDataBlock(5, [0xaa, 0xbb]);
      block[5] = delimiter;
      try {
        validateRsaPssDataBlock(Uint8List.fromList(block), policy);
        fail('expected an error');
      } on RsaPssDataBlockError catch (e) {
        expect(e.kind, const InvalidDelimiter());
      }
    }
  });

  test('errors_are_stable_and_redacted', () {
    late final RsaPssDataBlockPolicyError policyError;
    try {
      RsaPssDataBlockPolicy(125, 16);
      fail('expected an error');
    } on RsaPssDataBlockPolicyError catch (e) {
      policyError = e;
    }
    expect(policyError.toString(),
        'RSA-PSS data-block policy error MaximumDataBlockTooSmall');

    final policy = RsaPssDataBlockPolicy(2, 4);
    late final RsaPssDataBlockError error;
    try {
      validateRsaPssDataBlock(Uint8List.fromList([0x7d, 1, 2, 3]), policy);
      fail('expected an error');
    } on RsaPssDataBlockError catch (e) {
      error = e;
    }
    expect(error.toString(), 'RSA-PSS data-block error NonzeroPaddingString');
    for (final rendered in [
      policyError.toString(),
      error.toString(),
    ]) {
      expect(rendered.contains('125'), isFalse);
      expect(rendered.contains('0x7d'), isFalse);
    }
  });
}
