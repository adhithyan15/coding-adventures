// SPDX-License-Identifier: Apache-2.0
//
// Exact EMSA-PSS SHA-384 encoded messages: validate one complete
// recovered encoded message against one expected digest for the
// fixed SHA-384 / MGF1-SHA-384 / 48-byte-salt / 0xbc profile.
//
// This library performs no RSA arithmetic and grants no
// signature, certificate, TLS, HTTP, OAuth, or network authority
// by itself.

import 'dart:typed_data';

import 'package:coding_adventures_rsa_pss_encoded_message_layout/rsa_pss_encoded_message_layout.dart'
    as layout;
import 'package:coding_adventures_rsa_pss_mgf1_sha384/rsa_pss_mgf1_sha384.dart'
    as mgf1;
import 'package:coding_adventures_sha384/sha384.dart';

/// SHA-384 and this fixed PSS profile both use 48 octets.
const int sha384DigestLength = 48;

/// This reviewed profile requires salt length to equal SHA-384 output length.
const int sha384PssSaltLength = sha384DigestLength;

/// Eight zero octets, one message digest, and one salt are hashed as `M'`.
const int _pssHashInputLength = 8 + sha384DigestLength + sha384PssSaltLength;

/// Stable invalid-limits categories retaining no caller values.
sealed class RsaPssSha384LimitsErrorKind {
  const RsaPssSha384LimitsErrorKind();
}

/// The encoded-message ceiling failed layout-policy validation.
final class Sha384LimitsLayout extends RsaPssSha384LimitsErrorKind {
  const Sha384LimitsLayout(this.kind);

  final layout.RsaPssEncodedMessageLayoutPolicyErrorKind kind;

  @override
  bool operator ==(Object other) =>
      other is Sha384LimitsLayout && other.kind == kind;

  @override
  int get hashCode => kind.hashCode;
}

/// The encoded-message ceiling failed MGF1-limits validation.
final class Sha384LimitsMaskGeneration extends RsaPssSha384LimitsErrorKind {
  const Sha384LimitsMaskGeneration(this.kind);

  final mgf1.Mgf1Sha384LimitsErrorKind kind;

  @override
  bool operator ==(Object other) =>
      other is Sha384LimitsMaskGeneration && other.kind == kind;

  @override
  int get hashCode => kind.hashCode;
}

/// A redacted invalid-limits error.
final class RsaPssSha384LimitsError implements Exception {
  const RsaPssSha384LimitsError(this.kind);

  final RsaPssSha384LimitsErrorKind kind;

  @override
  bool operator ==(Object other) =>
      other is RsaPssSha384LimitsError && other.kind == kind;

  @override
  int get hashCode => kind.hashCode;

  /// The reference's `Display` rendering (Dart has a single
  /// rendering channel, so `Display` wins over `Debug` as the
  /// user-facing one; both carry exactly the kind).
  @override
  String toString() => 'RSA-PSS SHA-384 limits error ${_kindName(kind)}';

  static String _kindName(RsaPssSha384LimitsErrorKind kind) => switch (kind) {
        Sha384LimitsLayout(:final kind) => 'Layout(${_layoutPolicyName(kind)})',
        Sha384LimitsMaskGeneration(:final kind) =>
          'MaskGeneration(${_mgf1LimitsName(kind)})',
      };

  /// The dependency lanes keep their Rust `{:?}` spellings in
  /// library-private getters, so this lane re-spells the payload
  /// here. The switches are exhaustive: a new dependency kind is a
  /// compile error here, never a silent mis-rendering.
  static String _layoutPolicyName(
          layout.RsaPssEncodedMessageLayoutPolicyErrorKind kind) =>
      switch (kind) {
        layout.ZeroHashLength() => 'ZeroHashLength',
        layout.ZeroMaximumEncodedMessageBytes() =>
          'ZeroMaximumEncodedMessageBytes',
        layout.LengthOverflow() => 'LengthOverflow',
        layout.MaximumEncodedMessageTooSmall() =>
          'MaximumEncodedMessageTooSmall',
      };

  static String _mgf1LimitsName(mgf1.Mgf1Sha384LimitsErrorKind kind) =>
      switch (kind) {
        mgf1.ZeroMaximumMaskBytes() => 'ZeroMaximumMaskBytes',
        mgf1.MaximumMaskTooLong() => 'MaximumMaskTooLong',
      };
}

/// Validated public work limits for one fixed-profile verdict.
final class RsaPssSha384Limits {
  const RsaPssSha384Limits._({
    required this.layoutPolicy,
    required this.maskGeneration,
  });

  /// Validate one encoded-message ceiling for both layout and MGF1 work.
  ///
  /// Layout is validated before mask generation, exactly as in the
  /// reference. A non-positive ceiling fails layout validation
  /// first, so this factory never throws [ArgumentError].
  factory RsaPssSha384Limits(int maximumEncodedMessageBytes) {
    final layoutPolicy = _layoutPolicy(maximumEncodedMessageBytes);
    final maskGeneration = _maskGeneration(maximumEncodedMessageBytes);
    return RsaPssSha384Limits._(
      layoutPolicy: layoutPolicy,
      maskGeneration: maskGeneration,
    );
  }

  static layout.RsaPssEncodedMessageLayoutPolicy _layoutPolicy(
      int maximumEncodedMessageBytes) {
    try {
      return layout.RsaPssEncodedMessageLayoutPolicy(
        sha384DigestLength,
        sha384PssSaltLength,
        maximumEncodedMessageBytes,
      );
    } on layout.RsaPssEncodedMessageLayoutPolicyError catch (error) {
      throw RsaPssSha384LimitsError(Sha384LimitsLayout(error.kind));
    }
  }

  static mgf1.Mgf1Sha384Limits _maskGeneration(int maximumEncodedMessageBytes) {
    try {
      return mgf1.Mgf1Sha384Limits(maximumEncodedMessageBytes);
    } on mgf1.Mgf1Sha384LimitsError catch (error) {
      throw RsaPssSha384LimitsError(Sha384LimitsMaskGeneration(error.kind));
    }
  }

  final layout.RsaPssEncodedMessageLayoutPolicy layoutPolicy;
  final mgf1.Mgf1Sha384Limits maskGeneration;

  /// Return the caller-selected encoded-message ceiling.
  int get maximumEncodedMessageBytes => layoutPolicy.maximumEncodedMessageBytes;

  // Both policies are pure functions of the ceiling, so ceiling
  // equality is exactly structural equality (comparing both
  // policies would leave a provably-dead arm: equal ceilings
  // imply equal policies on both sides).
  @override
  bool operator ==(Object other) =>
      other is RsaPssSha384Limits &&
      other.maximumEncodedMessageBytes == maximumEncodedMessageBytes;

  @override
  int get hashCode => maximumEncodedMessageBytes.hashCode;

  /// Byte-exact with the reference's derived `Debug`, nesting the
  /// dependency lanes' own `Debug` mirrors.
  @override
  String toString() => 'RsaPssSha384Limits { layout: $layoutPolicy, '
      'mask_generation: $maskGeneration }';
}

/// Stable encoded-message failures retaining no caller bytes or offsets.
sealed class RsaPssSha384ErrorKind {
  const RsaPssSha384ErrorKind();
}

/// The recovered message failed outer-layout validation.
final class Sha384Layout extends RsaPssSha384ErrorKind {
  const Sha384Layout(this.kind);

  final layout.RsaPssEncodedMessageLayoutErrorKind kind;

  @override
  bool operator ==(Object other) => other is Sha384Layout && other.kind == kind;

  @override
  int get hashCode => kind.hashCode;
}

/// The scratch length differs from the decoded `maskedDB` length.
final class DataBlockScratchLengthMismatch extends RsaPssSha384ErrorKind {
  const DataBlockScratchLengthMismatch();

  @override
  bool operator ==(Object other) => other is DataBlockScratchLengthMismatch;

  @override
  int get hashCode => 0;
}

/// Mask expansion failed (unreachable under these limits; the kind
/// exists because the reference's `Result` carries it).
final class Sha384MaskGeneration extends RsaPssSha384ErrorKind {
  const Sha384MaskGeneration(this.kind);

  final mgf1.Mgf1Sha384ErrorKind kind;

  // The payload currently has a single inhabitant, so the
  // comparison routes through an exhaustive switch: a future MGF1
  // error kind breaks compilation here instead of silently
  // equating distinct payloads.
  @override
  bool operator ==(Object other) => switch (other) {
        Sha384MaskGeneration(:final kind) => _sameKind(kind, this.kind),
        _ => false,
      };

  @override
  int get hashCode => kind.hashCode;

  static bool _sameKind(
          mgf1.Mgf1Sha384ErrorKind a, mgf1.Mgf1Sha384ErrorKind b) =>
      switch ((a, b)) {
        (mgf1.MaskTooLongForPolicy(), mgf1.MaskTooLongForPolicy()) => true,
      };
}

/// The unmasked data block carries nonzero padding octets.
final class Sha384InvalidPadding extends RsaPssSha384ErrorKind {
  const Sha384InvalidPadding();

  @override
  bool operator ==(Object other) => other is Sha384InvalidPadding;

  @override
  int get hashCode => 1;
}

/// The unmasked data block carries a wrong `0x01` delimiter.
final class Sha384InvalidDelimiter extends RsaPssSha384ErrorKind {
  const Sha384InvalidDelimiter();

  @override
  bool operator ==(Object other) => other is Sha384InvalidDelimiter;

  @override
  int get hashCode => 2;
}

/// The recomputed `H` differs from the encoded `H` field.
final class Sha384HashMismatch extends RsaPssSha384ErrorKind {
  const Sha384HashMismatch();

  @override
  bool operator ==(Object other) => other is Sha384HashMismatch;

  @override
  int get hashCode => 3;
}

/// A redacted EMSA-PSS SHA-384 validation failure.
final class RsaPssSha384Error implements Exception {
  const RsaPssSha384Error(this.kind);

  final RsaPssSha384ErrorKind kind;

  @override
  bool operator ==(Object other) =>
      other is RsaPssSha384Error && other.kind == kind;

  @override
  int get hashCode => kind.hashCode;

  /// The reference's `Display` rendering (see
  /// [RsaPssSha384LimitsError.toString] for the
  /// `Display`-over-`Debug` convention).
  @override
  String toString() =>
      'RSA-PSS SHA-384 encoded-message error ${_kindName(kind)}';

  static String _kindName(RsaPssSha384ErrorKind kind) => switch (kind) {
        Sha384Layout(:final kind) => 'Layout(${_layoutName(kind)})',
        DataBlockScratchLengthMismatch() => 'DataBlockScratchLengthMismatch',
        Sha384MaskGeneration(:final kind) =>
          'MaskGeneration(${_mgf1Name(kind)})',
        Sha384InvalidPadding() => 'InvalidPadding',
        Sha384InvalidDelimiter() => 'InvalidDelimiter',
        Sha384HashMismatch() => 'HashMismatch',
      };

  /// Payload re-spellings, exhaustive for the same fail-closed
  /// reason as [RsaPssSha384LimitsError._layoutPolicyName].
  static String _layoutName(layout.RsaPssEncodedMessageLayoutErrorKind kind) =>
      switch (kind) {
        layout.EncodedMessageTooLongForPolicy() =>
          'EncodedMessageTooLongForPolicy',
        layout.ZeroEncodedMessageBits() => 'ZeroEncodedMessageBits',
        layout.EncodedMessageLengthMismatch() => 'EncodedMessageLengthMismatch',
        layout.EncodedMessageTooShortForParameters() =>
          'EncodedMessageTooShortForParameters',
        layout.InvalidTrailerField() => 'InvalidTrailerField',
        layout.NonzeroUnusedHighBits() => 'NonzeroUnusedHighBits',
      };

  static String _mgf1Name(mgf1.Mgf1Sha384ErrorKind kind) => switch (kind) {
        mgf1.MaskTooLongForPolicy() => 'MaskTooLongForPolicy',
      };
}

/// Opaque evidence that one complete encoded message matched one digest.
///
/// This verdict proves only the byte-level fixed-profile EMSA-PSS
/// encoding. A later verifier must derive the encoded message
/// through an exact RSA public operation and retain the
/// corresponding key and signed input.
final class ValidatedRsaPssSha384EncodedMessage {
  const ValidatedRsaPssSha384EncodedMessage._();

  @override
  bool operator ==(Object other) =>
      other is ValidatedRsaPssSha384EncodedMessage;

  @override
  int get hashCode => 0;

  /// Bare redacted rendering, byte-exact with the reference's
  /// `Debug` impl.
  @override
  String toString() => 'ValidatedRsaPssSha384EncodedMessage';
}

/// Validate one exact RFC 8017 EMSA-PSS SHA-384 encoded message.
///
/// The scratch length must equal the decoded `maskedDB` length.
/// Layout and scratch checks complete before scratch mutation.
/// After MGF1 succeeds, scratch is overwritten with the public
/// unmasked DB and may remain modified on a later padding,
/// delimiter, or hash failure.
///
/// Throws [ArgumentError] when [expectedMessageDigest] is not
/// exactly [sha384DigestLength] bytes (the reference's `[u8; 48]`
/// type guarantees this statically).
ValidatedRsaPssSha384EncodedMessage validateRsaPssSha384EncodedMessage(
  Uint8List encodedMessage,
  int encodedMessageBits,
  Uint8List expectedMessageDigest,
  Uint8List dataBlockScratch,
  RsaPssSha384Limits limits,
) {
  if (expectedMessageDigest.length != sha384DigestLength) {
    throw ArgumentError.value(expectedMessageDigest, 'expectedMessageDigest',
        'must hold exactly $sha384DigestLength bytes');
  }
  final decodedLayout =
      _decodeLayout(encodedMessage, encodedMessageBits, limits);

  final maskedDataBlock = decodedLayout.maskedDataBlock;
  if (dataBlockScratch.length != maskedDataBlock.length) {
    throw const RsaPssSha384Error(DataBlockScratchLengthMismatch());
  }

  // The layout guarantees an exact digest width, so the reference's
  // `try_into().expect(...)` is infallible and needs no Dart check.
  final hash = decodedLayout.hash;
  // No catch around mask generation: both MGF1 throw arms are
  // unreachable here, in the Rust reference too. The seed is
  // exactly 48 bytes by the layout invariant above, and the output
  // length is `total - 49`, strictly below `total`, which the
  // layout already proved is at most the shared ceiling — so
  // `MaskTooLongForPolicy` cannot fire either.
  mgf1.generateMgf1Sha384Mask(hash, dataBlockScratch, limits.maskGeneration);
  for (var i = 0; i < dataBlockScratch.length; i++) {
    dataBlockScratch[i] ^= maskedDataBlock[i];
  }
  if (decodedLayout.unusedHighBits != 0) {
    dataBlockScratch[0] &= 0xff >> decodedLayout.unusedHighBits;
  }

  final paddingLength = dataBlockScratch.length - sha384PssSaltLength - 1;
  for (var i = 0; i < paddingLength; i++) {
    if (dataBlockScratch[i] != 0) {
      throw const RsaPssSha384Error(Sha384InvalidPadding());
    }
  }
  if (dataBlockScratch[paddingLength] != 0x01) {
    throw const RsaPssSha384Error(Sha384InvalidDelimiter());
  }

  final salt = Uint8List.sublistView(dataBlockScratch, paddingLength + 1);
  final hashInput = Uint8List(_pssHashInputLength);
  hashInput.setRange(8, 8 + sha384DigestLength, expectedMessageDigest);
  hashInput.setRange(8 + sha384DigestLength, _pssHashInputLength, salt);
  final recomputedHash = sha384(hashInput);
  var difference = 0;
  for (var i = 0; i < sha384DigestLength; i++) {
    difference |= hash[i] ^ recomputedHash[i];
  }
  if (difference != 0) {
    throw const RsaPssSha384Error(Sha384HashMismatch());
  }

  return const ValidatedRsaPssSha384EncodedMessage._();
}

layout.ValidatedRsaPssEncodedMessageLayout _decodeLayout(
  Uint8List encodedMessage,
  int encodedMessageBits,
  RsaPssSha384Limits limits,
) {
  try {
    return layout.decodeRsaPssEncodedMessageLayout(
        encodedMessage, encodedMessageBits, limits.layoutPolicy);
  } on layout.RsaPssEncodedMessageLayoutError catch (error) {
    throw RsaPssSha384Error(Sha384Layout(error.kind));
  }
}
