/// Property tests for `coding_adventures_rsa_pss_hash_match`,
/// using the in-lane `pbt` package: match acceptance, mismatch
/// detection, check ordering, and determinism — all with fixed
/// seeds.
library;

import 'dart:typed_data';

import 'package:coding_adventures_pbt/coding_adventures_pbt.dart';
import 'package:coding_adventures_rsa_pss_hash_match/rsa_pss_hash_match.dart';
import 'package:test/test.dart';

void _check(String name, Verdict verdict) {
  if (verdict is Fail) {
    fail('$name falsified: [${verdict.failureId}] ${verdict.message}');
  }
}

void main() {
  group('properties', () {
    test('identical_hashes_validate', () {
      final gen = Gen.tuple2(
        Gen.integer(BigInt.from(1), BigInt.from(96)),
        Gen.list(1, 96, Gen.integer(BigInt.zero, BigInt.from(255))),
      );
      _check(
        'acceptance',
        checkProperty<(BigInt, List<BigInt>)>(
          BigInt.from(7501),
          PbtOptions(numTests: 300, seed: BigInt.from(7501)),
          (rng) => gen.sample(rng),
          (t) {
            var bytes = [for (final b in t.$2) b.toInt()];
            final length = t.$1.toInt();
            if (bytes.length > length) {
              bytes = bytes.sublist(0, length);
            }
            while (bytes.length < length) {
              bytes.add(0);
            }
            final hash = Uint8List.fromList(bytes);
            final policy = RsaPssHashMatchPolicy(length, 128);
            try {
              final matched = validateRsaPssHashMatch(hash, hash, policy);
              return matched.hashLength == length;
            } on RsaPssHashMatchError {
              return false;
            }
          },
        ),
      );
    });

    test('any_differing_byte_mismatches', () {
      final gen = Gen.tuple2(
        Gen.integer(BigInt.from(1), BigInt.from(64)),
        Gen.list(1, 64, Gen.integer(BigInt.zero, BigInt.from(255))),
      );
      _check(
        'mismatch',
        checkProperty<(BigInt, List<BigInt>)>(
          BigInt.from(7502),
          PbtOptions(numTests: 300, seed: BigInt.from(7502)),
          (rng) => gen.sample(rng),
          (t) {
            var bytes = [for (final b in t.$2) b.toInt()];
            final length = t.$1.toInt();
            if (bytes.length > length) {
              bytes = bytes.sublist(0, length);
            }
            while (bytes.length < length) {
              bytes.add(0);
            }
            final computed = Uint8List.fromList(bytes);
            final encoded = Uint8List.fromList(bytes);
            // Flip one deterministic bit.
            encoded[length - 1] ^= 0x01;
            final policy = RsaPssHashMatchPolicy(length, 128);
            try {
              validateRsaPssHashMatch(computed, encoded, policy);
            } on RsaPssHashMatchError catch (e) {
              return e.kind is HashMismatch;
            }
            return false;
          },
        ),
      );
    });

    test('computed_length_checked_first', () {
      final gen = Gen.tuple2(
        Gen.integer(BigInt.from(1), BigInt.from(64)),
        Gen.tuple2(Gen.integer(BigInt.zero, BigInt.from(96)),
            Gen.integer(BigInt.zero, BigInt.from(96))),
      );
      _check(
        'order',
        checkProperty<(BigInt, (BigInt, BigInt))>(
          BigInt.from(7503),
          PbtOptions(numTests: 300, seed: BigInt.from(7503)),
          (rng) => gen.sample(rng),
          (t) {
            final length = t.$1.toInt();
            final clen = t.$2.$1.toInt();
            final elen = t.$2.$2.toInt();
            final policy = RsaPssHashMatchPolicy(length, 128);
            try {
              validateRsaPssHashMatch(Uint8List(clen), Uint8List(elen), policy);
            } on RsaPssHashMatchError catch (e) {
              if (clen != length) {
                return e.kind is ComputedHashLengthMismatch;
              }
              if (elen != length) {
                return e.kind is EncodedHashLengthMismatch;
              }
              return e.kind is HashMismatch;
            }
            return clen == length && elen == length;
          },
        ),
      );
    });

    test('validation_is_deterministic', () {
      final gen = Gen.tuple2(
        Gen.integer(BigInt.from(1), BigInt.from(64)),
        Gen.tuple2(Gen.list(0, 80, Gen.integer(BigInt.zero, BigInt.from(255))),
            Gen.list(0, 80, Gen.integer(BigInt.zero, BigInt.from(255)))),
      );
      _check(
        'determinism',
        checkProperty<(BigInt, (List<BigInt>, List<BigInt>))>(
          BigInt.from(7504),
          PbtOptions(numTests: 300, seed: BigInt.from(7504)),
          (rng) => gen.sample(rng),
          (t) {
            final length = t.$1.toInt();
            final computed =
                Uint8List.fromList([for (final b in t.$2.$1) b.toInt()]);
            final encoded =
                Uint8List.fromList([for (final b in t.$2.$2) b.toInt()]);
            String run() {
              try {
                final matched = validateRsaPssHashMatch(
                    computed, encoded, RsaPssHashMatchPolicy(length, 128));
                return 'OK ${matched.hashLength}';
              } on RsaPssHashMatchError catch (e) {
                return 'ERR $e';
              }
            }

            return run() == run();
          },
        ),
      );
    });
  });
}
