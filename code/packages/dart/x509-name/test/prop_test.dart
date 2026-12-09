/// Property tests for `coding_adventures_x509_name`, using the
/// in-lane `pbt` package: structure round-trips, capacity
/// boundaries, determinism, and rendering stability — all with
/// fixed seeds.
library;

import 'dart:typed_data';

import 'package:coding_adventures_der_asn1/der_asn1.dart';
import 'package:coding_adventures_pbt/coding_adventures_pbt.dart';
import 'package:coding_adventures_x509_name/x509_name.dart';
import 'package:test/test.dart';

void _check(String name, Verdict verdict) {
  if (verdict is Fail) {
    fail('$name falsified: [${verdict.failureId}] ${verdict.message}');
  }
}

BigInt _b(int v) => BigInt.from(v);

Uint8List _der(int tag, List<int> value) {
  final length = value.length;
  final header = <int>[tag];
  if (length <= 127) {
    header.add(length);
  } else if (length <= 255) {
    header.addAll([0x81, length]);
  } else {
    assert(length <= 65535);
    header.addAll([0x82, length >> 8, length & 0xff]);
  }
  return Uint8List.fromList([...header, ...value]);
}

Uint8List _attribute(int lastArc, int size) => _der(
    0x30,
    [
      ..._der(0x06, [0x55, 0x1d, lastArc]),
      ..._der(0x0c, List.filled(size, 0x41)),
    ].toList());

void main() {
  group('properties', () {
    test('rdn counts bind exactly at the boundary', () {
      // One attribute per RDN with distinct arcs: well-formed
      // inputs whose count alone decides the verdict.
      final gen = Gen.integer(_b(0), _b(36));
      _check(
        'rdn-count',
        checkProperty<BigInt>(
          _b(12101),
          PbtOptions(numTests: 200, seed: _b(12101)),
          (rng) => gen.sample(rng),
          (count) {
            final n = count.toInt();
            final rdns = [
              for (var i = 0; i < n; i++) _der(0x31, _attribute(i, 1).toList())
            ];
            final encoded = _der(0x30, [for (final r in rdns) ...r]);
            final decoder = Asn1Decoder();
            final root = decoder.decodeExact(encoded);
            try {
              final name = decodeX509Name(decoder, root);
              return n <= maxX509NameRdns &&
                  name.rdnCount == n &&
                  name.attributeCount == n &&
                  name.rdns().length == n &&
                  name.isEmpty == (n == 0);
            } on X509NameError catch (e) {
              return n > maxX509NameRdns &&
                  e.kind == const TooManyRelativeDistinguishedNames();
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
          _b(12102),
          PbtOptions(numTests: 300, seed: _b(12102)),
          (rng) => gen.sample(rng),
          (bytes) {
            String run() {
              final decoder = Asn1Decoder();
              try {
                final root = decoder.decodeExact(bytes);
                try {
                  final name = decodeX509Name(decoder, root);
                  final rdns = <String>[];
                  for (final rdn in name.rdns()) {
                    rdns.add('${[
                      for (final a in rdn.iter())
                        '${a.attributeType.encoded}:${a.value.encoded}'
                    ]}');
                  }
                  return 'ok:${name.rdnCount}:${name.attributeCount}:$rdns';
                } on X509NameError catch (e) {
                  return 'err:$e';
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
      final template = _der(
          0x30,
          [
            ..._der(0x31, _attribute(3, 1).toList()),
            ..._der(0x31, _attribute(6, 2).toList()),
          ].toList());
      final gen = Gen.tuple2(
        Gen.integer(_b(0), _b(1)),
        Gen.bytes(0, 96),
      );
      final seen = <X509NameErrorKind, String>{};
      var compared = 0;
      _check(
        'redaction',
        checkProperty<(BigInt, Uint8List)>(
          _b(12103),
          PbtOptions(numTests: 400, seed: _b(12103)),
          (rng) => gen.sample(rng),
          (t) {
            // Half the samples mutate a valid template so
            // failures reach this lane with repeating kinds.
            final bytes = t.$1.toInt() == 0
                ? t.$2
                : Uint8List.fromList([
                    for (var i = 0; i < template.length; i++)
                      i < t.$2.length ? template[i] ^ t.$2[i] : template[i],
                  ]);
            final decoder = Asn1Decoder();
            try {
              final root = decoder.decodeExact(bytes);
              try {
                decodeX509Name(decoder, root);
                return true;
              } on X509NameError catch (e) {
                // Offsets vary by input; the kind rendering must
                // not, so compare the kind spelling alone.
                final rendering = e.toString().split(' at byte ').first;
                final prior = seen[e.kind];
                if (prior == null) {
                  seen[e.kind] = rendering;
                  return true;
                }
                compared++;
                return prior == rendering;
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
