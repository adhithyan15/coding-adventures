/// Behavioral mirrors of the Rust `x509_ocsp_cert_id`
/// integration suite: each `test` below matches one `#[test]`
/// in `tests/ocsp_cert_id.rs`.
library;

import 'dart:typed_data';

import 'package:coding_adventures_der_asn1/der_asn1.dart';
import 'package:coding_adventures_x509_algorithm_identifier/x509_algorithm_identifier.dart'
    as alg_id;
import 'package:coding_adventures_x509_ocsp_cert_id/x509_ocsp_cert_id.dart';
import 'package:coding_adventures_x509_serial_number/x509_serial_number.dart'
    as serial;
import 'package:test/test.dart';

const _sha1Oid = [0x2b, 0x0e, 0x03, 0x02, 0x1a];

Uint8List _oid(List<int> contents) =>
    Uint8List.fromList([0x06, contents.length, ...contents]);

Uint8List _sequence(List<Uint8List> fields) {
  final value = <int>[];
  for (final field in fields) {
    value.addAll(field);
  }
  assert(value.length < 128);
  return Uint8List.fromList([0x30, value.length, ...value]);
}

Uint8List _algorithm(Uint8List? parameters) {
  final fields = [_oid(_sha1Oid)];
  if (parameters != null) {
    fields.add(parameters);
  }
  return _sequence(fields);
}

Uint8List _octetString(List<int> contents) =>
    Uint8List.fromList([0x04, contents.length, ...contents]);

Uint8List _integer(List<int> contents) =>
    Uint8List.fromList([0x02, contents.length, ...contents]);

Uint8List _certId(
  Uint8List hashAlgorithm,
  Uint8List issuerNameHash,
  Uint8List issuerKeyHash,
  Uint8List serialNumber,
) =>
    _sequence([hashAlgorithm, issuerNameHash, issuerKeyHash, serialNumber]);

Uint8List _validCertId() => _certId(
      _algorithm(Uint8List.fromList([0x05, 0x00])),
      _octetString(List<int>.filled(20, 0x11)),
      _octetString(List<int>.filled(20, 0x22)),
      _integer([0x01, 0x23]),
    );

X509OcspCertId _decode(Uint8List encoded) {
  final decoder = Asn1Decoder();
  final element = decoder.decodeExact(encoded);
  return decodeX509OcspCertId(decoder, element);
}

X509OcspCertIdError _decodeError(Uint8List encoded) {
  final decoder = Asn1Decoder();
  final element = decoder.decodeExact(encoded);
  try {
    decodeX509OcspCertId(decoder, element);
    fail('expected an error');
  } on X509OcspCertIdError catch (error) {
    return error;
  }
}

void main() {
  group('mirrors', () {
    test('decodes the exact borrowed certificate identifier', () {
      final encoded = _validCertId();
      final value = _decode(encoded);

      expect(value.contents, encoded.sublist(2));
      expect(
        value.hashAlgorithm.algorithm.equals(
          [1, 3, 14, 3, 2, 26].map(BigInt.from),
        ),
        isTrue,
      );
      expect(
        value.hashAlgorithm.parameters!.encoded,
        [0x05, 0x00],
      );
      expect(value.issuerNameHash, List<int>.filled(20, 0x11));
      expect(value.issuerKeyHash, List<int>.filled(20, 0x22));
      expect(value.serialNumber.encodedValue, [0x01, 0x23]);
    });

    test('hash shapes remain data driven and serial numbers remain canonical',
        () {
      for (final (nameHash, keyHash) in [
        (<int>[], <int>[]),
        ([0xaa], [0xbb, 0xcc]),
        (List<int>.filled(32, 0x11), List<int>.filled(48, 0x22)),
      ]) {
        final encoded = _certId(
          _algorithm(null),
          _octetString(nameHash),
          _octetString(keyHash),
          _integer([0x00, 0x80]),
        );
        final value = _decode(encoded);
        expect(value.issuerNameHash, nameHash);
        expect(value.issuerKeyHash, keyHash);
        expect(value.serialNumber.magnitude, [0x80]);
      }
    });

    test('root must be one constructed universal sequence', () {
      for (final encoded in [
        Uint8List.fromList([0x10, 0]),
        Uint8List.fromList([0x31, 0]),
      ]) {
        expect(
          _decodeError(encoded).kind,
          const CertIdStructure(Asn1ErrorKind.unexpectedTag),
        );
      }
    });

    test('every field is required in schema order', () {
      final fields = [
        _algorithm(null),
        _octetString([0x11]),
        _octetString([0x22]),
        _integer([0x01]),
      ];
      final expected = [
        const MissingHashAlgorithm(),
        const MissingIssuerNameHash(),
        const MissingIssuerKeyHash(),
        const MissingSerialNumber(),
      ];

      for (var fieldCount = 0; fieldCount < fields.length; fieldCount++) {
        expect(
          _decodeError(_sequence(fields.sublist(0, fieldCount))).kind,
          expected[fieldCount],
        );
      }
    });

    test('hash algorithm is fully validated under shared limits', () {
      final wrongTag = _certId(
        Uint8List.fromList([0x05, 0x00]),
        _octetString([0x11]),
        _octetString([0x22]),
        _integer([0x01]),
      );
      expect(
        _decodeError(wrongTag).kind,
        const InvalidHashAlgorithm(
          alg_id.Structure(Asn1ErrorKind.unexpectedTag),
        ),
      );

      final invalidOid = _certId(
        _sequence([
          _oid([0x80])
        ]),
        _octetString([0x11]),
        _octetString([0x22]),
        _integer([0x01]),
      );
      expect(
        _decodeError(invalidOid).kind,
        const InvalidHashAlgorithm(
          alg_id.InvalidAlgorithm(Asn1ErrorKind.nonMinimalObjectIdentifier),
        ),
      );

      final encoded = _certId(
        _sequence([
          _oid([0x2a, 0x03])
        ]),
        _octetString([0x11]),
        _octetString([0x22]),
        _integer([0x01]),
      );
      final limits = Asn1Limits(maxOidArcs: 2);
      final decoder = Asn1Decoder(limits);
      final element = decoder.decodeExact(encoded);
      try {
        decodeX509OcspCertId(decoder, element);
        fail('expected an error');
      } on X509OcspCertIdError catch (error) {
        expect(
          error.kind,
          const InvalidHashAlgorithm(
            alg_id.InvalidAlgorithm(Asn1ErrorKind.oidArcLimitExceeded),
          ),
        );
      }
    });

    test('issuer hashes must be primitive octet strings', () {
      for (final (nameHash, keyHash, expected) in [
        (
          Uint8List.fromList([0x05, 0x00]),
          _octetString([0x22]),
          const InvalidIssuerNameHash(Asn1ErrorKind.unexpectedTag),
        ),
        (
          _octetString([0x11]),
          Uint8List.fromList([0x24, 0x00]),
          const InvalidIssuerKeyHash(Asn1ErrorKind.unexpectedTag),
        ),
      ]) {
        final encoded = _certId(
          _algorithm(null),
          nameHash,
          keyHash,
          _integer([0x01]),
        );
        expect(_decodeError(encoded).kind, expected);
      }
    });

    test('serial number uses the strict rfc 5280 primitive', () {
      for (final (serialBytes, expected) in [
        (
          _integer([0x00]),
          const serial.NotPositive(),
        ),
        (
          _integer([0x80]),
          const serial.NotPositive(),
        ),
        (
          _integer(List<int>.filled(21, 0x01)),
          const serial.TooLong(),
        ),
      ]) {
        final encoded = _certId(
          _algorithm(null),
          _octetString([0x11]),
          _octetString([0x22]),
          serialBytes,
        );
        expect(
          _decodeError(encoded).kind,
          InvalidSerialNumber(expected),
        );
      }
    });

    test('malformed children and trailing fields fail closed', () {
      for (final encoded in [
        _sequence([
          Uint8List.fromList([0x30, 2, 0x06])
        ]),
        _sequence([
          _algorithm(null),
          Uint8List.fromList([0x04, 2, 0xaa]),
        ]),
        _sequence([
          _algorithm(null),
          _octetString([0x11]),
          Uint8List.fromList([0x04, 2, 0xaa]),
        ]),
        _sequence([
          _algorithm(null),
          _octetString([0x11]),
          _octetString([0x22]),
          Uint8List.fromList([0x02, 2, 0x01]),
        ]),
      ]) {
        final error = _decodeError(encoded);
        final kind = error.kind;
        final isFramingStructure =
            kind is CertIdStructure && kind.kind == Asn1ErrorKind.framing;
        final isNestedFraming = kind is InvalidHashAlgorithm &&
            kind.kind is alg_id.Structure &&
            (kind.kind as alg_id.Structure).kind == Asn1ErrorKind.framing;
        expect(isFramingStructure || isNestedFraming, isTrue);
        expect(error.offset, encoded.length);
      }

      final fields = [
        _algorithm(null),
        _octetString([0x11]),
        _octetString([0x22]),
        _integer([0x01]),
      ];
      fields.add(Uint8List.fromList([0x05, 0x00]));
      expect(
        _decodeError(_sequence(fields)).kind,
        const TrailingElement(),
      );
    });

    test('shared depth and element budgets are enforced', () {
      final encoded = _validCertId();

      final depthDecoder = Asn1Decoder(Asn1Limits(maxDepth: 2));
      final depthElement = depthDecoder.decodeExact(encoded);
      try {
        decodeX509OcspCertId(depthDecoder, depthElement);
        fail('expected an error');
      } on X509OcspCertIdError catch (error) {
        expect(
          error.kind,
          const InvalidHashAlgorithm(
            alg_id.Structure(Asn1ErrorKind.depthLimitExceeded),
          ),
        );
      }

      final elementDecoder = Asn1Decoder(Asn1Limits(maxTotalElements: 5));
      final elementElement = elementDecoder.decodeExact(encoded);
      try {
        decodeX509OcspCertId(elementDecoder, elementElement);
        fail('expected an error');
      } on X509OcspCertIdError catch (error) {
        expect(
          error.kind,
          const CertIdStructure(Asn1ErrorKind.elementLimitExceeded),
        );
      }
    });

    test('diagnostics and debug output do not echo identifier payloads', () {
      final encoded = _certId(
        _sequence([
          _oid([0x80])
        ]),
        _octetString([0xaa]),
        _octetString([0xbb]),
        _integer([0x01]),
      );
      final error = _decodeError(encoded);
      expect('$error'.contains('80'), isFalse);
      expect('$error'.contains('aa'), isFalse);

      final value = _decode(_validCertId());
      final debug = '$value';
      expect(debug.contains('17, 17'), isFalse);
      expect(debug.contains('34, 34'), isFalse);
      expect(debug.contains('291'), isFalse);
    });
  });
}
