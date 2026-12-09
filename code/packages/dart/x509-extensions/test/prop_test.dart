/// Property tests for `coding_adventures_x509_extensions`, using
/// the in-lane `pbt` package: decode agreement, duplicate and
/// capacity boundaries, determinism, and rendering stability —
/// all with fixed seeds.
library;

import 'dart:typed_data';

import 'package:coding_adventures_der_asn1/der_asn1.dart';
import 'package:coding_adventures_pbt/coding_adventures_pbt.dart';
import 'package:coding_adventures_x509_extensions/x509_extensions.dart';
import 'package:test/test.dart';

void _check(String name, Verdict verdict) {
  if (verdict is Fail) {
    fail('$name falsified: [${verdict.failureId}] ${verdict.message}');
  }
}

BigInt _b(int v) => BigInt.from(v);

Uint8List _derLength(int length) {
  if (length < 128) {
    return Uint8List.fromList([length]);
  }
  final significant = <int>[];
  var n = length;
  while (n > 0) {
    significant.insert(0, n & 0xff);
    n >>= 8;
  }
  return Uint8List.fromList([0x80 | significant.length, ...significant]);
}

Uint8List _element(int tag, List<int> value) =>
    Uint8List.fromList([tag, ..._derLength(value.length), ...value]);

Uint8List _extension(int lastArc, bool critical, List<int> value) {
  final fields = <int>[
    ..._element(0x06, [0x55, 0x1d, lastArc])
  ];
  if (critical) {
    fields.addAll([0x01, 0x01, 0xff]);
  }
  fields.addAll(_element(0x04, value));
  return _element(0x30, fields);
}

String _shape(X509Extensions list) {
  final entries = <String>[];
  for (final value in list.iter()) {
    entries.add('${value.extensionId.encoded}:${value.critical}:'
        '${value.extensionValue}');
  }
  return '${list.length}:$entries';
}

void main() {
  group('properties', () {
    test('decode agrees with the encoded wire order', () {
      final gen = Gen.tuple2(
        Gen.list(
            1,
            16,
            Gen.tuple2(
              Gen.integer(_b(0), _b(127)),
              Gen.integer(_b(0), _b(1)),
            )),
        Gen.integer(_b(0), _b(20)),
      );
      _check(
        'wire-order',
        checkProperty(
          _b(11701),
          PbtOptions(numTests: 200, seed: _b(11701)),
          (rng) => gen.sample(rng),
          (t) {
            final specs = t.$1;
            final children = [
              for (final spec in specs)
                _extension(spec.$1.toInt(), spec.$2.toInt() == 1, [0x30, 0x00])
            ];
            final encoded = _element(0x30, [for (final c in children) ...c]);
            final decoder = Asn1Decoder();
            final root = decoder.decodeExact(encoded);
            final headerLength = root.header.length;
            try {
              final list = decodeX509Extensions(decoder, root);
              if (list.length != specs.length) {
                return false;
              }
              for (var i = 0; i < specs.length; i++) {
                final value = list.get(i)!;
                final arcs = [
                  for (final arc in value.extensionId.arcs) arc.toInt()
                ];
                if (arcs.length != 4 ||
                    arcs[3] != specs[i].$1.toInt() ||
                    value.critical != (specs[i].$2.toInt() == 1)) {
                  return false;
                }
              }
              // Distinct single-byte arcs decode exactly; a
              // repeated arc must have failed instead.
              final arcs = [for (final spec in specs) spec.$1.toInt()];
              return arcs.toSet().length == arcs.length;
            } on X509ExtensionsError catch (e) {
              if (e.kind is! DuplicateExtensionId) {
                return false;
              }
              // The duplicate must be a genuine repeat: find the
              // second occurrence and check its offset.
              final arcs = [for (final spec in specs) spec.$1.toInt()];
              final seen = <int>{};
              var offset = headerLength;
              for (var i = 0; i < arcs.length; i++) {
                if (!seen.add(arcs[i])) {
                  return e.offset == offset;
                }
                offset += children[i].length;
              }
              return false;
            }
          },
        ),
      );
    });

    test('the capacity binds exactly at the boundary', () {
      final gen = Gen.integer(_b(60), _b(70));
      _check(
        'capacity',
        checkProperty<BigInt>(
          _b(11702),
          PbtOptions(numTests: 200, seed: _b(11702)),
          (rng) => gen.sample(rng),
          (count) {
            final n = count.toInt();
            final children = [
              for (var index = 0; index < n; index++)
                _extension(index, false, [])
            ];
            final encoded = _element(0x30, [for (final c in children) ...c]);
            final decoder = Asn1Decoder();
            final root = decoder.decodeExact(encoded);
            try {
              final list = decodeX509Extensions(decoder, root);
              return n <= maxX509Extensions && list.length == n;
            } on X509ExtensionsError catch (e) {
              if (e.kind is! TooManyExtensions) {
                return false;
              }
              var offset = root.header.length;
              for (var i = 0; i < maxX509Extensions; i++) {
                offset += children[i].length;
              }
              return n > maxX509Extensions && e.offset == offset;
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
          _b(11703),
          PbtOptions(numTests: 300, seed: _b(11703)),
          (rng) => gen.sample(rng),
          (bytes) {
            String run() {
              final decoder = Asn1Decoder();
              try {
                final root = decoder.decodeExact(bytes);
                try {
                  return 'ok:${_shape(decodeX509Extensions(decoder, root))}';
                } on X509ExtensionsError catch (e) {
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
      final template = _element(0x30, [
        ..._extension(15, true, [1, 2, 3]),
        ..._extension(17, false, [4, 5]),
      ]);
      final gen = Gen.tuple2(
        Gen.integer(_b(0), _b(1)),
        Gen.bytes(0, 96),
      );
      final seen = <X509ExtensionsErrorKind, String>{};
      var compared = 0;
      _check(
        'redaction',
        checkProperty<(BigInt, Uint8List)>(
          _b(11704),
          PbtOptions(numTests: 300, seed: _b(11704)),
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
                decodeX509Extensions(decoder, root);
                return true;
              } on X509ExtensionsError catch (e) {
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
