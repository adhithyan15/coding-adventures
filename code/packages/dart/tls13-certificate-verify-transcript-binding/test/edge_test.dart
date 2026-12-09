/// Edge tests for
/// `coding_adventures_tls13_certificate_verify_transcript_binding`:
/// exact renderings, equality, both-form agreement, and the
/// continuity-mismatch guard.
library;

import 'dart:typed_data';

import 'package:coding_adventures_der_asn1/der_asn1.dart';
import 'package:coding_adventures_hkdf/hkdf.dart';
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
import 'package:coding_adventures_tls13_certificate_verify_transcript_binding/tls13_certificate_verify_transcript_binding.dart';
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
import 'package:coding_adventures_x509_subject_public_key_info/x509_subject_public_key_info.dart';
import 'package:test/test.dart';

const String _publicKeySpkiHex =
    '30820122300d06092a864886f70d01010105000382010f003082010a0282010100'
    'a9a0b8549be6b8be9edb4261bb68f5cdbbc6f668164288368e65f9a615627de3'
    '534435e2e56f80839333265798aac333815d2f5447af611ee6de16a3e86313ea'
    '2be8a53df0c84a3140350095f052d525b386458a9d15d3edb745a5feca28a1d0'
    'e68b13f48274358e97d94136c2cf39c333f970d309323621a880c96a1b7407f2'
    'a0a8af6cec62e8348b861625e60e0945cd4055c3f9b486f67640a4797c5034d'
    'a14e6c6076ff2e5f19345f94540a8054add245613ab4bbab98ef83e4c3944082'
    'e29c492e3a7535cbb10d45686a2f02c1c1fc08f3c6d93cb9c9efabdc3e0494e'
    '609c807eaaaf5d46e9b2b0b1651c7c8c4a09cec15b5b89a3f76d88010ba8303'
    'ed90203010001';

const String _sha256SignatureHex =
    '1daecc6104adf9fdbbc8030b07962ed996bd838fbf21bcc8c54b61922349f02a'
    '22b8ee7ff4830685d98ad22001b6660db8a2228f516dae3478a3c7887ffe8baa'
    'bebf03c0f1baf77af8f1945d2c3634ea0ff5831efc0256cbdb20f1054c691b5d'
    'ff3ab84039265fc095e13d7a7caf6e9ddb38beac7c2c0cc406924f347e39dd90'
    '2d001ad51367942c79edfa88abe8023fde7727fc87579b7899d61f64e67d5685'
    '73437167593f3ff31f0427125e71d3fda83d8d9e72d664d1a80ba7612c8a389'
    '6803024e1763b294df3bc67630d86bd5e89058a019aaac99702ae73b1dc37346'
    '766d4bad7737e4cb49c7a281a03346c18fe6e4e45e937ea72596105aae5972c15';

Uint8List _decodeHex(String hexadecimal) => Uint8List.fromList([
      for (var i = 0; i < hexadecimal.length; i += 2)
        int.parse(hexadecimal.substring(i, i + 2), radix: 16),
    ]);

ValidatedRsaPublicKey _validatedKey() {
  final outer = Asn1Decoder();
  final root = outer.decodeExact(_decodeHex(_publicKeySpkiHex));
  return validateRsaPublicKey(
    decodeX509SubjectPublicKeyInfo(outer, root),
    RsaPublicKeyPolicy(2048, 2048, [BigInt.from(65537)]),
    Asn1Limits(),
  );
}

SelectedCipherSuite _selectedSuite(CipherSuite suite) {
  final entry = CipherSuitePolicyEntry(suite, BigInt.from(4096));
  return CipherSuitePolicy([entry]).select(suite.wireId);
}

void main() {
  group('edges', () {
    test('advance errors render every nested spelling', () {
      // Representative nested paths per family (the full dep
      // trees are pinned in their own lanes; the differential
      // pins the composed struct-`Debug` forms).
      certverify.Tls13RsaPssCertificateVerifyErrorKind sha256HashMismatch() =>
          const certverify.SignatureRoutingFailure(
            route.Sha256VerificationFailure(
              sig256.Sha256SignatureEncodedMessage(
                pss256.Sha256HashMismatch(),
              ),
            ),
          );
      certverify.Tls13RsaPssCertificateVerifyErrorKind sha384Layout() =>
          const certverify.SignatureRoutingFailure(
            route.Sha384VerificationFailure(
              sig384.Sha384SignatureEncodedMessage(
                pss384.Sha384Layout(layout.InvalidTrailerField()),
              ),
            ),
          );
      certverify.Tls13RsaPssCertificateVerifyErrorKind sha512Op() =>
          const certverify.SignatureRoutingFailure(
            route.Sha512VerificationFailure(
              sig512.Sha512SignaturePublicOperation(
                op.RsaPublicOperationErrorKind.signatureLengthMismatch,
              ),
            ),
          );
      // Touch the remaining re-spelling helpers so every arm is
      // covered: the mgf1 leaves, the remaining pss members, and
      // the remaining op variants.
      certverify.Tls13RsaPssCertificateVerifyErrorKind sha256Full() =>
          const certverify.SignatureRoutingFailure(
            route.Sha256VerificationFailure(
              sig256.Sha256SignatureEncodedMessage(
                pss256.Sha256MaskGeneration(mgf256.MaskTooLongForPolicy()),
              ),
            ),
          );
      final cases = <CertificateVerifyTranscriptAdvanceErrorKind, String>{
        const MessageFraming(TruncatedHeader()):
            'MessageFraming(TruncatedHeader)',
        const MessageFraming(SignatureLengthMismatch()):
            'MessageFraming(SignatureLengthMismatch)',
        const MessageFraming(SignatureTooLong()):
            'MessageFraming(SignatureTooLong)',
        const MessageFraming(OutputTooShort()):
            'MessageFraming(OutputTooShort)',
        const SignedInput(InputError.invalidTranscriptHashLength):
            'SignedInput(InvalidTranscriptHashLength)',
        const SignedInput(InputError.outputTooShort):
            'SignedInput(OutputTooShort)',
        AdvanceSignatureVerification(sha256HashMismatch()):
            'SignatureVerification(SignatureRouting(Sha256(EncodedMessage(HashMismatch))))',
        AdvanceSignatureVerification(sha384Layout()):
            'SignatureVerification(SignatureRouting(Sha384(EncodedMessage(Layout(InvalidTrailerField)))))',
        AdvanceSignatureVerification(sha512Op()):
            'SignatureVerification(SignatureRouting(Sha512(PublicOperation(SignatureLengthMismatch))))',
        AdvanceSignatureVerification(
          certverify.SignatureRoutingFailure(
            route.Sha256VerificationFailure(
              sig256.Sha256SignaturePublicOperation(
                op.RsaPublicOperationErrorKind.modulusTooLong,
              ),
            ),
          ),
        ): 'SignatureVerification(SignatureRouting(Sha256(PublicOperation(ModulusTooLong))))',
        AdvanceSignatureVerification(
          certverify.SignatureRoutingFailure(
            route.SignatureSchemeMismatch(),
          ),
        ): 'SignatureVerification(SignatureRouting(SignatureSchemeMismatch))',
        const AdvanceHandshakeFraming(HandshakeErrorKind.outputTooSmall):
            'HandshakeFraming(OutputTooSmall)',
        const AdvanceHandshakeFraming(HandshakeErrorKind.truncatedHeader):
            'HandshakeFraming(TruncatedHeader)',
        const AdvanceTranscript(
          TranscriptErrorKind.transcriptLimitExceeded,
        ): 'Transcript(TranscriptLimitExceeded)',
        const AdvanceTranscript(
          TranscriptErrorKind.helloRetryRequestAlreadyApplied,
        ): 'Transcript(HelloRetryRequestAlreadyApplied)',
        AdvanceSignatureVerification(sha256Full()):
            'SignatureVerification(SignatureRouting(Sha256(EncodedMessage(MaskGeneration(MaskTooLongForPolicy)))))',
        AdvanceSignatureVerification(
          certverify.SignatureRoutingFailure(
            route.Sha256VerificationFailure(
              sig256.Sha256SignatureNonzeroEncodedMessagePrefix(),
            ),
          ),
        ): 'SignatureVerification(SignatureRouting(Sha256(NonzeroEncodedMessagePrefix)))',
        AdvanceSignatureVerification(
          certverify.SignatureRoutingFailure(
            route.Sha384VerificationFailure(
              sig384.Sha384SignatureEncodedMessage(
                pss384.Sha384HashMismatch(),
              ),
            ),
          ),
        ): 'SignatureVerification(SignatureRouting(Sha384(EncodedMessage(HashMismatch))))',
        AdvanceSignatureVerification(
          certverify.SignatureRoutingFailure(
            route.Sha512VerificationFailure(
              sig512.Sha512SignatureEncodedMessage(
                pss512.Sha512HashMismatch(),
              ),
            ),
          ),
        ): 'SignatureVerification(SignatureRouting(Sha512(EncodedMessage(HashMismatch))))',
      };
      cases.forEach((kind, debug) {
        expect(
          '${CertificateVerifyTranscriptAdvanceError(kind)}',
          'TLS 1.3 CertificateVerify transcript-advance error $debug',
        );
      });
      // Cover the remaining re-spelling arms directly.
      final extra = <CertificateVerifyTranscriptAdvanceErrorKind, String>{
        AdvanceSignatureVerification(
          certverify.SignatureRoutingFailure(
            route.Sha384VerificationFailure(
              sig384.Sha384SignatureNonzeroEncodedMessagePrefix(),
            ),
          ),
        ): 'SignatureVerification(SignatureRouting(Sha384(NonzeroEncodedMessagePrefix)))',
        AdvanceSignatureVerification(
          certverify.SignatureRoutingFailure(
            route.Sha512VerificationFailure(
              sig512.Sha512SignatureEncodedMessage(
                pss512.Sha512Layout(
                  layout.EncodedMessageTooLongForPolicy(),
                ),
              ),
            ),
          ),
        ): 'SignatureVerification(SignatureRouting(Sha512(EncodedMessage(Layout(EncodedMessageTooLongForPolicy)))))',
        AdvanceSignatureVerification(
          certverify.SignatureRoutingFailure(
            route.DigestProfileMismatch(),
          ),
        ): 'SignatureVerification(SignatureRouting(DigestProfileMismatch))',
        AdvanceSignatureVerification(
          certverify.SignatureRoutingFailure(
            route.LimitsProfileMismatch(),
          ),
        ): 'SignatureVerification(SignatureRouting(LimitsProfileMismatch))',
        AdvanceSignatureVerification(
          certverify.SignatureRoutingFailure(
            route.Sha384VerificationFailure(
              sig384.Sha384SignatureEncodedMessage(
                pss384.Sha384MaskGeneration(mgf384.MaskTooLongForPolicy()),
              ),
            ),
          ),
        ): 'SignatureVerification(SignatureRouting(Sha384(EncodedMessage(MaskGeneration(MaskTooLongForPolicy)))))',
        AdvanceSignatureVerification(
          certverify.SignatureRoutingFailure(
            route.Sha512VerificationFailure(
              sig512.Sha512SignatureEncodedMessage(
                pss512.Sha512MaskGeneration(mgf512.MaskTooLongForPolicy()),
              ),
            ),
          ),
        ): 'SignatureVerification(SignatureRouting(Sha512(EncodedMessage(MaskGeneration(MaskTooLongForPolicy)))))',
        AdvanceSignatureVerification(
          certverify.SignatureRoutingFailure(
            route.Sha256VerificationFailure(
              sig256.Sha256SignatureEncodedMessage(
                pss256.DataBlockScratchLengthMismatch(),
              ),
            ),
          ),
        ): 'SignatureVerification(SignatureRouting(Sha256(EncodedMessage(DataBlockScratchLengthMismatch))))',
        AdvanceSignatureVerification(
          certverify.SignatureRoutingFailure(
            route.Sha384VerificationFailure(
              sig384.Sha384SignatureEncodedMessage(
                pss384.Sha384InvalidPadding(),
              ),
            ),
          ),
        ): 'SignatureVerification(SignatureRouting(Sha384(EncodedMessage(InvalidPadding))))',
        AdvanceSignatureVerification(
          certverify.SignatureRoutingFailure(
            route.Sha512VerificationFailure(
              sig512.Sha512SignatureEncodedMessage(
                pss512.Sha512InvalidDelimiter(),
              ),
            ),
          ),
        ): 'SignatureVerification(SignatureRouting(Sha512(EncodedMessage(InvalidDelimiter))))',
        AdvanceSignatureVerification(
          certverify.SignatureRoutingFailure(
            route.Sha256VerificationFailure(
              sig256.Sha256SignatureEncodedMessage(
                pss256.Sha256Layout(layout.ZeroEncodedMessageBits()),
              ),
            ),
          ),
        ): 'SignatureVerification(SignatureRouting(Sha256(EncodedMessage(Layout(ZeroEncodedMessageBits)))))',
        AdvanceSignatureVerification(
          certverify.SignatureRoutingFailure(
            route.Sha384VerificationFailure(
              sig384.Sha384SignatureEncodedMessage(
                pss384.Sha384Layout(
                  layout.EncodedMessageLengthMismatch(),
                ),
              ),
            ),
          ),
        ): 'SignatureVerification(SignatureRouting(Sha384(EncodedMessage(Layout(EncodedMessageLengthMismatch)))))',
        AdvanceSignatureVerification(
          certverify.SignatureRoutingFailure(
            route.Sha512VerificationFailure(
              sig512.Sha512SignatureEncodedMessage(
                pss512.Sha512Layout(
                  layout.EncodedMessageTooShortForParameters(),
                ),
              ),
            ),
          ),
        ): 'SignatureVerification(SignatureRouting(Sha512(EncodedMessage(Layout(EncodedMessageTooShortForParameters)))))',
        AdvanceSignatureVerification(
          certverify.SignatureRoutingFailure(
            route.Sha256VerificationFailure(
              sig256.Sha256SignatureEncodedMessage(
                pss256.Sha256Layout(layout.NonzeroUnusedHighBits()),
              ),
            ),
          ),
        ): 'SignatureVerification(SignatureRouting(Sha256(EncodedMessage(Layout(NonzeroUnusedHighBits)))))',
        AdvanceSignatureVerification(
          certverify.SignatureRoutingFailure(
            route.Sha384VerificationFailure(
              sig384.Sha384SignaturePublicOperation(
                op.RsaPublicOperationErrorKind
                    .signatureRepresentativeOutOfRange,
              ),
            ),
          ),
        ): 'SignatureVerification(SignatureRouting(Sha384(PublicOperation(SignatureRepresentativeOutOfRange))))',
        AdvanceSignatureVerification(
          certverify.SignatureRoutingFailure(
            route.Sha384VerificationFailure(
              sig384.Sha384SignatureEncodedMessage(
                pss384.Sha384InvalidDelimiter(),
              ),
            ),
          ),
        ): 'SignatureVerification(SignatureRouting(Sha384(EncodedMessage(InvalidDelimiter))))',
        AdvanceSignatureVerification(
          certverify.SignatureRoutingFailure(
            route.Sha512VerificationFailure(
              sig512.Sha512SignatureEncodedMessage(
                pss512.Sha512InvalidPadding(),
              ),
            ),
          ),
        ): 'SignatureVerification(SignatureRouting(Sha512(EncodedMessage(InvalidPadding))))',
        AdvanceSignatureVerification(
          certverify.SignatureRoutingFailure(
            route.Sha512VerificationFailure(
              sig512.Sha512SignatureEncodedMessage(
                pss512.DataBlockScratchLengthMismatch(),
              ),
            ),
          ),
        ): 'SignatureVerification(SignatureRouting(Sha512(EncodedMessage(DataBlockScratchLengthMismatch))))',
        AdvanceSignatureVerification(
          certverify.SignatureRoutingFailure(
            route.Sha384VerificationFailure(
              sig384.Sha384SignatureEncodedMessage(
                pss384.DataBlockScratchLengthMismatch(),
              ),
            ),
          ),
        ): 'SignatureVerification(SignatureRouting(Sha384(EncodedMessage(DataBlockScratchLengthMismatch))))',
        AdvanceSignatureVerification(
          certverify.SignatureRoutingFailure(
            route.Sha256VerificationFailure(
              sig256.Sha256SignatureEncodedMessage(
                pss256.Sha256InvalidPadding(),
              ),
            ),
          ),
        ): 'SignatureVerification(SignatureRouting(Sha256(EncodedMessage(InvalidPadding))))',
        AdvanceSignatureVerification(
          certverify.SignatureRoutingFailure(
            route.Sha256VerificationFailure(
              sig256.Sha256SignatureEncodedMessage(
                pss256.Sha256InvalidDelimiter(),
              ),
            ),
          ),
        ): 'SignatureVerification(SignatureRouting(Sha256(EncodedMessage(InvalidDelimiter))))',
        AdvanceSignatureVerification(
          certverify.SignatureRoutingFailure(
            route.Sha512VerificationFailure(
              sig512.Sha512SignatureNonzeroEncodedMessagePrefix(),
            ),
          ),
        ): 'SignatureVerification(SignatureRouting(Sha512(NonzeroEncodedMessagePrefix)))',
      };
      extra.forEach((kind, debug) {
        expect(
          '${CertificateVerifyTranscriptAdvanceError(kind)}',
          'TLS 1.3 CertificateVerify transcript-advance error $debug',
        );
      });
    });

    test('continuity errors render every spelling', () {
      final cases = <CertificateVerifyFinishedContinuityErrorKind, String>{
        const EndpointRoleMismatch(): 'EndpointRoleMismatch',
        const ContinuityFinished(
          binding.TranscriptBoundFinishedErrorKind.cipherSuiteMismatch,
        ): 'Finished(CipherSuiteMismatch)',
        const ContinuityFinished(
          binding.TranscriptBoundFinishedErrorKind.hashMismatch,
        ): 'Finished(HashMismatch)',
        const ContinuityFinished(
          binding.TranscriptBoundFinishedErrorKind.peerVerifyDataLengthMismatch,
        ): 'Finished(PeerVerifyDataLengthMismatch)',
        const ContinuityFinished(
          binding.TranscriptBoundFinishedErrorKind.finishedComputation,
        ): 'Finished(FinishedComputation)',
        const ContinuityFinished(
          binding.TranscriptBoundFinishedErrorKind.verifyDataMismatch,
        ): 'Finished(VerifyDataMismatch)',
        const TranscriptContinuityMismatch(): 'TranscriptContinuityMismatch',
      };
      cases.forEach((kind, debug) {
        expect(
          '${CertificateVerifyFinishedContinuityError(kind)}',
          'TLS 1.3 CertificateVerify-to-Finished continuity error $debug',
        );
      });
    });

    test('errors compare by value', () {
      const advance = CertificateVerifyTranscriptAdvanceError(
        MessageFraming(TruncatedHeader()),
      );
      expect(
        advance,
        const CertificateVerifyTranscriptAdvanceError(
          MessageFraming(TruncatedHeader()),
        ),
      );
      expect(
        advance.hashCode,
        const CertificateVerifyTranscriptAdvanceError(
          MessageFraming(TruncatedHeader()),
        ).hashCode,
      );
      expect(advance, advance);
      expect(
        advance ==
            const CertificateVerifyTranscriptAdvanceError(
              MessageFraming(SignatureLengthMismatch()),
            ),
        isFalse,
      );
      expect(
        const MessageFraming(TruncatedHeader()) ==
            const SignedInput(InputError.outputTooShort),
        isFalse,
      );
      expect(
        const SignedInput(InputError.outputTooShort) ==
            const SignedInput(InputError.invalidTranscriptHashLength),
        isFalse,
      );
      expect(advance == 'not an error', isFalse);

      const continuity = CertificateVerifyFinishedContinuityError(
        EndpointRoleMismatch(),
      );
      expect(
        continuity,
        const CertificateVerifyFinishedContinuityError(
          EndpointRoleMismatch(),
        ),
      );
      expect(
        continuity.hashCode,
        const CertificateVerifyFinishedContinuityError(
          EndpointRoleMismatch(),
        ).hashCode,
      );
      expect(
        continuity ==
            const CertificateVerifyFinishedContinuityError(
              TranscriptContinuityMismatch(),
            ),
        isFalse,
      );
      expect(
        const ContinuityFinished(
              binding.TranscriptBoundFinishedErrorKind.cipherSuiteMismatch,
            ) ==
            const ContinuityFinished(
              binding.TranscriptBoundFinishedErrorKind.verifyDataMismatch,
            ),
        isFalse,
      );
      expect(continuity == 'not an error', isFalse);
    });

    test('aliasing behind owned evidence trips continuity', () {
      // The reference move semantics forbid this scenario at
      // compile time; in Dart the shared transcript reference
      // stays usable, so the continuity check guards the
      // evidence loudly instead of trusting it.
      final key = _validatedKey();
      final signature = _decodeHex(_sha256SignatureHex);
      final wireId = SignatureScheme.rsaPssRsaeSha256.wireId;
      final body = Uint8List.fromList([
        (wireId >> 8) & 0xff,
        wireId & 0xff,
        (signature.length >> 8) & 0xff,
        signature.length & 0xff,
        ...signature,
      ]);
      final pending = PendingTls13Transcript(TranscriptPolicy(4096));
      pending.update(
        Uint8List.fromList(
          'selected transcript prefix through Certificate'.codeUnits,
        ),
      );
      final transcript = pending.select(
        _selectedSuite(CipherSuite.tlsChacha20Poly1305Sha256),
      );
      final continuityInput = verifyAndAdvanceOwnedCertificateVerifyTranscript(
        transcript,
        CertificateVerifyRole.server,
        SignatureSchemePolicy([SignatureScheme.rsaPssRsaeSha256]).select(
          SignatureScheme.rsaPssRsaeSha256.wireId,
        ),
        body,
        key,
        Uint8List(maximumInputLength),
        Uint8List(4 + body.length),
        Uint8List(223),
        route.Tls13Sha256SignatureLimits(
          sig256.RsaPssSha256SignatureLimits(300, 300),
        ),
      );
      // Misuse: advance the transcript behind the evidence.
      transcript.update(Uint8List.fromList([0x00]));
      final suite = _selectedSuite(CipherSuite.tlsChacha20Poly1305Sha256);
      final prk = suite.parameters.hkdfHash == HkdfHash.sha256
          ? HkdfPrk.importExact(
              FixedHkdfHash.sha256,
              List<int>.filled(32, 0x11),
            )
          : HkdfPrk.importExact(
              FixedHkdfHash.sha384,
              List<int>.filled(48, 0x22),
            );
      final finishedKey = deriveFinishedKey(
        prk,
        FinishedKeyStorage(suite, FinishedRole.server),
      );
      final peerData = Uint8List(32);
      finishedKey.writeVerifyData(
        continuityInput.transcript.snapshot().asBytes(),
        peerData,
      );
      try {
        verifyFinishedAfterOwnedCertificateVerify(
          continuityInput,
          finishedKey,
          peerData,
        );
        fail('expected an error');
      } on CertificateVerifyFinishedContinuityError catch (error) {
        expect(error.kind, const TranscriptContinuityMismatch());
      }
    });
  });
}
