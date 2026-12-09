/// Edge tests for
/// `coding_adventures_tls13_rsa_pss_signature_routing`:
/// exact renderings, equality, digest factories, the full
/// routing matrix, gate order, and per-route delegation.
library;

import 'dart:typed_data';

import 'package:coding_adventures_der_asn1/der_asn1.dart';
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
import 'package:coding_adventures_tls13_rsa_pss_signature_routing/tls13_rsa_pss_signature_routing.dart';
import 'package:coding_adventures_tls13_signature_scheme_policy/tls13_signature_scheme_policy.dart';
import 'package:coding_adventures_x509_rsa_public_key/x509_rsa_public_key.dart';
import 'package:coding_adventures_x509_subject_public_key_info/x509_subject_public_key_info.dart';
import 'package:test/test.dart';

const String _publicKeySpkiHex =
    '30820122300d06092a864886f70d01010105000382010f003082010a0282010100'
    'aaf4c35e78d18d27c6c5646b734fb1f2c5e34d59a6c346ed4e307b1f799fa57f'
    '9c2fc8f478dda0568fb7d9a008c69d9a4f3578cff390a2f4d1f91ea1a234e780'
    'faca60d56065bdc7f4e73845184e64a2ce87472c5e861eb8937d5bf1fece87095'
    'a5f69e3150a360e126f824252aba0d2c8d96cc016f03bdea7c68d5ade583b6e1'
    '88147bc96aa39fc76570785dabc9c39e98154e9fe147df2abda7a044217c96cc'
    '8932475c26db06599f4230accb2f991019acaf8181daacc0a096980219d53bd1'
    'f84cf83c0b439dae1c81ccbee5afb7094286ef933f65c717b26e635b6c55a2ad'
    'd045cf3a09045e32f851692d09f0f5e0fcb0ace77630893f469dcfa01bb1865'
    '0203010001';

const String _sha256SignatureHex =
    '07eeaf24fce70839e27694cfbd48eb8f9c0edb4e01758772109e69d468cc65d0'
    'e7b005d8e98506076b94ca7be1aa7da91e3bd205342c3ec68b5a824507d0598c'
    '150784bcdb2e03b189f24fc2d3872c9c945fa6c2b24ddc7e3e669ab62d019932'
    '73133addb1d87e703e7c7b0039c2871e96781a65fcfeb7f10eb0065dcbcb07ef'
    '35d850e00a707f5154ca9c830e3927ea9953192e05728e847a704ceb92b9711ab'
    '431ae023b216f070c8cbe5413a3d841b34df8fb4ca4122517dec393296251889f'
    '587d41d907fa03124c7f18e4f7c9185bada7ec2cb246a3724ca810bdf355279d'
    'ea8400ef781f7d079b80a48ff573b11d24bd965e6cd6ec8b30ea8070633afd';

const String _sha384SignatureHex =
    '54fd69d049c18f455c319f4f7b831468b622ecc026948a189af8cd07db7a161a'
    'edbdfa3239855232fd3264a7899e09d2f11572786ffb04a7ac4588883e063311'
    '0a70ff3cf862a588db37fdcffdcf9c89e59a94879abda2eab91d26223e10ce09'
    '27cc328bfab322d3530ffb5338b5ffb83d29e10ca2ecfdecccdc357842f787307'
    'fbe9dd7b611ef17b4bfbd305c3c837d177ab9e4ef0a71342b3a842385f73bc1'
    '22d0903f6f070c5f078ef61f1cc42a1de110b2e3185978cdae6162bccdd6b01f'
    'e02e7317018500b2acbfea7a6a3bf294a70609e80ea609f35b2ebd9bab5f21bd'
    '1c6bf6a556e1ec6d00c4c5e2f4232599aafad54049e85dca559754464d8a9e5d';

const String _sha512SignatureHex =
    '2e92d44a73a0e37e2f1e834aacb61dbf284c0fefd3987ba44266af1abd1eea5c'
    '43da67199cd029117c4afc97ad9d82b02d6538ba5528004570c08e11d4d30944'
    'f45d1102405eaae08992e9ae79c1a172617ba1ec424f72ce93cfc6d6d39b5b09'
    '2bb4ab6fac5f88e34ca83678cc3c5df54d40ae8c9a0c47983a8b07b8fa99fa0'
    'f1cce4e625e4ec776758d9a0c10a7d3591ca78e4a159e4ce7f20f83bb737630'
    '9a6c1247aeee0f8174133386b17b1659f41f972e4b997043e11ccb4d0382b5ef'
    'e3b0670b80c84becc8c741a0df1b33d3bf9d9ee682d7d61b9c2fa91b94013337'
    '122f5754eba31bdacba2082ea642c6e2da817d8499b15bf6b55d25c62e459afaec';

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

AuthorizedSignatureScheme _authorized(SignatureScheme scheme) =>
    SignatureSchemePolicy([scheme]).select(scheme.wireId);

void main() {
  group('edges', () {
    test('digests and limits render profile-only tuples', () {
      expect(
        '${Sha256MessageDigest(Uint8List(32))}',
        'RsaPssMessageDigest(Sha256)',
      );
      expect(
        '${Sha384MessageDigest(Uint8List(48))}',
        'RsaPssMessageDigest(Sha384)',
      );
      expect(
        '${Sha512MessageDigest(Uint8List(64))}',
        'RsaPssMessageDigest(Sha512)',
      );
      expect(
        '${Tls13Sha256SignatureLimits(sig256.RsaPssSha256SignatureLimits(256, 256))}',
        'Tls13RsaPssSignatureLimits(Sha256)',
      );
      expect(
        '${Tls13Sha384SignatureLimits(sig384.RsaPssSha384SignatureLimits(256, 256))}',
        'Tls13RsaPssSignatureLimits(Sha384)',
      );
      expect(
        '${Tls13Sha512SignatureLimits(sig512.RsaPssSha512SignatureLimits(256, 256))}',
        'Tls13RsaPssSignatureLimits(Sha512)',
      );
      expect(RsaPssSignatureProfile.sha256.debugName, 'Sha256');
      expect(RsaPssSignatureProfile.sha384.debugName, 'Sha384');
      expect(RsaPssSignatureProfile.sha512.debugName, 'Sha512');
    });

    test('errors render every routed spelling', () {
      final cases = <Tls13RsaPssSignatureRoutingErrorKind, String>{
        const SignatureSchemeMismatch(): 'SignatureSchemeMismatch',
        const DigestProfileMismatch(): 'DigestProfileMismatch',
        const LimitsProfileMismatch(): 'LimitsProfileMismatch',
        // SHA-256 routes (full nested tree).
        const Sha256VerificationFailure(
          sig256.Sha256SignaturePublicOperation(
            op.RsaPublicOperationErrorKind.modulusTooLong,
          ),
        ): 'Sha256(PublicOperation(ModulusTooLong))',
        const Sha256VerificationFailure(
          sig256.Sha256SignaturePublicOperation(
            op.RsaPublicOperationErrorKind.signatureLengthMismatch,
          ),
        ): 'Sha256(PublicOperation(SignatureLengthMismatch))',
        const Sha256VerificationFailure(
          sig256.Sha256SignaturePublicOperation(
            op.RsaPublicOperationErrorKind.signatureRepresentativeOutOfRange,
          ),
        ): 'Sha256(PublicOperation(SignatureRepresentativeOutOfRange))',
        const Sha256VerificationFailure(
          sig256.Sha256SignatureNonzeroEncodedMessagePrefix(),
        ): 'Sha256(NonzeroEncodedMessagePrefix)',
        const Sha256VerificationFailure(
          sig256.Sha256SignatureEncodedMessage(
            pss256.Sha256Layout(layout.EncodedMessageTooLongForPolicy()),
          ),
        ): 'Sha256(EncodedMessage(Layout(EncodedMessageTooLongForPolicy)))',
        const Sha256VerificationFailure(
          sig256.Sha256SignatureEncodedMessage(
            pss256.Sha256Layout(layout.ZeroEncodedMessageBits()),
          ),
        ): 'Sha256(EncodedMessage(Layout(ZeroEncodedMessageBits)))',
        const Sha256VerificationFailure(
          sig256.Sha256SignatureEncodedMessage(
            pss256.Sha256Layout(layout.EncodedMessageLengthMismatch()),
          ),
        ): 'Sha256(EncodedMessage(Layout(EncodedMessageLengthMismatch)))',
        const Sha256VerificationFailure(
          sig256.Sha256SignatureEncodedMessage(
            pss256.Sha256Layout(layout.EncodedMessageTooShortForParameters()),
          ),
        ): 'Sha256(EncodedMessage(Layout(EncodedMessageTooShortForParameters)))',
        const Sha256VerificationFailure(
          sig256.Sha256SignatureEncodedMessage(
            pss256.Sha256Layout(layout.InvalidTrailerField()),
          ),
        ): 'Sha256(EncodedMessage(Layout(InvalidTrailerField)))',
        const Sha256VerificationFailure(
          sig256.Sha256SignatureEncodedMessage(
            pss256.Sha256Layout(layout.NonzeroUnusedHighBits()),
          ),
        ): 'Sha256(EncodedMessage(Layout(NonzeroUnusedHighBits)))',
        const Sha256VerificationFailure(
          sig256.Sha256SignatureEncodedMessage(
            pss256.DataBlockScratchLengthMismatch(),
          ),
        ): 'Sha256(EncodedMessage(DataBlockScratchLengthMismatch))',
        const Sha256VerificationFailure(
          sig256.Sha256SignatureEncodedMessage(
            pss256.Sha256MaskGeneration(mgf256.MaskTooLongForPolicy()),
          ),
        ): 'Sha256(EncodedMessage(MaskGeneration(MaskTooLongForPolicy)))',
        const Sha256VerificationFailure(
          sig256.Sha256SignatureEncodedMessage(pss256.Sha256InvalidPadding()),
        ): 'Sha256(EncodedMessage(InvalidPadding))',
        const Sha256VerificationFailure(
          sig256.Sha256SignatureEncodedMessage(pss256.Sha256InvalidDelimiter()),
        ): 'Sha256(EncodedMessage(InvalidDelimiter))',
        const Sha256VerificationFailure(
          sig256.Sha256SignatureEncodedMessage(pss256.Sha256HashMismatch()),
        ): 'Sha256(EncodedMessage(HashMismatch))',
        // SHA-384 routes (full nested tree).
        const Sha384VerificationFailure(
          sig384.Sha384SignaturePublicOperation(
            op.RsaPublicOperationErrorKind.modulusTooLong,
          ),
        ): 'Sha384(PublicOperation(ModulusTooLong))',
        const Sha384VerificationFailure(
          sig384.Sha384SignaturePublicOperation(
            op.RsaPublicOperationErrorKind.signatureLengthMismatch,
          ),
        ): 'Sha384(PublicOperation(SignatureLengthMismatch))',
        const Sha384VerificationFailure(
          sig384.Sha384SignaturePublicOperation(
            op.RsaPublicOperationErrorKind.signatureRepresentativeOutOfRange,
          ),
        ): 'Sha384(PublicOperation(SignatureRepresentativeOutOfRange))',
        const Sha384VerificationFailure(
          sig384.Sha384SignatureNonzeroEncodedMessagePrefix(),
        ): 'Sha384(NonzeroEncodedMessagePrefix)',
        const Sha384VerificationFailure(
          sig384.Sha384SignatureEncodedMessage(
            pss384.Sha384Layout(layout.EncodedMessageTooLongForPolicy()),
          ),
        ): 'Sha384(EncodedMessage(Layout(EncodedMessageTooLongForPolicy)))',
        const Sha384VerificationFailure(
          sig384.Sha384SignatureEncodedMessage(
            pss384.Sha384Layout(layout.ZeroEncodedMessageBits()),
          ),
        ): 'Sha384(EncodedMessage(Layout(ZeroEncodedMessageBits)))',
        const Sha384VerificationFailure(
          sig384.Sha384SignatureEncodedMessage(
            pss384.Sha384Layout(layout.EncodedMessageLengthMismatch()),
          ),
        ): 'Sha384(EncodedMessage(Layout(EncodedMessageLengthMismatch)))',
        const Sha384VerificationFailure(
          sig384.Sha384SignatureEncodedMessage(
            pss384.Sha384Layout(layout.EncodedMessageTooShortForParameters()),
          ),
        ): 'Sha384(EncodedMessage(Layout(EncodedMessageTooShortForParameters)))',
        const Sha384VerificationFailure(
          sig384.Sha384SignatureEncodedMessage(
            pss384.Sha384Layout(layout.InvalidTrailerField()),
          ),
        ): 'Sha384(EncodedMessage(Layout(InvalidTrailerField)))',
        const Sha384VerificationFailure(
          sig384.Sha384SignatureEncodedMessage(
            pss384.Sha384Layout(layout.NonzeroUnusedHighBits()),
          ),
        ): 'Sha384(EncodedMessage(Layout(NonzeroUnusedHighBits)))',
        const Sha384VerificationFailure(
          sig384.Sha384SignatureEncodedMessage(
            pss384.DataBlockScratchLengthMismatch(),
          ),
        ): 'Sha384(EncodedMessage(DataBlockScratchLengthMismatch))',
        const Sha384VerificationFailure(
          sig384.Sha384SignatureEncodedMessage(
            pss384.Sha384MaskGeneration(mgf384.MaskTooLongForPolicy()),
          ),
        ): 'Sha384(EncodedMessage(MaskGeneration(MaskTooLongForPolicy)))',
        const Sha384VerificationFailure(
          sig384.Sha384SignatureEncodedMessage(pss384.Sha384InvalidPadding()),
        ): 'Sha384(EncodedMessage(InvalidPadding))',
        const Sha384VerificationFailure(
          sig384.Sha384SignatureEncodedMessage(pss384.Sha384InvalidDelimiter()),
        ): 'Sha384(EncodedMessage(InvalidDelimiter))',
        const Sha384VerificationFailure(
          sig384.Sha384SignatureEncodedMessage(pss384.Sha384HashMismatch()),
        ): 'Sha384(EncodedMessage(HashMismatch))',
        // SHA-512 routes (full nested tree).
        const Sha512VerificationFailure(
          sig512.Sha512SignaturePublicOperation(
            op.RsaPublicOperationErrorKind.modulusTooLong,
          ),
        ): 'Sha512(PublicOperation(ModulusTooLong))',
        const Sha512VerificationFailure(
          sig512.Sha512SignaturePublicOperation(
            op.RsaPublicOperationErrorKind.signatureLengthMismatch,
          ),
        ): 'Sha512(PublicOperation(SignatureLengthMismatch))',
        const Sha512VerificationFailure(
          sig512.Sha512SignaturePublicOperation(
            op.RsaPublicOperationErrorKind.signatureRepresentativeOutOfRange,
          ),
        ): 'Sha512(PublicOperation(SignatureRepresentativeOutOfRange))',
        const Sha512VerificationFailure(
          sig512.Sha512SignatureNonzeroEncodedMessagePrefix(),
        ): 'Sha512(NonzeroEncodedMessagePrefix)',
        const Sha512VerificationFailure(
          sig512.Sha512SignatureEncodedMessage(
            pss512.Sha512Layout(layout.EncodedMessageTooLongForPolicy()),
          ),
        ): 'Sha512(EncodedMessage(Layout(EncodedMessageTooLongForPolicy)))',
        const Sha512VerificationFailure(
          sig512.Sha512SignatureEncodedMessage(
            pss512.Sha512Layout(layout.ZeroEncodedMessageBits()),
          ),
        ): 'Sha512(EncodedMessage(Layout(ZeroEncodedMessageBits)))',
        const Sha512VerificationFailure(
          sig512.Sha512SignatureEncodedMessage(
            pss512.Sha512Layout(layout.EncodedMessageLengthMismatch()),
          ),
        ): 'Sha512(EncodedMessage(Layout(EncodedMessageLengthMismatch)))',
        const Sha512VerificationFailure(
          sig512.Sha512SignatureEncodedMessage(
            pss512.Sha512Layout(layout.EncodedMessageTooShortForParameters()),
          ),
        ): 'Sha512(EncodedMessage(Layout(EncodedMessageTooShortForParameters)))',
        const Sha512VerificationFailure(
          sig512.Sha512SignatureEncodedMessage(
            pss512.Sha512Layout(layout.InvalidTrailerField()),
          ),
        ): 'Sha512(EncodedMessage(Layout(InvalidTrailerField)))',
        const Sha512VerificationFailure(
          sig512.Sha512SignatureEncodedMessage(
            pss512.Sha512Layout(layout.NonzeroUnusedHighBits()),
          ),
        ): 'Sha512(EncodedMessage(Layout(NonzeroUnusedHighBits)))',
        const Sha512VerificationFailure(
          sig512.Sha512SignatureEncodedMessage(
            pss512.DataBlockScratchLengthMismatch(),
          ),
        ): 'Sha512(EncodedMessage(DataBlockScratchLengthMismatch))',
        const Sha512VerificationFailure(
          sig512.Sha512SignatureEncodedMessage(
            pss512.Sha512MaskGeneration(mgf512.MaskTooLongForPolicy()),
          ),
        ): 'Sha512(EncodedMessage(MaskGeneration(MaskTooLongForPolicy)))',
        const Sha512VerificationFailure(
          sig512.Sha512SignatureEncodedMessage(pss512.Sha512InvalidPadding()),
        ): 'Sha512(EncodedMessage(InvalidPadding))',
        const Sha512VerificationFailure(
          sig512.Sha512SignatureEncodedMessage(pss512.Sha512InvalidDelimiter()),
        ): 'Sha512(EncodedMessage(InvalidDelimiter))',
        const Sha512VerificationFailure(
          sig512.Sha512SignatureEncodedMessage(pss512.Sha512HashMismatch()),
        ): 'Sha512(EncodedMessage(HashMismatch))',
      };
      cases.forEach((kind, debug) {
        expect(
          '${Tls13RsaPssSignatureRoutingError(kind)}',
          'TLS RSA-PSS signature routing error $debug',
        );
      });
    });

    test('digests and limits compare by value', () {
      final digestA = Sha256MessageDigest(
          Uint8List.fromList([1, ...List<int>.filled(31, 0)]));
      final digestB = Sha256MessageDigest(
          Uint8List.fromList([1, ...List<int>.filled(31, 0)]));
      final digestC = Sha256MessageDigest(Uint8List(32));
      expect(digestA, digestB);
      expect(digestA.hashCode, digestB.hashCode);
      expect(digestA == digestC, isFalse);
      expect(digestA == Sha384MessageDigest(Uint8List(48)), isFalse);
      expect(digestA == 'not a digest', isFalse);
      expect(digestA.asBytes, [1, ...List<int>.filled(31, 0)]);
      expect(digestA.profile, RsaPssSignatureProfile.sha256);
      final digest384a = Sha384MessageDigest(Uint8List(48));
      final digest384b = Sha384MessageDigest(Uint8List(48));
      expect(digest384a, digest384b);
      expect(digest384a.hashCode, digest384b.hashCode);
      expect(
        digest384a ==
            Sha384MessageDigest(
                Uint8List.fromList([1, ...List<int>.filled(47, 0)])),
        isFalse,
      );
      expect(digest384a.profile, RsaPssSignatureProfile.sha384);
      final digest512a = Sha512MessageDigest(Uint8List(64));
      final digest512b = Sha512MessageDigest(Uint8List(64));
      expect(digest512a, digest512b);
      expect(digest512a.hashCode, digest512b.hashCode);
      expect(
        digest512a ==
            Sha512MessageDigest(
                Uint8List.fromList([1, ...List<int>.filled(63, 0)])),
        isFalse,
      );
      expect(digest512a.profile, RsaPssSignatureProfile.sha512);

      final limitsA = Tls13Sha256SignatureLimits(
        sig256.RsaPssSha256SignatureLimits(256, 256),
      );
      final limitsB = Tls13Sha256SignatureLimits(
        sig256.RsaPssSha256SignatureLimits(256, 256),
      );
      expect(limitsA, limitsB);
      expect(limitsA.hashCode, limitsB.hashCode);
      expect(
        limitsA ==
            Tls13Sha256SignatureLimits(
              sig256.RsaPssSha256SignatureLimits(255, 256),
            ),
        isFalse,
      );
      expect(
        limitsA ==
            Tls13Sha384SignatureLimits(
              sig384.RsaPssSha384SignatureLimits(256, 256),
            ),
        isFalse,
      );
      expect(limitsA == 'not limits', isFalse);
      expect(limitsA.profile, RsaPssSignatureProfile.sha256);
      final limits384a = Tls13Sha384SignatureLimits(
        sig384.RsaPssSha384SignatureLimits(256, 256),
      );
      final limits384b = Tls13Sha384SignatureLimits(
        sig384.RsaPssSha384SignatureLimits(256, 256),
      );
      expect(limits384a, limits384b);
      expect(limits384a.hashCode, limits384b.hashCode);
      expect(
        limits384a ==
            Tls13Sha384SignatureLimits(
              sig384.RsaPssSha384SignatureLimits(255, 256),
            ),
        isFalse,
      );
      expect(limits384a.profile, RsaPssSignatureProfile.sha384);
      final limits512a = Tls13Sha512SignatureLimits(
        sig512.RsaPssSha512SignatureLimits(256, 256),
      );
      final limits512b = Tls13Sha512SignatureLimits(
        sig512.RsaPssSha512SignatureLimits(256, 256),
      );
      expect(limits512a, limits512b);
      expect(limits512a.hashCode, limits512b.hashCode);
      expect(
        limits512a ==
            Tls13Sha512SignatureLimits(
              sig512.RsaPssSha512SignatureLimits(255, 256),
            ),
        isFalse,
      );
      expect(limits512a.profile, RsaPssSignatureProfile.sha512);

      const error = Tls13RsaPssSignatureRoutingError(SignatureSchemeMismatch());
      expect(error,
          const Tls13RsaPssSignatureRoutingError(SignatureSchemeMismatch()));
      expect(
        error.hashCode,
        const Tls13RsaPssSignatureRoutingError(SignatureSchemeMismatch())
            .hashCode,
      );
      expect(
        error ==
            const Tls13RsaPssSignatureRoutingError(DigestProfileMismatch()),
        isFalse,
      );
      expect(
        const Sha256VerificationFailure(
              sig256.Sha256SignatureNonzeroEncodedMessagePrefix(),
            ) ==
            const Sha256VerificationFailure(
              sig256.Sha256SignatureEncodedMessage(pss256.Sha256HashMismatch()),
            ),
        isFalse,
      );
      expect(error == 'not an error', isFalse);
    });

    test('digest factories reject wrong lengths', () {
      for (final bad in [0, 31, 33, 48, 64]) {
        try {
          Sha256MessageDigest(Uint8List(bad));
          fail('expected an error');
        } on ArgumentError catch (error) {
          expect(error.name, 'bytes');
        }
      }
      for (final bad in [0, 32, 47, 49, 64]) {
        try {
          Sha384MessageDigest(Uint8List(bad));
          fail('expected an error');
        } on ArgumentError catch (error) {
          expect(error.name, 'bytes');
        }
      }
      for (final bad in [0, 32, 48, 63, 65]) {
        try {
          Sha512MessageDigest(Uint8List(bad));
          fail('expected an error');
        } on ArgumentError catch (error) {
          expect(error.name, 'bytes');
        }
      }
    });

    test('gates fire in wire digest limits order', () {
      final key = _validatedKey();
      final signature = _decodeHex(_sha256SignatureHex);
      final wrongWire = CertificateVerifyMessage(0x0805, signature);
      final scratch = Uint8List(223);
      // Wire ID first, even when the digest and limits also mismatch.
      try {
        verifyTls13RsaPssSignature(
          _authorized(SignatureScheme.rsaPssRsaeSha256),
          wrongWire,
          key,
          Sha384MessageDigest(Uint8List(48)),
          scratch,
          Tls13Sha384SignatureLimits(
            sig384.RsaPssSha384SignatureLimits(256, 256),
          ),
        );
        fail('expected an error');
      } on Tls13RsaPssSignatureRoutingError catch (error) {
        expect(error.kind, const SignatureSchemeMismatch());
      }
      // Digest before limits.
      final rightWire = CertificateVerifyMessage(0x0804, signature);
      try {
        verifyTls13RsaPssSignature(
          _authorized(SignatureScheme.rsaPssRsaeSha256),
          rightWire,
          key,
          Sha384MessageDigest(Uint8List(48)),
          scratch,
          Tls13Sha384SignatureLimits(
            sig384.RsaPssSha384SignatureLimits(256, 256),
          ),
        );
        fail('expected an error');
      } on Tls13RsaPssSignatureRoutingError catch (error) {
        expect(error.kind, const DigestProfileMismatch());
      }
    });

    test('every route gates mismatched digests and limits', () {
      final key = _validatedKey();
      final signature = _decodeHex(_sha384SignatureHex);
      final message384 = CertificateVerifyMessage(0x0805, signature);
      final scheme384 = _authorized(SignatureScheme.rsaPssRsaeSha384);
      final scratch = Uint8List(207);
      try {
        verifyTls13RsaPssSignature(
          scheme384,
          message384,
          key,
          Sha256MessageDigest(Uint8List(32)),
          scratch,
          Tls13Sha384SignatureLimits(
            sig384.RsaPssSha384SignatureLimits(256, 256),
          ),
        );
        fail('expected an error');
      } on Tls13RsaPssSignatureRoutingError catch (error) {
        expect(error.kind, const DigestProfileMismatch());
      }
      try {
        verifyTls13RsaPssSignature(
          scheme384,
          message384,
          key,
          Sha384MessageDigest(Uint8List(48)),
          scratch,
          Tls13Sha256SignatureLimits(
            sig256.RsaPssSha256SignatureLimits(256, 256),
          ),
        );
        fail('expected an error');
      } on Tls13RsaPssSignatureRoutingError catch (error) {
        expect(error.kind, const LimitsProfileMismatch());
      }

      final signature512 = _decodeHex(_sha512SignatureHex);
      final message512 = CertificateVerifyMessage(0x0806, signature512);
      final scheme512 = _authorized(SignatureScheme.rsaPssRsaeSha512);
      final scratch512 = Uint8List(191);
      try {
        verifyTls13RsaPssSignature(
          scheme512,
          message512,
          key,
          Sha256MessageDigest(Uint8List(32)),
          scratch512,
          Tls13Sha512SignatureLimits(
            sig512.RsaPssSha512SignatureLimits(256, 256),
          ),
        );
        fail('expected an error');
      } on Tls13RsaPssSignatureRoutingError catch (error) {
        expect(error.kind, const DigestProfileMismatch());
      }
      try {
        verifyTls13RsaPssSignature(
          scheme512,
          message512,
          key,
          Sha512MessageDigest(Uint8List(64)),
          scratch512,
          Tls13Sha256SignatureLimits(
            sig256.RsaPssSha256SignatureLimits(256, 256),
          ),
        );
        fail('expected an error');
      } on Tls13RsaPssSignatureRoutingError catch (error) {
        expect(error.kind, const LimitsProfileMismatch());
      }
    });

    test('every route delegates fixed failures', () {
      final key = _validatedKey();
      // Short signature through the SHA-256 route.
      final short256 = CertificateVerifyMessage(
        0x0804,
        Uint8List.fromList(List<int>.filled(255, 0x42)),
      );
      final scratch256 = Uint8List.fromList(List<int>.filled(223, 0xa5));
      try {
        verifyTls13RsaPssSignature(
          _authorized(SignatureScheme.rsaPssRsaeSha256),
          short256,
          key,
          Sha256MessageDigest(Uint8List(32)),
          scratch256,
          Tls13Sha256SignatureLimits(
            sig256.RsaPssSha256SignatureLimits(256, 256),
          ),
        );
        fail('expected an error');
      } on Tls13RsaPssSignatureRoutingError catch (error) {
        expect(
          error.kind,
          const Sha256VerificationFailure(
            sig256.Sha256SignaturePublicOperation(
              op.RsaPublicOperationErrorKind.signatureLengthMismatch,
            ),
          ),
        );
      }
      expect(scratch256, List<int>.filled(223, 0xa5));
      // Short signature through the SHA-384 route.
      final short384 = CertificateVerifyMessage(
        0x0805,
        Uint8List.fromList(List<int>.filled(255, 0x42)),
      );
      final scratch384 = Uint8List.fromList(List<int>.filled(207, 0xa5));
      try {
        verifyTls13RsaPssSignature(
          _authorized(SignatureScheme.rsaPssRsaeSha384),
          short384,
          key,
          Sha384MessageDigest(Uint8List(48)),
          scratch384,
          Tls13Sha384SignatureLimits(
            sig384.RsaPssSha384SignatureLimits(256, 256),
          ),
        );
        fail('expected an error');
      } on Tls13RsaPssSignatureRoutingError catch (error) {
        expect(
          error.kind,
          const Sha384VerificationFailure(
            sig384.Sha384SignaturePublicOperation(
              op.RsaPublicOperationErrorKind.signatureLengthMismatch,
            ),
          ),
        );
      }
      expect(scratch384, List<int>.filled(207, 0xa5));
      // Wrong digest through the SHA-256 route maps the nested
      // hash failure.
      final signature = _decodeHex(_sha256SignatureHex);
      final message = CertificateVerifyMessage(0x0804, signature);
      final wrongDigest = Uint8List(32)..[31] = 0x01;
      try {
        verifyTls13RsaPssSignature(
          _authorized(SignatureScheme.rsaPssRsaeSha256),
          message,
          key,
          Sha256MessageDigest(wrongDigest),
          Uint8List(223),
          Tls13Sha256SignatureLimits(
            sig256.RsaPssSha256SignatureLimits(256, 256),
          ),
        );
        fail('expected an error');
      } on Tls13RsaPssSignatureRoutingError catch (error) {
        expect(
          error.kind,
          const Sha256VerificationFailure(
            sig256.Sha256SignatureEncodedMessage(pss256.Sha256HashMismatch()),
          ),
        );
      }
    });

    test('sha384 and sha512 evidence binds every input', () {
      final key = _validatedKey();
      final signature384 = _decodeHex(_sha384SignatureHex);
      final message384 = CertificateVerifyMessage(0x0805, signature384);
      final scheme384 = _authorized(SignatureScheme.rsaPssRsaeSha384);
      final verified384 = verifyTls13RsaPssSignature(
        scheme384,
        message384,
        key,
        Sha384MessageDigest(_decodeHex(
          'cb00753f45a35e8bb5a03d699ac65007272c32ab0eded1631a8b605a43ff5bed'
          '8086072ba1e7cc2358baeca134c825a7',
        )),
        Uint8List(207),
        Tls13Sha384SignatureLimits(
          sig384.RsaPssSha384SignatureLimits(256, 256),
        ),
      );
      expect(verified384.profile, RsaPssSignatureProfile.sha384);
      expect(verified384.authorizedScheme, scheme384);
      expect(verified384.message, message384);
      expect(verified384.publicKey.modulus, key.modulus);
      expect(
        verified384.digest.asBytes,
        _decodeHex(
          'cb00753f45a35e8bb5a03d699ac65007272c32ab0eded1631a8b605a43ff5bed'
          '8086072ba1e7cc2358baeca134c825a7',
        ),
      );
      expect('$verified384', 'VerifiedTls13RsaPssSignature::Sha384');
      final routed384 = verified384 as VerifiedTls13RsaPssSha384Signature;
      expect(routed384.signature.signature, signature384);

      final signature512 = _decodeHex(_sha512SignatureHex);
      final message512 = CertificateVerifyMessage(0x0806, signature512);
      final scheme512 = _authorized(SignatureScheme.rsaPssRsaeSha512);
      final verified512 = verifyTls13RsaPssSignature(
        scheme512,
        message512,
        key,
        Sha512MessageDigest(_decodeHex(
          'ddaf35a193617abacc417349ae20413112e6fa4e89a97ea20a9eeee64b55d39a'
          '2192992a274fc1a836ba3c23a3feebbd454d4423643ce80e2a9ac94fa54ca49f',
        )),
        Uint8List(191),
        Tls13Sha512SignatureLimits(
          sig512.RsaPssSha512SignatureLimits(256, 256),
        ),
      );
      expect(verified512.profile, RsaPssSignatureProfile.sha512);
      expect(verified512.authorizedScheme, scheme512);
      expect(verified512.message, message512);
      expect(verified512.publicKey.modulus, key.modulus);
      expect('$verified512', 'VerifiedTls13RsaPssSignature::Sha512');
      final routed512 = verified512 as VerifiedTls13RsaPssSha512Signature;
      expect(routed512.signature.signature, signature512);
    });
  });
}
