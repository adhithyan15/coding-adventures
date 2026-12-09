/// Mirror tests for `coding_adventures_rsa_pss_data_block_unmask`:
/// the reference
/// `rsa-pss-data-block-unmask/tests/rsa_pss_data_block_unmask.rs`
/// suite, ported 1:1.
///
/// One adaptation: the reference pins both `Debug` and `Display`
/// for its error types, but Dart has a single rendering channel,
/// so the error `toString`s carry the `Display` text (the
/// user-facing one, per lane convention); both renderings carry
/// exactly the kind.
library;

import 'dart:typed_data';

import 'package:coding_adventures_rsa_pss_data_block_unmask/rsa_pss_data_block_unmask.dart';
import 'package:test/test.dart';

void main() {
  test('unmasks_complete_data_block_and_clears_high_bits', () {
    final masked = Uint8List.fromList([0x80, 0xaa, 0x55, 0xff]);
    final mask = Uint8List.fromList([0xff, 0x0f, 0xf0, 0x0f]);
    final output = Uint8List.fromList(List.filled(4, 0xa5));
    final policy = RsaPssDataBlockUnmaskPolicy(4);

    final unmasked = unmaskRsaPssDataBlock(masked, mask, output, 1, policy);
    expect(unmasked.dataBlock, [0x7f, 0xa5, 0xa5, 0xf0]);
    expect(unmasked.unusedHighBits, 1);
    expect(unmasked.toString(), 'UnmaskedRsaPssDataBlock');
  });

  test('supports_every_valid_unused_high_bit_count', () {
    final policy = RsaPssDataBlockUnmaskPolicy(1);
    for (var unusedHighBits = 0; unusedHighBits <= 7; unusedHighBits++) {
      final output = Uint8List(1);
      final unmasked = unmaskRsaPssDataBlock(Uint8List.fromList([0xff]),
          Uint8List(1), output, unusedHighBits, policy);
      expect(unmasked.dataBlock, [0xff >> unusedHighBits]);
      expect(unmasked.unusedHighBits, unusedHighBits);
    }
  });

  test('policy_reports_and_enforces_public_ceiling', () {
    final policy = RsaPssDataBlockUnmaskPolicy(3);
    expect(policy.maximumDataBlockBytes, 3);

    final output = Uint8List.fromList(List.filled(4, 0xa5));
    try {
      unmaskRsaPssDataBlock(Uint8List(4), Uint8List(4), output, 0, policy);
      fail('expected MaskedDataBlockTooLongForPolicy');
    } on RsaPssDataBlockUnmaskError catch (e) {
      expect(e.kind, const MaskedDataBlockTooLongForPolicy());
    }
    expect(output, List.filled(4, 0xa5));
  });

  test('policy_rejects_zero_ceiling', () {
    try {
      RsaPssDataBlockUnmaskPolicy(0);
      fail('expected ZeroMaximumDataBlockBytes');
    } on RsaPssDataBlockUnmaskPolicyError catch (e) {
      expect(e.kind, const ZeroMaximumDataBlockBytes());
    }
  });

  test('rejects_empty_input_before_modifying_output', () {
    final policy = RsaPssDataBlockUnmaskPolicy(4);
    final output = Uint8List.fromList([0xa5]);
    try {
      unmaskRsaPssDataBlock(Uint8List(0), Uint8List(0), output, 0, policy);
      fail('expected EmptyMaskedDataBlock');
    } on RsaPssDataBlockUnmaskError catch (e) {
      expect(e.kind, const EmptyMaskedDataBlock());
    }
    expect(output, [0xa5]);
  });

  test('rejects_mask_length_before_modifying_output', () {
    final policy = RsaPssDataBlockUnmaskPolicy(4);
    for (final mask in [
      [0, 0],
      [0, 0, 0, 0]
    ]) {
      final output = Uint8List.fromList(List.filled(3, 0xa5));
      try {
        unmaskRsaPssDataBlock(Uint8List.fromList([1, 1, 1]),
            Uint8List.fromList(mask), output, 0, policy);
        fail('expected DataBlockMaskLengthMismatch');
      } on RsaPssDataBlockUnmaskError catch (e) {
        expect(e.kind, const DataBlockMaskLengthMismatch());
      }
      expect(output, List.filled(3, 0xa5));
    }
  });

  test('rejects_output_length_before_modifying_output', () {
    final policy = RsaPssDataBlockUnmaskPolicy(4);
    for (final outputLength in [2, 4]) {
      final output = Uint8List.fromList(List.filled(outputLength, 0xa5));
      try {
        unmaskRsaPssDataBlock(Uint8List.fromList([1, 1, 1]),
            Uint8List.fromList([2, 2, 2]), output, 0, policy);
        fail('expected OutputLengthMismatch');
      } on RsaPssDataBlockUnmaskError catch (e) {
        expect(e.kind, const OutputLengthMismatch());
      }
      expect(output.every((octet) => octet == 0xa5), isTrue);
    }
  });

  test('rejects_invalid_unused_high_bits_before_modifying_output', () {
    final policy = RsaPssDataBlockUnmaskPolicy(4);
    final output = Uint8List.fromList(List.filled(3, 0xa5));
    try {
      unmaskRsaPssDataBlock(Uint8List.fromList([1, 1, 1]),
          Uint8List.fromList([2, 2, 2]), output, 8, policy);
      fail('expected InvalidUnusedHighBits');
    } on RsaPssDataBlockUnmaskError catch (e) {
      expect(e.kind, const InvalidUnusedHighBits());
    }
    expect(output, List.filled(3, 0xa5));
  });

  test('errors_are_stable_and_redacted', () {
    RsaPssDataBlockUnmaskPolicyError policyError;
    try {
      RsaPssDataBlockUnmaskPolicy(0);
      throw StateError('unreachable');
    } on RsaPssDataBlockUnmaskPolicyError catch (e) {
      policyError = e;
    }
    expect(policyError.toString(),
        'RSA-PSS data-block-unmask policy error ZeroMaximumDataBlockBytes');

    final policy = RsaPssDataBlockUnmaskPolicy(4);
    final output = Uint8List.fromList(List.filled(3, 0xa5));
    try {
      unmaskRsaPssDataBlock(Uint8List.fromList([0x7d, 0x7d, 0x7d]),
          Uint8List.fromList([0x7e, 0x7e]), output, 0, policy);
      fail('expected DataBlockMaskLengthMismatch');
    } on RsaPssDataBlockUnmaskError catch (e) {
      expect(e.toString(),
          'RSA-PSS data-block-unmask error DataBlockMaskLengthMismatch');
      for (final rendered in [policyError.toString(), e.toString()]) {
        expect(rendered, isNot(contains('0x7d')));
        expect(rendered, isNot(contains('0x7e')));
      }
    }
  });
}
