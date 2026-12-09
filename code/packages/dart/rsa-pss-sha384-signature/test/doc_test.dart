/// README example test for
/// `coding_adventures_rsa_pss_sha384_signature`: the
/// documented call shape runs end to end over a tiny key,
/// mapping the out-of-range channel.
library;

import 'dart:typed_data';

import 'package:coding_adventures_der_asn1/der_asn1.dart';
import 'package:coding_adventures_rsa_pss_sha384_signature/rsa_pss_sha384_signature.dart';
import 'package:coding_adventures_rsa_public_operation/rsa_public_operation.dart'
    as op;
import 'package:coding_adventures_x509_rsa_public_key/x509_rsa_public_key.dart';
import 'package:coding_adventures_x509_subject_public_key_info/x509_subject_public_key_info.dart';
import 'package:test/test.dart';

void main() {
  group('docs', () {
    test('README snippet maps the out-of-range channel', () {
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
      final validatedKey = validateRsaPublicKey(
        decodeX509SubjectPublicKeyInfo(outer, outer.decodeExact(encoded)),
        RsaPublicKeyPolicy(9, 9, [BigInt.from(3)]),
        Asn1Limits(),
      );
      final signature = Uint8List.fromList([0x01, 0xff]);
      final messageDigest = Uint8List(48);
      final dataBlockScratch = Uint8List(0);
      try {
        verifyRsaPssSha384Signature(
          validatedKey,
          signature,
          messageDigest,
          dataBlockScratch,
          RsaPssSha384SignatureLimits(256, 256),
        );
        fail('expected an error');
      } on RsaPssSha384SignatureError catch (error) {
        expect(
          error.kind,
          const Sha384SignaturePublicOperation(
            op.RsaPublicOperationErrorKind.signatureRepresentativeOutOfRange,
          ),
        );
      }
    });
  });
}
