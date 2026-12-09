/// Property tests for `coding_adventures_x509_ocsp_request`
/// over the in-lane `pbt` package: hash-length round-trips,
/// mutation robustness (success-or-refusal, never anything
/// else), and truncation refusal. Fixed seeds.
library;

import 'dart:typed_data';

import 'package:coding_adventures_der_asn1/der_asn1.dart';
import 'package:coding_adventures_pbt/coding_adventures_pbt.dart';
import 'package:coding_adventures_x509_ocsp_request/x509_ocsp_request.dart';
import 'package:test/test.dart';

void _check(String name, Verdict verdict) {
  if (verdict is Fail) {
    fail('$name falsified: [${verdict.failureId}] ${verdict.message}');
  }
}

BigInt _b(int v) => BigInt.from(v);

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

Uint8List _certId(List<int> state, int hashLength) {
  int byte() {
    state[0] = (state[0] * 1103515245 + 12345) & 0x7fffffff;
    return (state[0] >> 16) & 0xff;
  }

  final issuerNameHash = [for (var i = 0; i < hashLength; i++) byte()];
  final issuerKeyHash = [for (var i = 0; i < hashLength; i++) byte()];
  return _der(0x30, [
    ..._der(0x30, [0x06, 0x05, 0x2b, 0x0e, 0x03, 0x02, 0x1a, 0x05, 0x00]),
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
  group('properties', () {
    test('hash lengths round-trip byte-exactly', () {
      _check(
        'round trip',
        checkProperty<BigInt>(
          _b(19901),
          PbtOptions(numTests: 100, seed: _b(19901)),
          (rng) => Gen.integer(_b(0), _b(300)).sample(rng),
          (h) {
            final hashLength = h.toInt();
            final state = [hashLength + 1];
            final certId = _certId(state, hashLength);
            final ValidatedX509OcspRequestCertId validated;
            try {
              validated = validateX509OcspRequestCertId(
                certId,
                Asn1Limits(),
              );
            } on X509OcspRequestError {
              return false;
            }
            final expected = _expectedRequest(certId);
            if (validated.encodedRequestLen != expected.length) {
              return false;
            }
            final output = Uint8List(expected.length + 5);
            final encoded = encodeUnsignedX509OcspRequest(validated, output);
            return _bytesEqual(encoded.encoded, expected);
          },
        ),
      );
    });

    test('mutations succeed or refuse, never anything else', () {
      _check(
        'mutation robustness',
        checkProperty<BigInt>(
          _b(19902),
          PbtOptions(numTests: 200, seed: _b(19902)),
          (rng) => Gen.integer(_b(0), _b(9999)).sample(rng),
          (seed) {
            final state = [seed.toInt() + 1];
            int draw(int n) {
              state[0] = (state[0] * 1103515245 + 12345) & 0x7fffffff;
              return (state[0] >> 16) % n;
            }

            final certId = Uint8List.fromList(_certId(state, 20));
            final edits = 1 + draw(4);
            for (var i = 0; i < edits; i++) {
              certId[draw(certId.length)] = draw(256);
            }
            final ValidatedX509OcspRequestCertId validated;
            try {
              validated = validateX509OcspRequestCertId(certId, Asn1Limits());
            } on X509OcspRequestError {
              return true;
            }
            // A mutation that still validates must encode exactly.
            final expected = _expectedRequest(
              validated.encodedCertId,
            );
            if (validated.encodedRequestLen != expected.length) {
              return false;
            }
            final output = Uint8List(expected.length);
            final encoded = encodeUnsignedX509OcspRequest(validated, output);
            return _bytesEqual(encoded.encoded, expected);
          },
        ),
      );
    });

    test('every truncation refuses', () {
      _check(
        'truncation refusal',
        checkProperty<BigInt>(
          _b(19903),
          PbtOptions(numTests: 30, seed: _b(19903)),
          (rng) => Gen.integer(_b(0), _b(60)).sample(rng),
          (h) {
            final state = [h.toInt() + 1];
            final certId = _certId(state, h.toInt());
            for (var cut = 0; cut < certId.length; cut++) {
              var threw = false;
              try {
                validateX509OcspRequestCertId(
                  Uint8List.fromList(certId.sublist(0, cut)),
                  Asn1Limits(),
                );
              } on X509OcspRequestError {
                threw = true;
              }
              if (!threw) {
                return false;
              }
            }
            return true;
          },
        ),
      );
    });
  });
}
