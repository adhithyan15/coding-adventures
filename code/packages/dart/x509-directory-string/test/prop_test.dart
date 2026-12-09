/// Property tests for `coding_adventures_x509_directory_string`,
/// using the in-lane `pbt` package: printable ASCII round-trips,
/// fixed-width codec agreement, comparison laws, and rendering
/// stability — all with fixed seeds.
library;

import 'dart:typed_data';

import 'package:coding_adventures_der_asn1/der_asn1.dart';
import 'package:coding_adventures_pbt/coding_adventures_pbt.dart';
import 'package:coding_adventures_x509_directory_string/x509_directory_string.dart';
import 'package:test/test.dart';

void _check(String name, Verdict verdict) {
  if (verdict is Fail) {
    fail('$name falsified: [${verdict.failureId}] ${verdict.message}');
  }
}

BigInt _b(int v) => BigInt.from(v);

Uint8List _der(int tag, List<int> value) =>
    Uint8List.fromList([tag, value.length, ...value]);

X509DirectoryString _decode(Uint8List encoded) {
  final decoder = Asn1Decoder();
  return decodeX509DirectoryString(decoder.decodeExact(encoded));
}

bool _printable(int byte) =>
    (byte >= 0x30 && byte <= 0x39) ||
    (byte >= 0x41 && byte <= 0x5a) ||
    (byte >= 0x61 && byte <= 0x7a) ||
    byte == 0x20 ||
    byte == 0x27 ||
    byte == 0x28 ||
    byte == 0x29 ||
    byte == 0x2b ||
    byte == 0x2c ||
    byte == 0x2d ||
    byte == 0x2e ||
    byte == 0x2f ||
    byte == 0x3a ||
    byte == 0x3d ||
    byte == 0x3f;

void main() {
  group('properties', () {
    test('printable ascii round-trips bytes as scalars', () {
      final gen = Gen.list(1, 32, Gen.integer(_b(0x20), _b(0x7e)));
      _check(
        'printable-round-trip',
        checkProperty<List<BigInt>>(
          _b(12001),
          PbtOptions(numTests: 300, seed: _b(12001)),
          (rng) => gen.sample(rng),
          (chars) {
            final bytes = [for (final c in chars) c.toInt()];
            try {
              final decoded = _decode(_der(0x13, bytes));
              return decoded.unicodeScalars()!.toList().toString() ==
                  bytes.toString();
            } on X509DirectoryStringError catch (e) {
              if (e.kind is! DirectoryInvalidPrintableCharacter) {
                return false;
              }
              // The reported offset is the first bad octet.
              final index = e.offset - 2;
              return index >= 0 &&
                  index < bytes.length &&
                  !_printable(bytes[index]) &&
                  bytes.take(index).every(_printable);
            }
          },
        ),
      );
    });

    test('fixed width scalars agree with big-endian groups', () {
      final gen = Gen.tuple2(
        Gen.integer(_b(0), _b(1)),
        Gen.list(1, 8, Gen.integer(_b(0), _b(0x10ffff))),
      );
      _check(
        'fixed-width',
        checkProperty<(BigInt, List<BigInt>)>(
          _b(12002),
          PbtOptions(numTests: 300, seed: _b(12002)),
          (rng) => gen.sample(rng),
          (t) {
            final universal = t.$1.toInt() == 0;
            final width = universal ? 4 : 2;
            final tag = universal ? 0x1c : 0x1e;
            // Mask to the wire width so the sampled scalar is
            // exactly what the bytes carry (BMP cannot express
            // wider values at all).
            final mask = (1 << (8 * width)) - 1;
            final scalars = [for (final s in t.$2) s.toInt() & mask];
            final bytes = <int>[];
            for (final scalar in scalars) {
              for (var i = width - 1; i >= 0; i--) {
                bytes.add((scalar >> (8 * i)) & 0xff);
              }
            }
            bool valid(int scalar) {
              if (scalar >= 0xd800 && scalar <= 0xdfff) {
                return false;
              }
              return universal ? scalar <= 0x10ffff : scalar <= 0xffff;
            }

            try {
              final decoded = _decode(_der(tag, bytes));
              final actual = decoded.unicodeScalars()!.toList();
              return scalars.every(valid) &&
                  actual.toString() == scalars.toString();
            } on X509DirectoryStringError catch (e) {
              final bad = scalars.indexWhere((s) => !valid(s));
              if (bad < 0) {
                return false;
              }
              final expected = universal
                  ? const DirectoryInvalidUniversalScalar()
                  : const DirectoryInvalidBmpScalar();
              return e.kind == expected && e.offset == 2 + bad * width;
            }
          },
        ),
      );
    });

    test('comparison is reflexive symmetric and prefix-sensitive', () {
      final gen = Gen.tuple2(
        Gen.list(1, 16, Gen.integer(_b(0x41), _b(0x5a))),
        Gen.list(1, 16, Gen.integer(_b(0x41), _b(0x5a))),
      );
      _check(
        'comparison-laws',
        checkProperty<(List<BigInt>, List<BigInt>)>(
          _b(12003),
          PbtOptions(numTests: 300, seed: _b(12003)),
          (rng) => gen.sample(rng),
          (t) {
            final a = _decode(_der(0x0c, [for (final c in t.$1) c.toInt()]));
            final b = _decode(_der(0x0c, [for (final c in t.$2) c.toInt()]));
            final ab = compareX509DirectoryStringsByScalar(a, b);
            final ba = compareX509DirectoryStringsByScalar(b, a);
            final aa = compareX509DirectoryStringsByScalar(a, a);
            if (!aa || ab != ba) {
              return false;
            }
            final expected = t.$1.toString() == t.$2.toString();
            return ab == expected;
          },
        ),
      );
    });

    test('same-kind failures render identically', () {
      final gen = Gen.tuple2(
        Gen.integer(_b(0), _b(5)),
        Gen.bytes(0, 40),
      );
      final seen = <X509DirectoryStringErrorKind, String>{};
      var compared = 0;
      _check(
        'redaction',
        checkProperty<(BigInt, Uint8List)>(
          _b(12004),
          PbtOptions(numTests: 400, seed: _b(12004)),
          (rng) => gen.sample(rng),
          (t) {
            const tags = [0x0c, 0x13, 0x14, 0x1c, 0x1e, 0x16];
            final encoded =
                Uint8List.fromList([tags[t.$1.toInt()], t.$2.length, ...t.$2]);
            final decoder = Asn1Decoder();
            try {
              final root = decoder.decodeExact(encoded);
              try {
                decodeX509DirectoryString(root);
                return true;
              } on X509DirectoryStringError catch (e) {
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
