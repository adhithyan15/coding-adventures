/// Edge tests: exact diagnostics, value semantics, check
/// ordering, output aliasing, and the negative-bits adaptation.
library;

import 'dart:typed_data';

import 'package:coding_adventures_rsa_pss_data_block_unmask/rsa_pss_data_block_unmask.dart';
import 'package:test/test.dart';

void main() {
  test('error_message_text', () {
    expect(
        const RsaPssDataBlockUnmaskPolicyError(ZeroMaximumDataBlockBytes())
            .toString(),
        'RSA-PSS data-block-unmask policy error ZeroMaximumDataBlockBytes');
    expect(const RsaPssDataBlockUnmaskError(EmptyMaskedDataBlock()).toString(),
        'RSA-PSS data-block-unmask error EmptyMaskedDataBlock');
    expect(
        const RsaPssDataBlockUnmaskError(MaskedDataBlockTooLongForPolicy())
            .toString(),
        'RSA-PSS data-block-unmask error MaskedDataBlockTooLongForPolicy');
    expect(
        const RsaPssDataBlockUnmaskError(DataBlockMaskLengthMismatch())
            .toString(),
        'RSA-PSS data-block-unmask error DataBlockMaskLengthMismatch');
    expect(const RsaPssDataBlockUnmaskError(OutputLengthMismatch()).toString(),
        'RSA-PSS data-block-unmask error OutputLengthMismatch');
    expect(const RsaPssDataBlockUnmaskError(InvalidUnusedHighBits()).toString(),
        'RSA-PSS data-block-unmask error InvalidUnusedHighBits');
  });

  test('kind_value_semantics', () {
    expect(
        const ZeroMaximumDataBlockBytes(), const ZeroMaximumDataBlockBytes());
    expect(const EmptyMaskedDataBlock(), const EmptyMaskedDataBlock());
    expect(const MaskedDataBlockTooLongForPolicy(),
        const MaskedDataBlockTooLongForPolicy());
    expect(const DataBlockMaskLengthMismatch(),
        const DataBlockMaskLengthMismatch());
    expect(const OutputLengthMismatch(), const OutputLengthMismatch());
    expect(const InvalidUnusedHighBits(), const InvalidUnusedHighBits());
    expect(const EmptyMaskedDataBlock(), isNot(const OutputLengthMismatch()));
    expect(const ZeroMaximumDataBlockBytes().hashCode,
        const ZeroMaximumDataBlockBytes().hashCode);
    expect(const EmptyMaskedDataBlock().hashCode,
        const EmptyMaskedDataBlock().hashCode);
    expect(const MaskedDataBlockTooLongForPolicy().hashCode,
        const MaskedDataBlockTooLongForPolicy().hashCode);
    expect(const DataBlockMaskLengthMismatch().hashCode,
        const DataBlockMaskLengthMismatch().hashCode);
    expect(const OutputLengthMismatch().hashCode,
        const OutputLengthMismatch().hashCode);
    expect(const InvalidUnusedHighBits().hashCode,
        const InvalidUnusedHighBits().hashCode);
  });

  test('error_value_semantics', () {
    expect(const RsaPssDataBlockUnmaskPolicyError(ZeroMaximumDataBlockBytes()),
        const RsaPssDataBlockUnmaskPolicyError(ZeroMaximumDataBlockBytes()));
    expect(
        const RsaPssDataBlockUnmaskPolicyError(ZeroMaximumDataBlockBytes())
            .hashCode,
        const RsaPssDataBlockUnmaskPolicyError(ZeroMaximumDataBlockBytes())
            .hashCode);
    expect(const RsaPssDataBlockUnmaskError(EmptyMaskedDataBlock()),
        const RsaPssDataBlockUnmaskError(EmptyMaskedDataBlock()));
    expect(const RsaPssDataBlockUnmaskError(EmptyMaskedDataBlock()).hashCode,
        const RsaPssDataBlockUnmaskError(EmptyMaskedDataBlock()).hashCode);
    expect(const RsaPssDataBlockUnmaskError(EmptyMaskedDataBlock()),
        isNot(const RsaPssDataBlockUnmaskError(OutputLengthMismatch())));
    expect(const RsaPssDataBlockUnmaskPolicyError(ZeroMaximumDataBlockBytes()),
        isNot('an error'));
  });

  test('policy_value_semantics', () {
    expect(RsaPssDataBlockUnmaskPolicy(4), RsaPssDataBlockUnmaskPolicy(4));
    expect(RsaPssDataBlockUnmaskPolicy(4).hashCode,
        RsaPssDataBlockUnmaskPolicy(4).hashCode);
    expect(
        RsaPssDataBlockUnmaskPolicy(4), isNot(RsaPssDataBlockUnmaskPolicy(5)));
    expect(RsaPssDataBlockUnmaskPolicy(4), isNot('a policy'));
  });

  test('policy_rendering_is_byte_exact', () {
    expect(RsaPssDataBlockUnmaskPolicy(4).toString(),
        'RsaPssDataBlockUnmaskPolicy { maximum_data_block_bytes: 4 }');
  });

  test('negative_ceiling_rejected', () {
    expect(() => RsaPssDataBlockUnmaskPolicy(-1), throwsA(isArgumentError));
  });

  test('negative_unused_bits_report_invalid', () {
    // RFC 8017 permits zero through seven; a negative count is
    // outside that range exactly like 8, so it reports the same
    // kind (the reference's `u8` cannot express it).
    final policy = RsaPssDataBlockUnmaskPolicy(4);
    final output = Uint8List.fromList(List.filled(3, 0xa5));
    try {
      unmaskRsaPssDataBlock(Uint8List.fromList([1, 1, 1]),
          Uint8List.fromList([2, 2, 2]), output, -1, policy);
      fail('expected InvalidUnusedHighBits');
    } on RsaPssDataBlockUnmaskError catch (e) {
      expect(e.kind, const InvalidUnusedHighBits());
    }
    expect(output, List.filled(3, 0xa5));
  });

  test('check_order_empty_before_policy', () {
    // Empty input under a zero-length-tolerant... no: empty always
    // reports EmptyMaskedDataBlock, even when the policy would
    // also fail (it cannot — policies are positive — but empty
    // still precedes the ceiling check textually).
    final policy = RsaPssDataBlockUnmaskPolicy(1);
    try {
      unmaskRsaPssDataBlock(
          Uint8List(0), Uint8List(0), Uint8List(0), 0, policy);
      fail('expected EmptyMaskedDataBlock');
    } on RsaPssDataBlockUnmaskError catch (e) {
      expect(e.kind, const EmptyMaskedDataBlock());
    }
  });

  test('check_order_mask_before_output_before_bits', () {
    final policy = RsaPssDataBlockUnmaskPolicy(8);
    // Mask and output both wrong: mask wins.
    try {
      unmaskRsaPssDataBlock(Uint8List.fromList([1, 1, 1]),
          Uint8List.fromList([2, 2]), Uint8List(5), 0, policy);
      fail('expected DataBlockMaskLengthMismatch');
    } on RsaPssDataBlockUnmaskError catch (e) {
      expect(e.kind, const DataBlockMaskLengthMismatch());
    }
    // Output and bits both wrong: output wins.
    try {
      unmaskRsaPssDataBlock(Uint8List.fromList([1, 1, 1]),
          Uint8List.fromList([2, 2, 2]), Uint8List(5), 9, policy);
      fail('expected OutputLengthMismatch');
    } on RsaPssDataBlockUnmaskError catch (e) {
      expect(e.kind, const OutputLengthMismatch());
    }
  });

  test('evidence_aliases_the_output', () {
    final policy = RsaPssDataBlockUnmaskPolicy(4);
    final output = Uint8List(4);
    final unmasked = unmaskRsaPssDataBlock(Uint8List.fromList([1, 2, 3, 4]),
        Uint8List.fromList([4, 3, 2, 1]), output, 0, policy);
    expect(unmasked.dataBlock, [5, 1, 1, 5]);
    // No copy: the evidence borrows the caller's buffer.
    output[0] = 0xFF;
    expect(unmasked.dataBlock[0], 0xFF);
  });

  test('zero_unused_bits_leaves_first_octet_whole', () {
    final policy = RsaPssDataBlockUnmaskPolicy(1);
    final output = Uint8List(1);
    final unmasked = unmaskRsaPssDataBlock(
        Uint8List.fromList([0xff]), Uint8List(1), output, 0, policy);
    expect(unmasked.dataBlock, [0xff]);
  });

  test('seven_unused_bits_keeps_only_the_low_bit', () {
    final policy = RsaPssDataBlockUnmaskPolicy(1);
    final output = Uint8List(1);
    final unmasked = unmaskRsaPssDataBlock(
        Uint8List.fromList([0xff]), Uint8List(1), output, 7, policy);
    expect(unmasked.dataBlock, [0x01]);
  });
}
