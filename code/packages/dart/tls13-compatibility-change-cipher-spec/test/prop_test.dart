/// Property tests for
/// `coding_adventures_tls13_compatibility_change_cipher_spec`,
/// using the in-lane `pbt` package: the one-byte decision
/// model, determinism, encode atomicity, and fixed renderings —
/// all with fixed seeds.
library;

import 'dart:typed_data';

import 'package:coding_adventures_pbt/coding_adventures_pbt.dart';
import 'package:coding_adventures_tls13_compatibility_change_cipher_spec/tls13_compatibility_change_cipher_spec.dart';
import 'package:test/test.dart';

void _check(String name, Verdict verdict) {
  if (verdict is Fail) {
    fail('$name falsified: [${verdict.failureId}] ${verdict.message}');
  }
}

Object _tryDecode(Uint8List body) {
  try {
    return decodeCompatibilityChangeCipherSpec(body);
  } on CompatibilityChangeCipherSpecError catch (e) {
    return e;
  }
}

const _messages = [
  'TLS 1.3 compatibility ChangeCipherSpec error InvalidBodyLength',
  'TLS 1.3 compatibility ChangeCipherSpec error InvalidBody',
  'TLS 1.3 compatibility ChangeCipherSpec error OutputTooSmall',
];

void main() {
  group('properties', () {
    test('one_byte_prefix_decides_the_outcome', () {
      final gen = Gen.list(0, 8, Gen.integer(BigInt.zero, BigInt.from(255)));
      _check(
        'byte-model',
        checkProperty<List<BigInt>>(
          BigInt.from(10601),
          PbtOptions(numTests: 500, seed: BigInt.from(10601)),
          (rng) => gen.sample(rng),
          (bytes) {
            final input = [for (final b in bytes) b.toInt()];
            final result = _tryDecode(Uint8List.fromList(input));
            if (input.length != 1) {
              return result is CompatibilityChangeCipherSpecError &&
                  result.kind is InvalidBodyLength;
            }
            if (input[0] != 1) {
              return result is CompatibilityChangeCipherSpecError &&
                  result.kind is InvalidBody;
            }
            return result is CompatibilityChangeCipherSpec &&
                result.wireValue == 1;
          },
        ),
      );
    });

    test('decoding is deterministic', () {
      final gen = Gen.list(0, 8, Gen.integer(BigInt.zero, BigInt.from(255)));
      _check(
        'determinism',
        checkProperty<List<BigInt>>(
          BigInt.from(10602),
          PbtOptions(numTests: 300, seed: BigInt.from(10602)),
          (rng) => gen.sample(rng),
          (bytes) {
            final encoded =
                Uint8List.fromList([for (final b in bytes) b.toInt()]);
            final a = _tryDecode(encoded);
            final b = _tryDecode(encoded);
            return a == b;
          },
        ),
      );
    });

    test('encoding_is_atomic', () {
      final gen = Gen.list(0, 4, Gen.integer(BigInt.zero, BigInt.from(255)));
      _check(
        'atomicity',
        checkProperty<List<BigInt>>(
          BigInt.from(10603),
          PbtOptions(numTests: 300, seed: BigInt.from(10603)),
          (rng) => gen.sample(rng),
          (bytes) {
            final message =
                decodeCompatibilityChangeCipherSpec(Uint8List.fromList([1]));
            final output =
                Uint8List.fromList([for (final b in bytes) b.toInt()]);
            final snapshot = output.toList();
            try {
              final used = encodeCompatibilityChangeCipherSpec(message, output);
              return used == 1 && output[0] == 1;
            } on CompatibilityChangeCipherSpecError catch (e) {
              if (e.kind is! OutputTooSmall) {
                return false;
              }
              for (var index = 0; index < output.length; index++) {
                if (output[index] != snapshot[index]) {
                  return false;
                }
              }
              return true;
            }
          },
        ),
      );
    });

    test('renderings_are_fixed_messages', () {
      final gen = Gen.list(0, 8, Gen.integer(BigInt.zero, BigInt.from(255)));
      _check(
        'fixed-text',
        checkProperty<List<BigInt>>(
          BigInt.from(10604),
          PbtOptions(numTests: 300, seed: BigInt.from(10604)),
          (rng) => gen.sample(rng),
          (bytes) {
            final encoded =
                Uint8List.fromList([for (final b in bytes) b.toInt()]);
            final result = _tryDecode(encoded);
            if (result is CompatibilityChangeCipherSpec) {
              return result.toString() == 'CompatibilityChangeCipherSpec';
            }
            if (result is! CompatibilityChangeCipherSpecError) {
              return false;
            }
            return _messages.contains(result.toString());
          },
        ),
      );
    });
  });
}
