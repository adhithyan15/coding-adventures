// SPDX-License-Identifier: Apache-2.0
//
// Exact EMSA-PSS SHA-512 encoded messages: validate one complete
// recovered encoded message against one expected digest for the
// fixed SHA-512 / MGF1-SHA-512 / 64-byte-salt / 0xbc profile.
//
// This library performs no RSA arithmetic and grants no
// signature, certificate, TLS, HTTP, OAuth, or network authority
// by itself.

import 'dart:typed_data';

import 'package:coding_adventures_rsa_pss_encoded_message_layout/rsa_pss_encoded_message_layout.dart'
    as layout;
import 'package:coding_adventures_rsa_pss_mgf1_sha512/rsa_pss_mgf1_sha512.dart'
    as mgf1;
import 'package:coding_adventures_sha512/coding_adventures_sha512.dart';

/// SHA-512 and this fixed PSS profile both use 64 octets.
const int sha512DigestLength = 64;

/// This reviewed profile requires salt length to equal SHA-512 output length.
const int sha512PssSaltLength = sha512DigestLength;

/// Eight zero octets, one message digest, and one salt are hashed as `M'`.
const int _pssHashInputLength = 8 + sha512DigestLength + sha512PssSaltLength;

/// Stable invalid-limits categories retaining no caller values.
sealed class RsaPssSha512LimitsErrorKind {
  const RsaPssSha512LimitsErrorKind();
}

/// The encoded-message ceiling failed layout-policy validation.
final class Sha512LimitsLayout extends RsaPssSha512LimitsErrorKind {
  const Sha512LimitsLayout(this.kind);

  final layout.RsaPssEncodedMessageLayoutPolicyErrorKind kind;

  @override
  bool operator ==(Object other) =>
      other is Sha512LimitsLayout && other.kind == kind;

  @override
  int get hashCode => kind.hashCode;
}

/// The encoded-message ceiling failed MGF1-limits validation.
final class Sha512LimitsMaskGeneration extends RsaPssSha512LimitsErrorKind {
  const Sha512LimitsMaskGeneration(this.kind);

  final mgf1.Mgf1Sha512LimitsErrorKind kind;

  @override
  bool operator ==(Object other) =>
      other is Sha512LimitsMaskGeneration && other.kind == kind;

  @override
  int get hashCode => kind.hashCode;
}

/// A redacted invalid-limits error.
final class RsaPssSha512LimitsError implements Exception {
  const RsaPssSha512LimitsError(this.kind);

  final RsaPssSha512LimitsErrorKind kind;

  @override
  bool operator ==(Object other) =>
      other is RsaPssSha512LimitsError && other.kind == kind;

  @override
  int get hashCode => kind.hashCode;

  /// The reference's `Display` rendering (Dart has a single
  /// rendering channel, so `Display` wins over `Debug` as the
  /// user-facing one; both carry exactly the kind).
  @override
  String toString() => 'RSA-PSS SHA-512 limits error ${_kindName(kind)}';

  static String _kindName(RsaPssSha512LimitsErrorKind kind) => switch (kind) {
        Sha512LimitsLayout(:final kind) => 'Layout(${_layoutPolicyName(kind)})',
        Sha512LimitsMaskGeneration(:final kind) =>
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

  static String _mgf1LimitsName(mgf1.Mgf1Sha512LimitsErrorKind kind) =>
      switch (kind) {
        mgf1.ZeroMaximumMaskBytes() => 'ZeroMaximumMaskBytes',
        mgf1.MaximumMaskTooLong() => 'MaximumMaskTooLong',
      };
}

/// Validated public work limits for one fixed-profile verdict.
final class RsaPssSha512Limits {
  const RsaPssSha512Limits._({
    required this.layoutPolicy,
    required this.maskGeneration,
  });

  /// Validate one encoded-message ceiling for both layout and MGF1 work.
  ///
  /// Layout is validated before mask generation, exactly as in the
  /// reference. A non-positive ceiling fails layout validation
  /// first, so this factory never throws [ArgumentError].
  factory RsaPssSha512Limits(int maximumEncodedMessageBytes) {
    final layoutPolicy = _layoutPolicy(maximumEncodedMessageBytes);
    final maskGeneration = _maskGeneration(maximumEncodedMessageBytes);
    return RsaPssSha512Limits._(
      layoutPolicy: layoutPolicy,
      maskGeneration: maskGeneration,
    );
  }

  static layout.RsaPssEncodedMessageLayoutPolicy _layoutPolicy(
      int maximumEncodedMessageBytes) {
    try {
      return layout.RsaPssEncodedMessageLayoutPolicy(
        sha512DigestLength,
        sha512PssSaltLength,
        maximumEncodedMessageBytes,
      );
    } on layout.RsaPssEncodedMessageLayoutPolicyError catch (error) {
      throw RsaPssSha512LimitsError(Sha512LimitsLayout(error.kind));
    }
  }

  static mgf1.Mgf1Sha512Limits _maskGeneration(int maximumEncodedMessageBytes) {
    try {
      return mgf1.Mgf1Sha512Limits(maximumEncodedMessageBytes);
    } on mgf1.Mgf1Sha512LimitsError catch (error) {
      throw RsaPssSha512LimitsError(Sha512LimitsMaskGeneration(error.kind));
    }
  }

  final layout.RsaPssEncodedMessageLayoutPolicy layoutPolicy;
  final mgf1.Mgf1Sha512Limits maskGeneration;

  /// Return the caller-selected encoded-message ceiling.
  int get maximumEncodedMessageBytes => layoutPolicy.maximumEncodedMessageBytes;

  // Both policies are pure functions of the ceiling, so ceiling
  // equality is exactly structural equality (comparing both
  // policies would leave a provably-dead arm: equal ceilings
  // imply equal policies on both sides).
  @override
  bool operator ==(Object other) =>
      other is RsaPssSha512Limits &&
      other.maximumEncodedMessageBytes == maximumEncodedMessageBytes;

  @override
  int get hashCode => maximumEncodedMessageBytes.hashCode;

  /// Byte-exact with the reference's derived `Debug`, nesting the
  /// dependency lanes' own `Debug` mirrors.
  @override
  String toString() => 'RsaPssSha512Limits { layout: $layoutPolicy, '
      'mask_generation: $maskGeneration }';
}

/// Stable encoded-message failures retaining no caller bytes or offsets.
sealed class RsaPssSha512ErrorKind {
  const RsaPssSha512ErrorKind();
}

/// The recovered message failed outer-layout validation.
final class Sha512Layout extends RsaPssSha512ErrorKind {
  const Sha512Layout(this.kind);

  final layout.RsaPssEncodedMessageLayoutErrorKind kind;

  @override
  bool operator ==(Object other) => other is Sha512Layout && other.kind == kind;

  @override
  int get hashCode => kind.hashCode;
}

/// The scratch length differs from the decoded `maskedDB` length.
final class DataBlockScratchLengthMismatch extends RsaPssSha512ErrorKind {
  const DataBlockScratchLengthMismatch();

  @override
  bool operator ==(Object other) => other is DataBlockScratchLengthMismatch;

  @override
  int get hashCode => 0;
}

/// Mask expansion failed (unreachable under these limits; the kind
/// exists because the reference's `Result` carries it).
final class Sha512MaskGeneration extends RsaPssSha512ErrorKind {
  const Sha512MaskGeneration(this.kind);

  final mgf1.Mgf1Sha512ErrorKind kind;

  // The payload currently has a single inhabitant, so the
  // comparison routes through an exhaustive switch: a future MGF1
  // error kind breaks compilation here instead of silently
  // equating distinct payloads.
  @override
  bool operator ==(Object other) => switch (other) {
        Sha512MaskGeneration(:final kind) => _sameKind(kind, this.kind),
        _ => false,
      };

  @override
  int get hashCode => kind.hashCode;

  static bool _sameKind(
          mgf1.Mgf1Sha512ErrorKind a, mgf1.Mgf1Sha512ErrorKind b) =>
      switch ((a, b)) {
        (mgf1.MaskTooLongForPolicy(), mgf1.MaskTooLongForPolicy()) => true,
      };
}

/// The unmasked data block carries nonzero padding octets.
final class Sha512InvalidPadding extends RsaPssSha512ErrorKind {
  const Sha512InvalidPadding();

  @override
  bool operator ==(Object other) => other is Sha512InvalidPadding;

  @override
  int get hashCode => 1;
}

/// The unmasked data block carries a wrong `0x01` delimiter.
final class Sha512InvalidDelimiter extends RsaPssSha512ErrorKind {
  const Sha512InvalidDelimiter();

  @override
  bool operator ==(Object other) => other is Sha512InvalidDelimiter;

  @override
  int get hashCode => 2;
}

/// The recomputed `H` differs from the encoded `H` field.
final class Sha512HashMismatch extends RsaPssSha512ErrorKind {
  const Sha512HashMismatch();

  @override
  bool operator ==(Object other) => other is Sha512HashMismatch;

  @override
  int get hashCode => 3;
}

/// A redacted EMSA-PSS SHA-512 validation failure.
final class RsaPssSha512Error implements Exception {
  const RsaPssSha512Error(this.kind);

  final RsaPssSha512ErrorKind kind;

  @override
  bool operator ==(Object other) =>
      other is RsaPssSha512Error && other.kind == kind;

  @override
  int get hashCode => kind.hashCode;

  /// The reference's `Display` rendering (see
  /// [RsaPssSha512LimitsError.toString] for the
  /// `Display`-over-`Debug` convention).
  @override
  String toString() =>
      'RSA-PSS SHA-512 encoded-message error ${_kindName(kind)}';

  static String _kindName(RsaPssSha512ErrorKind kind) => switch (kind) {
        Sha512Layout(:final kind) => 'Layout(${_layoutName(kind)})',
        DataBlockScratchLengthMismatch() => 'DataBlockScratchLengthMismatch',
        Sha512MaskGeneration(:final kind) =>
          'MaskGeneration(${_mgf1Name(kind)})',
        Sha512InvalidPadding() => 'InvalidPadding',
        Sha512InvalidDelimiter() => 'InvalidDelimiter',
        Sha512HashMismatch() => 'HashMismatch',
      };

  /// Payload re-spellings, exhaustive for the same fail-closed
  /// reason as [RsaPssSha512LimitsError._layoutPolicyName].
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

  static String _mgf1Name(mgf1.Mgf1Sha512ErrorKind kind) => switch (kind) {
        mgf1.MaskTooLongForPolicy() => 'MaskTooLongForPolicy',
      };
}

/// Opaque evidence that one complete encoded message matched one digest.
///
/// This verdict proves only the byte-level fixed-profile EMSA-PSS
/// encoding. A later verifier must derive the encoded message
/// through an exact RSA public operation and retain the
/// corresponding key and signed input.
final class ValidatedRsaPssSha512EncodedMessage {
  const ValidatedRsaPssSha512EncodedMessage._();

  @override
  bool operator ==(Object other) =>
      other is ValidatedRsaPssSha512EncodedMessage;

  @override
  int get hashCode => 0;

  /// Bare redacted rendering, byte-exact with the reference's
  /// `Debug` impl.
  @override
  String toString() => 'ValidatedRsaPssSha512EncodedMessage';
}

/// Validate one exact RFC 8017 EMSA-PSS SHA-512 encoded message.
///
/// The scratch length must equal the decoded `maskedDB` length.
/// Layout and scratch checks complete before scratch mutation.
/// After MGF1 succeeds, scratch is overwritten with the public
/// unmasked DB and may remain modified on a later padding,
/// delimiter, or hash failure. The hash comparison consumes all
/// 64 public bytes but makes no constant-time guarantee.
///
/// Throws [ArgumentError] when [expectedMessageDigest] is not
/// exactly [sha512DigestLength] bytes (the reference's `[u8; 64]`
/// type guarantees this statically).
ValidatedRsaPssSha512EncodedMessage validateRsaPssSha512EncodedMessage(
  Uint8List encodedMessage,
  int encodedMessageBits,
  Uint8List expectedMessageDigest,
  Uint8List dataBlockScratch,
  RsaPssSha512Limits limits,
) {
  if (expectedMessageDigest.length != sha512DigestLength) {
    throw ArgumentError.value(expectedMessageDigest, 'expectedMessageDigest',
        'must hold exactly $sha512DigestLength bytes');
  }
  final decodedLayout =
      _decodeLayout(encodedMessage, encodedMessageBits, limits);

  final maskedDataBlock = decodedLayout.maskedDataBlock;
  if (dataBlockScratch.length != maskedDataBlock.length) {
    throw const RsaPssSha512Error(DataBlockScratchLengthMismatch());
  }

  // The layout guarantees an exact digest width, so the reference's
  // `try_into().expect(...)` is infallible and needs no Dart check.
  final hash = decodedLayout.hash;
  // No catch around mask generation: both MGF1 throw arms are
  // unreachable here, in the Rust reference too. The seed is
  // exactly 64 bytes by the layout invariant above, and the output
  // length is `total - 65`, strictly below `total`, which the
  // layout already proved is at most the shared ceiling — so
  // `MaskTooLongForPolicy` cannot fire either.
  mgf1.generateMgf1Sha512Mask(hash, dataBlockScratch, limits.maskGeneration);
  for (var i = 0; i < dataBlockScratch.length; i++) {
    dataBlockScratch[i] ^= maskedDataBlock[i];
  }
  if (decodedLayout.unusedHighBits != 0) {
    dataBlockScratch[0] &= 0xff >> decodedLayout.unusedHighBits;
  }

  final paddingLength = dataBlockScratch.length - sha512PssSaltLength - 1;
  for (var i = 0; i < paddingLength; i++) {
    if (dataBlockScratch[i] != 0) {
      throw const RsaPssSha512Error(Sha512InvalidPadding());
    }
  }
  if (dataBlockScratch[paddingLength] != 0x01) {
    throw const RsaPssSha512Error(Sha512InvalidDelimiter());
  }

  final salt = Uint8List.sublistView(dataBlockScratch, paddingLength + 1);
  final hashInput = Uint8List(_pssHashInputLength);
  hashInput.setRange(8, 8 + sha512DigestLength, expectedMessageDigest);
  hashInput.setRange(8 + sha512DigestLength, _pssHashInputLength, salt);
  final recomputedHash = sha512(hashInput);
  var difference = 0;
  for (var i = 0; i < sha512DigestLength; i++) {
    difference |= hash[i] ^ recomputedHash[i];
  }
  if (difference != 0) {
    throw const RsaPssSha512Error(Sha512HashMismatch());
  }

  return const ValidatedRsaPssSha512EncodedMessage._();
}

layout.ValidatedRsaPssEncodedMessageLayout _decodeLayout(
  Uint8List encodedMessage,
  int encodedMessageBits,
  RsaPssSha512Limits limits,
) {
  try {
    return layout.decodeRsaPssEncodedMessageLayout(
        encodedMessage, encodedMessageBits, limits.layoutPolicy);
  } on layout.RsaPssEncodedMessageLayoutError catch (error) {
    throw RsaPssSha512Error(Sha512Layout(error.kind));
  }
}
