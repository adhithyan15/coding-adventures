/// README example test for
/// `coding_adventures_tls13_rsa_pss_signature_routing`:
/// the documented call shape runs end to end over a tiny
/// key, reporting the wire-ID gate.
library;

import 'dart:typed_data';

import 'package:coding_adventures_der_asn1/der_asn1.dart';
import 'package:coding_adventures_rsa_pss_sha256_signature/rsa_pss_sha256_signature.dart'
    as sig256;
import 'package:coding_adventures_tls13_certificate_verify_message/tls13_certificate_verify_message.dart';
import 'package:coding_adventures_tls13_rsa_pss_signature_routing/tls13_rsa_pss_signature_routing.dart';
import 'package:coding_adventures_tls13_signature_scheme_policy/tls13_signature_scheme_policy.dart';
import 'package:coding_adventures_x509_rsa_public_key/x509_rsa_public_key.dart';
import 'package:coding_adventures_x509_subject_public_key_info/x509_subject_public_key_info.dart';
import 'package:test/test.dart';

void main() {
  group('docs', () {
    test('README snippet reports the wire-ID gate', () {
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
      ).select(0x0804);
      final message = CertificateVerifyMessage(0x0805, Uint8List(2));
      final digest = Sha256MessageDigest(Uint8List(32));
      final dataBlockScratch = Uint8List(0);
      final limits = Tls13Sha256SignatureLimits(
        sig256.RsaPssSha256SignatureLimits(2, 66),
      );
      try {
        final verified = verifyTls13RsaPssSignature(
          authorizedScheme,
          message,
          publicKey,
          digest,
          dataBlockScratch,
          limits,
        );
        // `verified` binds the scheme, message, key, and digest.
        fail('expected an error, got $verified');
      } on Tls13RsaPssSignatureRoutingError catch (error) {
        // `error.kind` is the redacted failure category.
        expect(error.kind, const SignatureSchemeMismatch());
      }
    });
  });
}
