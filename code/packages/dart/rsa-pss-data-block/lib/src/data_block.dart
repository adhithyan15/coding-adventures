/// Bounded RSA-PSS data-block validation.
///
/// The Dart lane of the Rust `rsa-pss-data-block` crate. After
/// MGF1 unmasking and high-bit clearing, RFC 8017 EMSA-PSS
/// verification requires `DB = PS || 0x01 || salt`, where every
/// octet in `PS` is zero. This library validates only that
/// public structure under a caller-owned bound.
///
/// It does not run MGF1, clear high bits, hash a message,
/// compare `H`, perform RSA arithmetic, or establish a
/// signature verdict.
library;

import 'dart:typed_data';

/// RFC 8017 EMSA-PSS's separator between `PS` and the salt.
const rsaPssDataBlockDelimiter = 0x01;

/// Stable invalid-policy categories that retain no caller-supplied values.
sealed class RsaPssDataBlockPolicyErrorKind {
  const RsaPssDataBlockPolicyErrorKind();

  /// The Rust `{:?}` spelling, for the byte-exact
  /// [RsaPssDataBlockPolicyError] rendering.
  String get _debug;
}

/// A zero ceiling admits no data block.
final class ZeroMaximumDataBlockBytes extends RsaPssDataBlockPolicyErrorKind {
  const ZeroMaximumDataBlockBytes();

  @override
  String get _debug => 'ZeroMaximumDataBlockBytes';

  @override
  bool operator ==(Object other) => other is ZeroMaximumDataBlockBytes;

  @override
  int get hashCode => 0;
}

/// The selected salt plus its delimiter cannot be represented.
final class LengthOverflow extends RsaPssDataBlockPolicyErrorKind {
  const LengthOverflow();

  @override
  String get _debug => 'LengthOverflow';

  @override
  bool operator ==(Object other) => other is LengthOverflow;

  @override
  int get hashCode => 1;
}

/// The ceiling cannot hold the selected salt and delimiter.
final class MaximumDataBlockTooSmall extends RsaPssDataBlockPolicyErrorKind {
  const MaximumDataBlockTooSmall();

  @override
  String get _debug => 'MaximumDataBlockTooSmall';

  @override
  bool operator ==(Object other) => other is MaximumDataBlockTooSmall;

  @override
  int get hashCode => 2;
}

/// A redacted policy-construction failure.
///
/// Thrown (rather than returned) following the lane convention
/// for the reference's `Result<_, RsaPssDataBlockPolicyError>`.
final class RsaPssDataBlockPolicyError implements Exception {
  const RsaPssDataBlockPolicyError(this.kind);

  /// Return the stable redacted failure category.
  final RsaPssDataBlockPolicyErrorKind kind;

  @override
  bool operator ==(Object other) =>
      other is RsaPssDataBlockPolicyError && other.kind == kind;

  @override
  int get hashCode => kind.hashCode;

  @override
  String toString() => 'RSA-PSS data-block policy error ${kind._debug}';
}

/// Validated public sizing policy for one selected RSA-PSS salt profile.
final class RsaPssDataBlockPolicy {
  const RsaPssDataBlockPolicy._({
    required this.saltLength,
    required this.maximumDataBlockBytes,
    required this.minimumDataBlockBytes,
  });

  /// Validate a selected salt length and public data-block work ceiling.
  ///
  /// A zero-length salt is valid. The minimum data block contains
  /// the delimiter followed by the selected salt and may have an
  /// empty `PS`. Negative salt lengths are unrepresentable as the
  /// reference `usize` and throw [ArgumentError]; a zero ceiling
  /// throws [ZeroMaximumDataBlockBytes], like the reference.
  /// [LengthOverflow] needs `salt_length == u64::MAX`, which
  /// Dart's `int` cannot express, so the variant survives only
  /// as a type with exact rendering tests.
  factory RsaPssDataBlockPolicy(int saltLength, int maximumDataBlockBytes) {
    if (maximumDataBlockBytes <= 0) {
      throw const RsaPssDataBlockPolicyError(ZeroMaximumDataBlockBytes());
    }
    if (saltLength < 0) {
      throw ArgumentError.value(
          saltLength, 'saltLength', 'must not be negative');
    }
    // NOTE: `maximum < salt + 1` is spelled without the addition
    // so no overflow arm is needed: over non-negative values it is
    // exactly `salt >= maximum`. The reference's `checked_add`
    // overflow arm only fires at `salt == u64::MAX`, which is
    // unrepresentable here (the lane-59/60 dead-arm precedent).
    if (saltLength >= maximumDataBlockBytes) {
      throw const RsaPssDataBlockPolicyError(MaximumDataBlockTooSmall());
    }
    return RsaPssDataBlockPolicy._(
      saltLength: saltLength,
      maximumDataBlockBytes: maximumDataBlockBytes,
      minimumDataBlockBytes: saltLength + 1,
    );
  }

  /// Return the selected salt length.
  final int saltLength;

  /// Return the caller-owned data-block work ceiling.
  final int maximumDataBlockBytes;

  /// Return the minimum data-block width allowed by the selected salt.
  final int minimumDataBlockBytes;

  @override
  bool operator ==(Object other) =>
      other is RsaPssDataBlockPolicy &&
      other.saltLength == saltLength &&
      other.maximumDataBlockBytes == maximumDataBlockBytes &&
      other.minimumDataBlockBytes == minimumDataBlockBytes;

  @override
  int get hashCode =>
      Object.hash(saltLength, maximumDataBlockBytes, minimumDataBlockBytes);

  @override
  String toString() => 'RsaPssDataBlockPolicy { salt_length: $saltLength, '
      'maximum_data_block_bytes: $maximumDataBlockBytes, '
      'minimum_data_block_bytes: $minimumDataBlockBytes }';
}

/// Stable validation-failure categories that retain no caller bytes or lengths.
sealed class RsaPssDataBlockErrorKind {
  const RsaPssDataBlockErrorKind();

  /// The Rust `{:?}` spelling, for the byte-exact
  /// [RsaPssDataBlockError] rendering.
  String get _debug;
}

/// The input exceeds the caller-owned work ceiling.
final class DataBlockTooLongForPolicy extends RsaPssDataBlockErrorKind {
  const DataBlockTooLongForPolicy();

  @override
  String get _debug => 'DataBlockTooLongForPolicy';

  @override
  bool operator ==(Object other) => other is DataBlockTooLongForPolicy;

  @override
  int get hashCode => 0;
}

/// The input cannot hold the selected salt and delimiter.
final class DataBlockTooShortForSalt extends RsaPssDataBlockErrorKind {
  const DataBlockTooShortForSalt();

  @override
  String get _debug => 'DataBlockTooShortForSalt';

  @override
  bool operator ==(Object other) => other is DataBlockTooShortForSalt;

  @override
  int get hashCode => 1;
}

/// At least one octet in `PS` is nonzero.
final class NonzeroPaddingString extends RsaPssDataBlockErrorKind {
  const NonzeroPaddingString();

  @override
  String get _debug => 'NonzeroPaddingString';

  @override
  bool operator ==(Object other) => other is NonzeroPaddingString;

  @override
  int get hashCode => 2;
}

/// The separator before the salt is not `0x01`.
final class InvalidDelimiter extends RsaPssDataBlockErrorKind {
  const InvalidDelimiter();

  @override
  String get _debug => 'InvalidDelimiter';

  @override
  bool operator ==(Object other) => other is InvalidDelimiter;

  @override
  int get hashCode => 3;
}

/// A redacted RSA-PSS data-block validation failure.
///
/// Thrown (rather than returned) following the lane convention
/// for the reference's `Result<_, RsaPssDataBlockError>`.
final class RsaPssDataBlockError implements Exception {
  const RsaPssDataBlockError(this.kind);

  /// Return the stable redacted failure category.
  final RsaPssDataBlockErrorKind kind;

  @override
  bool operator ==(Object other) =>
      other is RsaPssDataBlockError && other.kind == kind;

  @override
  int get hashCode => kind.hashCode;

  @override
  String toString() => 'RSA-PSS data-block error ${kind._debug}';
}

/// Borrowed evidence that one public unmasked PSS data block is canonical.
///
/// Both views borrow the validated input (never copied), like
/// the reference's borrows.
final class ValidatedRsaPssDataBlock {
  const ValidatedRsaPssDataBlock._({
    required this.dataBlock,
    required this.salt,
    required this.paddingStringLength,
  });

  /// Return the complete exact unmasked data block.
  final Uint8List dataBlock;

  /// Return the exact borrowed salt selected by policy.
  final Uint8List salt;

  /// Return the number of leading zero octets proven to form `PS`.
  final int paddingStringLength;

  /// Bare redacted rendering, byte-exact with the reference's
  /// `Debug` impl.
  @override
  String toString() => 'ValidatedRsaPssDataBlock';
}

/// Validate one exact unmasked RFC 8017 EMSA-PSS data block.
///
/// The caller must first run the selected MGF1 operation and
/// clear the unused high bits required by `emBits`. This
/// function validates only the resulting `PS || 0x01 || salt`
/// structure and returns the selected salt by borrowing.
ValidatedRsaPssDataBlock validateRsaPssDataBlock(
  Uint8List dataBlock,
  RsaPssDataBlockPolicy policy,
) {
  if (dataBlock.length > policy.maximumDataBlockBytes) {
    throw const RsaPssDataBlockError(DataBlockTooLongForPolicy());
  }
  if (dataBlock.length < policy.minimumDataBlockBytes) {
    throw const RsaPssDataBlockError(DataBlockTooShortForSalt());
  }

  final delimiterIndex = dataBlock.length - policy.saltLength - 1;
  for (var index = 0; index < delimiterIndex; index++) {
    if (dataBlock[index] != 0) {
      throw const RsaPssDataBlockError(NonzeroPaddingString());
    }
  }
  if (dataBlock[delimiterIndex] != rsaPssDataBlockDelimiter) {
    throw const RsaPssDataBlockError(InvalidDelimiter());
  }

  return ValidatedRsaPssDataBlock._(
    dataBlock: dataBlock,
    salt: Uint8List.sublistView(dataBlock, delimiterIndex + 1),
    paddingStringLength: delimiterIndex,
  );
}
