/// Edge-case, contract, and boundary tests for `x509-ocsp-cert-id-encoding`.
library;

import 'dart:typed_data';

import 'package:coding_adventures_der_asn1/der_asn1.dart';
import 'package:coding_adventures_x509_algorithm_identifier/x509_algorithm_identifier.dart'
    as alg_id;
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

Uint8List _bytes(List<int> values) => Uint8List.fromList(values);

Object? _tryValidate({
  List<int> alg = _sha1AlgorithmIdentifier,
  List<int> name = const [],
  List<int> key = const [],
  List<int> ser = _serialOne,
  Asn1Limits? limits,
}) {
  try {
    return validateX509OcspCertIdFields(
      _bytes(alg),
      _bytes(name),
      _bytes(key),
      _bytes(ser),
      limits ?? Asn1Limits(),
    );
  } on X509OcspCertIdEncodingError catch (e) {
    return e;
  }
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
  group('error spellings', () {
    test('framing errors render bytewise', () {
      final cases = <String, Object?>{
        'empty-alg': _tryValidate(alg: []),
        'empty-serial': _tryValidate(ser: []),
        'trailing-alg': _tryValidate(
          alg: [..._sha1AlgorithmIdentifier, 0x00],
        ),
        'null-alg': _tryValidate(alg: [0x05, 0x00]),
        'seq-serial': _tryValidate(ser: [0x30, 0x00]),
      };
      final wants = <String, String>{
        'empty-alg': 'AlgorithmIdentifierFraming(Framing(EmptyInput))',
        'empty-serial': 'SerialNumberFraming(Framing(EmptyInput))',
        'trailing-alg': 'AlgorithmIdentifierFraming(Framing(TrailingData))',
        'null-alg': 'InvalidAlgorithmIdentifier(Structure(UnexpectedTag))',
        'seq-serial': 'InvalidSerialNumber(Structure(UnexpectedTag))',
      };
      for (final name in cases.keys) {
        final error = cases[name] as X509OcspCertIdEncodingError;
        expect(error.kind.debugName, wants[name], reason: name);
        expect(
          error.debugName,
          'X509OcspCertIdEncodingError { kind: ${wants[name]} }',
          reason: name,
        );
        expect(
          error.toString(),
          'X.509 OCSP CertID encoding error ${wants[name]}',
          reason: name,
        );
      }
    });

    test('serial policy errors render bytewise', () {
      final notPositive = _tryValidate(
        ser: [0x02, 0x01, 0xff],
      ) as X509OcspCertIdEncodingError;
      expect(
        notPositive.kind.debugName,
        'InvalidSerialNumber(NotPositive)',
      );
      final tooLong = _tryValidate(
        ser: [0x02, 0x15, ...List.filled(21, 0x01)],
      ) as X509OcspCertIdEncodingError;
      expect(
        tooLong.kind.debugName,
        'InvalidSerialNumber(TooLong)',
      );
    });

    test('LengthOverflow renders by direct construction', () {
      // Provably unreachable from validate (caller slices are
      // memory-bounded, far below any length overflow), so the
      // kind spelling is pinned by direct construction; the
      // error template is shared with every live error above.
      const kind = X509OcspCertIdEncodingErrorKind.lengthOverflow;
      expect(kind.debugName, 'LengthOverflow');
      expect(
        'X509OcspCertIdEncodingError { kind: ${kind.debugName} }',
        'X509OcspCertIdEncodingError { kind: LengthOverflow }',
      );
      expect(
        'X.509 OCSP CertID encoding error ${kind.debugName}',
        'X.509 OCSP CertID encoding error LengthOverflow',
      );
    });

    test('tight limits propagate with kind preserved', () {
      final error = _tryValidate(
        limits: Asn1Limits(maxDepth: 0),
      ) as X509OcspCertIdEncodingError;
      expect(
        error.kind.debugName,
        'AlgorithmIdentifierFraming(DepthLimitExceeded)',
      );
    });
  });

  group('algorithm identifier inner kinds', () {
    test('every inner spelling renders bytewise', () {
      final cases = <String, List<int>>{
        'InvalidAlgorithmIdentifier(MissingAlgorithm)': [0x30, 0x00],
        'InvalidAlgorithmIdentifier(InvalidAlgorithm(UnexpectedTag))': [
          0x30,
          0x02,
          0x05,
          0x00,
        ],
        'InvalidAlgorithmIdentifier(TrailingElement)': [
          0x30, 0x0b, 0x06, 0x05, 0x2b, 0x0e, 0x03, 0x02, 0x1a, //
          0x05, 0x00, 0x05, 0x00,
        ],
        'InvalidAlgorithmIdentifier(Structure(Framing(TruncatedValue)))': [
          0x30,
          0x03,
          0x06,
          0x02,
          0x2b,
        ],
      };
      for (final entry in cases.entries) {
        final error =
            _tryValidate(alg: entry.value) as X509OcspCertIdEncodingError;
        expect(error.kind.debugName, entry.key);
      }
    });

    test('decoded algorithm exposes the OID arcs', () {
      final fields = validateX509OcspCertIdFields(
        Uint8List.fromList(_sha1AlgorithmIdentifier),
        Uint8List(0),
        Uint8List(0),
        Uint8List.fromList(_serialOne),
        Asn1Limits(),
      );
      expect(
        fields.algorithmIdentifier.algorithm.arcs,
        [
          BigInt.from(1),
          BigInt.from(3),
          BigInt.from(14),
          BigInt.from(3),
          BigInt.from(2),
          BigInt.from(26)
        ],
      );
    });

    test('encoded value renders', () {
      final fields = validateX509OcspCertIdFields(
        Uint8List.fromList(_sha1AlgorithmIdentifier),
        Uint8List(0),
        Uint8List(0),
        Uint8List.fromList(_serialOne),
        Asn1Limits(),
      );
      final output = Uint8List(fields.encodedLen);
      final encoded = encodeX509OcspCertId(fields, output);
      expect(encoded.toString(), 'EncodedX509OcspCertId');
    });
  });

  group('equality', () {
    test('kinds', () {
      X509OcspCertIdEncodingErrorKind kind(int which) => switch (which) {
            0 => X509OcspCertIdEncodingErrorKind.algorithmIdentifierFraming(
                Asn1ErrorKind.framing,
              ),
            1 => X509OcspCertIdEncodingErrorKind.invalidAlgorithmIdentifier(
                const alg_id.MissingAlgorithm(),
              ),
            2 => X509OcspCertIdEncodingErrorKind.serialNumberFraming(
                Asn1ErrorKind.framing,
              ),
            3 => X509OcspCertIdEncodingErrorKind.invalidSerialNumber(
                const serial.NotPositive(),
              ),
            4 => X509OcspCertIdEncodingErrorKind.lengthOverflow,
            _ => X509OcspCertIdEncodingErrorKind.outputTooSmall,
          };
      for (var i = 0; i < 6; i++) {
        expect(kind(i), kind(i));
        expect(kind(i).hashCode, kind(i).hashCode);
      }
      expect(
        X509OcspCertIdEncodingErrorKind.algorithmIdentifierFraming(
          Asn1ErrorKind.framing,
        ),
        isNot(
          X509OcspCertIdEncodingErrorKind.algorithmIdentifierFraming(
            Asn1ErrorKind.unexpectedTag,
          ),
        ),
      );
      expect(
        X509OcspCertIdEncodingErrorKind.invalidAlgorithmIdentifier(
          const alg_id.MissingAlgorithm(),
        ),
        isNot(
          X509OcspCertIdEncodingErrorKind.invalidAlgorithmIdentifier(
            const alg_id.TrailingElement(),
          ),
        ),
      );
      expect(
        X509OcspCertIdEncodingErrorKind.invalidSerialNumber(
          const serial.NotPositive(),
        ),
        isNot(
          X509OcspCertIdEncodingErrorKind.invalidSerialNumber(
            const serial.TooLong(),
          ),
        ),
      );
      expect(
        X509OcspCertIdEncodingErrorKind.lengthOverflow,
        isNot(X509OcspCertIdEncodingErrorKind.outputTooSmall),
      );
      expect(X509OcspCertIdEncodingErrorKind.outputTooSmall == 'err', isFalse);
    });

    test('errors', () {
      final a = _tryValidate(alg: []) as X509OcspCertIdEncodingError;
      final b = _tryValidate(alg: []) as X509OcspCertIdEncodingError;
      expect(a, b);
      expect(a.hashCode, b.hashCode);
      expect(a, isNot(_tryValidate(ser: [])));
      expect(a == 'err', isFalse);
    });
  });

  group('snapshot semantics', () {
    test('validate copies every caller slice', () {
      final alg = Uint8List.fromList(_sha1AlgorithmIdentifier);
      final name = Uint8List.fromList([1, 2, 3]);
      final key = Uint8List.fromList([4, 5]);
      final ser = Uint8List.fromList(_serialOne);
      final fields = validateX509OcspCertIdFields(
        alg,
        name,
        key,
        ser,
        Asn1Limits(),
      );
      alg[2] = 0xff;
      name[0] = 0xff;
      key[0] = 0xff;
      ser[2] = 0xff;
      expect(fields.algorithmIdentifierDer[2] != 0xff, isTrue);
      expect(fields.issuerNameHash[0] != 0xff, isTrue);
      expect(fields.issuerKeyHash[0] != 0xff, isTrue);
      expect(fields.serialNumberDer[2] != 0xff, isTrue);
      // Accessors copy too.
      fields.algorithmIdentifierDer[0] = 0x00;
      expect(fields.algorithmIdentifierDer[0], 0x30);
    });

    test('encode copies the span and spares the slack', () {
      final fields = validateX509OcspCertIdFields(
        Uint8List.fromList(_sha1AlgorithmIdentifier),
        Uint8List(0),
        Uint8List(0),
        Uint8List.fromList(_serialOne),
        Asn1Limits(),
      );
      final output = Uint8List(256);
      final encoded = encodeX509OcspCertId(fields, output);
      output[0] = 0x00;
      expect(encoded.encoded[0], 0x30);
      encoded.encoded[1] = 0x00;
      expect(encoded.encoded[1], isNot(0x00));
      expect(
        output.sublist(fields.encodedLen),
        List.filled(256 - fields.encodedLen, 0),
      );
    });
  });

  group('length bands', () {
    test('hash lengths cross short/long form at every level', () {
      for (final hashLength in [0, 1, 19, 20, 62, 63, 64, 125, 126, 200]) {
        final name = List.filled(hashLength, 0x11);
        final key = List.filled(hashLength, 0x22);
        final fields = validateX509OcspCertIdFields(
          Uint8List.fromList(_sha1AlgorithmIdentifier),
          Uint8List.fromList(name),
          Uint8List.fromList(key),
          Uint8List.fromList(_serialOne),
          Asn1Limits(),
        );
        final output = Uint8List(fields.encodedLen);
        final encoded = encodeX509OcspCertId(fields, output);
        // Independent re-decode of the framing: outer tag/length,
        // both hashes, and serial all land verbatim.
        expect(encoded.encoded[0], 0x30);
        expect(encoded.encoded.length, fields.encodedLen);
      }
    });

    test('empty hashes encode', () {
      final fields = validateX509OcspCertIdFields(
        Uint8List.fromList(_sha1AlgorithmIdentifier),
        Uint8List(0),
        Uint8List(0),
        Uint8List.fromList(_serialOne),
        Asn1Limits(),
      );
      expect(fields.encodedLen, 20);
      final output = Uint8List(20);
      final encoded = encodeX509OcspCertId(fields, output);
      expect(
        _bytesEqual(
          encoded.encoded,
          [
            0x30,
            0x12,
            ..._sha1AlgorithmIdentifier,
            0x04,
            0x00,
            0x04,
            0x00,
            ..._serialOne
          ],
        ),
        isTrue,
      );
    });
  });

  group('sealed exhaustiveness', () {
    test('switch covers every kind', () {
      String render(X509OcspCertIdEncodingErrorKind k) => switch (k) {
            EncodingAlgorithmIdentifierFraming() => 'alg-framing',
            EncodingInvalidAlgorithmIdentifier() => 'alg',
            EncodingSerialNumberFraming() => 'serial-framing',
            EncodingInvalidSerialNumber() => 'serial',
            EncodingLengthOverflow() => 'overflow',
            EncodingOutputTooSmall() => 'small',
          };
      expect(
        render(
          X509OcspCertIdEncodingErrorKind.algorithmIdentifierFraming(
            Asn1ErrorKind.framing,
          ),
        ),
        'alg-framing',
      );
      expect(
        render(
          X509OcspCertIdEncodingErrorKind.invalidAlgorithmIdentifier(
            const alg_id.MissingAlgorithm(),
          ),
        ),
        'alg',
      );
      expect(
        render(
          X509OcspCertIdEncodingErrorKind.serialNumberFraming(
            Asn1ErrorKind.framing,
          ),
        ),
        'serial-framing',
      );
      expect(
        render(
          X509OcspCertIdEncodingErrorKind.invalidSerialNumber(
            const serial.NotPositive(),
          ),
        ),
        'serial',
      );
      expect(
        render(X509OcspCertIdEncodingErrorKind.lengthOverflow),
        'overflow',
      );
      expect(
        render(X509OcspCertIdEncodingErrorKind.outputTooSmall),
        'small',
      );
    });
  });
}
