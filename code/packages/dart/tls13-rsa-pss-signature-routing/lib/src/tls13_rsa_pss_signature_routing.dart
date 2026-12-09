library;

// SPDX-License-Identifier: Apache-2.0
//
// Policy-bound TLS 1.3 RSA-PSS signature routing. TLS carries
// a signature-scheme identifier beside each `CertificateVerify`
// signature. This library requires that identifier to match an
// already authorized scheme, then routes an exact typed digest,
// validated RSA key, signature, scratch buffer, and
// fixed-profile limits to the corresponding repository-owned
// SHA-256, SHA-384, or SHA-512 RSASSA-PSS verifier.
//
// The caller computes the digest. This library does not build
// or hash the TLS signed input, prove transcript provenance,
// parse certificates, establish trust, sequence a handshake,
// process records, or perform I/O.

import 'dart:typed_data';

import 'package:coding_adventures_rsa_pss_encoded_message_layout/rsa_pss_encoded_message_layout.dart'
    as layout;
import 'package:coding_adventures_rsa_pss_mgf1_sha256/rsa_pss_mgf1_sha256.dart'
    as mgf256;
import 'package:coding_adventures_rsa_pss_mgf1_sha384/rsa_pss_mgf1_sha384.dart'
    as mgf384;
import 'package:coding_adventures_rsa_pss_mgf1_sha512/rsa_pss_mgf1_sha512.dart'
    as mgf512;
import 'package:coding_adventures_rsa_pss_sha256/rsa_pss_sha256.dart' as pss256;
import 'package:coding_adventures_rsa_pss_sha256_signature/rsa_pss_sha256_signature.dart'
    as sig256;
import 'package:coding_adventures_rsa_pss_sha384/rsa_pss_sha384.dart' as pss384;
import 'package:coding_adventures_rsa_pss_sha384_signature/rsa_pss_sha384_signature.dart'
    as sig384;
import 'package:coding_adventures_rsa_pss_sha512/rsa_pss_sha512.dart' as pss512;
import 'package:coding_adventures_rsa_pss_sha512_signature/rsa_pss_sha512_signature.dart'
    as sig512;
import 'package:coding_adventures_rsa_public_operation/rsa_public_operation.dart'
    as op;
import 'package:coding_adventures_tls13_certificate_verify_message/tls13_certificate_verify_message.dart';
import 'package:coding_adventures_tls13_signature_scheme_policy/tls13_signature_scheme_policy.dart';
import 'package:coding_adventures_x509_rsa_public_key/x509_rsa_public_key.dart';

/// The fixed RSA-PSS profile selected by one authorized TLS scheme.
enum RsaPssSignatureProfile {
  /// SHA-256, MGF1-SHA-256, and a 32-byte salt.
  sha256,

  /// SHA-384, MGF1-SHA-384, and a 48-byte salt.
  sha384,

  /// SHA-512, MGF1-SHA-512, and a 64-byte salt.
  sha512;

  /// The reference `{:?}` spelling, used by the digest and
  /// limits tuple renderings. Exhaustive, so a future profile
  /// is a compile error here.
  String get debugName => switch (this) {
        RsaPssSignatureProfile.sha256 => 'Sha256',
        RsaPssSignatureProfile.sha384 => 'Sha384',
        RsaPssSignatureProfile.sha512 => 'Sha512',
      };
}

/// One exact caller-computed message digest.
sealed class RsaPssMessageDigest {
  const RsaPssMessageDigest();

  /// Return the fixed profile implied by the digest length.
  RsaPssSignatureProfile get profile;

  /// Borrow the exact digest bytes.
  Uint8List get asBytes;

  /// Byte-exact with the reference's tuple `Debug`, which
  /// prints only the profile (never the digest bytes).
  @override
  String toString() => 'RsaPssMessageDigest(${profile.debugName})';
}

/// A 32-byte SHA-256 digest.
final class Sha256MessageDigest extends RsaPssMessageDigest {
  /// Bind exactly 32 digest bytes. Throws [ArgumentError]
  /// otherwise (the reference's `[u8; 32]` type guarantees
  /// this statically).
  factory Sha256MessageDigest(Uint8List bytes) {
    if (bytes.length != pss256.sha256DigestLength) {
      throw ArgumentError.value(bytes, 'bytes',
          'must hold exactly ${pss256.sha256DigestLength} bytes');
    }
    return Sha256MessageDigest._(bytes);
  }

  const Sha256MessageDigest._(this.bytes);

  final Uint8List bytes;

  @override
  RsaPssSignatureProfile get profile => RsaPssSignatureProfile.sha256;

  @override
  Uint8List get asBytes => bytes;

  @override
  bool operator ==(Object other) =>
      other is Sha256MessageDigest && _bytesEqual(other.bytes, bytes);

  @override
  int get hashCode => Object.hashAll(bytes);
}

/// A 48-byte SHA-384 digest.
final class Sha384MessageDigest extends RsaPssMessageDigest {
  /// Bind exactly 48 digest bytes. Throws [ArgumentError]
  /// otherwise (the reference's `[u8; 48]` type guarantees
  /// this statically).
  factory Sha384MessageDigest(Uint8List bytes) {
    if (bytes.length != pss384.sha384DigestLength) {
      throw ArgumentError.value(bytes, 'bytes',
          'must hold exactly ${pss384.sha384DigestLength} bytes');
    }
    return Sha384MessageDigest._(bytes);
  }

  const Sha384MessageDigest._(this.bytes);

  final Uint8List bytes;

  @override
  RsaPssSignatureProfile get profile => RsaPssSignatureProfile.sha384;

  @override
  Uint8List get asBytes => bytes;

  @override
  bool operator ==(Object other) =>
      other is Sha384MessageDigest && _bytesEqual(other.bytes, bytes);

  @override
  int get hashCode => Object.hashAll(bytes);
}

/// A 64-byte SHA-512 digest.
final class Sha512MessageDigest extends RsaPssMessageDigest {
  /// Bind exactly 64 digest bytes. Throws [ArgumentError]
  /// otherwise (the reference's `[u8; 64]` type guarantees
  /// this statically).
  factory Sha512MessageDigest(Uint8List bytes) {
    if (bytes.length != pss512.sha512DigestLength) {
      throw ArgumentError.value(bytes, 'bytes',
          'must hold exactly ${pss512.sha512DigestLength} bytes');
    }
    return Sha512MessageDigest._(bytes);
  }

  const Sha512MessageDigest._(this.bytes);

  final Uint8List bytes;

  @override
  RsaPssSignatureProfile get profile => RsaPssSignatureProfile.sha512;

  @override
  Uint8List get asBytes => bytes;

  @override
  bool operator ==(Object other) =>
      other is Sha512MessageDigest && _bytesEqual(other.bytes, bytes);

  @override
  int get hashCode => Object.hashAll(bytes);
}

bool _bytesEqual(Uint8List a, Uint8List b) {
  // Both inputs are same-profile digest bytes, whose factories
  // enforce one exact length, so the lengths are provably
  // equal and no length check is needed here.
  for (var i = 0; i < a.length; i++) {
    if (a[i] != b[i]) {
      return false;
    }
  }
  return true;
}

/// One fixed verifier's already-validated public work limits.
sealed class Tls13RsaPssSignatureLimits {
  const Tls13RsaPssSignatureLimits();

  /// Return the fixed profile to which these limits belong.
  RsaPssSignatureProfile get profile;

  /// Byte-exact with the reference's tuple `Debug`, which
  /// prints only the profile (never the ceilings).
  @override
  String toString() => 'Tls13RsaPssSignatureLimits(${profile.debugName})';
}

/// SHA-256 fixed-verifier limits.
final class Tls13Sha256SignatureLimits extends Tls13RsaPssSignatureLimits {
  const Tls13Sha256SignatureLimits(this.limits);

  final sig256.RsaPssSha256SignatureLimits limits;

  @override
  RsaPssSignatureProfile get profile => RsaPssSignatureProfile.sha256;

  @override
  bool operator ==(Object other) =>
      other is Tls13Sha256SignatureLimits && other.limits == limits;

  @override
  int get hashCode => limits.hashCode;
}

/// SHA-384 fixed-verifier limits.
final class Tls13Sha384SignatureLimits extends Tls13RsaPssSignatureLimits {
  const Tls13Sha384SignatureLimits(this.limits);

  final sig384.RsaPssSha384SignatureLimits limits;

  @override
  RsaPssSignatureProfile get profile => RsaPssSignatureProfile.sha384;

  @override
  bool operator ==(Object other) =>
      other is Tls13Sha384SignatureLimits && other.limits == limits;

  @override
  int get hashCode => limits.hashCode;
}

/// SHA-512 fixed-verifier limits.
final class Tls13Sha512SignatureLimits extends Tls13RsaPssSignatureLimits {
  const Tls13Sha512SignatureLimits(this.limits);

  final sig512.RsaPssSha512SignatureLimits limits;

  @override
  RsaPssSignatureProfile get profile => RsaPssSignatureProfile.sha512;

  @override
  bool operator ==(Object other) =>
      other is Tls13Sha512SignatureLimits && other.limits == limits;

  @override
  int get hashCode => limits.hashCode;
}

/// Stable failures retaining no signature, digest, key, or caller lengths.
sealed class Tls13RsaPssSignatureRoutingErrorKind {
  const Tls13RsaPssSignatureRoutingErrorKind();
}

/// The decoded message did not carry the authorized scheme's wire ID.
final class SignatureSchemeMismatch
    extends Tls13RsaPssSignatureRoutingErrorKind {
  const SignatureSchemeMismatch();

  @override
  bool operator ==(Object other) => other is SignatureSchemeMismatch;

  @override
  int get hashCode => 0;
}

/// The caller supplied a digest for another fixed profile.
final class DigestProfileMismatch extends Tls13RsaPssSignatureRoutingErrorKind {
  const DigestProfileMismatch();

  @override
  bool operator ==(Object other) => other is DigestProfileMismatch;

  @override
  int get hashCode => 1;
}

/// The caller supplied limits for another fixed profile.
final class LimitsProfileMismatch extends Tls13RsaPssSignatureRoutingErrorKind {
  const LimitsProfileMismatch();

  @override
  bool operator ==(Object other) => other is LimitsProfileMismatch;

  @override
  int get hashCode => 2;
}

/// SHA-256 fixed verification failed.
final class Sha256VerificationFailure
    extends Tls13RsaPssSignatureRoutingErrorKind {
  const Sha256VerificationFailure(this.kind);

  final sig256.RsaPssSha256SignatureErrorKind kind;

  @override
  bool operator ==(Object other) =>
      other is Sha256VerificationFailure && other.kind == kind;

  @override
  int get hashCode => kind.hashCode;
}

/// SHA-384 fixed verification failed.
final class Sha384VerificationFailure
    extends Tls13RsaPssSignatureRoutingErrorKind {
  const Sha384VerificationFailure(this.kind);

  final sig384.RsaPssSha384SignatureErrorKind kind;

  @override
  bool operator ==(Object other) =>
      other is Sha384VerificationFailure && other.kind == kind;

  @override
  int get hashCode => kind.hashCode;
}

/// SHA-512 fixed verification failed.
final class Sha512VerificationFailure
    extends Tls13RsaPssSignatureRoutingErrorKind {
  const Sha512VerificationFailure(this.kind);

  final sig512.RsaPssSha512SignatureErrorKind kind;

  @override
  bool operator ==(Object other) =>
      other is Sha512VerificationFailure && other.kind == kind;

  @override
  int get hashCode => kind.hashCode;
}

/// A redacted routing or fixed-verifier failure.
final class Tls13RsaPssSignatureRoutingError implements Exception {
  const Tls13RsaPssSignatureRoutingError(this.kind);

  final Tls13RsaPssSignatureRoutingErrorKind kind;

  @override
  bool operator ==(Object other) =>
      other is Tls13RsaPssSignatureRoutingError && other.kind == kind;

  @override
  int get hashCode => kind.hashCode;

  /// The reference's `Display` rendering: Dart has a single
  /// rendering channel, so `Display` wins over `Debug`; the
  /// embedded kind spelling is the reference `{:?}`.
  @override
  String toString() =>
      'TLS RSA-PSS signature routing error ${_debugKind(kind)}';

  static String _debugKind(Tls13RsaPssSignatureRoutingErrorKind kind) =>
      switch (kind) {
        SignatureSchemeMismatch() => 'SignatureSchemeMismatch',
        DigestProfileMismatch() => 'DigestProfileMismatch',
        LimitsProfileMismatch() => 'LimitsProfileMismatch',
        Sha256VerificationFailure(:final kind) =>
          'Sha256(${_sig256Name(kind)})',
        Sha384VerificationFailure(:final kind) =>
          'Sha384(${_sig384Name(kind)})',
        Sha512VerificationFailure(:final kind) =>
          'Sha512(${_sig512Name(kind)})',
      };

  /// Dependency `{:?}` re-spellings. The switches are
  /// exhaustive: a new dependency kind is a compile error
  /// here, never a silent mis-rendering.
  static String _sig256Name(sig256.RsaPssSha256SignatureErrorKind kind) =>
      switch (kind) {
        sig256.Sha256SignaturePublicOperation(:final kind) =>
          'PublicOperation(${_opName(kind)})',
        sig256.Sha256SignatureNonzeroEncodedMessagePrefix() =>
          'NonzeroEncodedMessagePrefix',
        sig256.Sha256SignatureEncodedMessage(:final kind) =>
          'EncodedMessage(${_pss256Name(kind)})',
      };

  static String _sig384Name(sig384.RsaPssSha384SignatureErrorKind kind) =>
      switch (kind) {
        sig384.Sha384SignaturePublicOperation(:final kind) =>
          'PublicOperation(${_opName(kind)})',
        sig384.Sha384SignatureNonzeroEncodedMessagePrefix() =>
          'NonzeroEncodedMessagePrefix',
        sig384.Sha384SignatureEncodedMessage(:final kind) =>
          'EncodedMessage(${_pss384Name(kind)})',
      };

  static String _sig512Name(sig512.RsaPssSha512SignatureErrorKind kind) =>
      switch (kind) {
        sig512.Sha512SignaturePublicOperation(:final kind) =>
          'PublicOperation(${_opName(kind)})',
        sig512.Sha512SignatureNonzeroEncodedMessagePrefix() =>
          'NonzeroEncodedMessagePrefix',
        sig512.Sha512SignatureEncodedMessage(:final kind) =>
          'EncodedMessage(${_pss512Name(kind)})',
      };

  static String _opName(op.RsaPublicOperationErrorKind kind) => switch (kind) {
        op.RsaPublicOperationErrorKind.modulusTooLong => 'ModulusTooLong',
        op.RsaPublicOperationErrorKind.signatureLengthMismatch =>
          'SignatureLengthMismatch',
        op.RsaPublicOperationErrorKind.signatureRepresentativeOutOfRange =>
          'SignatureRepresentativeOutOfRange',
      };

  static String _pss256Name(pss256.RsaPssSha256ErrorKind kind) =>
      switch (kind) {
        pss256.Sha256Layout(:final kind) => 'Layout(${_layoutName(kind)})',
        pss256.DataBlockScratchLengthMismatch() =>
          'DataBlockScratchLengthMismatch',
        pss256.Sha256MaskGeneration(:final kind) =>
          'MaskGeneration(${_mgf256Name(kind)})',
        pss256.Sha256InvalidPadding() => 'InvalidPadding',
        pss256.Sha256InvalidDelimiter() => 'InvalidDelimiter',
        pss256.Sha256HashMismatch() => 'HashMismatch',
      };

  static String _pss384Name(pss384.RsaPssSha384ErrorKind kind) =>
      switch (kind) {
        pss384.Sha384Layout(:final kind) => 'Layout(${_layoutName(kind)})',
        pss384.DataBlockScratchLengthMismatch() =>
          'DataBlockScratchLengthMismatch',
        pss384.Sha384MaskGeneration(:final kind) =>
          'MaskGeneration(${_mgf384Name(kind)})',
        pss384.Sha384InvalidPadding() => 'InvalidPadding',
        pss384.Sha384InvalidDelimiter() => 'InvalidDelimiter',
        pss384.Sha384HashMismatch() => 'HashMismatch',
      };

  static String _pss512Name(pss512.RsaPssSha512ErrorKind kind) =>
      switch (kind) {
        pss512.Sha512Layout(:final kind) => 'Layout(${_layoutName(kind)})',
        pss512.DataBlockScratchLengthMismatch() =>
          'DataBlockScratchLengthMismatch',
        pss512.Sha512MaskGeneration(:final kind) =>
          'MaskGeneration(${_mgf512Name(kind)})',
        pss512.Sha512InvalidPadding() => 'InvalidPadding',
        pss512.Sha512InvalidDelimiter() => 'InvalidDelimiter',
        pss512.Sha512HashMismatch() => 'HashMismatch',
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

  static String _mgf256Name(mgf256.Mgf1Sha256ErrorKind kind) => switch (kind) {
        mgf256.MaskTooLongForPolicy() => 'MaskTooLongForPolicy',
      };

  static String _mgf384Name(mgf384.Mgf1Sha384ErrorKind kind) => switch (kind) {
        mgf384.MaskTooLongForPolicy() => 'MaskTooLongForPolicy',
      };

  static String _mgf512Name(mgf512.Mgf1Sha512ErrorKind kind) => switch (kind) {
        mgf512.MaskTooLongForPolicy() => 'MaskTooLongForPolicy',
      };
}

/// Non-copyable policy-bound evidence from one fixed RSA-PSS verifier.
///
/// The three fixed route structs extend this sealed class
/// directly, so routing downcasts read exactly as in the
/// reference. The shared rendering is the reference enum
/// form (`VerifiedTls13RsaPssSignature::Sha256`); the
/// structs' bare `Debug` has no separate channel in Dart,
/// and the reference suite never observes it.
sealed class VerifiedTls13RsaPssSignature {
  const VerifiedTls13RsaPssSignature();

  /// Return the selected fixed profile.
  RsaPssSignatureProfile get profile;

  /// Return the exact policy-authorized scheme used for routing.
  AuthorizedSignatureScheme get authorizedScheme;

  /// Return the exact structurally decoded message that supplied
  /// the signature.
  CertificateVerifyMessage get message;

  /// Return the exact validated RSA key used by the fixed verifier.
  ValidatedRsaPublicKey get publicKey;

  /// Return the exact caller-computed digest used by the fixed verifier.
  RsaPssMessageDigest get digest;
}

/// Non-copyable evidence from the policy-authorized SHA-256
/// fixed verifier.
final class VerifiedTls13RsaPssSha256Signature
    extends VerifiedTls13RsaPssSignature {
  const VerifiedTls13RsaPssSha256Signature._({
    required this.authorizedScheme,
    required this.message,
    required this.digest,
    required this.signature,
  });

  @override
  final AuthorizedSignatureScheme authorizedScheme;

  @override
  final CertificateVerifyMessage message;

  @override
  final RsaPssMessageDigest digest;

  /// Return the selected fixed verifier's evidence.
  final sig256.VerifiedRsaPssSha256Signature signature;

  @override
  RsaPssSignatureProfile get profile => RsaPssSignatureProfile.sha256;

  @override
  ValidatedRsaPublicKey get publicKey => signature.publicKey;

  @override
  String toString() => 'VerifiedTls13RsaPssSignature::Sha256';
}

/// Non-copyable evidence from the policy-authorized SHA-384
/// fixed verifier.
final class VerifiedTls13RsaPssSha384Signature
    extends VerifiedTls13RsaPssSignature {
  const VerifiedTls13RsaPssSha384Signature._({
    required this.authorizedScheme,
    required this.message,
    required this.digest,
    required this.signature,
  });

  @override
  final AuthorizedSignatureScheme authorizedScheme;

  @override
  final CertificateVerifyMessage message;

  @override
  final RsaPssMessageDigest digest;

  /// Return the selected fixed verifier's evidence.
  final sig384.VerifiedRsaPssSha384Signature signature;

  @override
  RsaPssSignatureProfile get profile => RsaPssSignatureProfile.sha384;

  @override
  ValidatedRsaPublicKey get publicKey => signature.publicKey;

  @override
  String toString() => 'VerifiedTls13RsaPssSignature::Sha384';
}

/// Non-copyable evidence from the policy-authorized SHA-512
/// fixed verifier.
final class VerifiedTls13RsaPssSha512Signature
    extends VerifiedTls13RsaPssSignature {
  const VerifiedTls13RsaPssSha512Signature._({
    required this.authorizedScheme,
    required this.message,
    required this.digest,
    required this.signature,
  });

  @override
  final AuthorizedSignatureScheme authorizedScheme;

  @override
  final CertificateVerifyMessage message;

  @override
  final RsaPssMessageDigest digest;

  /// Return the selected fixed verifier's evidence.
  final sig512.VerifiedRsaPssSha512Signature signature;

  @override
  RsaPssSignatureProfile get profile => RsaPssSignatureProfile.sha512;

  @override
  ValidatedRsaPublicKey get publicKey => signature.publicKey;

  @override
  String toString() => 'VerifiedTls13RsaPssSignature::Sha512';
}

/// Route one authorized TLS signature to its exact fixed RSA-PSS verifier.
///
/// The message wire ID, typed digest, and typed limits are checked before the
/// selected fixed verifier performs RSA work or can mutate DB scratch.
VerifiedTls13RsaPssSignature verifyTls13RsaPssSignature(
  AuthorizedSignatureScheme authorizedScheme,
  CertificateVerifyMessage message,
  ValidatedRsaPublicKey publicKey,
  RsaPssMessageDigest digest,
  Uint8List dataBlockScratch,
  Tls13RsaPssSignatureLimits limits,
) {
  final scheme = authorizedScheme.scheme;
  if (message.algorithmWireId != scheme.wireId) {
    throw const Tls13RsaPssSignatureRoutingError(SignatureSchemeMismatch());
  }
  // The reference gates the digest profile, then the limits
  // profile, then matches the proven triple (its fallback arm
  // is unreachable). Routing on the scheme first with
  // narrowing checks reports the same kind in the same order —
  // digest before limits within every arm — while keeping
  // every arm reachable and the switch exhaustive.
  switch (scheme) {
    case SignatureScheme.rsaPssRsaeSha256:
      final sha256Digest = digest;
      if (sha256Digest is! Sha256MessageDigest) {
        throw const Tls13RsaPssSignatureRoutingError(DigestProfileMismatch());
      }
      final sha256Limits = limits;
      if (sha256Limits is! Tls13Sha256SignatureLimits) {
        throw const Tls13RsaPssSignatureRoutingError(LimitsProfileMismatch());
      }
      try {
        final signature = sig256.verifyRsaPssSha256Signature(
          publicKey,
          message.signature,
          sha256Digest.asBytes,
          dataBlockScratch,
          sha256Limits.limits,
        );
        return VerifiedTls13RsaPssSha256Signature._(
          authorizedScheme: authorizedScheme,
          message: message,
          digest: sha256Digest,
          signature: signature,
        );
      } on sig256.RsaPssSha256SignatureError catch (error) {
        throw Tls13RsaPssSignatureRoutingError(
          Sha256VerificationFailure(error.kind),
        );
      }
    case SignatureScheme.rsaPssRsaeSha384:
      final sha384Digest = digest;
      if (sha384Digest is! Sha384MessageDigest) {
        throw const Tls13RsaPssSignatureRoutingError(DigestProfileMismatch());
      }
      final sha384Limits = limits;
      if (sha384Limits is! Tls13Sha384SignatureLimits) {
        throw const Tls13RsaPssSignatureRoutingError(LimitsProfileMismatch());
      }
      try {
        final signature = sig384.verifyRsaPssSha384Signature(
          publicKey,
          message.signature,
          sha384Digest.asBytes,
          dataBlockScratch,
          sha384Limits.limits,
        );
        return VerifiedTls13RsaPssSha384Signature._(
          authorizedScheme: authorizedScheme,
          message: message,
          digest: sha384Digest,
          signature: signature,
        );
      } on sig384.RsaPssSha384SignatureError catch (error) {
        throw Tls13RsaPssSignatureRoutingError(
          Sha384VerificationFailure(error.kind),
        );
      }
    case SignatureScheme.rsaPssRsaeSha512:
      final sha512Digest = digest;
      if (sha512Digest is! Sha512MessageDigest) {
        throw const Tls13RsaPssSignatureRoutingError(DigestProfileMismatch());
      }
      final sha512Limits = limits;
      if (sha512Limits is! Tls13Sha512SignatureLimits) {
        throw const Tls13RsaPssSignatureRoutingError(LimitsProfileMismatch());
      }
      try {
        final signature = sig512.verifyRsaPssSha512Signature(
          publicKey,
          message.signature,
          sha512Digest.asBytes,
          dataBlockScratch,
          sha512Limits.limits,
        );
        return VerifiedTls13RsaPssSha512Signature._(
          authorizedScheme: authorizedScheme,
          message: message,
          digest: sha512Digest,
          signature: signature,
        );
      } on sig512.RsaPssSha512SignatureError catch (error) {
        throw Tls13RsaPssSignatureRoutingError(
          Sha512VerificationFailure(error.kind),
        );
      }
  }
}
