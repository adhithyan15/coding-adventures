/// Documentation tests for `coding_adventures_x509_ocsp_request`:
/// the README snippet, exactly as written.
library;

import 'dart:typed_data';

import 'package:coding_adventures_der_asn1/der_asn1.dart';
import 'package:coding_adventures_x509_ocsp_request/x509_ocsp_request.dart';
import 'package:test/test.dart';

void main() {
  group('docs', () {
    test('readme snippet', () {
      final bytes = Uint8List.fromList([
        0x30, 0x16, 0x30, 0x09, 0x06, 0x05, 0x2b, 0x0e, 0x03, 0x02, 0x1a, //
        0x05, 0x00, 0x04, 0x02, 0xaa, 0xbb, 0x04, 0x02, 0xcc, 0xdd, //
        0x02, 0x01, 0x7f, //
      ]);
      final validated = validateX509OcspRequestCertId(bytes, Asn1Limits());
      final output = Uint8List(validated.encodedRequestLen);
      final encoded = encodeUnsignedX509OcspRequest(validated, output);
      expect(encoded.encoded.length, validated.encodedRequestLen);
      expect(encoded.encoded[0], 0x30);
    });
  });
}
