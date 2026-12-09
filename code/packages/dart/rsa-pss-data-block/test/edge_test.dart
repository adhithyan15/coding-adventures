/// Edge tests: exact diagnostics, value semantics, policy
/// boundaries, and borrow pinning.
library;

import 'dart:typed_data';

import 'package:coding_adventures_rsa_pss_data_block/rsa_pss_data_block.dart';
import 'package:test/test.dart';

const _maxInt64 = 9223372036854775807;

void main() {
  test('error_message_text', () {
    expect(
        const RsaPssDataBlockPolicyError(ZeroMaximumDataBlockBytes())
            .toString(),
        'RSA-PSS data-block policy error ZeroMaximumDataBlockBytes');
    expect(const RsaPssDataBlockPolicyError(LengthOverflow()).toString(),
        'RSA-PSS data-block policy error LengthOverflow');
    expect(
        const RsaPssDataBlockPolicyError(MaximumDataBlockTooSmall()).toString(),
        'RSA-PSS data-block policy error MaximumDataBlockTooSmall');
    expect(const RsaPssDataBlockError(DataBlockTooLongForPolicy()).toString(),
        'RSA-PSS data-block error DataBlockTooLongForPolicy');
    expect(const RsaPssDataBlockError(DataBlockTooShortForSalt()).toString(),
        'RSA-PSS data-block error DataBlockTooShortForSalt');
    expect(const RsaPssDataBlockError(NonzeroPaddingString()).toString(),
        'RSA-PSS data-block error NonzeroPaddingString');
    expect(const RsaPssDataBlockError(InvalidDelimiter()).toString(),
        'RSA-PSS data-block error InvalidDelimiter');
  });

  test('policy_kind_and_error_value_semantics', () {
    expect(RsaPssDataBlockPolicy(48, 512), RsaPssDataBlockPolicy(48, 512));
    expect(RsaPssDataBlockPolicy(48, 512).hashCode,
        RsaPssDataBlockPolicy(48, 512).hashCode);
    expect(
        RsaPssDataBlockPolicy(48, 512), isNot(RsaPssDataBlockPolicy(47, 512)));
    expect(
        RsaPssDataBlockPolicy(48, 512), isNot(RsaPssDataBlockPolicy(48, 511)));
    expect(RsaPssDataBlockPolicy(48, 512) == 'policy', isFalse);
    expect(
        RsaPssDataBlockPolicy(48, 512).toString(),
        'RsaPssDataBlockPolicy { salt_length: 48, '
        'maximum_data_block_bytes: 512, minimum_data_block_bytes: 49 }');

    expect(
        const ZeroMaximumDataBlockBytes(), const ZeroMaximumDataBlockBytes());
    expect(const LengthOverflow(), const LengthOverflow());
    expect(const MaximumDataBlockTooSmall(), const MaximumDataBlockTooSmall());
    expect(
        const DataBlockTooLongForPolicy(), const DataBlockTooLongForPolicy());
    expect(const DataBlockTooShortForSalt(), const DataBlockTooShortForSalt());
    expect(const NonzeroPaddingString(), const NonzeroPaddingString());
    expect(const InvalidDelimiter(), const InvalidDelimiter());
    expect(const ZeroMaximumDataBlockBytes(), isNot(const LengthOverflow()));
    expect(const DataBlockTooLongForPolicy(),
        isNot(const DataBlockTooShortForSalt()));
    expect(const ZeroMaximumDataBlockBytes().hashCode,
        const ZeroMaximumDataBlockBytes().hashCode);
    expect(const LengthOverflow().hashCode, const LengthOverflow().hashCode);
    expect(const MaximumDataBlockTooSmall().hashCode,
        const MaximumDataBlockTooSmall().hashCode);
    expect(const DataBlockTooLongForPolicy().hashCode,
        const DataBlockTooLongForPolicy().hashCode);
    expect(const DataBlockTooShortForSalt().hashCode,
        const DataBlockTooShortForSalt().hashCode);
    expect(const NonzeroPaddingString().hashCode,
        const NonzeroPaddingString().hashCode);
    expect(
        const InvalidDelimiter().hashCode, const InvalidDelimiter().hashCode);
    expect(const RsaPssDataBlockPolicyError(ZeroMaximumDataBlockBytes()),
        const RsaPssDataBlockPolicyError(ZeroMaximumDataBlockBytes()));
    expect(
        const RsaPssDataBlockPolicyError(ZeroMaximumDataBlockBytes()).hashCode,
        const RsaPssDataBlockPolicyError(ZeroMaximumDataBlockBytes()).hashCode);
    expect(const RsaPssDataBlockError(DataBlockTooLongForPolicy()),
        const RsaPssDataBlockError(DataBlockTooLongForPolicy()));
    expect(const RsaPssDataBlockError(DataBlockTooLongForPolicy()).hashCode,
        const RsaPssDataBlockError(DataBlockTooLongForPolicy()).hashCode);
    expect(const RsaPssDataBlockError(DataBlockTooLongForPolicy()),
        isNot(const RsaPssDataBlockError(DataBlockTooShortForSalt())));
  });

  test('policy_boundaries', () {
    expect(() => RsaPssDataBlockPolicy(-1, 8), throwsArgumentError);
    expect(() => RsaPssDataBlockPolicy(2, -1),
        throwsA(const RsaPssDataBlockPolicyError(ZeroMaximumDataBlockBytes())));
    // Salt equal to the ceiling cannot fit its delimiter.
    expect(() => RsaPssDataBlockPolicy(5, 5),
        throwsA(const RsaPssDataBlockPolicyError(MaximumDataBlockTooSmall())));
    // Salt one below the ceiling fits exactly.
    final exact = RsaPssDataBlockPolicy(5, 6);
    expect(exact.minimumDataBlockBytes, 6);
    // The int64 ceiling never wraps the minimum computation.
    final huge = RsaPssDataBlockPolicy(_maxInt64 - 1, _maxInt64);
    expect(huge.minimumDataBlockBytes, _maxInt64);
    expect(() => RsaPssDataBlockPolicy(_maxInt64, _maxInt64),
        throwsA(const RsaPssDataBlockPolicyError(MaximumDataBlockTooSmall())));
    expect(rsaPssDataBlockDelimiter, 1);
  });

  test('views_borrow_the_validated_input', () {
    final policy = RsaPssDataBlockPolicy(2, 8);
    final input = Uint8List.fromList([0, 0, 0, 0, 0, 1, 0xaa, 0xbb]);
    final validated = validateRsaPssDataBlock(input, policy);
    expect(validated.paddingStringLength, 5);
    input[6] = 0xcc;
    expect(validated.salt, orderedEquals([0xcc, 0xbb]));
    input[0] = 0x01;
    expect(validated.dataBlock[0], 0x01);
  });
}
