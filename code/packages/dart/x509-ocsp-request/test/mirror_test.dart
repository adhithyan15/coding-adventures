/// Behavioral mirrors of the Rust `x509-ocsp-request` test suite:
/// the four `#[test]`s in `tests/x509_ocsp_request.rs`.
library;

import 'dart:typed_data';

import 'package:coding_adventures_der_asn1/der_asn1.dart';
import 'package:coding_adventures_x509_ocsp_cert_id/x509_ocsp_cert_id.dart';
import 'package:coding_adventures_x509_ocsp_request/x509_ocsp_request.dart';
import 'package:test/test.dart';

List<int> _derLength(int length) {
  if (length <= 127) {
    return [length];
  }
  final bytes = <int>[];
  var v = length;
  while (v > 0) {
    bytes.add(v & 0xff);
    v >>= 8;
  }
  return [0x80 | bytes.length, ...bytes.reversed];
}

Uint8List _der(int tag, List<int> value) =>
    Uint8List.fromList([tag, ..._derLength(value.length), ...value]);

Uint8List _certId(int hashLength) {
  final algorithmIdentifier = _der(0x30, [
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
  final issuerNameHash = [for (var i = 0; i < hashLength; i++) i & 0xff];
  final issuerKeyHash = [
    for (var i = 0; i < hashLength; i++) (i + 0x40) & 0xff,
  ];
  final contents = [
    ...algorithmIdentifier,
    ..._der(0x04, issuerNameHash),
    ..._der(0x04, issuerKeyHash),
    0x02,
    0x01,
    0x7f,
  ];
  return _der(0x30, contents);
}

Uint8List _expectedRequest(Uint8List certId) {
  final request = _der(0x30, certId);
  final requestList = _der(0x30, request);
  final tbsRequest = _der(0x30, requestList);
  return _der(0x30, tbsRequest);
}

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
    test('encodes one exact minimal unsigned request', () {
      final encodedCertId = _certId(20);
      final validated = validateX509OcspRequestCertId(
        encodedCertId,
        Asn1Limits(),
      );
      final expected = _expectedRequest(encodedCertId);
      final output = Uint8List.fromList([
        ...List.filled(expected.length, 0),
        0xa5,
        0xa5,
        0xa5,
      ]);

      final encoded = encodeUnsignedX509OcspRequest(validated, output);

      expect(_bytesEqual(encoded.encoded, expected), isTrue);
      expect(validated.encodedRequestLen, expected.length);
      expect(_bytesEqual(validated.encodedCertId, encodedCertId), isTrue);
      expect(validated.certId.issuerNameHash.length, 20);
      // The reference asserts borrow-pointer identity here; the
      // Dart port holds the same object, checked with identical.
      expect(identical(encoded.certId, validated), isTrue);
      expect(validated.toString(), 'ValidatedX509OcspRequestCertId');
      expect(encoded.toString(), 'EncodedX509OcspRequest');
      expect(output.sublist(expected.length), [0xa5, 0xa5, 0xa5]);
    });

    test('encodes canonical nested long form lengths', () {
      final encodedCertId = _certId(64);
      final validated = validateX509OcspRequestCertId(
        encodedCertId,
        Asn1Limits(),
      );
      final expected = _expectedRequest(encodedCertId);
      final output = Uint8List(expected.length);

      final encoded = encodeUnsignedX509OcspRequest(validated, output);

      expect(_bytesEqual(encoded.encoded, expected), isTrue);
      expect(encoded.encoded[1] & 0x80, 0x80);
    });

    test('rejects noncanonical or invalid identifier input', () {
      final trailing = Uint8List.fromList([..._certId(20), 0x05, 0x00]);
      Object? trailingError;
      try {
        validateX509OcspRequestCertId(trailing, Asn1Limits());
        trailingError = null;
      } on X509OcspRequestError catch (e) {
        trailingError = e;
      }
      expect(trailingError, isA<X509OcspRequestError>());
      final trailingKind = (trailingError as X509OcspRequestError).kind;
      expect(trailingKind, isA<RequestCertIdFraming>());
      expect(
          (trailingKind as RequestCertIdFraming).kind, Asn1ErrorKind.framing);

      final invalid = _der(0x30, [0x05, 0x00]);
      Object? invalidError;
      try {
        validateX509OcspRequestCertId(invalid, Asn1Limits());
        invalidError = null;
      } on X509OcspRequestError catch (e) {
        invalidError = e;
      }
      final invalidKind = (invalidError as X509OcspRequestError).kind;
      expect(invalidKind, isA<RequestInvalidCertId>());
      expect(
        (invalidKind as RequestInvalidCertId).kind,
        isA<InvalidHashAlgorithm>(),
      );
      expect(invalidError.toString().contains('0500'), isFalse);
    });

    test('insufficient output is unchanged and redacted', () {
      final encodedCertId = _certId(20);
      final validated = validateX509OcspRequestCertId(
        encodedCertId,
        Asn1Limits(),
      );
      final output = Uint8List.fromList(
        List.filled(validated.encodedRequestLen - 1, 0x5a),
      );

      Object? error;
      try {
        encodeUnsignedX509OcspRequest(validated, output);
      } on X509OcspRequestError catch (e) {
        error = e;
      }

      expect(
        (error as X509OcspRequestError).kind,
        X509OcspRequestErrorKind.outputTooSmall,
      );
      expect(output.every((byte) => byte == 0x5a), isTrue);
      expect(
        error.toString(),
        'X.509 OCSP request framing error OutputTooSmall',
      );
    });
  });
}
