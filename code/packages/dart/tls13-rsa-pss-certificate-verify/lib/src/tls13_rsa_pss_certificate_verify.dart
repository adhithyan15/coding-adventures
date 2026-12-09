library;

// SPDX-License-Identifier: Apache-2.0
//
// Bound TLS 1.3 RSA-PSS `CertificateVerify`.
//
// This library hashes one exact, already-framed TLS 1.3 `CertificateVerify`
// signed input with the hash bound to an authorized RSA-PSS RSAE scheme. A
// second stage accepts only that retained hash evidence and delegates the
// exact decoded signature, validated RSA key, scratch, and fixed limits to
// repository-owned RSA-PSS routing.
//
// It does not prove transcript provenance, select a cipher suite, parse or
// validate certificates, sequence a handshake, protect records, or perform
// I/O.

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
import 'package:coding_adventures_sha256/coding_adventures_sha256.dart'
    as sha256;
import 'package:coding_adventures_sha384/sha384.dart' as sha384;
import 'package:coding_adventures_sha512/coding_adventures_sha512.dart'
    as sha512;
import 'package:coding_adventures_tls13_certificate_verify_input/tls13_certificate_verify_input.dart';
import 'package:coding_adventures_tls13_certificate_verify_message/tls13_certificate_verify_message.dart';
import 'package:coding_adventures_tls13_rsa_pss_signature_routing/tls13_rsa_pss_signature_routing.dart'
    as route;
import 'package:coding_adventures_tls13_signature_scheme_policy/tls13_signature_scheme_policy.dart';
import 'package:coding_adventures_x509_rsa_public_key/x509_rsa_public_key.dart';

/// Non-copyable evidence binding one authorized scheme to the digest of one
/// exact framed `CertificateVerify` signed input.
final class HashedTls13CertificateVerifyInput {
  const HashedTls13CertificateVerifyInput._({
    required this.authorizedScheme,
    required this.input,
    required Uint8List digest,
    required route.RsaPssSignatureProfile profile,
  })  : _digest = digest,
        _profile = profile;

  /// Return the exact policy-authorized scheme that selected the hash.
  final AuthorizedSignatureScheme authorizedScheme;

  /// Return the exact framed signed input that was hashed.
  final CertificateVerifyInput input;

  final Uint8List _digest;
  final route.RsaPssSignatureProfile _profile;

  /// Borrow the owned digest under its exact fixed RSA-PSS profile.
  route.RsaPssMessageDigest digest() => switch (_profile) {
        route.RsaPssSignatureProfile.sha256 =>
          route.Sha256MessageDigest(_digest),
        route.RsaPssSignatureProfile.sha384 =>
          route.Sha384MessageDigest(_digest),
        route.RsaPssSignatureProfile.sha512 =>
          route.Sha512MessageDigest(_digest),
      };

  /// Bare redacted rendering, byte-exact with the reference's
  /// `Debug` impl.
  @override
  String toString() => 'HashedTls13CertificateVerifyInput';
}

/// Hash one exact framed signed input with the authorized scheme's fixed hash.
///
/// All supported input encodings are far below the repository hash primitives'
/// message-length bounds, so this operation is infallible after the input and
/// scheme have independently been validated.
HashedTls13CertificateVerifyInput hashTls13CertificateVerifyInput(
  AuthorizedSignatureScheme authorizedScheme,
  CertificateVerifyInput input,
) {
  final Uint8List digest;
  final route.RsaPssSignatureProfile profile;
  switch (authorizedScheme.scheme) {
    case SignatureScheme.rsaPssRsaeSha256:
      digest = sha256.sha256(input.asBytes);
      profile = route.RsaPssSignatureProfile.sha256;
    case SignatureScheme.rsaPssRsaeSha384:
      digest = sha384.sha384(input.asBytes);
      profile = route.RsaPssSignatureProfile.sha384;
    case SignatureScheme.rsaPssRsaeSha512:
      digest = sha512.sha512(input.asBytes);
      profile = route.RsaPssSignatureProfile.sha512;
  }
  return HashedTls13CertificateVerifyInput._(
    authorizedScheme: authorizedScheme,
    input: input,
    digest: digest,
    profile: profile,
  );
}

/// Stable payload-free failures from fixed RSA-PSS signature routing.
sealed class Tls13RsaPssCertificateVerifyErrorKind {
  const Tls13RsaPssCertificateVerifyErrorKind();
}

/// The retained hash evidence could not verify the exact message and key.
final class SignatureRoutingFailure
    extends Tls13RsaPssCertificateVerifyErrorKind {
  const SignatureRoutingFailure(this.kind);

  final route.Tls13RsaPssSignatureRoutingErrorKind kind;

  @override
  bool operator ==(Object other) =>
      other is SignatureRoutingFailure && other.kind == kind;

  @override
  int get hashCode => kind.hashCode;
}

/// One redacted bound `CertificateVerify` failure.
final class Tls13RsaPssCertificateVerifyError implements Exception {
  const Tls13RsaPssCertificateVerifyError(this.kind);

  final Tls13RsaPssCertificateVerifyErrorKind kind;

  @override
  bool operator ==(Object other) =>
      other is Tls13RsaPssCertificateVerifyError && other.kind == kind;

  @override
  int get hashCode => kind.hashCode;

  /// The reference's `Display` rendering: Dart has a single
  /// rendering channel, so `Display` wins over `Debug`; the
  /// embedded kind spelling is the reference `{:?}`.
  @override
  String toString() =>
      'TLS RSA-PSS CertificateVerify error ${_debugKind(kind)}';

  static String _debugKind(Tls13RsaPssCertificateVerifyErrorKind kind) =>
      switch (kind) {
        SignatureRoutingFailure(:final kind) =>
          'SignatureRouting(${_routeName(kind)})',
      };

  /// Dependency `{:?}` re-spellings. The switches are
  /// exhaustive: a new dependency kind is a compile error
  /// here, never a silent mis-rendering.
  static String _routeName(route.Tls13RsaPssSignatureRoutingErrorKind kind) =>
      switch (kind) {
        route.SignatureSchemeMismatch() => 'SignatureSchemeMismatch',
        route.DigestProfileMismatch() => 'DigestProfileMismatch',
        route.LimitsProfileMismatch() => 'LimitsProfileMismatch',
        route.Sha256VerificationFailure(:final kind) =>
          'Sha256(${_sig256Name(kind)})',
        route.Sha384VerificationFailure(:final kind) =>
          'Sha384(${_sig384Name(kind)})',
        route.Sha512VerificationFailure(:final kind) =>
          'Sha512(${_sig512Name(kind)})',
      };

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

/// Non-copyable evidence binding the exact hashed input to exact routed RSA-PSS
/// verification evidence.
final class VerifiedTls13RsaPssCertificateVerify {
  const VerifiedTls13RsaPssCertificateVerify._({
    required this.hashedInput,
    required this.signature,
  });

  /// Return the exact retained input-hash evidence.
  final HashedTls13CertificateVerifyInput hashedInput;

  /// Return the exact fixed RSA-PSS routing evidence.
  final route.VerifiedTls13RsaPssSignature signature;

  /// Bare redacted rendering, byte-exact with the reference's
  /// `Debug` impl.
  @override
  String toString() => 'VerifiedTls13RsaPssCertificateVerify';
}

/// Verify one decoded RSA-PSS `CertificateVerify` using only exact retained
/// input-hash evidence.
VerifiedTls13RsaPssCertificateVerify verifyTls13RsaPssCertificateVerify(
  HashedTls13CertificateVerifyInput hashedInput,
  CertificateVerifyMessage message,
  ValidatedRsaPublicKey publicKey,
  Uint8List dataBlockScratch,
  route.Tls13RsaPssSignatureLimits limits,
) {
  late final route.VerifiedTls13RsaPssSignature signature;
  try {
    signature = route.verifyTls13RsaPssSignature(
      hashedInput.authorizedScheme,
      message,
      publicKey,
      hashedInput.digest(),
      dataBlockScratch,
      limits,
    );
  } on route.Tls13RsaPssSignatureRoutingError catch (error) {
    throw Tls13RsaPssCertificateVerifyError(
      SignatureRoutingFailure(error.kind),
    );
  }

  return VerifiedTls13RsaPssCertificateVerify._(
    hashedInput: hashedInput,
    signature: signature,
  );
}
