/// Edge tests for `x509_ocsp_cert_id`: byte-exact renderings
/// (the differential re-verifies the full spellings against the
/// reference binary), equality, exact offsets, and the serial
/// length boundary.
library;

import 'dart:typed_data';

import 'package:coding_adventures_der_asn1/der_asn1.dart';
import 'package:coding_adventures_der_tlv/der_tlv.dart';
import 'package:coding_adventures_x509_algorithm_identifier/x509_algorithm_identifier.dart'
    as alg_id;
import 'package:coding_adventures_x509_ocsp_cert_id/x509_ocsp_cert_id.dart';
import 'package:coding_adventures_x509_serial_number/x509_serial_number.dart'
    as serial;
import 'package:test/test.dart';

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
  const sha1 = [0x2b, 0x0e, 0x03, 0x02, 0x1a];
  final fields = [_oid(sha1)];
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
  group('edges', () {
    test('debug renderings are byte-exact', () {
      final value = _decode(
        _certId(
          _algorithm(Uint8List.fromList([0x05, 0x00])),
          _octetString(List<int>.filled(20, 0x11)),
          _octetString(List<int>.filled(20, 0x22)),
          _integer([0x01, 0x23]),
        ),
      );
      expect(
        '$value',
        'X509OcspCertId { hash_algorithm: "validated AlgorithmIdentifier", '
            'issuer_name_hash_len: 20, '
            'issuer_key_hash_len: 20, '
            'serial_number_len: 2 }',
      );

      final error = _decodeError(
        _sequence([
          _algorithm(null),
          _octetString([0x11]),
          _octetString([0x22]),
        ]),
      );
      expect(error.kind, const MissingSerialNumber());
      expect(error.offset, 17);
      expect(
        error.debugName,
        'X509OcspCertIdError { kind: MissingSerialNumber, offset: 17 }',
      );
      expect(
        '$error',
        'X.509 OCSP certificate identifier error MissingSerialNumber at byte 17',
      );
    });

    test('nested kinds carry reference Debug spellings', () {
      final kinds = <X509OcspCertIdErrorKind, String>{
        const CertIdStructure(Asn1ErrorKind.unexpectedTag):
            'Structure(UnexpectedTag)',
        const CertIdStructure(
          Asn1ErrorKind.framing,
          DerErrorKind.truncatedLength,
        ): 'Structure(Framing(TruncatedLength))',
        const CertIdStructure(
          Asn1ErrorKind.framing,
          DerErrorKind.tagLimitExceeded,
        ): 'Structure(Framing(TagLimitExceeded))',
        const MissingHashAlgorithm(): 'MissingHashAlgorithm',
        const InvalidHashAlgorithm(alg_id.MissingAlgorithm()):
            'InvalidHashAlgorithm(MissingAlgorithm)',
        const InvalidHashAlgorithm(
          alg_id.Structure(Asn1ErrorKind.depthLimitExceeded),
        ): 'InvalidHashAlgorithm(Structure(DepthLimitExceeded))',
        const InvalidHashAlgorithm(
          alg_id.InvalidAlgorithm(Asn1ErrorKind.nonMinimalObjectIdentifier),
        ): 'InvalidHashAlgorithm(InvalidAlgorithm(NonMinimalObjectIdentifier))',
        const InvalidHashAlgorithm(alg_id.TrailingElement()):
            'InvalidHashAlgorithm(TrailingElement)',
        const MissingIssuerNameHash(): 'MissingIssuerNameHash',
        const InvalidIssuerNameHash(Asn1ErrorKind.unexpectedTag):
            'InvalidIssuerNameHash(UnexpectedTag)',
        const MissingIssuerKeyHash(): 'MissingIssuerKeyHash',
        const InvalidIssuerKeyHash(
          Asn1ErrorKind.framing,
          DerErrorKind.truncatedValue,
        ): 'InvalidIssuerKeyHash(Framing(TruncatedValue))',
        const MissingSerialNumber(): 'MissingSerialNumber',
        const InvalidSerialNumber(serial.NotPositive()):
            'InvalidSerialNumber(NotPositive)',
        const InvalidSerialNumber(serial.TooLong()):
            'InvalidSerialNumber(TooLong)',
        const InvalidSerialNumber(
          serial.Structure(Asn1ErrorKind.emptyInteger),
        ): 'InvalidSerialNumber(Structure(EmptyInteger))',
        const TrailingElement(): 'TrailingElement',
      };
      for (final entry in kinds.entries) {
        expect(entry.key.debugName, entry.value);
      }
      // Error-level renderings come from live decodes (the
      // constructor is private, as in the reference).
      final error = _decodeError(_sequence([]));
      expect(
        error.debugName,
        'X509OcspCertIdError { kind: MissingHashAlgorithm, offset: 2 }',
      );
      expect(
        '$error',
        'X.509 OCSP certificate identifier error MissingHashAlgorithm at byte 2',
      );
    });

    test('kinds errors and values compare by shape', () {
      expect(
        const MissingHashAlgorithm(),
        const MissingHashAlgorithm(),
      );
      expect(
        const MissingHashAlgorithm() == const MissingIssuerNameHash(),
        isFalse,
      );
      expect(
        const MissingHashAlgorithm().hashCode,
        const MissingHashAlgorithm().hashCode,
      );
      const structLeft = CertIdStructure(Asn1ErrorKind.unexpectedTag);
      const structRight = CertIdStructure(Asn1ErrorKind.unexpectedTag);
      const structOther = CertIdStructure(
        Asn1ErrorKind.framing,
        DerErrorKind.truncatedLength,
      );
      expect(structLeft, structRight);
      expect(structLeft.hashCode, structRight.hashCode);
      expect(structLeft == structOther, isFalse);
      expect(structLeft == const MissingHashAlgorithm(), isFalse);
      expect(structLeft == 'Structure', isFalse);
      const hashLeft = InvalidHashAlgorithm(alg_id.MissingAlgorithm());
      const hashRight = InvalidHashAlgorithm(alg_id.MissingAlgorithm());
      const hashOther = InvalidHashAlgorithm(alg_id.TrailingElement());
      expect(hashLeft, hashRight);
      expect(hashLeft.hashCode, hashRight.hashCode);
      expect(hashLeft == hashOther, isFalse);
      expect(hashLeft == const MissingHashAlgorithm(), isFalse);
      const serialLeft = InvalidSerialNumber(serial.NotPositive());
      const serialRight = InvalidSerialNumber(serial.NotPositive());
      const serialOther = InvalidSerialNumber(serial.TooLong());
      expect(serialLeft, serialRight);
      expect(serialLeft.hashCode, serialRight.hashCode);
      expect(serialLeft == serialOther, isFalse);
      expect(serialLeft == const MissingHashAlgorithm(), isFalse);

      X509OcspCertIdError missingAt(int nameLen) => _decodeError(
            _sequence([
              _algorithm(null),
              _octetString(List<int>.filled(nameLen, 0x11)),
              _octetString([0x22]),
            ]),
          );
      final errorLeft = missingAt(1);
      final errorRight = missingAt(1);
      final errorOtherOffset = missingAt(2);
      final errorOtherKind = _decodeError(
        _sequence([
          _algorithm(null),
          _octetString([0x11]),
          _octetString([0x22]),
          _integer([0x01]),
          Uint8List.fromList([0x05, 0x00]),
        ]),
      );
      expect(errorLeft, errorRight);
      expect(errorLeft.hashCode, errorRight.hashCode);
      expect(errorLeft == errorOtherKind, isFalse);
      expect(errorLeft == errorOtherOffset, isFalse);
      expect(errorLeft == const MissingSerialNumber(), isFalse);

      X509OcspCertId decodeWith({
        Uint8List? nameHash,
        Uint8List? keyHash,
        Uint8List? serialBytes,
      }) =>
          _decode(
            _certId(
              _algorithm(null),
              nameHash ?? _octetString([0x11]),
              keyHash ?? _octetString([0x22]),
              serialBytes ?? _integer([0x01]),
            ),
          );
      final base = decodeWith();
      final same = decodeWith();
      expect(base, same);
      expect(base.hashCode, same.hashCode);
      expect(
        base == decodeWith(nameHash: _octetString([0x99])),
        isFalse,
      );
      expect(
        base == decodeWith(keyHash: _octetString([0x99])),
        isFalse,
      );
      expect(
        base == decodeWith(serialBytes: _integer([0x02])),
        isFalse,
      );
      expect(
        base == decodeWith(nameHash: _octetString([0x11, 0x12])),
        isFalse,
      );
      expect(base == 'X509OcspCertId', isFalse);
    });

    test('missing field offsets track consumed bytes', () {
      // Empty sequence: field 0 starts right after the header.
      var error = _decodeError(_sequence([]));
      expect(error.kind, const MissingHashAlgorithm());
      expect(error.offset, 2);

      // One field consumed: field 1 starts after it.
      error = _decodeError(_sequence([_algorithm(null)]));
      expect(error.kind, const MissingIssuerNameHash());
      expect(error.offset, 2 + _algorithm(null).length);
    });

    test('twenty byte serials decode and twenty one fail', () {
      final ok = _decode(
        _certId(
          _algorithm(null),
          _octetString([0x11]),
          _octetString([0x22]),
          _integer(List<int>.filled(20, 0x01)),
        ),
      );
      expect(ok.serialNumber.encodedLen, 20);

      final error = _decodeError(
        _certId(
          _algorithm(null),
          _octetString([0x11]),
          _octetString([0x22]),
          _integer(List<int>.filled(21, 0x01)),
        ),
      );
      expect(
        error.kind,
        const InvalidSerialNumber(serial.TooLong()),
      );
    });
  });
}
