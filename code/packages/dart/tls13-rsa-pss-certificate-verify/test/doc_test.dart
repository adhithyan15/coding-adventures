/// README example test for
/// `coding_adventures_tls13_rsa_pss_certificate_verify`:
/// the documented hash-then-verify shape runs end to end
/// over a tiny key, mapping the nested delegation failure.
library;

import 'dart:typed_data';

import 'package:coding_adventures_der_asn1/der_asn1.dart';
import 'package:coding_adventures_rsa_pss_encoded_message_layout/rsa_pss_encoded_message_layout.dart'
    as layout;
import 'package:coding_adventures_rsa_pss_sha256/rsa_pss_sha256.dart' as pss256;
import 'package:coding_adventures_rsa_pss_sha256_signature/rsa_pss_sha256_signature.dart'
    as sig256;
import 'package:coding_adventures_tls13_certificate_verify_input/tls13_certificate_verify_input.dart';
import 'package:coding_adventures_tls13_certificate_verify_message/tls13_certificate_verify_message.dart';
import 'package:coding_adventures_tls13_rsa_pss_certificate_verify/tls13_rsa_pss_certificate_verify.dart';
import 'package:coding_adventures_tls13_rsa_pss_signature_routing/tls13_rsa_pss_signature_routing.dart'
    as route;
import 'package:coding_adventures_tls13_signature_scheme_policy/tls13_signature_scheme_policy.dart';
import 'package:coding_adventures_x509_rsa_public_key/x509_rsa_public_key.dart';
import 'package:coding_adventures_x509_subject_public_key_info/x509_subject_public_key_info.dart';
import 'package:test/test.dart';

void main() {
  group('docs', () {
    test('README snippet maps the delegation failure', () {
      final inputStorage = Uint8List(maximumInputLength);
      final input = buildCertificateVerifyInput(
        CertificateVerifyRole.server,
        TranscriptHashAlgorithm.sha256,
        Uint8List(32),
        inputStorage,
      );
      final key = Uint8List.fromList([
        0x30,
        0x07,
        0x02,
        0x02,
        0x01,
        0xff,
        0x02,
        0x01,
        0x03,
      ]);
      final encoded = Uint8List.fromList([
        0x30,
        0x1b,
        0x30,
        0x0d,
        0x06,
        0x09,
        0x2a,
        0x86,
        0x48,
        0x86,
        0xf7,
        0x0d,
        0x01,
        0x01,
        0x01,
        0x05,
        0x00,
        0x03,
        0x0a,
        0x00,
        ...key,
      ]);
      final outer = Asn1Decoder();
      final publicKey = validateRsaPublicKey(
        decodeX509SubjectPublicKeyInfo(outer, outer.decodeExact(encoded)),
        RsaPublicKeyPolicy(9, 9, [BigInt.from(3)]),
        Asn1Limits(),
      );
      final authorizedScheme = SignatureSchemePolicy(
        [SignatureScheme.rsaPssRsaeSha256],
      ).select(SignatureScheme.rsaPssRsaeSha256.wireId);
      final message = CertificateVerifyMessage(
        0x0804,
        Uint8List.fromList([0x00, 0x00]),
      );
      final dataBlockScratch = Uint8List(0);
      final limits = route.Tls13Sha256SignatureLimits(
        sig256.RsaPssSha256SignatureLimits(2, 66),
      );
      final hashed = hashTls13CertificateVerifyInput(authorizedScheme, input);
      try {
        final verified = verifyTls13RsaPssCertificateVerify(
          hashed,
          message,
          publicKey,
          dataBlockScratch,
          limits,
        );
        // `verified` binds the hashed input and the routed evidence.
        fail('expected an error, got $verified');
      } on Tls13RsaPssCertificateVerifyError catch (error) {
        // `error.kind` is the redacted failure category.
        expect(
          error.kind,
          const SignatureRoutingFailure(
            route.Sha256VerificationFailure(
              sig256.Sha256SignatureEncodedMessage(
                // The 9-bit key derives emLen 1, below the
                // 66-octet PSS minimum.
                pss256.Sha256Layout(
                  layout.EncodedMessageTooShortForParameters(),
                ),
              ),
            ),
          ),
        );
      }
    });
  });
}
