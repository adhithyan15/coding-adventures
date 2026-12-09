/// Documentation tests for
/// `coding_adventures_x509_ocsp_cert_id_encoding`: the README
/// snippet, exactly as written.
library;

import 'dart:typed_data';

import 'package:coding_adventures_der_asn1/der_asn1.dart';
import 'package:coding_adventures_x509_ocsp_cert_id_encoding/x509_ocsp_cert_id_encoding.dart';
import 'package:test/test.dart';

void main() {
  group('docs', () {
    test('readme snippet', () {
      final algorithmDer = Uint8List.fromList([
        0x30,
        0x09,
        0x06,
        0x05,
        0x2b,
        0x0e,
        0x03,
        0x02,
        0x1a,
        0x05,
        0x00,
      ]);
      final nameHash = Uint8List.fromList([0xaa, 0xbb]);
      final keyHash = Uint8List.fromList([0xcc, 0xdd]);
      final serialDer = Uint8List.fromList([0x02, 0x01, 0x01]);
      final fields = validateX509OcspCertIdFields(
        algorithmDer,
        nameHash,
        keyHash,
        serialDer,
        Asn1Limits(),
      );
      final output = Uint8List(fields.encodedLen);
      final encoded = encodeX509OcspCertId(fields, output);
      expect(encoded.encoded[0], 0x30);
      expect(encoded.encoded.length, fields.encodedLen);
    });
  });
}
