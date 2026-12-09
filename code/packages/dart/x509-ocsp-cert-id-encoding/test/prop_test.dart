/// Property tests for `coding_adventures_x509_ocsp_cert_id_encoding`
/// over the in-lane `pbt` package: hash-length round-trips,
/// mutation robustness, and input truncation refusal. Fixed seeds.
library;

import 'dart:typed_data';

import 'package:coding_adventures_der_asn1/der_asn1.dart';
import 'package:coding_adventures_pbt/coding_adventures_pbt.dart';
import 'package:coding_adventures_x509_ocsp_cert_id_encoding/x509_ocsp_cert_id_encoding.dart';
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

Uint8List _expectedEncoding(
  Uint8List alg,
  Uint8List name,
  Uint8List key,
  Uint8List ser,
) {
  final contents = [
    ...alg,
    ..._der(0x04, name),
    ..._der(0x04, key),
    ...ser,
  ];
  return _der(0x30, contents);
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

const _alg = [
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
const _ser = [0x02, 0x01, 0x01];

void main() {
  group('properties', () {
    test('hash lengths round-trip byte-exactly', () {
      _check(
        'round trip',
        checkProperty<BigInt>(
          _b(20001),
          PbtOptions(numTests: 100, seed: _b(20001)),
          (rng) => Gen.integer(_b(0), _b(300)).sample(rng),
          (h) {
            final hashLength = h.toInt();
            final state = [hashLength * 31 + 7];
            int byte() {
              state[0] = (state[0] * 1103515245 + 12345) & 0x7fffffff;
              return (state[0] >> 16) & 0xff;
            }

            final name = Uint8List.fromList(
              [for (var i = 0; i < hashLength; i++) byte()],
            );
            final key = Uint8List.fromList(
              [for (var i = 0; i < hashLength; i++) byte()],
            );
            final ValidatedX509OcspCertIdFields fields;
            try {
              fields = validateX509OcspCertIdFields(
                Uint8List.fromList(_alg),
                name,
                key,
                Uint8List.fromList(_ser),
                Asn1Limits(),
              );
            } on X509OcspCertIdEncodingError {
              return false;
            }
            final expected = _expectedEncoding(
              Uint8List.fromList(_alg),
              name,
              key,
              Uint8List.fromList(_ser),
            );
            if (fields.encodedLen != expected.length) {
              return false;
            }
            final output = Uint8List(expected.length);
            final encoded = encodeX509OcspCertId(fields, output);
            return _bytesEqual(encoded.encoded, expected);
          },
        ),
      );
    });

    test('mutations succeed or refuse, never anything else', () {
      _check(
        'mutation robustness',
        checkProperty<BigInt>(
          _b(20002),
          PbtOptions(numTests: 200, seed: _b(20002)),
          (rng) => Gen.integer(_b(0), _b(9999)).sample(rng),
          (seed) {
            final state = [seed.toInt() + 1];
            int draw(int n) {
              state[0] = (state[0] * 1103515245 + 12345) & 0x7fffffff;
              return (state[0] >> 16) % n;
            }

            final alg = Uint8List.fromList(_alg);
            final name = Uint8List.fromList(List.filled(20, 0x11));
            final key = Uint8List.fromList(List.filled(20, 0x22));
            final ser = Uint8List.fromList(_ser);
            final inputs = [alg, name, key, ser];
            final edits = 1 + draw(4);
            for (var i = 0; i < edits; i++) {
              final target = inputs[draw(4)];
              target[draw(target.length)] = draw(256);
            }
            final ValidatedX509OcspCertIdFields fields;
            try {
              fields = validateX509OcspCertIdFields(
                alg,
                name,
                key,
                ser,
                Asn1Limits(),
              );
            } on X509OcspCertIdEncodingError {
              return true;
            }
            // A mutation that still validates must encode exactly.
            final expected = _expectedEncoding(
              fields.algorithmIdentifierDer,
              fields.issuerNameHash,
              fields.issuerKeyHash,
              fields.serialNumberDer,
            );
            if (fields.encodedLen != expected.length) {
              return false;
            }
            final output = Uint8List(expected.length);
            final encoded = encodeX509OcspCertId(fields, output);
            return _bytesEqual(encoded.encoded, expected);
          },
        ),
      );
    });

    test('truncated DER inputs refuse', () {
      _check(
        'truncation refusal',
        checkProperty<BigInt>(
          _b(20003),
          PbtOptions(numTests: 60, seed: _b(20003)),
          (rng) => Gen.integer(_b(0), _b(11)).sample(rng),
          (cut) {
            final alg = Uint8List.fromList(
              _alg.sublist(0, cut.toInt().clamp(0, _alg.length)),
            );
            final ser = Uint8List.fromList(
              _ser.sublist(0, (cut.toInt() ~/ 4).clamp(0, _ser.length)),
            );
            // At least one input is truncated here (cut < 11
            // shortens the 11-byte alg, or the serial collapses).
            var threw = false;
            try {
              validateX509OcspCertIdFields(
                alg,
                Uint8List(0),
                Uint8List(0),
                ser,
                Asn1Limits(),
              );
            } on X509OcspCertIdEncodingError {
              threw = true;
            }
            return threw;
          },
        ),
      );
    });
  });
}
