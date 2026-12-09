/// Property tests for `coding_adventures_http1_chunk_size_line`,
/// using the in-lane `pbt` package: hex round-trips, decoding
/// determinism, the limit-enforcement model, and fixed
/// renderings — all with fixed seeds.
library;

import 'dart:typed_data';

import 'package:coding_adventures_http1_chunk_size_line/http1_chunk_size_line.dart';
import 'package:coding_adventures_pbt/coding_adventures_pbt.dart';
import 'package:test/test.dart';

void _check(String name, Verdict verdict) {
  if (verdict is Fail) {
    fail('$name falsified: [${verdict.failureId}] ${verdict.message}');
  }
}

Object _tryDecode(Uint8List encoded, Http1ChunkSizeLineLimits limits) {
  try {
    return decodeHttp1ChunkSizeLine(encoded, limits);
  } on Http1ChunkSizeLineError catch (e) {
    return e;
  }
}

/// Structural equality: values carry no `==` (like the
/// reference, which derives no `PartialEq` for them), so
/// determinism compares field by field.
bool _sameDecode(Object a, Object b) {
  if (a is Http1ChunkSizeLine && b is Http1ChunkSizeLine) {
    return a.chunkSize == b.chunkSize &&
        a.toString() == b.toString() &&
        a.encodedLine.length == b.encodedLine.length &&
        a.remainder.length == b.remainder.length;
  }
  return a == b;
}

const _messages = [
  'invalid HTTP chunk-size-line limits',
  'incomplete HTTP chunk-size line',
  'HTTP chunk-size line exceeds its byte limit',
  'invalid HTTP chunk-size line ending',
  'HTTP chunk size is empty',
  'invalid HTTP chunk size',
  'HTTP chunk size overflows the platform size',
  'HTTP chunk size exceeds the caller limit',
  'HTTP chunk extensions are unsupported',
];

void main() {
  group('properties', () {
    test('sizes_round_trip_through_hex', () {
      final gen = Gen.integer(BigInt.zero, BigInt.from(0xffffff));
      _check(
        'size-map',
        checkProperty<BigInt>(
          BigInt.from(9101),
          PbtOptions(numTests: 300, seed: BigInt.from(9101)),
          (rng) => gen.sample(rng),
          (k) {
            final size = k.toInt();
            final limits = Http1ChunkSizeLineLimits(32, 0xffffff);
            for (final digits in [
              size.toRadixString(16),
              size.toRadixString(16).toUpperCase(),
            ]) {
              final encoded = Uint8List.fromList(
                  [...digits.codeUnits, 0x0d, 0x0a, 0xaa, 0xbb]);
              final result = _tryDecode(encoded, limits);
              if (result is! Http1ChunkSizeLine) {
                return false;
              }
              if (result.chunkSize != size) {
                return false;
              }
              if (result.encodedLine.length != digits.length + 2) {
                return false;
              }
              if (result.remainder.length != 2 ||
                  result.remainder[0] != 0xaa ||
                  result.remainder[1] != 0xbb) {
                return false;
              }
            }
            return true;
          },
        ),
      );
    });

    test('decoding is deterministic', () {
      final gen = Gen.list(0, 24, Gen.integer(BigInt.zero, BigInt.from(255)));
      _check(
        'determinism',
        checkProperty<List<BigInt>>(
          BigInt.from(9102),
          PbtOptions(numTests: 300, seed: BigInt.from(9102)),
          (rng) => gen.sample(rng),
          (bytes) {
            final encoded =
                Uint8List.fromList([for (final b in bytes) b.toInt()]);
            final limits = Http1ChunkSizeLineLimits(32, 4096);
            final a = _tryDecode(encoded, limits);
            final b = _tryDecode(encoded, limits);
            return _sameDecode(a, b);
          },
        ),
      );
    });

    test('limit_enforcement_matches_the_model', () {
      final sizeGen = Gen.integer(BigInt.zero, BigInt.from(5000));
      final lineGen = Gen.integer(BigInt.one, BigInt.from(8));
      final chunkGen = Gen.integer(BigInt.zero, BigInt.from(6000));
      final gen = Gen.tuple3(sizeGen, lineGen, chunkGen);
      _check(
        'limits-model',
        checkProperty<(BigInt, BigInt, BigInt)>(
          BigInt.from(9103),
          PbtOptions(numTests: 500, seed: BigInt.from(9103)),
          (rng) => gen.sample(rng),
          (triple) {
            final size = triple.$1.toInt();
            final lineLimit = triple.$2.toInt();
            final chunkLimit = triple.$3.toInt();
            final digits = size.toRadixString(16);
            final encoded =
                Uint8List.fromList([...digits.codeUnits, 0x0d, 0x0a]);
            final limits = Http1ChunkSizeLineLimits(lineLimit, chunkLimit);
            final result = _tryDecode(encoded, limits);
            if (digits.length > lineLimit) {
              return result is LineTooLong;
            }
            if (size > chunkLimit) {
              return result is ChunkTooLarge;
            }
            return result is Http1ChunkSizeLine && result.chunkSize == size;
          },
        ),
      );
    });

    test('renderings_are_fixed_messages', () {
      final gen = Gen.list(0, 24, Gen.integer(BigInt.zero, BigInt.from(255)));
      _check(
        'fixed-text',
        checkProperty<List<BigInt>>(
          BigInt.from(9104),
          PbtOptions(numTests: 300, seed: BigInt.from(9104)),
          (rng) => gen.sample(rng),
          (bytes) {
            final encoded =
                Uint8List.fromList([for (final b in bytes) b.toInt()]);
            final limits = Http1ChunkSizeLineLimits(32, 4096);
            final result = _tryDecode(encoded, limits);
            if (result is Http1ChunkSizeLine) {
              // The value rendering leaks only the parsed size.
              final text = result.toString();
              if (!text.startsWith('Http1ChunkSizeLine { chunk_size: ')) {
                return false;
              }
              return text.contains('[REDACTED]');
            }
            if (result is! Http1ChunkSizeLineError) {
              return false;
            }
            return _messages.contains(result.toString());
          },
        ),
      );
    });
  });
}
