/// Documentation tests for `coding_adventures_x509_ocsp_cert_id`:
/// the README snippet, exactly as written.
library;

import 'dart:typed_data';

import 'package:coding_adventures_der_asn1/der_asn1.dart';
import 'package:coding_adventures_x509_ocsp_cert_id/x509_ocsp_cert_id.dart';
import 'package:test/test.dart';

void main() {
  group('docs', () {
    test('readme snippet', () {
      final encoded = Uint8List.fromList([
        0x30, 0x17, 0x30, 0x09, 0x06, 0x05, 0x2b, 0x0e, 0x03, 0x02, 0x1a,
        0x05, 0x00, 0x04, 0x02, 0x11, 0x11, 0x04, 0x02, 0x22, 0x22, 0x02,
        0x02, 0x01, 0x23, //
      ]);

      final decoder = Asn1Decoder();
      final value = decodeX509OcspCertId(
        decoder,
        decoder.decodeExact(encoded),
      );
      final serial = value.serialNumber;
      expect(serial.encodedLen, 2);
      expect(value.issuerNameHash, [0x11, 0x11]);
    });
  });
}
