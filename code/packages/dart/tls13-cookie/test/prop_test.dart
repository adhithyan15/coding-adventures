/// Property tests for `coding_adventures_tls13_cookie`,
/// using the in-lane `pbt` package: encode round-trips,
/// determinism, the decode model, and fixed renderings — all
/// with fixed seeds.
library;

import 'dart:typed_data';

import 'package:coding_adventures_pbt/coding_adventures_pbt.dart';
import 'package:coding_adventures_tls13_cookie/tls13_cookie.dart';
import 'package:test/test.dart';

void _check(String name, Verdict verdict) {
  if (verdict is Fail) {
    fail('$name falsified: [${verdict.failureId}] ${verdict.message}');
  }
}

Object _tryDecode(Uint8List encoded, CookieLimits limits) {
  try {
    return decodeCookie(encoded, limits);
  } on CookieError catch (e) {
    return e;
  }
}

bool _bytesEqual(Uint8List a, List<int> b) {
  if (a.length != b.length) {
    return false;
  }
  for (var index = 0; index < a.length; index++) {
    if (a[index] != b[index]) {
      return false;
    }
  }
  return true;
}

const _messages = [
  'invalid maximum TLS cookie length',
  'truncated TLS cookie length',
  'empty TLS cookie',
  'TLS cookie exceeds the configured limit',
  'TLS cookie length mismatch',
  'output is too small for the TLS cookie',
  'retried ClientHello changed the TLS cookie',
];

void main() {
  group('properties', () {
    test('cookies_round_trip_through_encode', () {
      final gen = Gen.list(1, 64, Gen.integer(BigInt.zero, BigInt.from(255)));
      _check(
        'cookie-map',
        checkProperty<List<BigInt>>(
          BigInt.from(9501),
          PbtOptions(numTests: 300, seed: BigInt.from(9501)),
          (rng) => gen.sample(rng),
          (payload) {
            final bytes = [for (final b in payload) b.toInt()];
            final limits = CookieLimits(1024);
            final output = Uint8List(bytes.length + 2);
            final encoded =
                encodeCookie(Uint8List.fromList(bytes), limits, output);
            if (!_bytesEqual(encoded.extensionData,
                [(bytes.length >> 8) & 0xff, bytes.length & 0xff, ...bytes])) {
              return false;
            }
            final decoded = _tryDecode(encoded.extensionData, limits);
            return decoded == encoded;
          },
        ),
      );
    });

    test('decoding is deterministic', () {
      final gen = Gen.list(0, 40, Gen.integer(BigInt.zero, BigInt.from(255)));
      _check(
        'determinism',
        checkProperty<List<BigInt>>(
          BigInt.from(9502),
          PbtOptions(numTests: 300, seed: BigInt.from(9502)),
          (rng) => gen.sample(rng),
          (bytes) {
            final encoded =
                Uint8List.fromList([for (final b in bytes) b.toInt()]);
            final limits = CookieLimits(64);
            final a = _tryDecode(encoded, limits);
            final b = _tryDecode(encoded, limits);
            return a == b;
          },
        ),
      );
    });

    test('decode_matches_the_model', () {
      final bytesGen =
          Gen.list(0, 40, Gen.integer(BigInt.zero, BigInt.from(255)));
      final limitGen = Gen.integer(BigInt.zero, BigInt.from(4));
      final gen = Gen.tuple2(bytesGen, limitGen);
      const limits = [1, 4, 8, 64, 65535];
      _check(
        'decode-model',
        checkProperty<(List<BigInt>, BigInt)>(
          BigInt.from(9503),
          PbtOptions(numTests: 500, seed: BigInt.from(9503)),
          (rng) => gen.sample(rng),
          (pair) {
            final input = [for (final b in pair.$1) b.toInt()];
            final limit = limits[pair.$2.toInt()];
            final result =
                _tryDecode(Uint8List.fromList(input), CookieLimits(limit));
            if (input.length < 2) {
              return result is TruncatedLength;
            }
            final declared = (input[0] << 8) | input[1];
            if (declared == 0) {
              return result is EmptyCookie;
            }
            if (declared > limit) {
              return result is CookieTooLong;
            }
            if (input.length - 2 != declared) {
              return result is LengthMismatch;
            }
            return result is Tls13Cookie &&
                result.length == declared &&
                !result.isEmpty &&
                _bytesEqual(result.cookie, input.sublist(2));
          },
        ),
      );
    });

    test('renderings_are_fixed_messages', () {
      final gen = Gen.list(0, 40, Gen.integer(BigInt.zero, BigInt.from(255)));
      _check(
        'fixed-text',
        checkProperty<List<BigInt>>(
          BigInt.from(9504),
          PbtOptions(numTests: 300, seed: BigInt.from(9504)),
          (rng) => gen.sample(rng),
          (bytes) {
            final encoded =
                Uint8List.fromList([for (final b in bytes) b.toInt()]);
            final limits = CookieLimits(64);
            final result = _tryDecode(encoded, limits);
            if (result is Tls13Cookie) {
              return result.toString() == 'Tls13Cookie';
            }
            if (result is! CookieError) {
              return false;
            }
            return _messages.contains(result.toString());
          },
        ),
      );
    });
  });
}
