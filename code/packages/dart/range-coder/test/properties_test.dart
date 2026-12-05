/// Property tests for the range-coder lane over the in-lane `pbt`
/// package: round-trips, determinism, and exhaustion monotonicity.
/// Fixed seeds.
library;

import 'package:coding_adventures_pbt/coding_adventures_pbt.dart';
import 'package:coding_adventures_range_coder/range_coder.dart';
import 'package:test/test.dart';

void check(String name, Verdict verdict) {
  if (verdict is Fail) {
    fail('$name falsified: [${verdict.failureId}] ${verdict.message}');
  }
}

List<(bool, int)> scriptFrom(SplitMix64 rng, int maxLen) {
  final len = rng.bounded(maxLen + 1);
  return [
    for (var i = 0; i < len; i++) (rng.bounded(2) == 0, rng.bounded(256)),
  ];
}

void main() {
  group('properties', () {
    test('round-trip is exact', () {
      check(
        'round-trip',
        checkProperty<BigInt>(
          BigInt.from(1801),
          PbtOptions(numTests: 300, seed: BigInt.from(1801)),
          (rng) => Gen.integer(BigInt.zero, BigInt.from(1 << 30)).sample(rng),
          (seed) {
            final rng = SplitMix64(seed);
            final script = scriptFrom(rng, 120);
            final enc = BoolEncoder();
            for (final entry in script) {
              enc.writeBit(entry.$1, entry.$2);
            }
            final dec = BoolDecoder(enc.finish());
            for (var i = 0; i < script.length; i++) {
              if (dec.readBit(script[i].$2) != script[i].$1) {
                return false;
              }
            }
            return true;
          },
        ),
      );
    });

    test('encoding is deterministic', () {
      check(
        'encode-det',
        checkProperty<BigInt>(
          BigInt.from(1802),
          PbtOptions(numTests: 200, seed: BigInt.from(1802)),
          (rng) => Gen.integer(BigInt.zero, BigInt.from(1 << 30)).sample(rng),
          (seed) {
            final rng = SplitMix64(seed);
            final script = scriptFrom(rng, 120);
            List<int> run() {
              final enc = BoolEncoder();
              for (final entry in script) {
                enc.writeBit(entry.$1, entry.$2);
              }
              return enc.finish().toList();
            }

            final a = run();
            final b = run();
            if (a.length != b.length) return false;
            for (var i = 0; i < a.length; i++) {
              if (a[i] != b[i]) return false;
            }
            return true;
          },
        ),
      );
    });

    test('write-read bits round-trip', () {
      check(
        'bits-rt',
        checkProperty<BigInt>(
          BigInt.from(1803),
          PbtOptions(numTests: 300, seed: BigInt.from(1803)),
          (rng) => Gen.integer(BigInt.zero, BigInt.from(1 << 30)).sample(rng),
          (seed) {
            final rng = SplitMix64(seed);
            final n = rng.bounded(33);
            final value = (Gen.integer(BigInt.zero, BigInt.from(0xFFFFFFFF))
                    .sample(rng)
                    .toInt()) &
                (n == 0 ? 0 : (1 << n) - 1);
            final enc = BoolEncoder();
            enc.writeBits(value, n);
            final dec = BoolDecoder(enc.finish());
            return dec.readBits(n) == value;
          },
        ),
      );
    });

    test('prefix decodes match', () {
      check(
        'prefix-law',
        checkProperty<BigInt>(
          BigInt.from(1804),
          PbtOptions(numTests: 200, seed: BigInt.from(1804)),
          (rng) => Gen.integer(BigInt.zero, BigInt.from(1 << 30)).sample(rng),
          (seed) {
            final rng = SplitMix64(seed);
            final script = scriptFrom(rng, 60);
            if (script.isEmpty) return true;
            final enc = BoolEncoder();
            for (final entry in script) {
              enc.writeBit(entry.$1, entry.$2);
            }
            final bytes = enc.finish();
            final k = rng.bounded(script.length + 1);
            final dec = BoolDecoder(bytes);
            for (var i = 0; i < k; i++) {
              if (dec.readBit(script[i].$2) != script[i].$1) {
                return false;
              }
            }
            return true;
          },
        ),
      );
    });

    test('exhaustion is monotonic', () {
      check(
        'exhaust-mono',
        checkProperty<BigInt>(
          BigInt.from(1805),
          PbtOptions(numTests: 200, seed: BigInt.from(1805)),
          (rng) => Gen.integer(BigInt.zero, BigInt.from(1 << 30)).sample(rng),
          (seed) {
            final rng = SplitMix64(seed);
            final script = scriptFrom(rng, 60);
            final enc = BoolEncoder();
            for (final entry in script) {
              enc.writeBit(entry.$1, entry.$2);
            }
            final dec = BoolDecoder(enc.finish());
            var sawTrue = false;
            for (var i = 0; i < script.length + 16; i++) {
              dec.readBit(128);
              if (dec.isExhausted()) {
                sawTrue = true;
              } else if (sawTrue) {
                return false; // flipped back: impossible
              }
            }
            return true;
          },
        ),
      );
    });
  });
}
