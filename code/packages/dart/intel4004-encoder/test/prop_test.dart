/// Property tests for `coding_adventures_intel4004_encoder`,
/// using the in-lane `pbt` package: field round-trips, masking
/// periodicity, opcode preservation, and determinism — all with
/// fixed seeds.
library;

import 'package:coding_adventures_intel4004_encoder/intel4004_encoder.dart';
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
        Gen.integer(BigInt.zero, BigInt.from(511)),
        Gen.integer(BigInt.zero, BigInt.from(511)),
      );
      _check(
        'round-trip',
        checkProperty<(BigInt, BigInt)>(
          BigInt.from(7301),
          PbtOptions(numTests: 300, seed: BigInt.from(7301)),
          (rng) => gen.sample(rng),
          (t) {
            final a = t.$1.toInt();
            final b = t.$2.toInt();
            if (encodeLdm(a) & 0xF != a & 0xF) {
              return false;
            }
            if (encodeLd(a) & 0xF != a & 0xF || encodeXch(a) & 0xF != a & 0xF) {
              return false;
            }
            if (encodeWrStatus(a) & 0x3 != a & 0x3 ||
                encodeRdStatus(a) & 0x3 != a & 0x3) {
              return false;
            }
            final jun = encodeJun(a);
            if ((((jun[0] & 0xF) << 8) | jun[1]) != a & 0xFFF) {
              return false;
            }
            final fim = encodeFim(a, b);
            return (fim[0] & 0xE) >> 1 == a & 0x7 &&
                fim[1] == b & 0xFF &&
                encodeSrc(a) == (fimOpcode | ((a & 0x7) << 1) | 1);
          },
        ),
      );
    });

    test('masking is periodic', () {
      final gen = Gen.tuple2(
        Gen.integer(BigInt.zero, BigInt.from(3000)),
        Gen.integer(BigInt.zero, BigInt.from(3000)),
      );
      _check(
        'periodic',
        checkProperty<(BigInt, BigInt)>(
          BigInt.from(7302),
          PbtOptions(numTests: 300, seed: BigInt.from(7302)),
          (rng) => gen.sample(rng),
          (t) {
            final a = t.$1.toInt();
            final b = t.$2.toInt();
            if (encodeLdm(a + 16) != encodeLdm(a) ||
                encodeLd(a + 16) != encodeLd(a) ||
                encodeXch(a + 16) != encodeXch(a)) {
              return false;
            }
            if (encodeWrStatus(a + 4) != encodeWrStatus(a) ||
                encodeRdStatus(a + 4) != encodeRdStatus(a)) {
              return false;
            }
            final j1 = encodeJun(a + 0x1000);
            final j2 = encodeJun(a);
            if (j1[0] != j2[0] || j1[1] != j2[1]) {
              return false;
            }
            final f1 = encodeFim(a + 8, b + 256);
            final f2 = encodeFim(a, b);
            return f1[0] == f2[0] &&
                f1[1] == f2[1] &&
                encodeSrc(a + 8) == encodeSrc(a);
          },
        ),
      );
    });

    test('opcode nibbles preserved', () {
      final gen = Gen.integer(BigInt.zero, BigInt.from(511));
      _check(
        'opcode-bits',
        checkProperty<BigInt>(
          BigInt.from(7303),
          PbtOptions(numTests: 300, seed: BigInt.from(7303)),
          (rng) => gen.sample(rng),
          (k) {
            final a = k.toInt();
            return encodeLdm(a) & 0xF0 == 0xD0 &&
                encodeLd(a) & 0xF0 == 0xA0 &&
                encodeXch(a) & 0xF0 == 0xB0 &&
                encodeJun(a)[0] & 0xF0 == 0x40 &&
                encodeFim(a, a)[0] & 0xF0 == 0x20 &&
                encodeSrc(a) & 0xF0 == 0x20 &&
                encodeWrStatus(a) & 0xFC == 0xE4 &&
                encodeRdStatus(a) & 0xFC == 0xEC;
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
          BigInt.from(7304),
          PbtOptions(numTests: 300, seed: BigInt.from(7304)),
          (rng) => gen.sample(rng),
          (t) {
            final a = t.$1.toInt();
            final b = t.$2.toInt();
            final j1 = encodeJun(a);
            final j2 = encodeJun(a);
            final f1 = encodeFim(a, b);
            final f2 = encodeFim(a, b);
            return encodeLdm(a) == encodeLdm(a) &&
                encodeLd(a) == encodeLd(a) &&
                encodeXch(a) == encodeXch(a) &&
                encodeSrc(a) == encodeSrc(a) &&
                encodeWrStatus(a) == encodeWrStatus(a) &&
                encodeRdStatus(a) == encodeRdStatus(a) &&
                j1[0] == j2[0] &&
                j1[1] == j2[1] &&
                f1[0] == f2[0] &&
                f1[1] == f2[1];
          },
        ),
      );
    });
  });
}
