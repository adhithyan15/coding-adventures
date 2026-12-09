/// Bounded RSA-PSS data-block unmasking.
///
/// The Dart lane of the Rust `rsa-pss-data-block-unmask` crate.
/// RFC 8017 EMSA-PSS verification derives `DB` by XORing the
/// complete `maskedDB` field with an equal-length MGF1 mask, then
/// clearing the unused high bits required by `emBits`; this
/// library performs only that public-byte transformation in
/// caller-owned memory under a caller-owned byte ceiling.
library;

import 'dart:typed_data';

/// Stable invalid-policy categories that retain no caller-supplied values.
sealed class RsaPssDataBlockUnmaskPolicyErrorKind {
  const RsaPssDataBlockUnmaskPolicyErrorKind();
}

/// A zero ceiling admits no data block.
final class ZeroMaximumDataBlockBytes
    extends RsaPssDataBlockUnmaskPolicyErrorKind {
  const ZeroMaximumDataBlockBytes();

  @override
  bool operator ==(Object other) => other is ZeroMaximumDataBlockBytes;

  @override
  int get hashCode => 0;
}

/// A redacted data-block-unmask policy-construction failure.
///
/// Thrown (rather than returned) following the lane convention
/// for the reference's `Result<_, RsaPssDataBlockUnmaskPolicyError>`.
final class RsaPssDataBlockUnmaskPolicyError implements Exception {
  const RsaPssDataBlockUnmaskPolicyError(this.kind);

  final RsaPssDataBlockUnmaskPolicyErrorKind kind;

  @override
  bool operator ==(Object other) =>
      other is RsaPssDataBlockUnmaskPolicyError && other.kind == kind;

  @override
  int get hashCode => kind.hashCode;

  /// The reference's `Display` rendering (Dart has a single
  /// rendering channel, so `Display` wins over `Debug` as the
  /// user-facing one; both carry exactly the kind).
  @override
  String toString() =>
      'RSA-PSS data-block-unmask policy error ${_kindName(kind)}';

  static String _kindName(RsaPssDataBlockUnmaskPolicyErrorKind kind) =>
      switch (kind) {
        ZeroMaximumDataBlockBytes() => 'ZeroMaximumDataBlockBytes',
      };
}

/// Validated public work policy for one RSA-PSS data-block unmask operation.
final class RsaPssDataBlockUnmaskPolicy {
  const RsaPssDataBlockUnmaskPolicy._(this.maximumDataBlockBytes);

  /// Validate a public data-block byte ceiling.
  ///
  /// Throws [ArgumentError] for a negative ceiling, which the
  /// reference's `usize` cannot represent.
  factory RsaPssDataBlockUnmaskPolicy(int maximumDataBlockBytes) {
    if (maximumDataBlockBytes < 0) {
      throw ArgumentError.value(maximumDataBlockBytes, 'maximumDataBlockBytes',
          'must not be negative');
    }
    if (maximumDataBlockBytes == 0) {
      throw const RsaPssDataBlockUnmaskPolicyError(ZeroMaximumDataBlockBytes());
    }
    return RsaPssDataBlockUnmaskPolicy._(maximumDataBlockBytes);
  }

  /// The caller-owned data-block work ceiling.
  final int maximumDataBlockBytes;

  @override
  bool operator ==(Object other) =>
      other is RsaPssDataBlockUnmaskPolicy &&
      other.maximumDataBlockBytes == maximumDataBlockBytes;

  @override
  int get hashCode => maximumDataBlockBytes.hashCode;

  @override
  String toString() =>
      'RsaPssDataBlockUnmaskPolicy { maximum_data_block_bytes: '
      '$maximumDataBlockBytes }';
}

/// Stable unmask failures that retain no caller bytes or lengths.
sealed class RsaPssDataBlockUnmaskErrorKind {
  const RsaPssDataBlockUnmaskErrorKind();
}

/// The complete `maskedDB` input is empty.
final class EmptyMaskedDataBlock extends RsaPssDataBlockUnmaskErrorKind {
  const EmptyMaskedDataBlock();

  @override
  bool operator ==(Object other) => other is EmptyMaskedDataBlock;

  @override
  int get hashCode => 0;
}

/// The input exceeds the caller-owned work ceiling.
final class MaskedDataBlockTooLongForPolicy
    extends RsaPssDataBlockUnmaskErrorKind {
  const MaskedDataBlockTooLongForPolicy();

  @override
  bool operator ==(Object other) => other is MaskedDataBlockTooLongForPolicy;

  @override
  int get hashCode => 1;
}

/// The MGF1 mask length differs from the complete `maskedDB` length.
final class DataBlockMaskLengthMismatch extends RsaPssDataBlockUnmaskErrorKind {
  const DataBlockMaskLengthMismatch();

  @override
  bool operator ==(Object other) => other is DataBlockMaskLengthMismatch;

  @override
  int get hashCode => 2;
}

/// The caller-owned output length differs from the complete input length.
final class OutputLengthMismatch extends RsaPssDataBlockUnmaskErrorKind {
  const OutputLengthMismatch();

  @override
  bool operator ==(Object other) => other is OutputLengthMismatch;

  @override
  int get hashCode => 3;
}

/// RFC 8017 permits between zero and seven unused high bits.
final class InvalidUnusedHighBits extends RsaPssDataBlockUnmaskErrorKind {
  const InvalidUnusedHighBits();

  @override
  bool operator ==(Object other) => other is InvalidUnusedHighBits;

  @override
  int get hashCode => 4;
}

/// A redacted RSA-PSS data-block-unmask failure.
///
/// Thrown (rather than returned) following the lane convention
/// for the reference's `Result<_, RsaPssDataBlockUnmaskError>`.
final class RsaPssDataBlockUnmaskError implements Exception {
  const RsaPssDataBlockUnmaskError(this.kind);

  final RsaPssDataBlockUnmaskErrorKind kind;

  @override
  bool operator ==(Object other) =>
      other is RsaPssDataBlockUnmaskError && other.kind == kind;

  @override
  int get hashCode => kind.hashCode;

  /// The reference's `Display` rendering (see
  /// [RsaPssDataBlockUnmaskPolicyError.toString] for the
  /// `Display`-over-`Debug` convention).
  @override
  String toString() => 'RSA-PSS data-block-unmask error ${_kindName(kind)}';

  static String _kindName(RsaPssDataBlockUnmaskErrorKind kind) =>
      switch (kind) {
        EmptyMaskedDataBlock() => 'EmptyMaskedDataBlock',
        MaskedDataBlockTooLongForPolicy() => 'MaskedDataBlockTooLongForPolicy',
        DataBlockMaskLengthMismatch() => 'DataBlockMaskLengthMismatch',
        OutputLengthMismatch() => 'OutputLengthMismatch',
        InvalidUnusedHighBits() => 'InvalidUnusedHighBits',
      };
}

/// Borrowed evidence retaining one complete unmasked RSA-PSS data block.
///
/// The view borrows the caller's output (never copied), like the
/// reference's borrow. It proves only that the complete XOR and
/// required high-bit clear were applied; it proves no data-block
/// structure, hash, RSA signature, certificate, or trust verdict.
final class UnmaskedRsaPssDataBlock {
  const UnmaskedRsaPssDataBlock._({
    required this.dataBlock,
    required this.unusedHighBits,
  });

  /// The complete unmasked data-block bytes.
  final Uint8List dataBlock;

  /// The number of high bits cleared in the first output octet.
  final int unusedHighBits;

  /// Redacted, exactly like the reference's `Debug` impl.
  @override
  String toString() => 'UnmaskedRsaPssDataBlock';
}

/// Unmask one complete RFC 8017 EMSA-PSS data block.
///
/// All lengths and the public unused-bit count are validated
/// before [output] is modified. Success writes
/// `maskedDataBlock XOR dataBlockMask` across the complete
/// output, then clears the selected high bits of its first
/// octet. A negative [unusedHighBits] is outside RFC 8017's
/// zero-to-seven range and reports [InvalidUnusedHighBits],
/// exactly like an oversized count. This API makes no
/// constant-time guarantee; RSA-PSS verification values are
/// public.
UnmaskedRsaPssDataBlock unmaskRsaPssDataBlock(
    Uint8List maskedDataBlock,
    Uint8List dataBlockMask,
    Uint8List output,
    int unusedHighBits,
    RsaPssDataBlockUnmaskPolicy policy) {
  if (maskedDataBlock.isEmpty) {
    throw const RsaPssDataBlockUnmaskError(EmptyMaskedDataBlock());
  }
  if (maskedDataBlock.length > policy.maximumDataBlockBytes) {
    throw const RsaPssDataBlockUnmaskError(MaskedDataBlockTooLongForPolicy());
  }
  if (dataBlockMask.length != maskedDataBlock.length) {
    throw const RsaPssDataBlockUnmaskError(DataBlockMaskLengthMismatch());
  }
  if (output.length != maskedDataBlock.length) {
    throw const RsaPssDataBlockUnmaskError(OutputLengthMismatch());
  }
  if (unusedHighBits < 0 || unusedHighBits > 7) {
    throw const RsaPssDataBlockUnmaskError(InvalidUnusedHighBits());
  }

  for (var i = 0; i < output.length; i++) {
    output[i] = maskedDataBlock[i] ^ dataBlockMask[i];
  }
  output[0] &= 0xFF >> unusedHighBits;

  return UnmaskedRsaPssDataBlock._(
    dataBlock: output,
    unusedHighBits: unusedHighBits,
  );
}
