/// Edge tests for
/// `coding_adventures_tls13_rsa_pss_certificate_verify`:
/// exact renderings, equality, hash binding, aliasing.
library;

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
import 'package:coding_adventures_tls13_rsa_pss_certificate_verify/tls13_rsa_pss_certificate_verify.dart';
import 'package:coding_adventures_tls13_rsa_pss_signature_routing/tls13_rsa_pss_signature_routing.dart'
    as route;
import 'package:coding_adventures_tls13_signature_scheme_policy/tls13_signature_scheme_policy.dart';
import 'package:test/test.dart';

void main() {
  group('edges', () {
    test('errors render every routed spelling', () {
      final cases = <Tls13RsaPssCertificateVerifyErrorKind, String>{
        const SignatureRoutingFailure(
          route.SignatureSchemeMismatch(),
        ): 'SignatureRouting(SignatureSchemeMismatch)',
        const SignatureRoutingFailure(
          route.DigestProfileMismatch(),
        ): 'SignatureRouting(DigestProfileMismatch)',
        const SignatureRoutingFailure(
          route.LimitsProfileMismatch(),
        ): 'SignatureRouting(LimitsProfileMismatch)',
        // SHA-256 routes (full nested tree).
        const SignatureRoutingFailure(
          route.Sha256VerificationFailure(
            sig256.Sha256SignaturePublicOperation(
              op.RsaPublicOperationErrorKind.modulusTooLong,
            ),
          ),
        ): 'SignatureRouting(Sha256(PublicOperation(ModulusTooLong)))',
        const SignatureRoutingFailure(
          route.Sha256VerificationFailure(
            sig256.Sha256SignaturePublicOperation(
              op.RsaPublicOperationErrorKind.signatureLengthMismatch,
            ),
          ),
        ): 'SignatureRouting(Sha256(PublicOperation(SignatureLengthMismatch)))',
        const SignatureRoutingFailure(
          route.Sha256VerificationFailure(
            sig256.Sha256SignaturePublicOperation(
              op.RsaPublicOperationErrorKind.signatureRepresentativeOutOfRange,
            ),
          ),
        ): 'SignatureRouting(Sha256(PublicOperation(SignatureRepresentativeOutOfRange)))',
        const SignatureRoutingFailure(
          route.Sha256VerificationFailure(
            sig256.Sha256SignatureNonzeroEncodedMessagePrefix(),
          ),
        ): 'SignatureRouting(Sha256(NonzeroEncodedMessagePrefix))',
        const SignatureRoutingFailure(
          route.Sha256VerificationFailure(
            sig256.Sha256SignatureEncodedMessage(
              pss256.Sha256Layout(layout.EncodedMessageTooLongForPolicy()),
            ),
          ),
        ): 'SignatureRouting(Sha256(EncodedMessage(Layout(EncodedMessageTooLongForPolicy))))',
        const SignatureRoutingFailure(
          route.Sha256VerificationFailure(
            sig256.Sha256SignatureEncodedMessage(
              pss256.Sha256Layout(layout.ZeroEncodedMessageBits()),
            ),
          ),
        ): 'SignatureRouting(Sha256(EncodedMessage(Layout(ZeroEncodedMessageBits))))',
        const SignatureRoutingFailure(
          route.Sha256VerificationFailure(
            sig256.Sha256SignatureEncodedMessage(
              pss256.Sha256Layout(layout.EncodedMessageLengthMismatch()),
            ),
          ),
        ): 'SignatureRouting(Sha256(EncodedMessage(Layout(EncodedMessageLengthMismatch))))',
        const SignatureRoutingFailure(
          route.Sha256VerificationFailure(
            sig256.Sha256SignatureEncodedMessage(
              pss256.Sha256Layout(layout.EncodedMessageTooShortForParameters()),
            ),
          ),
        ): 'SignatureRouting(Sha256(EncodedMessage(Layout(EncodedMessageTooShortForParameters))))',
        const SignatureRoutingFailure(
          route.Sha256VerificationFailure(
            sig256.Sha256SignatureEncodedMessage(
              pss256.Sha256Layout(layout.InvalidTrailerField()),
            ),
          ),
        ): 'SignatureRouting(Sha256(EncodedMessage(Layout(InvalidTrailerField))))',
        const SignatureRoutingFailure(
          route.Sha256VerificationFailure(
            sig256.Sha256SignatureEncodedMessage(
              pss256.Sha256Layout(layout.NonzeroUnusedHighBits()),
            ),
          ),
        ): 'SignatureRouting(Sha256(EncodedMessage(Layout(NonzeroUnusedHighBits))))',
        const SignatureRoutingFailure(
          route.Sha256VerificationFailure(
            sig256.Sha256SignatureEncodedMessage(
              pss256.DataBlockScratchLengthMismatch(),
            ),
          ),
        ): 'SignatureRouting(Sha256(EncodedMessage(DataBlockScratchLengthMismatch)))',
        const SignatureRoutingFailure(
          route.Sha256VerificationFailure(
            sig256.Sha256SignatureEncodedMessage(
              pss256.Sha256MaskGeneration(mgf256.MaskTooLongForPolicy()),
            ),
          ),
        ): 'SignatureRouting(Sha256(EncodedMessage(MaskGeneration(MaskTooLongForPolicy))))',
        const SignatureRoutingFailure(
          route.Sha256VerificationFailure(
            sig256.Sha256SignatureEncodedMessage(pss256.Sha256InvalidPadding()),
          ),
        ): 'SignatureRouting(Sha256(EncodedMessage(InvalidPadding)))',
        const SignatureRoutingFailure(
          route.Sha256VerificationFailure(
            sig256.Sha256SignatureEncodedMessage(
                pss256.Sha256InvalidDelimiter()),
          ),
        ): 'SignatureRouting(Sha256(EncodedMessage(InvalidDelimiter)))',
        const SignatureRoutingFailure(
          route.Sha256VerificationFailure(
            sig256.Sha256SignatureEncodedMessage(pss256.Sha256HashMismatch()),
          ),
        ): 'SignatureRouting(Sha256(EncodedMessage(HashMismatch)))',
        // SHA-384 routes (full nested tree).
        const SignatureRoutingFailure(
          route.Sha384VerificationFailure(
            sig384.Sha384SignaturePublicOperation(
              op.RsaPublicOperationErrorKind.modulusTooLong,
            ),
          ),
        ): 'SignatureRouting(Sha384(PublicOperation(ModulusTooLong)))',
        const SignatureRoutingFailure(
          route.Sha384VerificationFailure(
            sig384.Sha384SignaturePublicOperation(
              op.RsaPublicOperationErrorKind.signatureLengthMismatch,
            ),
          ),
        ): 'SignatureRouting(Sha384(PublicOperation(SignatureLengthMismatch)))',
        const SignatureRoutingFailure(
          route.Sha384VerificationFailure(
            sig384.Sha384SignaturePublicOperation(
              op.RsaPublicOperationErrorKind.signatureRepresentativeOutOfRange,
            ),
          ),
        ): 'SignatureRouting(Sha384(PublicOperation(SignatureRepresentativeOutOfRange)))',
        const SignatureRoutingFailure(
          route.Sha384VerificationFailure(
            sig384.Sha384SignatureNonzeroEncodedMessagePrefix(),
          ),
        ): 'SignatureRouting(Sha384(NonzeroEncodedMessagePrefix))',
        const SignatureRoutingFailure(
          route.Sha384VerificationFailure(
            sig384.Sha384SignatureEncodedMessage(
              pss384.Sha384Layout(layout.EncodedMessageTooLongForPolicy()),
            ),
          ),
        ): 'SignatureRouting(Sha384(EncodedMessage(Layout(EncodedMessageTooLongForPolicy))))',
        const SignatureRoutingFailure(
          route.Sha384VerificationFailure(
            sig384.Sha384SignatureEncodedMessage(
              pss384.Sha384Layout(layout.ZeroEncodedMessageBits()),
            ),
          ),
        ): 'SignatureRouting(Sha384(EncodedMessage(Layout(ZeroEncodedMessageBits))))',
        const SignatureRoutingFailure(
          route.Sha384VerificationFailure(
            sig384.Sha384SignatureEncodedMessage(
              pss384.Sha384Layout(layout.EncodedMessageLengthMismatch()),
            ),
          ),
        ): 'SignatureRouting(Sha384(EncodedMessage(Layout(EncodedMessageLengthMismatch))))',
        const SignatureRoutingFailure(
          route.Sha384VerificationFailure(
            sig384.Sha384SignatureEncodedMessage(
              pss384.Sha384Layout(layout.EncodedMessageTooShortForParameters()),
            ),
          ),
        ): 'SignatureRouting(Sha384(EncodedMessage(Layout(EncodedMessageTooShortForParameters))))',
        const SignatureRoutingFailure(
          route.Sha384VerificationFailure(
            sig384.Sha384SignatureEncodedMessage(
              pss384.Sha384Layout(layout.InvalidTrailerField()),
            ),
          ),
        ): 'SignatureRouting(Sha384(EncodedMessage(Layout(InvalidTrailerField))))',
        const SignatureRoutingFailure(
          route.Sha384VerificationFailure(
            sig384.Sha384SignatureEncodedMessage(
              pss384.Sha384Layout(layout.NonzeroUnusedHighBits()),
            ),
          ),
        ): 'SignatureRouting(Sha384(EncodedMessage(Layout(NonzeroUnusedHighBits))))',
        const SignatureRoutingFailure(
          route.Sha384VerificationFailure(
            sig384.Sha384SignatureEncodedMessage(
              pss384.DataBlockScratchLengthMismatch(),
            ),
          ),
        ): 'SignatureRouting(Sha384(EncodedMessage(DataBlockScratchLengthMismatch)))',
        const SignatureRoutingFailure(
          route.Sha384VerificationFailure(
            sig384.Sha384SignatureEncodedMessage(
              pss384.Sha384MaskGeneration(mgf384.MaskTooLongForPolicy()),
            ),
          ),
        ): 'SignatureRouting(Sha384(EncodedMessage(MaskGeneration(MaskTooLongForPolicy))))',
        const SignatureRoutingFailure(
          route.Sha384VerificationFailure(
            sig384.Sha384SignatureEncodedMessage(pss384.Sha384InvalidPadding()),
          ),
        ): 'SignatureRouting(Sha384(EncodedMessage(InvalidPadding)))',
        const SignatureRoutingFailure(
          route.Sha384VerificationFailure(
            sig384.Sha384SignatureEncodedMessage(
                pss384.Sha384InvalidDelimiter()),
          ),
        ): 'SignatureRouting(Sha384(EncodedMessage(InvalidDelimiter)))',
        const SignatureRoutingFailure(
          route.Sha384VerificationFailure(
            sig384.Sha384SignatureEncodedMessage(pss384.Sha384HashMismatch()),
          ),
        ): 'SignatureRouting(Sha384(EncodedMessage(HashMismatch)))',
        // SHA-512 routes (full nested tree).
        const SignatureRoutingFailure(
          route.Sha512VerificationFailure(
            sig512.Sha512SignaturePublicOperation(
              op.RsaPublicOperationErrorKind.modulusTooLong,
            ),
          ),
        ): 'SignatureRouting(Sha512(PublicOperation(ModulusTooLong)))',
        const SignatureRoutingFailure(
          route.Sha512VerificationFailure(
            sig512.Sha512SignaturePublicOperation(
              op.RsaPublicOperationErrorKind.signatureLengthMismatch,
            ),
          ),
        ): 'SignatureRouting(Sha512(PublicOperation(SignatureLengthMismatch)))',
        const SignatureRoutingFailure(
          route.Sha512VerificationFailure(
            sig512.Sha512SignaturePublicOperation(
              op.RsaPublicOperationErrorKind.signatureRepresentativeOutOfRange,
            ),
          ),
        ): 'SignatureRouting(Sha512(PublicOperation(SignatureRepresentativeOutOfRange)))',
        const SignatureRoutingFailure(
          route.Sha512VerificationFailure(
            sig512.Sha512SignatureNonzeroEncodedMessagePrefix(),
          ),
        ): 'SignatureRouting(Sha512(NonzeroEncodedMessagePrefix))',
        const SignatureRoutingFailure(
          route.Sha512VerificationFailure(
            sig512.Sha512SignatureEncodedMessage(
              pss512.Sha512Layout(layout.EncodedMessageTooLongForPolicy()),
            ),
          ),
        ): 'SignatureRouting(Sha512(EncodedMessage(Layout(EncodedMessageTooLongForPolicy))))',
        const SignatureRoutingFailure(
          route.Sha512VerificationFailure(
            sig512.Sha512SignatureEncodedMessage(
              pss512.Sha512Layout(layout.ZeroEncodedMessageBits()),
            ),
          ),
        ): 'SignatureRouting(Sha512(EncodedMessage(Layout(ZeroEncodedMessageBits))))',
        const SignatureRoutingFailure(
          route.Sha512VerificationFailure(
            sig512.Sha512SignatureEncodedMessage(
              pss512.Sha512Layout(layout.EncodedMessageLengthMismatch()),
            ),
          ),
        ): 'SignatureRouting(Sha512(EncodedMessage(Layout(EncodedMessageLengthMismatch))))',
        const SignatureRoutingFailure(
          route.Sha512VerificationFailure(
            sig512.Sha512SignatureEncodedMessage(
              pss512.Sha512Layout(layout.EncodedMessageTooShortForParameters()),
            ),
          ),
        ): 'SignatureRouting(Sha512(EncodedMessage(Layout(EncodedMessageTooShortForParameters))))',
        const SignatureRoutingFailure(
          route.Sha512VerificationFailure(
            sig512.Sha512SignatureEncodedMessage(
              pss512.Sha512Layout(layout.InvalidTrailerField()),
            ),
          ),
        ): 'SignatureRouting(Sha512(EncodedMessage(Layout(InvalidTrailerField))))',
        const SignatureRoutingFailure(
          route.Sha512VerificationFailure(
            sig512.Sha512SignatureEncodedMessage(
              pss512.Sha512Layout(layout.NonzeroUnusedHighBits()),
            ),
          ),
        ): 'SignatureRouting(Sha512(EncodedMessage(Layout(NonzeroUnusedHighBits))))',
        const SignatureRoutingFailure(
          route.Sha512VerificationFailure(
            sig512.Sha512SignatureEncodedMessage(
              pss512.DataBlockScratchLengthMismatch(),
            ),
          ),
        ): 'SignatureRouting(Sha512(EncodedMessage(DataBlockScratchLengthMismatch)))',
        const SignatureRoutingFailure(
          route.Sha512VerificationFailure(
            sig512.Sha512SignatureEncodedMessage(
              pss512.Sha512MaskGeneration(mgf512.MaskTooLongForPolicy()),
            ),
          ),
        ): 'SignatureRouting(Sha512(EncodedMessage(MaskGeneration(MaskTooLongForPolicy))))',
        const SignatureRoutingFailure(
          route.Sha512VerificationFailure(
            sig512.Sha512SignatureEncodedMessage(pss512.Sha512InvalidPadding()),
          ),
        ): 'SignatureRouting(Sha512(EncodedMessage(InvalidPadding)))',
        const SignatureRoutingFailure(
          route.Sha512VerificationFailure(
            sig512.Sha512SignatureEncodedMessage(
                pss512.Sha512InvalidDelimiter()),
          ),
        ): 'SignatureRouting(Sha512(EncodedMessage(InvalidDelimiter)))',
        const SignatureRoutingFailure(
          route.Sha512VerificationFailure(
            sig512.Sha512SignatureEncodedMessage(pss512.Sha512HashMismatch()),
          ),
        ): 'SignatureRouting(Sha512(EncodedMessage(HashMismatch)))',
      };
      cases.forEach((kind, debug) {
        expect(
          '${Tls13RsaPssCertificateVerifyError(kind)}',
          'TLS RSA-PSS CertificateVerify error $debug',
        );
      });
    });

    test('errors compare by value', () {
      const error = Tls13RsaPssCertificateVerifyError(
        SignatureRoutingFailure(route.SignatureSchemeMismatch()),
      );
      expect(
        error,
        const Tls13RsaPssCertificateVerifyError(
          SignatureRoutingFailure(route.SignatureSchemeMismatch()),
        ),
      );
      expect(
        error.hashCode,
        const Tls13RsaPssCertificateVerifyError(
          SignatureRoutingFailure(route.SignatureSchemeMismatch()),
        ).hashCode,
      );
      expect(error, error);
      expect(
        error ==
            const Tls13RsaPssCertificateVerifyError(
              SignatureRoutingFailure(route.DigestProfileMismatch()),
            ),
        isFalse,
      );
      expect(error == 'not an error', isFalse);
    });

    test('hashing is deterministic and profile-bound', () {
      final storage = Uint8List(maximumInputLength);
      final input = buildCertificateVerifyInput(
        CertificateVerifyRole.client,
        TranscriptHashAlgorithm.sha384,
        Uint8List(48),
        storage,
      );
      final digests = <int>[];
      for (final scheme in SignatureScheme.values) {
        final authorized =
            SignatureSchemePolicy([scheme]).select(scheme.wireId);
        final first = hashTls13CertificateVerifyInput(authorized, input);
        final second = hashTls13CertificateVerifyInput(authorized, input);
        expect(first.digest().asBytes, second.digest().asBytes);
        expect(first.authorizedScheme, authorized);
        expect(identical(first.input, input), isTrue);
        digests.add(first.digest().asBytes.length);
      }
      expect(digests, [32, 48, 64]);
    });

    test('retained digests alias the hashed evidence', () {
      final storage = Uint8List(maximumInputLength);
      final input = buildCertificateVerifyInput(
        CertificateVerifyRole.server,
        TranscriptHashAlgorithm.sha256,
        Uint8List(32),
        storage,
      );
      final authorized = SignatureSchemePolicy(
        [SignatureScheme.rsaPssRsaeSha256],
      ).select(SignatureScheme.rsaPssRsaeSha256.wireId);
      final hashed = hashTls13CertificateVerifyInput(authorized, input);
      // The routing digest borrows the retained bytes, exactly
      // as in the reference: mutation through one view shows
      // through the next.
      final first = hashed.digest().asBytes;
      final snapshot = Uint8List.fromList(first);
      first[0] ^= 0xff;
      expect(hashed.digest().asBytes[0], snapshot[0] ^ 0xff);
    });
  });
}
