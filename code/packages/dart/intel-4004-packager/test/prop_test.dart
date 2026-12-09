/// Property tests for `coding_adventures_intel4004_packager`,
/// using the in-lane `pbt` package: round-trips, checksum
/// model, mutation totality, and segment merging — all with
/// fixed seeds.
library;

import 'dart:typed_data';

import 'package:coding_adventures_intel4004_packager/intel4004_packager.dart';
import 'package:coding_adventures_pbt/coding_adventures_pbt.dart';
import 'package:test/test.dart';

void _check(String name, Verdict verdict) {
  if (verdict is Fail) {
    fail('$name falsified: [${verdict.failureId}] ${verdict.message}');
  }
}

BigInt _b(int v) => BigInt.from(v);

bool _equal(Uint8List a, Uint8List b) {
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

int _modelChecksum(List<int> fields) {
  var total = 0;
  for (final value in fields) {
    total += value;
  }
  return ((0x100 - (total % 0x100)) % 0x100);
}

void main() {
  group('properties', () {
    test('encodings round-trip within 16-bit origins', () {
      final gen = Gen.tuple2(
        Gen.bytes(1, 40),
        Gen.integer(_b(0), _b(0xffff)),
      );
      _check(
        'round-trip',
        checkProperty<(Uint8List, BigInt)>(
          _b(13601),
          PbtOptions(numTests: 400, seed: _b(13601)),
          (rng) => gen.sample(rng),
          (t) {
            final decoded = decodeHex(encodeHex(t.$1, t.$2.toInt()));
            return decoded.origin == t.$2.toInt() &&
                _equal(decoded.binary, t.$1);
          },
        ),
      );
    });

    test('emitted lines verify under the checksum model', () {
      // Origins stay 16-bit here: wider origins emit
      // odd-length fields the decoder rejects (pinned in
      // edges, verified byte-exact in the differential).
      final gen = Gen.tuple2(
        Gen.bytes(1, 40),
        Gen.integer(_b(0), _b(0xffff)),
      );
      _check(
        'checksum model',
        checkProperty<(Uint8List, BigInt)>(
          _b(13602),
          PbtOptions(numTests: 400, seed: _b(13602)),
          (rng) => gen.sample(rng),
          (t) {
            final lines = encodeHex(t.$1, t.$2.toInt()).split('\n');
            // Every line but the trailing empty split verifies.
            for (var i = 0; i < lines.length - 1; i++) {
              final line = lines[i];
              // Valid lines are ':' plus an even hex run.
              if (!line.startsWith(':') ||
                  line.length < 3 ||
                  (line.length - 1).isOdd) {
                return false;
              }
              final bytes = <int>[];
              for (var j = 1; j < line.length; j += 2) {
                final byte = int.tryParse(
                  line.substring(j, j + 2),
                  radix: 16,
                );
                if (byte == null) {
                  return false;
                }
                bytes.add(byte);
              }
              if (bytes.length < 5) {
                return false;
              }
              final body = bytes.sublist(0, bytes.length - 1);
              if (_modelChecksum(body) != bytes.last) {
                return false;
              }
            }
            return lines.last.isEmpty;
          },
        ),
      );
    });

    test('mutations only ever throw the lane error', () {
      final gen = Gen.tuple2(
        Gen.bytes(1, 24),
        Gen.integer(_b(0), _b(999)),
      );
      _check(
        'mutation totality',
        checkProperty<(Uint8List, BigInt)>(
          _b(13603),
          PbtOptions(numTests: 400, seed: _b(13603)),
          (rng) => gen.sample(rng),
          (t) {
            final text = encodeHex(t.$1, 0);
            // Deterministic hostile edit driven by the integer.
            final cut = t.$2.toInt() % (text.length + 1);
            final flip = t.$2.toInt() % 3;
            final mutated = switch (flip) {
              0 => text.substring(0, cut),
              1 => '${text.substring(0, cut)}zz${text.substring(cut)}',
              _ => text.replaceRange(cut, cut, ' '),
            };
            String run() {
              try {
                final decoded = decodeHex(mutated);
                return 'ok:${decoded.origin}:${decoded.binary.length}';
              } on Intel4004HexError catch (e) {
                return 'err:$e';
              }
            }

            return run() == run();
          },
        ),
      );
    });

    test('segments merge by address with zero gaps', () {
      final gen = Gen.list(
        1,
        4,
        Gen.tuple2(
          Gen.integer(_b(0), _b(256)),
          Gen.bytes(1, 8),
        ),
      );
      _check(
        'segment merge',
        checkProperty<List<(BigInt, Uint8List)>>(
          _b(13604),
          PbtOptions(numTests: 400, seed: _b(13604)),
          (rng) => gen.sample(rng),
          (segments) {
            // Build text with correct checksums via the model.
            String record(int address, Uint8List data) {
              final fields = [
                data.length,
                (address >> 8) & 0xff,
                address & 0xff,
                0,
                ...data,
              ];
              String hex(int v) =>
                  v.toRadixString(16).toUpperCase().padLeft(2, '0');
              return ':${fields.map(hex).join()}${hex(_modelChecksum(fields))}';
            }

            final text = [
              for (final (address, data) in segments)
                record(address.toInt(), data),
              ':00000001FF',
            ].join('\n');
            final decoded = decodeHex(text);
            // Model: lowest address wins origin; every segment
            // byte lands; gaps read zero.
            var origin = 1 << 30;
            var end = 0;
            for (final (address, data) in segments) {
              final a = address.toInt();
              if (a < origin) {
                origin = a;
              }
              final candidate = a + data.length;
              if (candidate > end) {
                end = candidate;
              }
            }
            if (decoded.origin != origin ||
                decoded.binary.length != end - origin) {
              return false;
            }
            // Each absolute position reads the covering
            // segment with the greatest address (ties go to
            // the last segment in text order), else zero.
            for (var p = origin; p < end; p++) {
              var expected = 0;
              var bestAddress = -1;
              for (var s = 0; s < segments.length; s++) {
                final a = segments[s].$1.toInt();
                final data = segments[s].$2;
                if (p >= a && p < a + data.length && a >= bestAddress) {
                  bestAddress = a;
                  expected = data[p - a];
                }
              }
              if (decoded.binary[p - origin] != expected) {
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
