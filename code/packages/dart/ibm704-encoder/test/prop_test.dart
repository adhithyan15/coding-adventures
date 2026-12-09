/// Property tests for `coding_adventures_ibm704_encoder`,
/// using the in-lane `pbt` package: field round-trips, pack
/// round-trips, prefix validation, and determinism — all with
/// fixed seeds.
library;

import 'dart:typed_data';

import 'package:coding_adventures_ibm704_encoder/ibm704_encoder.dart';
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
        Gen.integer(BigInt.zero, BigInt.from(0xFFFF)),
        Gen.integer(BigInt.zero, BigInt.from(0xFFFF)),
      );
      _check(
        'round-trip',
        checkProperty<(BigInt, BigInt)>(
          BigInt.from(8101),
          PbtOptions(numTests: 300, seed: BigInt.from(8101)),
          (rng) => gen.sample(rng),
          (t) {
            final a = t.$1.toInt();
            final b = t.$2.toInt();
            final word = encodeTypeB(a & 1 == 1, a >> 1, (a >> 10) & 0xFF, b);
            if ((word >> opcodeShift) & opcodeMask != ((a >> 1) & opcodeMask)) {
              return false;
            }
            if ((word >> tagShift) & tagMask !=
                (((a >> 10) & 0xFF) & tagMask)) {
              return false;
            }
            if (word & addrMask != b & addrMask) {
              return false;
            }
            return (word >> 35) & 1 == (a & 1 == 1 ? 1 : 0);
          },
        ),
      );
    });

    test('pack_unpack_round_trips', () {
      final gen = Gen.integer(BigInt.zero, BigInt.from(0xFFFFFFFFF));
      _check(
        'pack-round-trip',
        checkProperty<BigInt>(
          BigInt.from(8102),
          PbtOptions(numTests: 300, seed: BigInt.from(8102)),
          (rng) => gen.sample(rng),
          (k) {
            final word = k.toInt();
            final packed = packWord(word);
            if (packed.length != 5 || packed[0] & 0xF0 != 0) {
              return false;
            }
            return unpackWord(Uint8List.fromList(packed)) == word;
          },
        ),
      );
    });

    test('prefix_rule_matches_reference', () {
      final gen = Gen.integer(BigInt.zero, BigInt.from(255));
      _check(
        'prefix-rule',
        checkProperty<BigInt>(
          BigInt.from(8103),
          PbtOptions(numTests: 300, seed: BigInt.from(8103)),
          (rng) => gen.sample(rng),
          (k) {
            final prefix = k.toInt();
            final valid = prefix <= 7 && prefix & 0x3 != 0;
            try {
              final word = encodeTypeA(prefix, 0x123, 0, 0x456);
              if (!valid) {
                return false;
              }
              return (word >> 33) & 0x7 == prefix;
            } on InvalidTypeAPrefix {
              return !valid;
            }
          },
        ),
      );
    });

    test('encoding_is_deterministic', () {
      final gen = Gen.tuple2(
        Gen.integer(BigInt.from(-500), BigInt.from(70000)),
        Gen.integer(BigInt.from(-500), BigInt.from(70000)),
      );
      _check(
        'determinism',
        checkProperty<(BigInt, BigInt)>(
          BigInt.from(8104),
          PbtOptions(numTests: 300, seed: BigInt.from(8104)),
          (rng) => gen.sample(rng),
          (t) {
            final a = t.$1.toInt();
            final b = t.$2.toInt();
            if (encodeTypeB(true, a, b, a) != encodeTypeB(true, a, b, a)) {
              return false;
            }
            final p1 = packWord(a);
            final p2 = packWord(a);
            for (var i = 0; i < 5; i++) {
              if (p1[i] != p2[i]) {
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
