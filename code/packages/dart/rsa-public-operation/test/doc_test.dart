/// README example test for
/// `coding_adventures_rsa_public_operation`: the documented
/// snippet runs end to end over a tiny textbook key.
library;

import 'dart:typed_data';

import 'package:coding_adventures_der_asn1/der_asn1.dart';
import 'package:coding_adventures_rsa_public_operation/rsa_public_operation.dart';
import 'package:coding_adventures_x509_rsa_public_key/x509_rsa_public_key.dart';
import 'package:coding_adventures_x509_subject_public_key_info/x509_subject_public_key_info.dart';
import 'package:test/test.dart';

void main() {
  group('docs', () {
    test('README snippet recovers the encoded message', () {
      final key = Uint8List.fromList([
        0x30,
        0x07,
        0x02,
        0x02,
        0x0c,
        0xa1,
        0x02,
        0x01,
        0x11,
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
        RsaPublicKeyPolicy(2, 16, [BigInt.from(17)]),
        Asn1Limits(),
      );
      final signature = Uint8List.fromList([0x0a, 0xe6]);
      final recovered = recoverEncodedMessage(
        validatedKey,
        signature,
        RsaPublicOperationLimits(512),
      );
      expect(recovered, [0x05, 0xac]);
    });
  });
}
