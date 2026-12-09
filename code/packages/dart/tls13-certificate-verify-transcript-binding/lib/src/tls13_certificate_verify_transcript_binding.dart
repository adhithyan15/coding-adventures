library;

// SPDX-License-Identifier: Apache-2.0
//
// Transcript-bound TLS 1.3 `CertificateVerify` input.
//
// This library snapshots one immutable, cipher-suite-selected repository TLS
// transcript, maps its bound hash algorithm into the exact RFC 8446
// `CertificateVerify` framing metadata, and constructs the role-specific
// signed input. A second stage hashes only that retained input through the
// existing authorized RSA-PSS scheme composition. A third stage accepts only
// that complete outer evidence and delegates the exact decoded message,
// validated RSA key, scratch, and fixed limits to repository-owned RSA-PSS
// verification. A consuming form performs those stages internally and admits
// the exact authenticated CertificateVerify body to an owned transcript as
// one complete handshake encoding. A final consuming transition verifies
// Finished directly from that exact post-CertificateVerify state.
//
// The API accepts neither detached transcript bytes nor caller-selected
// transcript-hash metadata. It does not prove the preceding ordered handshake
// state, authorize the selected role, bind a certificate key to a reviewed
// path, prove the preceding flight order, append Finished, or make TLS or
// HTTPS available.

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
import 'package:coding_adventures_tls13_certificate_verify_input/tls13_certificate_verify_input.dart';
import 'package:coding_adventures_tls13_certificate_verify_message/tls13_certificate_verify_message.dart';
import 'package:coding_adventures_tls13_cipher_suite_policy/tls13_cipher_suite_policy.dart';
import 'package:coding_adventures_tls13_finished/tls13_finished.dart';
import 'package:coding_adventures_tls13_finished_transcript_binding/tls13_finished_transcript_binding.dart'
    as binding;
import 'package:coding_adventures_tls13_handshake/tls13_handshake.dart';
import 'package:coding_adventures_tls13_rsa_pss_certificate_verify/tls13_rsa_pss_certificate_verify.dart'
    as certverify;
import 'package:coding_adventures_tls13_rsa_pss_signature_routing/tls13_rsa_pss_signature_routing.dart'
    as route;
import 'package:coding_adventures_tls13_signature_scheme_policy/tls13_signature_scheme_policy.dart';
import 'package:coding_adventures_tls13_transcript/tls13_transcript.dart';
import 'package:coding_adventures_x509_rsa_public_key/x509_rsa_public_key.dart';

/// One exact framed input bound to the selected transcript state that produced
/// its snapshot.
///
/// This value intentionally derives neither `Copy` nor `Clone`. Its immutable
/// transcript borrow prevents that state from advancing while the evidence is
/// live, and its input borrow prevents caller-owned output mutation.
final class TranscriptBoundCertificateVerifyInput {
  const TranscriptBoundCertificateVerifyInput._({
    required this.transcript,
    required this.snapshot,
    required this.input,
  });

  /// Return the exact selected transcript state retained by this evidence.
  final SelectedTls13Transcript transcript;

  /// Return the exact suite-bound snapshot framed into the signed input.
  final TranscriptHash snapshot;

  /// Return the exact role-bound RFC 8446 signed input.
  final CertificateVerifyInput input;

  /// Bare redacted rendering, byte-exact with the reference's
  /// `Debug` impl.
  @override
  String toString() => 'TranscriptBoundCertificateVerifyInput';
}

/// Snapshot one selected transcript and construct its exact role-specific
/// `CertificateVerify` signed input.
///
/// The transcript chooses both digest bytes and digest-length metadata. The
/// caller chooses only the endpoint role and output storage. The underlying
/// framing boundary preflights output capacity before changing `output`.
TranscriptBoundCertificateVerifyInput bindCertificateVerifyTranscript(
  SelectedTls13Transcript transcript,
  CertificateVerifyRole role,
  Uint8List output,
) {
  final snapshot = transcript.snapshot();
  final algorithm = switch (snapshot.algorithm) {
    HkdfHash.sha256 => TranscriptHashAlgorithm.sha256,
    HkdfHash.sha384 => TranscriptHashAlgorithm.sha384,
  };
  final input = buildCertificateVerifyInput(
    role,
    algorithm,
    snapshot.asBytes(),
    output,
  );

  return TranscriptBoundCertificateVerifyInput._(
    transcript: transcript,
    snapshot: snapshot,
    input: input,
  );
}

/// Non-copyable evidence retaining both transcript-bound framing and the exact
/// scheme-bound hash evidence derived from it.
final class HashedTranscriptBoundCertificateVerifyInput {
  const HashedTranscriptBoundCertificateVerifyInput._({
    required this.boundInput,
    required this.hashedInput,
  });

  /// Return the exact selected-transcript framing evidence.
  final TranscriptBoundCertificateVerifyInput boundInput;

  /// Return the exact authorized-scheme hash evidence.
  final certverify.HashedTls13CertificateVerifyInput hashedInput;

  /// Bare redacted rendering, byte-exact with the reference's
  /// `Debug` impl.
  @override
  String toString() => 'HashedTranscriptBoundCertificateVerifyInput';
}

/// Hash only the exact input retained by selected-transcript framing evidence.
HashedTranscriptBoundCertificateVerifyInput
    hashTranscriptBoundCertificateVerifyInput(
  AuthorizedSignatureScheme authorizedScheme,
  TranscriptBoundCertificateVerifyInput boundInput,
) {
  final hashedInput = certverify.hashTls13CertificateVerifyInput(
    authorizedScheme,
    boundInput.input,
  );
  return HashedTranscriptBoundCertificateVerifyInput._(
    boundInput: boundInput,
    hashedInput: hashedInput,
  );
}

/// Non-copyable signature-verdict evidence retaining the complete outer
/// selected-transcript proof rather than only its lower hash evidence.
final class VerifiedTranscriptBoundCertificateVerify {
  const VerifiedTranscriptBoundCertificateVerify._({
    required this.hashedInput,
    required this.verification,
  });

  /// Return the exact outer transcript-bound hash evidence required for this
  /// verdict.
  final HashedTranscriptBoundCertificateVerifyInput hashedInput;

  /// Return the exact lower repository-owned RSA-PSS verification evidence.
  final certverify.VerifiedTls13RsaPssCertificateVerify verification;

  /// Bare redacted rendering, byte-exact with the reference's
  /// `Debug` impl.
  @override
  String toString() => 'VerifiedTranscriptBoundCertificateVerify';
}

/// Verify one exact decoded RSA-PSS `CertificateVerify` message using only
/// outer transcript-bound hash evidence.
VerifiedTranscriptBoundCertificateVerify verifyTranscriptBoundCertificateVerify(
  HashedTranscriptBoundCertificateVerifyInput hashedInput,
  CertificateVerifyMessage message,
  ValidatedRsaPublicKey publicKey,
  Uint8List dataBlockScratch,
  route.Tls13RsaPssSignatureLimits limits,
) {
  final verification = certverify.verifyTls13RsaPssCertificateVerify(
    hashedInput.hashedInput,
    message,
    publicKey,
    dataBlockScratch,
    limits,
  );

  return VerifiedTranscriptBoundCertificateVerify._(
    hashedInput: hashedInput,
    verification: verification,
  );
}

/// Stable, payload-free failures from consuming CertificateVerify transcript
/// advancement.
sealed class CertificateVerifyTranscriptAdvanceErrorKind {
  const CertificateVerifyTranscriptAdvanceErrorKind();
}

/// The exact borrowed CertificateVerify body was not structurally valid.
final class MessageFraming extends CertificateVerifyTranscriptAdvanceErrorKind {
  const MessageFraming(this.error);

  final MessageError error;

  @override
  bool operator ==(Object other) =>
      other is MessageFraming && other.error == error;

  @override
  int get hashCode => error.hashCode;
}

/// The selected transcript could not be framed into the signed input.
final class SignedInput extends CertificateVerifyTranscriptAdvanceErrorKind {
  const SignedInput(this.error);

  final InputError error;

  @override
  bool operator ==(Object other) =>
      other is SignedInput && other.error == error;

  @override
  int get hashCode => error.hashCode;
}

/// Repository-owned RSA-PSS verification rejected the exact message.
final class AdvanceSignatureVerification
    extends CertificateVerifyTranscriptAdvanceErrorKind {
  const AdvanceSignatureVerification(this.kind);

  final certverify.Tls13RsaPssCertificateVerifyErrorKind kind;

  @override
  bool operator ==(Object other) =>
      other is AdvanceSignatureVerification && other.kind == kind;

  @override
  int get hashCode => kind.hashCode;
}

/// The authenticated body could not be framed as one handshake message.
final class AdvanceHandshakeFraming
    extends CertificateVerifyTranscriptAdvanceErrorKind {
  const AdvanceHandshakeFraming(this.kind);

  final HandshakeErrorKind kind;

  @override
  bool operator ==(Object other) =>
      other is AdvanceHandshakeFraming && other.kind == kind;

  @override
  int get hashCode => kind.hashCode;
}

/// The complete authenticated encoding could not advance the transcript.
final class AdvanceTranscript
    extends CertificateVerifyTranscriptAdvanceErrorKind {
  const AdvanceTranscript(this.kind);

  final TranscriptErrorKind kind;

  @override
  bool operator ==(Object other) =>
      other is AdvanceTranscript && other.kind == kind;

  @override
  int get hashCode => kind.hashCode;
}

/// One redacted consuming CertificateVerify transcript-advance failure.
final class CertificateVerifyTranscriptAdvanceError implements Exception {
  const CertificateVerifyTranscriptAdvanceError(this.kind);

  final CertificateVerifyTranscriptAdvanceErrorKind kind;

  @override
  bool operator ==(Object other) =>
      other is CertificateVerifyTranscriptAdvanceError && other.kind == kind;

  @override
  int get hashCode => kind.hashCode;

  /// The reference's `Display` rendering: Dart has a single
  /// rendering channel, so `Display` wins over `Debug`; the
  /// embedded kind spelling is the reference `{:?}`.
  @override
  String toString() =>
      'TLS 1.3 CertificateVerify transcript-advance error ${_debugKind(kind)}';

  static String _debugKind(CertificateVerifyTranscriptAdvanceErrorKind kind) =>
      switch (kind) {
        MessageFraming(:final error) =>
          'MessageFraming(${_messageName(error)})',
        SignedInput(:final error) => 'SignedInput(${error.debugName})',
        AdvanceSignatureVerification(:final kind) =>
          'SignatureVerification(${_certVerifyName(kind)})',
        AdvanceHandshakeFraming(:final kind) =>
          'HandshakeFraming(${kind.debugName})',
        AdvanceTranscript(:final kind) => 'Transcript(${kind.debugName})',
      };

  /// Dependency `{:?}` re-spellings. The switches are
  /// exhaustive: a new dependency kind is a compile error
  /// here, never a silent mis-rendering.
  static String _messageName(MessageError error) => switch (error) {
        TruncatedHeader() => 'TruncatedHeader',
        SignatureLengthMismatch() => 'SignatureLengthMismatch',
        SignatureTooLong() => 'SignatureTooLong',
        OutputTooShort() => 'OutputTooShort',
      };

  static String _certVerifyName(
          certverify.Tls13RsaPssCertificateVerifyErrorKind kind) =>
      switch (kind) {
        certverify.SignatureRoutingFailure(:final kind) =>
          'SignatureRouting(${_routeName(kind)})',
      };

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

/// Non-copyable evidence owning one transcript advanced by an authenticated
/// exact CertificateVerify handshake encoding.
final class OwnedVerifiedCertificateVerifyTranscript {
  const OwnedVerifiedCertificateVerifyTranscript._({
    required this.transcript,
    required this.beforeSnapshot,
    required this.afterSnapshot,
    required this.role,
    required this.authorizedScheme,
    required this.certificateVerifyBody,
    required this.publicKey,
    required this.encodedHandshakeLength,
  });

  /// Borrow the exact selected transcript after authenticated advancement.
  final SelectedTls13Transcript transcript;

  /// Return the transcript snapshot authenticated by CertificateVerify.
  final TranscriptHash beforeSnapshot;

  /// Return the transcript snapshot after hashing the complete message.
  final TranscriptHash afterSnapshot;

  /// Return the endpoint role framed into the authenticated signed input.
  final CertificateVerifyRole role;

  /// Return the exact policy-authorized signature scheme.
  final AuthorizedSignatureScheme authorizedScheme;

  /// Borrow the exact structurally decoded body hashed into the transcript.
  /// This view aliases the caller's bytes, matching the reference borrow.
  final Uint8List certificateVerifyBody;

  /// Return the exact validated RSA key used for signature verification.
  final ValidatedRsaPublicKey publicKey;

  /// Return the complete handshake encoding length added to the transcript.
  final int encodedHandshakeLength;

  /// Bare redacted rendering, byte-exact with the reference's
  /// `Debug` impl.
  @override
  String toString() => 'OwnedVerifiedCertificateVerifyTranscript';
}

/// Authenticate one exact CertificateVerify body and advance an owned selected
/// transcript with that complete handshake encoding.
///
/// The exact body is decoded internally before any signed-input output changes.
/// Signature verification is completed against the transcript's captured
/// pre-message snapshot before the body is framed and admitted to the owned
/// transcript. Every failure consumes the transcript and returns only a stable
/// redacted category, preventing caller retry or reuse of partial state.
///
/// Dart cannot move values, so callers must drop the transcript reference
/// after this consuming form, mirroring the ownership transfer.
OwnedVerifiedCertificateVerifyTranscript
    verifyAndAdvanceOwnedCertificateVerifyTranscript(
  SelectedTls13Transcript transcript,
  CertificateVerifyRole role,
  AuthorizedSignatureScheme authorizedScheme,
  Uint8List certificateVerifyBody,
  ValidatedRsaPublicKey publicKey,
  Uint8List signedInputOutput,
  Uint8List handshakeOutput,
  Uint8List dataBlockScratch,
  route.Tls13RsaPssSignatureLimits limits,
) {
  final CertificateVerifyMessage message;
  try {
    message = CertificateVerifyMessage.decode(certificateVerifyBody);
  } on MessageError catch (error) {
    throw CertificateVerifyTranscriptAdvanceError(MessageFraming(error));
  }
  final beforeSnapshot = transcript.snapshot();

  final TranscriptBoundCertificateVerifyInput bound;
  try {
    bound = bindCertificateVerifyTranscript(
      transcript,
      role,
      signedInputOutput,
    );
  } on InputError catch (error) {
    throw CertificateVerifyTranscriptAdvanceError(SignedInput(error));
  }
  final hashed = hashTranscriptBoundCertificateVerifyInput(
    authorizedScheme,
    bound,
  );
  try {
    verifyTranscriptBoundCertificateVerify(
      hashed,
      message,
      publicKey,
      dataBlockScratch,
      limits,
    );
  } on certverify.Tls13RsaPssCertificateVerifyError catch (error) {
    throw CertificateVerifyTranscriptAdvanceError(
      AdvanceSignatureVerification(error.kind),
    );
  }

  // Infallible by construction: the allowlist is fixed and valid,
  // and the decoded body length (at most 65539) sits far below
  // the uint24 policy ceiling, so no catch is needed here.
  final handshakePolicy = Tls13HandshakePolicy(
    [Tls13HandshakeType.certificateVerify],
    certificateVerifyBody.length,
  );
  final int encodedHandshakeLength;
  try {
    encodedHandshakeLength = encodeTls13Handshake(
      handshakePolicy,
      Tls13HandshakeType.certificateVerify,
      certificateVerifyBody,
      handshakeOutput,
    );
  } on HandshakeError catch (error) {
    throw CertificateVerifyTranscriptAdvanceError(
      AdvanceHandshakeFraming(error.kind),
    );
  }
  try {
    transcript.update(
      Uint8List.sublistView(handshakeOutput, 0, encodedHandshakeLength),
    );
  } on TranscriptError catch (error) {
    throw CertificateVerifyTranscriptAdvanceError(
      AdvanceTranscript(error.kind),
    );
  }
  final afterSnapshot = transcript.snapshot();

  return OwnedVerifiedCertificateVerifyTranscript._(
    transcript: transcript,
    beforeSnapshot: beforeSnapshot,
    afterSnapshot: afterSnapshot,
    role: role,
    authorizedScheme: authorizedScheme,
    certificateVerifyBody: certificateVerifyBody,
    publicKey: publicKey,
    encodedHandshakeLength: encodedHandshakeLength,
  );
}

/// Stable, payload-free failures from consuming CertificateVerify-to-Finished
/// transcript continuity.
sealed class CertificateVerifyFinishedContinuityErrorKind {
  const CertificateVerifyFinishedContinuityErrorKind();
}

/// The Finished sender role differed from the authenticated signature role.
final class EndpointRoleMismatch
    extends CertificateVerifyFinishedContinuityErrorKind {
  const EndpointRoleMismatch();

  @override
  bool operator ==(Object other) => other is EndpointRoleMismatch;

  @override
  int get hashCode => 0;
}

/// Exact selected-transcript Finished verification failed.
final class ContinuityFinished
    extends CertificateVerifyFinishedContinuityErrorKind {
  const ContinuityFinished(this.kind);

  final binding.TranscriptBoundFinishedErrorKind kind;

  @override
  bool operator ==(Object other) =>
      other is ContinuityFinished && other.kind == kind;

  @override
  int get hashCode => kind.hashCode;
}

/// The Finished binding did not snapshot the retained post-signature state.
final class TranscriptContinuityMismatch
    extends CertificateVerifyFinishedContinuityErrorKind {
  const TranscriptContinuityMismatch();

  @override
  bool operator ==(Object other) => other is TranscriptContinuityMismatch;

  @override
  int get hashCode => 1;
}

/// One redacted consuming CertificateVerify-to-Finished continuity failure.
final class CertificateVerifyFinishedContinuityError implements Exception {
  const CertificateVerifyFinishedContinuityError(this.kind);

  final CertificateVerifyFinishedContinuityErrorKind kind;

  @override
  bool operator ==(Object other) =>
      other is CertificateVerifyFinishedContinuityError && other.kind == kind;

  @override
  int get hashCode => kind.hashCode;

  /// The reference's `Display` rendering: Dart has a single
  /// rendering channel, so `Display` wins over `Debug`; the
  /// embedded kind spelling is the reference `{:?}`.
  @override
  String toString() =>
      'TLS 1.3 CertificateVerify-to-Finished continuity error ${_debugKind(kind)}';

  static String _debugKind(CertificateVerifyFinishedContinuityErrorKind kind) =>
      switch (kind) {
        EndpointRoleMismatch() => 'EndpointRoleMismatch',
        ContinuityFinished(:final kind) => 'Finished(${_bindingName(kind)})',
        TranscriptContinuityMismatch() => 'TranscriptContinuityMismatch',
      };

  static String _bindingName(binding.TranscriptBoundFinishedErrorKind kind) =>
      switch (kind) {
        binding.TranscriptBoundFinishedErrorKind.cipherSuiteMismatch =>
          'CipherSuiteMismatch',
        binding.TranscriptBoundFinishedErrorKind.hashMismatch => 'HashMismatch',
        binding.TranscriptBoundFinishedErrorKind.peerVerifyDataLengthMismatch =>
          'PeerVerifyDataLengthMismatch',
        binding.TranscriptBoundFinishedErrorKind.finishedComputation =>
          'FinishedComputation',
        binding.TranscriptBoundFinishedErrorKind.verifyDataMismatch =>
          'VerifyDataMismatch',
      };
}

/// Non-copyable evidence retaining one authenticated CertificateVerify
/// transition and exact Finished verification over its resulting transcript.
final class OwnedVerifiedCertificateVerifyFinishedContinuity {
  const OwnedVerifiedCertificateVerifyFinishedContinuity._({
    required this.beforeCertificateVerifySnapshot,
    required this.afterCertificateVerifySnapshot,
    required this.role,
    required this.authorizedScheme,
    required this.certificateVerifyBody,
    required this.publicKey,
    required this.encodedCertificateVerifyLength,
    required this.finished,
  });

  /// Return the snapshot authenticated by CertificateVerify.
  final TranscriptHash beforeCertificateVerifySnapshot;

  /// Return the post-CertificateVerify snapshot authenticated by Finished.
  final TranscriptHash afterCertificateVerifySnapshot;

  /// Return the endpoint role shared by both authenticated messages.
  final CertificateVerifyRole role;

  /// Return the policy-authorized CertificateVerify signature scheme.
  final AuthorizedSignatureScheme authorizedScheme;

  /// Borrow the exact authenticated CertificateVerify body.
  /// This view aliases the caller's bytes, matching the reference borrow.
  final Uint8List certificateVerifyBody;

  /// Return the validated RSA key used for CertificateVerify.
  final ValidatedRsaPublicKey publicKey;

  /// Return the complete CertificateVerify handshake encoding length.
  final int encodedCertificateVerifyLength;

  /// Return the owned transcript and repository Finished verdict.
  final binding.OwnedVerifiedTranscriptBoundFinished finished;

  /// Bare redacted rendering, byte-exact with the reference's
  /// `Debug` impl.
  @override
  String toString() => 'OwnedVerifiedCertificateVerifyFinishedContinuity';
}

/// Consume an authenticated post-CertificateVerify transcript and verify
/// Finished directly against that exact state.
///
/// Sender-role mismatch fails before Finished verification. The repository
/// Finished transcript binding then checks selected-suite equality, snapshots
/// only the consumed transcript, and authenticates the exact peer verify-data.
/// Every failure consumes all earlier evidence and returns no transcript state.
///
/// Dart cannot move values, so callers must drop the continuity input
/// reference after this consuming form, mirroring the ownership transfer.
OwnedVerifiedCertificateVerifyFinishedContinuity
    verifyFinishedAfterOwnedCertificateVerify(
  OwnedVerifiedCertificateVerifyTranscript certificateVerify,
  FinishedKey finishedKey,
  Uint8List peerVerifyData,
) {
  // Roles agree exactly when both are client or both are server,
  // which is precisely the reference's map-then-compare. A switch
  // on the evidence role would carry a dead client arm (no
  // client-role vectors exist to construct such evidence), so the
  // agreement reads as one branchless boolean instead.
  final rolesAgree = (certificateVerify.role == CertificateVerifyRole.client) ==
      (finishedKey.role == FinishedRole.client);
  if (!rolesAgree) {
    throw const CertificateVerifyFinishedContinuityError(
      EndpointRoleMismatch(),
    );
  }

  final transcript = certificateVerify.transcript;
  final beforeSnapshot = certificateVerify.beforeSnapshot;
  final afterSnapshot = certificateVerify.afterSnapshot;
  final role = certificateVerify.role;
  final authorizedScheme = certificateVerify.authorizedScheme;
  final certificateVerifyBody = certificateVerify.certificateVerifyBody;
  final publicKey = certificateVerify.publicKey;
  final encodedHandshakeLength = certificateVerify.encodedHandshakeLength;
  final binding.OwnedVerifiedTranscriptBoundFinished finished;
  try {
    finished = binding.verifyOwnedTranscriptBoundFinished(
      transcript,
      finishedKey,
      peerVerifyData,
    );
  } on binding.TranscriptBoundFinishedError catch (error) {
    throw CertificateVerifyFinishedContinuityError(
      ContinuityFinished(error.kind),
    );
  }
  if (finished.snapshot != afterSnapshot) {
    // Reachable in Dart only through aliasing misuse (mutating
    // the transcript behind the owned evidence, which the
    // reference move semantics forbid); the reference keeps the
    // same check fail-closed.
    throw const CertificateVerifyFinishedContinuityError(
      TranscriptContinuityMismatch(),
    );
  }

  return OwnedVerifiedCertificateVerifyFinishedContinuity._(
    beforeCertificateVerifySnapshot: beforeSnapshot,
    afterCertificateVerifySnapshot: afterSnapshot,
    role: role,
    authorizedScheme: authorizedScheme,
    certificateVerifyBody: certificateVerifyBody,
    publicKey: publicKey,
    encodedCertificateVerifyLength: encodedHandshakeLength,
    finished: finished,
  );
}
