/// Property tests for `coding_adventures_x509_subject_alt_name`,
/// using the in-lane `pbt` package: identity round-trips,
/// capacity binding, determinism, and rendering stability —
/// all with fixed seeds.
library;

import 'dart:typed_data';

import 'package:coding_adventures_der_asn1/der_asn1.dart';
import 'package:coding_adventures_pbt/coding_adventures_pbt.dart';
import 'package:coding_adventures_x509_extension/x509_extension.dart';
import 'package:coding_adventures_x509_subject_alt_name/x509_subject_alt_name.dart';
import 'package:test/test.dart';

void _check(String name, Verdict verdict) {
  if (verdict is Fail) {
    fail('$name falsified: [${verdict.failureId}] ${verdict.message}');
  }
}

BigInt _b(int v) => BigInt.from(v);

Uint8List _element(int tag, List<int> value) {
  final length = value.length;
  final header = <int>[tag];
  if (length <= 127) {
    header.add(length);
  } else if (length <= 255) {
    header.addAll([0x81, length]);
  } else {
    header.addAll([0x82, length >> 8, length & 0xff]);
  }
  return Uint8List.fromList([...header, ...value]);
}

Uint8List _wrap(List<Uint8List> names) => _element(
    0x30,
    [
      ..._element(0x06, [0x55, 0x1d, 0x11]),
      ..._element(0x04, _element(0x30, [for (final n in names) ...n]).toList()),
    ].toList());

void main() {
  group('properties', () {
    test('dns and ip identities round-trip in order', () {
      final gen = Gen.tuple2(
        Gen.list(0, 8, Gen.integer(_b(0x61), _b(0x7a))),
        Gen.list(0, 3, Gen.integer(_b(0), _b(255))),
      );
      _check(
        'round-trip',
        checkProperty<(List<BigInt>, List<BigInt>)>(
          _b(12201),
          PbtOptions(numTests: 300, seed: _b(12201)),
          (rng) => gen.sample(rng),
          (t) {
            final dnsCount = t.$1.length;
            final ipQuads = t.$2;
            if (dnsCount == 0 && ipQuads.isEmpty) {
              return true;
            }
            final names = <Uint8List>[
              for (var i = 0; i < dnsCount; i++)
                _element(0x82, [0x61 + (i % 26)]),
              for (var q = 0; q + 4 <= ipQuads.length; q += 4)
                _element(
                    0x87, [for (var k = 0; k < 4; k++) ipQuads[q + k].toInt()]),
            ];
            if (names.isEmpty) {
              return true;
            }
            final decoder = Asn1Decoder();
            final root = decoder.decodeExact(_wrap(names));
            final generic = decodeX509Extension(decoder, root);
            final decoded = decodeSubjectAltName(decoder, generic);
            if (decoded.length != names.length ||
                decoded.dnsNames.length != dnsCount) {
              return false;
            }
            for (var i = 0; i < dnsCount; i++) {
              if (decoded.dnsNames[i] != String.fromCharCode(0x61 + (i % 26))) {
                return false;
              }
            }
            var quad = 0;
            for (final address in decoded.ipAddresses) {
              final expected = [
                for (var k = 0; k < 4; k++) ipQuads[quad * 4 + k].toInt()
              ];
              if (!address.isV4 ||
                  address.octets.toString() != expected.toString()) {
                return false;
              }
              quad++;
            }
            return decoded.opaqueNames == 0 &&
                decoded.toString() ==
                    'SubjectAlternativeName { dns_names: $dnsCount, '
                        'ip_addresses: ${decoded.ipAddresses.length}, '
                        'opaque_names: 0 }';
          },
        ),
      );
    });

    test('capacity binds exactly at the boundary', () {
      final gen = Gen.integer(_b(250), _b(260));
      _check(
        'capacity',
        checkProperty<BigInt>(
          _b(12202),
          PbtOptions(numTests: 200, seed: _b(12202)),
          (rng) => gen.sample(rng),
          (count) {
            final n = count.toInt();
            final child = _element(0x82, [0x61]);
            final names = [for (var i = 0; i < n; i++) child];
            final payload = _element(0x30, [for (final c in names) ...c]);
            final decoder = Asn1Decoder();
            final root = decoder.decodeExact(_wrap(names));
            final generic = decodeX509Extension(decoder, root);
            try {
              final decoded = decodeSubjectAltName(decoder, generic);
              return n <= maxGeneralNames && decoded.length == n;
            } on SubjectAltNameError catch (e) {
              // Every child is identical: the rejected 257th
              // child sits (n - 256) children before the end.
              return n > maxGeneralNames &&
                  e.kind == const TooManyNames() &&
                  e.offset ==
                      payload.length - (n - maxGeneralNames) * child.length;
            }
          },
        ),
      );
    });

    test('decoding is deterministic', () {
      final gen = Gen.bytes(0, 96);
      _check(
        'determinism',
        checkProperty<Uint8List>(
          _b(12203),
          PbtOptions(numTests: 300, seed: _b(12203)),
          (rng) => gen.sample(rng),
          (bytes) {
            String run() {
              final decoder = Asn1Decoder();
              try {
                final root = decoder.decodeExact(bytes);
                try {
                  final generic = decodeX509Extension(decoder, root);
                  try {
                    final decoded = decodeSubjectAltName(decoder, generic);
                    return 'ok:$decoded:${decoded.dnsNames}:'
                        '${[for (final a in decoded.ipAddresses) a.octets]}';
                  } on SubjectAltNameError catch (e) {
                    return 'err:$e';
                  }
                } on X509ExtensionError catch (e) {
                  return 'ext:$e';
                }
              } on Asn1Exception catch (e) {
                return 'root:$e';
              }
            }

            return run() == run();
          },
        ),
      );
    });

    test('same-kind failures render identically', () {
      // Mutations apply to the inner payload only, re-wrapped
      // in valid outer framing every sample, so failures reach
      // this lane with repeating kinds.
      final inner = _element(0x30, [
        ..._element(0x82, [0x61, 0x62]),
        ..._element(0x87, [192, 0, 2, 44]),
      ]);
      Uint8List wrap(List<int> payload) => _element(0x30, [
            ..._element(0x06, [0x55, 0x1d, 0x11]),
            ..._element(0x04, payload),
          ]);
      final gen = Gen.tuple2(
        Gen.integer(_b(0), _b(1)),
        Gen.bytes(0, 96),
      );
      final seen = <SubjectAltNameErrorKind, String>{};
      var compared = 0;
      _check(
        'redaction',
        checkProperty<(BigInt, Uint8List)>(
          _b(12204),
          PbtOptions(numTests: 400, seed: _b(12204)),
          (rng) => gen.sample(rng),
          (t) {
            final bytes = t.$1.toInt() == 0
                ? t.$2
                : wrap([
                    for (var i = 0; i < inner.length; i++)
                      i < t.$2.length ? inner[i] ^ t.$2[i] : inner[i],
                  ]);
            final decoder = Asn1Decoder();
            try {
              final root = decoder.decodeExact(bytes);
              try {
                final generic = decodeX509Extension(decoder, root);
                try {
                  decodeSubjectAltName(decoder, generic);
                  return true;
                } on SubjectAltNameError catch (e) {
                  // Offsets vary by input; the kind rendering
                  // must not, so compare the kind spelling alone.
                  final rendering = e.toString().split(' at byte ').first;
                  final prior = seen[e.kind];
                  if (prior == null) {
                    seen[e.kind] = rendering;
                    return true;
                  }
                  compared++;
                  return prior == rendering;
                }
              } on X509ExtensionError {
                return true;
              }
            } on Asn1Exception {
              return true;
            }
          },
        ),
      );
      expect(compared, greaterThan(0));
    });
  });
}
