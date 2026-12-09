/// Property tests for `coding_adventures_x509_ocsp_cert_id`
/// over the in-lane `pbt` package: valid-encoding determinism
/// with accessor agreement, and the truncation matrix (every
/// strict prefix fails). Fixed seeds.
library;

import 'dart:typed_data';

import 'package:coding_adventures_der_asn1/der_asn1.dart';
import 'package:coding_adventures_pbt/coding_adventures_pbt.dart';
import 'package:coding_adventures_x509_ocsp_cert_id/x509_ocsp_cert_id.dart';
import 'package:test/test.dart';

void _check(String name, Verdict verdict) {
  if (verdict is Fail) {
    fail('$name falsified: [${verdict.failureId}] ${verdict.message}');
  }
}

BigInt _b(int v) => BigInt.from(v);

const _sha1 = [0x2b, 0x0e, 0x03, 0x02, 0x1a];
const _sha256 = [0x60, 0x86, 0x48, 0x01, 0x65, 0x03, 0x04, 0x02, 0x01];

Uint8List _field(int tag, List<int> contents) {
  final out = <int>[tag];
  if (contents.length < 128) {
    out.add(contents.length);
  } else {
    final lengthBytes = <int>[];
    var remaining = contents.length;
    while (remaining > 0) {
      lengthBytes.insert(0, remaining & 0xff);
      remaining >>= 8;
    }
    out.add(0x80 | lengthBytes.length);
    out.addAll(lengthBytes);
  }
  out.addAll(contents);
  return Uint8List.fromList(out);
}

int _next(List<int> state) {
  state[0] = (state[0] * 1103515245 + 12345) & 0x7fffffff;
  return state[0];
}

void main() {
  group('properties', () {
    test('valid encodings decode deterministically', () {
      // ((oidIdx, nameLen, keyLen, serialLen, withNull), seed).
      final gen = Gen.tuple2(
        Gen.tuple2(
          Gen.tuple2(
            Gen.integer(_b(0), _b(1)),
            Gen.integer(_b(0), _b(40)),
          ),
          Gen.tuple2(
            Gen.integer(_b(0), _b(40)),
            Gen.tuple2(
              Gen.integer(_b(1), _b(20)),
              Gen.integer(_b(0), _b(1)),
            ),
          ),
        ),
        Gen.integer(_b(0), _b(999)),
      );
      _check(
        'valid determinism',
        checkProperty<(((BigInt, BigInt), (BigInt, (BigInt, BigInt))), BigInt)>(
          _b(18301),
          PbtOptions(numTests: 200, seed: _b(18301)),
          (rng) => gen.sample(rng),
          (t) {
            final oid = t.$1.$1.$1.toInt() == 0 ? _sha1 : _sha256;
            final nameLen = t.$1.$1.$2.toInt();
            final keyLen = t.$1.$2.$1.toInt();
            final serialLen = t.$1.$2.$2.$1.toInt();
            final withNull = t.$1.$2.$2.$2.toInt() == 1;
            final state = [t.$2.toInt() + 1];
            final nameHash = [
              for (var i = 0; i < nameLen; i++) _next(state) % 256,
            ];
            final keyHash = [
              for (var i = 0; i < keyLen; i++) _next(state) % 256,
            ];
            // Canonical positive serial: nonzero leading
            // byte with the high bit clear (else DER reads a
            // negative value or demands a sign octet).
            final serial = [
              1 + (_next(state) % 127),
              for (var i = 1; i < serialLen; i++) _next(state) % 256,
            ];
            final algFields = <Uint8List>[_field(0x06, oid)];
            if (withNull) {
              algFields.add(_field(0x05, []));
            }
            final algorithm = _field(
              0x30,
              [for (final field in algFields) ...field],
            );
            final encoded = _field(0x30, [
              ...algorithm,
              ..._field(0x04, nameHash),
              ..._field(0x04, keyHash),
              ..._field(0x02, serial),
            ]);

            X509OcspCertId decodeOnce() {
              final decoder = Asn1Decoder();
              final element = decoder.decodeExact(encoded);
              return decodeX509OcspCertId(decoder, element);
            }

            final first = decodeOnce();
            final second = decodeOnce();
            if (first != second) return false;
            if (first.issuerNameHash.join(',') != nameHash.join(',')) {
              return false;
            }
            if (first.issuerKeyHash.join(',') != keyHash.join(',')) {
              return false;
            }
            if (first.serialNumber.magnitude.join(',') != serial.join(',')) {
              return false;
            }
            return first.contents.join(',') == encoded.sublist(2).join(',');
          },
        ),
      );
    });

    test('every strict prefix fails', () {
      // (seed, caseIdx): one fixed valid encoding per case.
      final gen = Gen.tuple2(
        Gen.integer(_b(0), _b(999)),
        Gen.integer(_b(0), _b(2)),
      );
      _check(
        'truncation matrix',
        checkProperty<(BigInt, BigInt)>(
          _b(18302),
          PbtOptions(numTests: 60, seed: _b(18302)),
          (rng) => gen.sample(rng),
          (t) {
            final state = [t.$1.toInt() + 1];
            final hashLen = [20, 32, 48][t.$2.toInt() % 3];
            final hash = [
              for (var i = 0; i < hashLen; i++) _next(state) % 256,
            ];
            final encoded = _field(0x30, [
              ..._field(0x30, [..._field(0x06, _sha1)]),
              ..._field(0x04, hash),
              ..._field(0x04, hash),
              ..._field(0x02, [0x01]),
            ]);
            // The whole encoding decodes.
            try {
              final decoder = Asn1Decoder();
              decodeX509OcspCertId(
                decoder,
                decoder.decodeExact(encoded),
              );
            } catch (_) {
              return false;
            }
            // Every strict prefix fails somewhere.
            for (var cut = 0; cut < encoded.length; cut++) {
              final prefix = Uint8List.sublistView(encoded, 0, cut);
              try {
                final decoder = Asn1Decoder();
                decodeX509OcspCertId(
                  decoder,
                  decoder.decodeExact(prefix),
                );
                return false;
              } on X509OcspCertIdError {
                // Expected.
              } on Asn1Exception {
                // Expected: outer framing fails first.
              }
            }
            return true;
          },
        ),
      );
    });
  });
}
