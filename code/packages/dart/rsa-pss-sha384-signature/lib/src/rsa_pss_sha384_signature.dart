library;

// SPDX-License-Identifier: Apache-2.0
//
// Bounded SHA-384 RSASSA-PSS signatures: compose the
// repository-owned RSA public operation with the fixed
// SHA-384, MGF1-SHA-384, 48-byte-salt EMSA-PSS validator.
// Accepts a previously validated RSA public key, one exact
// signature, an already-computed message digest, exact
// caller-owned scratch, and explicit ceilings.
//
// It does not hash messages, parse parameters or
// certificates, choose an algorithm or issuer, establish
// trust, run TLS or HTTP, or perform I/O.

import 'dart:typed_data';

import 'package:coding_adventures_rsa_pss_encoded_message_layout/rsa_pss_encoded_message_layout.dart'
    as layout;
import 'package:coding_adventures_rsa_pss_mgf1_sha384/rsa_pss_mgf1_sha384.dart'
    as mgf1;
import 'package:coding_adventures_rsa_pss_sha384/rsa_pss_sha384.dart' as pss;
import 'package:coding_adventures_rsa_public_operation/rsa_public_operation.dart'
    as op;
import 'package:coding_adventures_x509_rsa_public_key/x509_rsa_public_key.dart';

/// Stable work-limit failures retaining no caller values.
sealed class RsaPssSha384SignatureLimitsErrorKind {
  const RsaPssSha384SignatureLimitsErrorKind();
}

/// The RSA public-operation ceiling is invalid.
final class Sha384SignatureLimitsPublicOperation
    extends RsaPssSha384SignatureLimitsErrorKind {
  const Sha384SignatureLimitsPublicOperation(this.kind);

  final op.RsaPublicOperationLimitsErrorKind kind;

  @override
  bool operator ==(Object other) =>
      other is Sha384SignatureLimitsPublicOperation && other.kind == kind;

  @override
  int get hashCode => kind.hashCode;
}

/// The fixed-profile encoded-message ceiling is invalid.
final class Sha384SignatureLimitsEncodedMessage
    extends RsaPssSha384SignatureLimitsErrorKind {
  const Sha384SignatureLimitsEncodedMessage(this.kind);

  final pss.RsaPssSha384LimitsErrorKind kind;

  @override
  bool operator ==(Object other) =>
      other is Sha384SignatureLimitsEncodedMessage && other.kind == kind;

  @override
  int get hashCode => kind.hashCode;
}

/// A redacted signature-work-limit failure.
final class RsaPssSha384SignatureLimitsError implements Exception {
  const RsaPssSha384SignatureLimitsError(this.kind);

  final RsaPssSha384SignatureLimitsErrorKind kind;

  @override
  bool operator ==(Object other) =>
      other is RsaPssSha384SignatureLimitsError && other.kind == kind;

  @override
  int get hashCode => kind.hashCode;

  /// The reference's `Display` rendering: Dart has a single
  /// rendering channel, so `Display` wins over `Debug`; the
  /// embedded kind spelling is the reference `{:?}`.
  @override
  String toString() =>
      'RSA-PSS SHA-384 signature limits error ${_debugKind(kind)}';

  static String _debugKind(RsaPssSha384SignatureLimitsErrorKind kind) =>
      switch (kind) {
        Sha384SignatureLimitsPublicOperation(:final kind) =>
          'PublicOperation(${_opLimitsName(kind)})',
        Sha384SignatureLimitsEncodedMessage(:final kind) =>
          'EncodedMessage(${_pssLimitsName(kind)})',
      };

  /// Dependency `{:?}` re-spellings. The switches are
  /// exhaustive: a new dependency kind is a compile error
  /// here, never a silent mis-rendering.
  static String _opLimitsName(op.RsaPublicOperationLimitsErrorKind kind) =>
      switch (kind) {
        op.RsaPublicOperationLimitsErrorKind.zeroMaximumModulusBytes =>
          'ZeroMaximumModulusBytes',
      };

  static String _pssLimitsName(pss.RsaPssSha384LimitsErrorKind kind) =>
      switch (kind) {
        pss.Sha384LimitsLayout(:final kind) =>
          'Layout(${_layoutPolicyName(kind)})',
        pss.Sha384LimitsMaskGeneration(:final kind) =>
          'MaskGeneration(${_mgf1LimitsName(kind)})',
      };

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

/// Validated public work limits for RSA arithmetic and PSS validation.
final class RsaPssSha384SignatureLimits {
  const RsaPssSha384SignatureLimits._({
    required this.publicOperation,
    required this.encodedMessage,
  });

  /// Validate independent RSA-modulus and encoded-message byte
  /// ceilings. The RSA ceiling is validated before the
  /// encoded-message ceiling, exactly as in the reference.
  factory RsaPssSha384SignatureLimits(
    int maximumModulusBytes,
    int maximumEncodedMessageBytes,
  ) {
    final publicOperation = _publicOperation(maximumModulusBytes);
    final encodedMessage = _encodedMessage(maximumEncodedMessageBytes);
    return RsaPssSha384SignatureLimits._(
      publicOperation: publicOperation,
      encodedMessage: encodedMessage,
    );
  }

  static op.RsaPublicOperationLimits _publicOperation(int maximumModulusBytes) {
    try {
      return op.RsaPublicOperationLimits(maximumModulusBytes);
    } on op.RsaPublicOperationLimitsError catch (error) {
      throw RsaPssSha384SignatureLimitsError(
        Sha384SignatureLimitsPublicOperation(error.kind),
      );
    }
  }

  static pss.RsaPssSha384Limits _encodedMessage(
      int maximumEncodedMessageBytes) {
    try {
      return pss.RsaPssSha384Limits(maximumEncodedMessageBytes);
    } on pss.RsaPssSha384LimitsError catch (error) {
      throw RsaPssSha384SignatureLimitsError(
        Sha384SignatureLimitsEncodedMessage(error.kind),
      );
    }
  }

  final op.RsaPublicOperationLimits publicOperation;
  final pss.RsaPssSha384Limits encodedMessage;

  /// Return the caller-owned RSA modulus ceiling.
  int get maximumModulusBytes => publicOperation.maximumModulusBytes;

  /// Return the caller-owned encoded-message ceiling.
  int get maximumEncodedMessageBytes =>
      encodedMessage.maximumEncodedMessageBytes;

  @override
  bool operator ==(Object other) =>
      other is RsaPssSha384SignatureLimits &&
      other.publicOperation == publicOperation &&
      other.encodedMessage == encodedMessage;

  @override
  int get hashCode => Object.hash(publicOperation, encodedMessage);

  /// Byte-exact with the reference's derived `Debug`, nesting
  /// the dependency lanes' own `Debug` mirrors.
  @override
  String toString() => 'RsaPssSha384SignatureLimits { '
      'public_operation: $publicOperation, '
      'encoded_message: $encodedMessage }';
}

/// Stable verification failures retaining no key, signature, or
/// digest bytes.
sealed class RsaPssSha384SignatureErrorKind {
  const RsaPssSha384SignatureErrorKind();
}

/// Bounded RSAVP1 failed.
final class Sha384SignaturePublicOperation
    extends RsaPssSha384SignatureErrorKind {
  const Sha384SignaturePublicOperation(this.kind);

  final op.RsaPublicOperationErrorKind kind;

  @override
  bool operator ==(Object other) =>
      other is Sha384SignaturePublicOperation && other.kind == kind;

  @override
  int get hashCode => kind.hashCode;
}

/// Modulus-width RSAVP1 output has a nonzero prefix outside `emLen`.
final class Sha384SignatureNonzeroEncodedMessagePrefix
    extends RsaPssSha384SignatureErrorKind {
  const Sha384SignatureNonzeroEncodedMessagePrefix();

  @override
  bool operator ==(Object other) =>
      other is Sha384SignatureNonzeroEncodedMessagePrefix;

  @override
  int get hashCode => 0;
}

/// The complete recovered EMSA-PSS encoding is invalid.
final class Sha384SignatureEncodedMessage
    extends RsaPssSha384SignatureErrorKind {
  const Sha384SignatureEncodedMessage(this.kind);

  final pss.RsaPssSha384ErrorKind kind;

  @override
  bool operator ==(Object other) =>
      other is Sha384SignatureEncodedMessage && other.kind == kind;

  @override
  int get hashCode => kind.hashCode;
}

/// A redacted SHA-384 RSASSA-PSS verification failure.
final class RsaPssSha384SignatureError implements Exception {
  const RsaPssSha384SignatureError(this.kind);

  final RsaPssSha384SignatureErrorKind kind;

  @override
  bool operator ==(Object other) =>
      other is RsaPssSha384SignatureError && other.kind == kind;

  @override
  int get hashCode => kind.hashCode;

  /// The reference's `Display` rendering (see
  /// [RsaPssSha384SignatureLimitsError.toString] for the
  /// `Display`-over-`Debug` convention).
  @override
  String toString() => 'RSA-PSS SHA-384 signature error ${_debugKind(kind)}';

  static String _debugKind(RsaPssSha384SignatureErrorKind kind) =>
      switch (kind) {
        Sha384SignaturePublicOperation(:final kind) =>
          'PublicOperation(${_opName(kind)})',
        Sha384SignatureNonzeroEncodedMessagePrefix() =>
          'NonzeroEncodedMessagePrefix',
        Sha384SignatureEncodedMessage(:final kind) =>
          'EncodedMessage(${_pssName(kind)})',
      };

  static String _opName(op.RsaPublicOperationErrorKind kind) => switch (kind) {
        op.RsaPublicOperationErrorKind.modulusTooLong => 'ModulusTooLong',
        op.RsaPublicOperationErrorKind.signatureLengthMismatch =>
          'SignatureLengthMismatch',
        op.RsaPublicOperationErrorKind.signatureRepresentativeOutOfRange =>
          'SignatureRepresentativeOutOfRange',
      };

  static String _pssName(pss.RsaPssSha384ErrorKind kind) => switch (kind) {
        pss.Sha384Layout(:final kind) => 'Layout(${_layoutName(kind)})',
        pss.DataBlockScratchLengthMismatch() =>
          'DataBlockScratchLengthMismatch',
        pss.Sha384MaskGeneration(:final kind) =>
          'MaskGeneration(${_mgf1Name(kind)})',
        pss.Sha384InvalidPadding() => 'InvalidPadding',
        pss.Sha384InvalidDelimiter() => 'InvalidDelimiter',
        pss.Sha384HashMismatch() => 'HashMismatch',
      };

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

/// Borrowed evidence binding the exact public verification inputs.
///
/// The type deliberately binds the validated public key,
/// signature bytes, and already-computed digest used by the
/// exact RSAVP1 and EMSA-PSS operations. It proves no
/// certificate, issuer, path, trust, revocation, TLS, HTTP,
/// OAuth-transport, or live-provider verdict.
final class VerifiedRsaPssSha384Signature {
  const VerifiedRsaPssSha384Signature._({
    required this.publicKey,
    required this.signature,
    required this.messageDigest,
  });

  /// The exact validated public key used for RSAVP1.
  final ValidatedRsaPublicKey publicKey;

  /// The exact signature bytes verified by RSAVP1 and EMSA-PSS.
  /// This view aliases the caller's bytes, matching the
  /// reference borrow.
  final Uint8List signature;

  /// The exact already-computed message digest used by EMSA-PSS.
  /// This view aliases the caller's bytes, matching the
  /// reference borrow.
  final Uint8List messageDigest;

  /// Bare redacted rendering, byte-exact with the reference's
  /// `Debug` impl.
  @override
  String toString() => 'VerifiedRsaPssSha384Signature';
}

/// Verify one exact fixed-profile SHA-384 RSASSA-PSS signature.
///
/// The validated public key supplies the exact public modulus
/// bit length, so this composition derives RFC 8017's `emBits =
/// modBits - 1` instead of assuming a byte-aligned modulus.
/// RSAVP1 completes before the fixed-profile encoded-message
/// validator can mutate caller-owned DB scratch. All operands
/// are public verification data; the composed operations make
/// no constant-time guarantee and expose no private RSA
/// operation.
///
/// Throws [ArgumentError] when [expectedMessageDigest] is not
/// exactly [pss.sha384DigestLength] bytes (the reference's `[u8;
/// 48]` type guarantees this statically).
VerifiedRsaPssSha384Signature verifyRsaPssSha384Signature(
  ValidatedRsaPublicKey publicKey,
  Uint8List signature,
  Uint8List expectedMessageDigest,
  Uint8List dataBlockScratch,
  RsaPssSha384SignatureLimits limits,
) {
  if (expectedMessageDigest.length != pss.sha384DigestLength) {
    throw ArgumentError.value(expectedMessageDigest, 'expectedMessageDigest',
        'must hold exactly ${pss.sha384DigestLength} bytes');
  }
  final Uint8List encodedMessage;
  try {
    encodedMessage = op.recoverEncodedMessage(
      publicKey,
      signature,
      limits.publicOperation,
    );
  } on op.RsaPublicOperationError catch (error) {
    throw RsaPssSha384SignatureError(
      Sha384SignaturePublicOperation(error.kind),
    );
  }
  // Validated keys always carry at least one modulus bit (the
  // strength policy rejects a zero minimum), so the reference's
  // `checked_sub(1).expect(...)` is infallible here.
  final encodedMessageBits = publicKey.modulusBits - 1;
  final encodedMessageLength =
      encodedMessageBits ~/ 8 + (encodedMessageBits % 8 == 0 ? 0 : 1);
  // `emLen = ceil((modBits - 1) / 8)` never exceeds the modulus
  // width `ceil(modBits / 8)`, so the reference's second
  // `checked_sub(...).expect(...)` is infallible too.
  final prefixLength = encodedMessage.length - encodedMessageLength;
  for (var i = 0; i < prefixLength; i++) {
    if (encodedMessage[i] != 0) {
      throw const RsaPssSha384SignatureError(
        Sha384SignatureNonzeroEncodedMessagePrefix(),
      );
    }
  }
  final encodedMessageSuffix =
      Uint8List.sublistView(encodedMessage, prefixLength);
  try {
    pss.validateRsaPssSha384EncodedMessage(
      encodedMessageSuffix,
      encodedMessageBits,
      expectedMessageDigest,
      dataBlockScratch,
      limits.encodedMessage,
    );
  } on pss.RsaPssSha384Error catch (error) {
    throw RsaPssSha384SignatureError(
      Sha384SignatureEncodedMessage(error.kind),
    );
  }

  return VerifiedRsaPssSha384Signature._(
    publicKey: publicKey,
    signature: signature,
    messageDigest: expectedMessageDigest,
  );
}
