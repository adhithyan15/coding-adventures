/// Property tests for `coding_adventures_tls13_key_share_entry`,
/// using the in-lane `pbt` package: entry round-trips,
/// determinism, the decode model, and fixed renderings — all
/// with fixed seeds.
library;

import 'dart:typed_data';

import 'package:coding_adventures_pbt/coding_adventures_pbt.dart';
import 'package:coding_adventures_tls13_key_share_entry/tls13_key_share_entry.dart';
import 'package:test/test.dart';

void _check(String name, Verdict verdict) {
  if (verdict is Fail) {
    fail('$name falsified: [${verdict.failureId}] ${verdict.message}');
  }
}

Object _tryDecode(Uint8List encoded, KeyShareLimits limits) {
  try {
    return KeyShareEntry.decodePrefix(encoded, limits);
  } on KeyShareEntryError catch (e) {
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
  'invalid maximum TLS key-share payload length',
  'empty TLS key-share payload',
  'TLS key-share payload exceeds the configured limit',
  'output is too small for the TLS key-share entry',
  'truncated TLS key-share entry header',
  'truncated TLS key-share payload',
];

void main() {
  group('properties', () {
    test('entries_round_trip_through_encode', () {
      final groupGen = Gen.integer(BigInt.zero, BigInt.from(65535));
      final payloadGen =
          Gen.list(1, 64, Gen.integer(BigInt.zero, BigInt.from(255)));
      final gen = Gen.tuple2(groupGen, payloadGen);
      _check(
        'entry-map',
        checkProperty<(BigInt, List<BigInt>)>(
          BigInt.from(10201),
          PbtOptions(numTests: 300, seed: BigInt.from(10201)),
          (rng) => gen.sample(rng),
          (pair) {
            final group = pair.$1.toInt();
            final payload = [for (final b in pair.$2) b.toInt()];
            final limits = KeyShareLimits(1024);
            final entry =
                KeyShareEntry(group, Uint8List.fromList(payload), limits);
            if (entry.group != group ||
                entry.encodedLength != payload.length + 4) {
              return false;
            }
            final output = Uint8List(payload.length + 4);
            final written = entry.encode(output);
            if (written != payload.length + 4) {
              return false;
            }
            if (!_bytesEqual(output, [
              (group >> 8) & 0xff,
              group & 0xff,
              (payload.length >> 8) & 0xff,
              payload.length & 0xff,
              ...payload,
            ])) {
              return false;
            }
            final decoded = _tryDecode(output, limits);
            if (decoded is! (KeyShareEntry, Uint8List)) {
              return false;
            }
            return decoded.$1 == entry && decoded.$2.isEmpty;
          },
        ),
      );
    });

    test('decoding is deterministic', () {
      final gen = Gen.list(0, 40, Gen.integer(BigInt.zero, BigInt.from(255)));
      _check(
        'determinism',
        checkProperty<List<BigInt>>(
          BigInt.from(10202),
          PbtOptions(numTests: 300, seed: BigInt.from(10202)),
          (rng) => gen.sample(rng),
          (bytes) {
            final encoded =
                Uint8List.fromList([for (final b in bytes) b.toInt()]);
            final limits = KeyShareLimits(64);
            final a = _tryDecode(encoded, limits);
            final b = _tryDecode(encoded, limits);
            if (a is (KeyShareEntry, Uint8List) &&
                b is (KeyShareEntry, Uint8List)) {
              return a.$1 == b.$1 && _bytesEqual(a.$2, b.$2);
            }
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
          BigInt.from(10203),
          PbtOptions(numTests: 500, seed: BigInt.from(10203)),
          (rng) => gen.sample(rng),
          (pair) {
            final input = [for (final b in pair.$1) b.toInt()];
            final limit = limits[pair.$2.toInt()];
            final result =
                _tryDecode(Uint8List.fromList(input), KeyShareLimits(limit));
            if (input.length < 4) {
              return result is TruncatedHeader;
            }
            final group = (input[0] << 8) | input[1];
            final declared = (input[2] << 8) | input[3];
            if (declared == 0) {
              return result is EmptyKeyExchange;
            }
            if (declared > limit) {
              return result is KeyExchangeTooLong;
            }
            if (input.length < 4 + declared) {
              return result is TruncatedKeyExchange;
            }
            if (result is! (KeyShareEntry, Uint8List)) {
              return false;
            }
            final (entry, remainder) = result;
            return entry.group == group &&
                _bytesEqual(
                    entry.keyExchange, input.sublist(4, 4 + declared)) &&
                _bytesEqual(remainder, input.sublist(4 + declared));
          },
        ),
      );
    });

    test('renderings_are_fixed_messages', () {
      final gen = Gen.list(0, 40, Gen.integer(BigInt.zero, BigInt.from(255)));
      _check(
        'fixed-text',
        checkProperty<List<BigInt>>(
          BigInt.from(10204),
          PbtOptions(numTests: 300, seed: BigInt.from(10204)),
          (rng) => gen.sample(rng),
          (bytes) {
            final encoded =
                Uint8List.fromList([for (final b in bytes) b.toInt()]);
            final limits = KeyShareLimits(64);
            final result = _tryDecode(encoded, limits);
            if (result is (KeyShareEntry, Uint8List)) {
              final text = result.$1.toString();
              if (!text.startsWith('KeyShareEntry { ')) {
                return false;
              }
              return text.contains('[OPAQUE GROUP ID]') &&
                  text.contains('[OPAQUE PUBLIC KEY DATA]') &&
                  text.endsWith(', .. }');
            }
            if (result is! KeyShareEntryError) {
              return false;
            }
            return _messages.contains(result.toString());
          },
        ),
      );
    });
  });
}
