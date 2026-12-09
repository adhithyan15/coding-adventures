/// Property tests for `coding_adventures_armv7_encoder`,
/// using the in-lane `pbt` package: field round-trips, masking
/// periodicity, base preservation, and determinism — all with
/// fixed seeds.
library;

import 'package:coding_adventures_armv7_encoder/armv7_encoder.dart';
import 'package:coding_adventures_pbt/coding_adventures_pbt.dart';
import 'package:test/test.dart';

void _check(String name, Verdict verdict) {
  if (verdict is Fail) {
    fail('$name falsified: [${verdict.failureId}] ${verdict.message}');
  }
}

void main() {
  group('properties', () {
    test('fields round-trip', () {
      final gen = Gen.tuple2(
        Gen.integer(BigInt.zero, BigInt.from(255)),
        Gen.integer(BigInt.zero, BigInt.from(255)),
      );
      _check(
        'round-trip',
        checkProperty<(BigInt, BigInt)>(
          BigInt.from(6301),
          PbtOptions(numTests: 300, seed: BigInt.from(6301)),
          (rng) => gen.sample(rng),
          (t) {
            final a = t.$1.toInt();
            final b = t.$2.toInt();
            final imm = encodeMovImm(a, b);
            if ((imm >> 12) & 0xF != a & 0xF) {
              return false;
            }
            if (imm & 0xFF != b & 0xFF) {
              return false;
            }
            final reg = encodeMovReg(a, b);
            return (reg >> 12) & 0xF == a & 0xF && reg & 0xF == b & 0xF;
          },
        ),
      );
    });

    test('masking is periodic mod 16 and 256', () {
      final gen = Gen.tuple2(
        Gen.integer(BigInt.zero, BigInt.from(2000)),
        Gen.integer(BigInt.zero, BigInt.from(2000)),
      );
      _check(
        'periodic',
        checkProperty<(BigInt, BigInt)>(
          BigInt.from(6302),
          PbtOptions(numTests: 300, seed: BigInt.from(6302)),
          (rng) => gen.sample(rng),
          (t) {
            final a = t.$1.toInt();
            final b = t.$2.toInt();
            return encodeMovImm(a + 16, b + 256) == encodeMovImm(a, b) &&
                encodeMovReg(a + 16, b + 16) == encodeMovReg(a, b);
          },
        ),
      );
    });

    test('bases preserved outside the fields', () {
      final gen = Gen.tuple2(
        Gen.integer(BigInt.zero, BigInt.from(255)),
        Gen.integer(BigInt.zero, BigInt.from(255)),
      );
      _check(
        'base-bits',
        checkProperty<(BigInt, BigInt)>(
          BigInt.from(6303),
          PbtOptions(numTests: 300, seed: BigInt.from(6303)),
          (rng) => gen.sample(rng),
          (t) {
            final a = t.$1.toInt();
            final b = t.$2.toInt();
            // Rd occupies bits 12..16, imm8 bits 0..8, Rm bits 0..4.
            if (encodeMovImm(a, b) & 0xFFFF0F00 != movImmR0Base & 0xFFFF0F00) {
              return false;
            }
            return encodeMovReg(a, b) & 0xFFFF0FF0 == movRegBase & 0xFFFF0FF0;
          },
        ),
      );
    });

    test('encoding is deterministic', () {
      final gen = Gen.tuple2(
        Gen.integer(BigInt.from(-500), BigInt.from(500)),
        Gen.integer(BigInt.from(-500), BigInt.from(500)),
      );
      _check(
        'determinism',
        checkProperty<(BigInt, BigInt)>(
          BigInt.from(6304),
          PbtOptions(numTests: 300, seed: BigInt.from(6304)),
          (rng) => gen.sample(rng),
          (t) {
            final a = t.$1.toInt();
            final b = t.$2.toInt();
            return encodeMovImm(a, b) == encodeMovImm(a, b) &&
                encodeMovReg(a, b) == encodeMovReg(a, b);
          },
        ),
      );
    });
  });
}
