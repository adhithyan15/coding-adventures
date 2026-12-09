/// Edge-case, contract, and boundary tests for `x509-ocsp-request`.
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
  return _der(0x30, [
    ...algorithmIdentifier,
    ..._der(0x04, issuerNameHash),
    ..._der(0x04, issuerKeyHash),
    0x02,
    0x01,
    0x7f,
  ]);
}

Uint8List _expectedRequest(Uint8List certId) {
  final request = _der(0x30, certId);
  final requestList = _der(0x30, request);
  final tbsRequest = _der(0x30, requestList);
  return _der(0x30, tbsRequest);
}

Object? _tryValidate(Uint8List bytes, [Asn1Limits? limits]) {
  try {
    return validateX509OcspRequestCertId(bytes, limits ?? Asn1Limits());
  } on X509OcspRequestError catch (e) {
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
      final cases = <List<int>, String>{
        []: 'CertIdFraming(Framing(EmptyInput))',
        [0x30, 0x05, 0x01, 0x02]: 'CertIdFraming(Framing(TruncatedValue))',
        [0x30, 0x81, 0x00]: 'CertIdFraming(Framing(NonMinimalLength))',
        [0x30, 0x80, 0x00, 0x00]: 'CertIdFraming(Framing(IndefiniteLength))',
      };
      for (final entry in cases.entries) {
        final error =
            _tryValidate(Uint8List.fromList(entry.key)) as X509OcspRequestError;
        expect(error.kind.debugName, entry.value);
        expect(
          error.debugName,
          'X509OcspRequestError { kind: ${entry.value} }',
        );
        expect(
          error.toString(),
          'X.509 OCSP request framing error ${entry.value}',
        );
      }
    });

    test('wrapped cert-id errors render bytewise', () {
      final integer = _der(0x02, [0x05]);
      final error = _tryValidate(integer) as X509OcspRequestError;
      expect(error.kind.debugName, 'InvalidCertId(Structure(UnexpectedTag))');
      expect(
        error.toString(),
        'X.509 OCSP request framing error '
        'InvalidCertId(Structure(UnexpectedTag))',
      );

      final negSerial = Uint8List.fromList(_certId(2));
      negSerial[negSerial.length - 1] = 0xff;
      final negError = _tryValidate(negSerial) as X509OcspRequestError;
      expect(
        negError.kind.debugName,
        'InvalidCertId(InvalidSerialNumber(NotPositive))',
      );
    });

    test('LengthOverflow renders by direct construction', () {
      // Provably unreachable from validate (caller slices are
      // memory-bounded, far below any length overflow), so the
      // kind spelling is pinned by direct construction; the
      // error template is shared with every live error above.
      const kind = X509OcspRequestErrorKind.lengthOverflow;
      expect(kind.debugName, 'LengthOverflow');
      expect(
        'X509OcspRequestError { kind: ${kind.debugName} }',
        'X509OcspRequestError { kind: LengthOverflow }',
      );
      expect(
        'X.509 OCSP request framing error ${kind.debugName}',
        'X.509 OCSP request framing error LengthOverflow',
      );
    });

    test('tight limits propagate with kind preserved', () {
      final tight = Asn1Limits(maxDepth: 0);
      final error = _tryValidate(_certId(2), tight) as X509OcspRequestError;
      expect(error.kind.debugName, 'CertIdFraming(DepthLimitExceeded)');
    });
  });

  group('equality', () {
    test('kinds', () {
      X509OcspRequestErrorKind kind(int which) => switch (which) {
            0 => X509OcspRequestErrorKind.certIdFraming(Asn1ErrorKind.framing),
            1 => X509OcspRequestErrorKind.invalidCertId(
                const MissingSerialNumber(),
              ),
            2 => X509OcspRequestErrorKind.lengthOverflow,
            _ => X509OcspRequestErrorKind.outputTooSmall,
          };
      for (var i = 0; i < 4; i++) {
        expect(kind(i), kind(i));
        expect(kind(i).hashCode, kind(i).hashCode);
      }
      expect(
        X509OcspRequestErrorKind.certIdFraming(Asn1ErrorKind.framing),
        isNot(
          X509OcspRequestErrorKind.certIdFraming(
            Asn1ErrorKind.unexpectedTag,
          ),
        ),
      );
      expect(
        X509OcspRequestErrorKind.invalidCertId(
          const MissingSerialNumber(),
        ),
        isNot(
          X509OcspRequestErrorKind.invalidCertId(
            const MissingIssuerNameHash(),
          ),
        ),
      );
      expect(
        X509OcspRequestErrorKind.lengthOverflow,
        isNot(X509OcspRequestErrorKind.outputTooSmall),
      );
      expect(X509OcspRequestErrorKind.outputTooSmall == 'err', isFalse);
    });

    test('errors', () {
      final a = _tryValidate(Uint8List(0)) as X509OcspRequestError;
      final b = _tryValidate(Uint8List(0)) as X509OcspRequestError;
      expect(a, b);
      expect(a.hashCode, b.hashCode);
      expect(
        a,
        isNot(_tryValidate(Uint8List.fromList([0x30]))),
      );
      expect(a == 'err', isFalse);
    });
  });

  group('snapshot semantics', () {
    test('validate copies caller bytes', () {
      final bytes = Uint8List.fromList(_certId(4));
      final validated = validateX509OcspRequestCertId(bytes, Asn1Limits());
      bytes[10] = 0xff;
      bytes[11] = 0xff;
      expect(validated.encodedCertId[10] != 0xff, isTrue);
      // Accessors copy too: mutating a return never affects the value.
      validated.encodedCertId[0] = 0x00;
      expect(validated.encodedCertId[0], 0x30);
    });

    test('encode copies the span and spares the slack', () {
      final validated = validateX509OcspRequestCertId(
        _certId(4),
        Asn1Limits(),
      );
      final output = Uint8List(512);
      final encoded = encodeUnsignedX509OcspRequest(validated, output);
      output[0] = 0x00;
      expect(encoded.encoded[0], 0x30);
      encoded.encoded[1] = 0x00;
      expect(encoded.encoded[1], isNot(0x00));
      expect(
        output.sublist(validated.encodedRequestLen),
        List.filled(512 - validated.encodedRequestLen, 0),
      );
    });

    test('exact-size output works', () {
      final validated = validateX509OcspRequestCertId(
        _certId(4),
        Asn1Limits(),
      );
      final output = Uint8List(validated.encodedRequestLen);
      final encoded = encodeUnsignedX509OcspRequest(validated, output);
      expect(
        _bytesEqual(encoded.encoded, _expectedRequest(_certId(4))),
        isTrue,
      );
    });
  });

  group('length bands', () {
    test('length headers cross short/long form at every nesting', () {
      // Hash lengths chosen so each nesting level straddles
      // the 127/128 DER length boundary in turn.
      for (final hashLength in [20, 32, 48, 64, 100, 127, 200, 255]) {
        final certId = _certId(hashLength);
        final validated = validateX509OcspRequestCertId(
          certId,
          Asn1Limits(),
        );
        final expected = _expectedRequest(certId);
        final output = Uint8List(expected.length);
        final encoded = encodeUnsignedX509OcspRequest(validated, output);
        expect(
          _bytesEqual(encoded.encoded, expected),
          isTrue,
          reason: 'hashLength=$hashLength',
        );
        expect(validated.encodedRequestLen, expected.length);
      }
    });
  });

  group('sealed exhaustiveness', () {
    test('switch covers every kind', () {
      String render(X509OcspRequestErrorKind k) => switch (k) {
            RequestCertIdFraming() => 'framing',
            RequestInvalidCertId() => 'cert-id',
            RequestLengthOverflow() => 'overflow',
            RequestOutputTooSmall() => 'small',
          };
      expect(
        render(
          X509OcspRequestErrorKind.certIdFraming(Asn1ErrorKind.framing),
        ),
        'framing',
      );
      expect(
        render(
          X509OcspRequestErrorKind.invalidCertId(
            const MissingSerialNumber(),
          ),
        ),
        'cert-id',
      );
      expect(render(X509OcspRequestErrorKind.lengthOverflow), 'overflow');
      expect(render(X509OcspRequestErrorKind.outputTooSmall), 'small');
    });
  });
}
