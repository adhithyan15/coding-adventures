/// Behavioral mirrors of the Rust `x509-ocsp-cert-id-encoding` test suite:
/// the four `#[test]`s in `tests/x509_ocsp_cert_id_encoding.rs`.
library;

import 'dart:typed_data';

import 'package:coding_adventures_der_asn1/der_asn1.dart';
import 'package:coding_adventures_x509_ocsp_cert_id/x509_ocsp_cert_id.dart';
import 'package:coding_adventures_x509_ocsp_cert_id_encoding/x509_ocsp_cert_id_encoding.dart';
import 'package:coding_adventures_x509_serial_number/x509_serial_number.dart'
    as serial;
import 'package:test/test.dart';

const _sha1AlgorithmIdentifier = [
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
];
const _serialOne = [0x02, 0x01, 0x01];

bool _bytesEqual(List<int> a, List<int> b) {
  if (a.length != b.length) {
    return false;
  }
  for (var i = 0; i < a.length; i++) {
    if (a[i] != b[i]) {
      return false;
    }
  }
  return true;
}

void main() {
  group('mirrors', () {
    test('encodes one exact short form identifier', () {
      final nameHash = Uint8List.fromList(List.filled(20, 0x11));
      final keyHash = Uint8List.fromList(List.filled(20, 0x22));
      final fields = validateX509OcspCertIdFields(
        Uint8List.fromList(_sha1AlgorithmIdentifier),
        nameHash,
        keyHash,
        Uint8List.fromList(_serialOne),
        Asn1Limits(),
      );

      expect(fields.encodedLen, 60);
      expect(
        _bytesEqual(fields.algorithmIdentifierDer, _sha1AlgorithmIdentifier),
        isTrue,
      );
      expect(_bytesEqual(fields.issuerNameHash, nameHash), isTrue);
      expect(_bytesEqual(fields.issuerKeyHash, keyHash), isTrue);
      expect(_bytesEqual(fields.serialNumberDer, _serialOne), isTrue);
      expect(fields.serialNumber.magnitude, [1]);

      final output = Uint8List.fromList(List.filled(64, 0xa5));
      final encoded = encodeX509OcspCertId(fields, output);

      final expected = [
        0x30,
        0x3a,
        ..._sha1AlgorithmIdentifier,
        0x04,
        0x14,
        ...nameHash,
        0x04,
        0x14,
        ...keyHash,
        ..._serialOne,
      ];

      expect(identical(encoded.fields, fields), isTrue);
      expect(_bytesEqual(encoded.encoded, expected), isTrue);
      final decoder = Asn1Decoder(Asn1Limits());
      final element = decoder.decodeExact(encoded.encoded);
      final decoded = decodeX509OcspCertId(decoder, element);
      expect(_bytesEqual(decoded.issuerNameHash, nameHash), isTrue);
      expect(_bytesEqual(decoded.issuerKeyHash, keyHash), isTrue);
      expect(decoded.serialNumber.magnitude, [1]);
      expect(output.sublist(60), [0xa5, 0xa5, 0xa5, 0xa5]);
    });

    test('encodes canonical nested long form lengths', () {
      final nameHash = Uint8List.fromList(List.filled(128, 0x31));
      final keyHash = Uint8List.fromList(List.filled(128, 0x42));
      final fields = validateX509OcspCertIdFields(
        Uint8List.fromList(_sha1AlgorithmIdentifier),
        nameHash,
        keyHash,
        Uint8List.fromList(_serialOne),
        Asn1Limits(),
      );
      expect(fields.encodedLen, 280);

      final output = Uint8List(280);
      final encoded = encodeX509OcspCertId(fields, output);

      expect(encoded.encoded.sublist(0, 4), [0x30, 0x82, 0x01, 0x14]);
      expect(
        encoded.encoded.sublist(4, 15),
        _sha1AlgorithmIdentifier,
      );
      expect(encoded.encoded.sublist(15, 18), [0x04, 0x81, 0x80]);
      expect(encoded.encoded.sublist(146, 149), [0x04, 0x81, 0x80]);
      expect(encoded.encoded.sublist(277), _serialOne);
    });

    test('rejects noncanonical algorithm or serial inputs', () {
      final nameHash = Uint8List.fromList(List.filled(20, 0x11));
      final keyHash = Uint8List.fromList(List.filled(20, 0x22));
      final trailingAlg = Uint8List.fromList([
        ..._sha1AlgorithmIdentifier,
        0x00,
      ]);
      Object? error;
      try {
        validateX509OcspCertIdFields(
          trailingAlg,
          nameHash,
          keyHash,
          Uint8List.fromList(_serialOne),
          Asn1Limits(),
        );
      } on X509OcspCertIdEncodingError catch (e) {
        error = e;
      }
      expect(
        (error as X509OcspCertIdEncodingError).kind,
        isA<EncodingAlgorithmIdentifierFraming>(),
      );

      final zeroSerial = Uint8List.fromList([0x02, 0x01, 0x00]);
      Object? error2;
      try {
        validateX509OcspCertIdFields(
          Uint8List.fromList(_sha1AlgorithmIdentifier),
          nameHash,
          keyHash,
          zeroSerial,
          Asn1Limits(),
        );
      } on X509OcspCertIdEncodingError catch (e) {
        error2 = e;
      }
      expect(
        (error2 as X509OcspCertIdEncodingError).kind,
        X509OcspCertIdEncodingErrorKind.invalidSerialNumber(
          const serial.NotPositive(),
        ),
      );

      final trailingSerial = Uint8List.fromList([0x02, 0x01, 0x01, 0x00]);
      Object? error3;
      try {
        validateX509OcspCertIdFields(
          Uint8List.fromList(_sha1AlgorithmIdentifier),
          nameHash,
          keyHash,
          trailingSerial,
          Asn1Limits(),
        );
      } on X509OcspCertIdEncodingError catch (e) {
        error3 = e;
      }
      expect(
        (error3 as X509OcspCertIdEncodingError).kind,
        isA<EncodingSerialNumberFraming>(),
      );
    });

    test('insufficient output is unchanged and failures are redacted', () {
      final nameHash = Uint8List.fromList(List.filled(20, 0x11));
      final keyHash = Uint8List.fromList(List.filled(20, 0x22));
      final fields = validateX509OcspCertIdFields(
        Uint8List.fromList(_sha1AlgorithmIdentifier),
        nameHash,
        keyHash,
        Uint8List.fromList(_serialOne),
        Asn1Limits(),
      );
      final output = Uint8List.fromList(List.filled(59, 0x7c));
      Object? error;
      try {
        encodeX509OcspCertId(fields, output);
      } on X509OcspCertIdEncodingError catch (e) {
        error = e;
      }
      expect(
        (error as X509OcspCertIdEncodingError).kind,
        X509OcspCertIdEncodingErrorKind.outputTooSmall,
      );
      expect(output, List.filled(59, 0x7c));
      expect(fields.toString(), 'ValidatedX509OcspCertIdFields');
      expect(error.debugName.contains('17'), isFalse);
      expect(error.toString().contains('17'), isFalse);
    });
  });
}
