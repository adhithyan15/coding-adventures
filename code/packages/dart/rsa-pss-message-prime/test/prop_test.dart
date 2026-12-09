/// Property tests for `coding_adventures_rsa_pss_message_prime`,
/// using the in-lane `pbt` package: profile round-trips,
/// determinism, the construction model, and fixed renderings —
/// all with fixed seeds.
library;

import 'dart:typed_data';

import 'package:coding_adventures_pbt/coding_adventures_pbt.dart';
import 'package:coding_adventures_rsa_pss_message_prime/rsa_pss_message_prime.dart';
import 'package:test/test.dart';

void _check(String name, Verdict verdict) {
  if (verdict is Fail) {
    fail('$name falsified: [${verdict.failureId}] ${verdict.message}');
  }
}

Object _tryEncode(Uint8List hash, Uint8List salt, Uint8List output,
    RsaPssMessagePrimePolicy policy) {
  try {
    return encodeRsaPssMessagePrime(hash, salt, output, policy);
  } on RsaPssMessagePrimeError catch (e) {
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
  'RSA-PSS M-prime policy error ZeroMessageHashLength',
  'RSA-PSS M-prime policy error ZeroMaximumMessagePrimeBytes',
  'RSA-PSS M-prime policy error LengthOverflow',
  'RSA-PSS M-prime policy error MaximumMessagePrimeTooSmall',
  'RSA-PSS M-prime error MessageHashLengthMismatch',
  'RSA-PSS M-prime error SaltLengthMismatch',
  'RSA-PSS M-prime error OutputLengthMismatch',
];

void main() {
  group('properties', () {
    test('profiles_round_trip', () {
      final hashGen =
          Gen.list(1, 48, Gen.integer(BigInt.zero, BigInt.from(255)));
      final saltGen =
          Gen.list(0, 32, Gen.integer(BigInt.zero, BigInt.from(255)));
      final gen = Gen.tuple2(hashGen, saltGen);
      _check(
        'profile-map',
        checkProperty<(List<BigInt>, List<BigInt>)>(
          BigInt.from(10801),
          PbtOptions(numTests: 300, seed: BigInt.from(10801)),
          (rng) => gen.sample(rng),
          (pair) {
            final hash = [for (final b in pair.$1) b.toInt()];
            final salt = [for (final b in pair.$2) b.toInt()];
            final total = 8 + hash.length + salt.length;
            final policy =
                RsaPssMessagePrimePolicy(hash.length, salt.length, total);
            if (policy.messagePrimeLength != total) {
              return false;
            }
            final output = Uint8List(total);
            final result = _tryEncode(Uint8List.fromList(hash),
                Uint8List.fromList(salt), output, policy);
            if (result is! EncodedRsaPssMessagePrime) {
              return false;
            }
            return _bytesEqual(result.bytes, [
              ...List<int>.filled(8, 0),
              ...hash,
              ...salt,
            ]);
          },
        ),
      );
    });

    test('construction is deterministic', () {
      final hashGen =
          Gen.list(0, 48, Gen.integer(BigInt.zero, BigInt.from(255)));
      final saltGen =
          Gen.list(0, 32, Gen.integer(BigInt.zero, BigInt.from(255)));
      final gen = Gen.tuple2(hashGen, saltGen);
      _check(
        'determinism',
        checkProperty<(List<BigInt>, List<BigInt>)>(
          BigInt.from(10802),
          PbtOptions(numTests: 300, seed: BigInt.from(10802)),
          (rng) => gen.sample(rng),
          (pair) {
            final hash = [for (final b in pair.$1) b.toInt()];
            final salt = [for (final b in pair.$2) b.toInt()];
            final policy = RsaPssMessagePrimePolicy(32, 16, 56);
            final output = Uint8List(56);
            final a = _tryEncode(Uint8List.fromList(hash),
                Uint8List.fromList(salt), Uint8List.fromList(output), policy);
            final b = _tryEncode(Uint8List.fromList(hash),
                Uint8List.fromList(salt), Uint8List.fromList(output), policy);
            if (a is EncodedRsaPssMessagePrime &&
                b is EncodedRsaPssMessagePrime) {
              return _bytesEqual(a.bytes, b.bytes.toList());
            }
            return a == b;
          },
        ),
      );
    });

    test('construction_matches_the_model', () {
      final hashGen =
          Gen.list(0, 48, Gen.integer(BigInt.zero, BigInt.from(255)));
      final saltGen =
          Gen.list(0, 32, Gen.integer(BigInt.zero, BigInt.from(255)));
      final outGen =
          Gen.list(0, 96, Gen.integer(BigInt.zero, BigInt.from(255)));
      final gen = Gen.tuple3(hashGen, saltGen, outGen);
      _check(
        'encode-model',
        checkProperty<(List<BigInt>, List<BigInt>, List<BigInt>)>(
          BigInt.from(10803),
          PbtOptions(numTests: 500, seed: BigInt.from(10803)),
          (rng) => gen.sample(rng),
          (triple) {
            final hash = [for (final b in triple.$1) b.toInt()];
            final salt = [for (final b in triple.$2) b.toInt()];
            final outLen = triple.$3.length;
            final policy = RsaPssMessagePrimePolicy(32, 16, 56);
            final output = Uint8List(outLen);
            final result = _tryEncode(Uint8List.fromList(hash),
                Uint8List.fromList(salt), output, policy);
            if (hash.length != 32) {
              return result is RsaPssMessagePrimeError &&
                  result.kind is MessageHashLengthMismatch;
            }
            if (salt.length != 16) {
              return result is RsaPssMessagePrimeError &&
                  result.kind is SaltLengthMismatch;
            }
            if (outLen != 56) {
              return result is RsaPssMessagePrimeError &&
                  result.kind is OutputLengthMismatch;
            }
            if (result is! EncodedRsaPssMessagePrime) {
              return false;
            }
            return _bytesEqual(result.bytes, [
              ...List<int>.filled(8, 0),
              ...hash,
              ...salt,
            ]);
          },
        ),
      );
    });

    test('renderings_are_fixed_messages', () {
      final hashGen =
          Gen.list(0, 48, Gen.integer(BigInt.zero, BigInt.from(255)));
      final saltGen =
          Gen.list(0, 32, Gen.integer(BigInt.zero, BigInt.from(255)));
      final gen = Gen.tuple2(hashGen, saltGen);
      _check(
        'fixed-text',
        checkProperty<(List<BigInt>, List<BigInt>)>(
          BigInt.from(10804),
          PbtOptions(numTests: 300, seed: BigInt.from(10804)),
          (rng) => gen.sample(rng),
          (pair) {
            final hash =
                Uint8List.fromList([for (final b in pair.$1) b.toInt()]);
            final salt =
                Uint8List.fromList([for (final b in pair.$2) b.toInt()]);
            final policy = RsaPssMessagePrimePolicy(32, 16, 56);
            final output = Uint8List(56);
            final result = _tryEncode(hash, salt, output, policy);
            if (result is EncodedRsaPssMessagePrime) {
              return result.toString() == 'EncodedRsaPssMessagePrime';
            }
            if (result is! RsaPssMessagePrimeError) {
              return false;
            }
            return _messages.contains(result.toString());
          },
        ),
      );
    });
  });
}
