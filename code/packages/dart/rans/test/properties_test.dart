/// Property tests for the rans lane over the in-lane `pbt` package:
/// round-trips, table laws, and determinism. Fixed seeds.
library;

import 'package:coding_adventures_pbt/coding_adventures_pbt.dart';
import 'package:coding_adventures_rans/rans.dart';
import 'package:test/test.dart';

void check(String name, Verdict verdict) {
  if (verdict is Fail) {
    fail('$name falsified: [${verdict.failureId}] ${verdict.message}');
  }
}

List<int> roundTrip(List<int> counts, List<int> symbols) {
  final table = AnsTable(counts);
  final enc = RansEncoder(table);
  for (final s in symbols.reversed) {
    enc.put(s);
  }
  final dec = RansDecoder(table, enc.finish());
  return [for (var i = 0; i < symbols.length; i++) dec.get()];
}

Gen<List<int>> countsGen() => Gen((rng) {
      final n = 1 + rng.bounded(8);
      return [
        for (var i = 0; i < n; i++) 1 + rng.bounded(40),
      ];
    });

Gen<List<int>> symbolsGen(int n, int len) => Gen((rng) {
      return [for (var i = 0; i < len; i++) rng.bounded(n)];
    });

void main() {
  group('properties', () {
    test('round-trip is exact', () {
      check(
        'round-trip',
        checkProperty<BigInt>(
          BigInt.from(1701),
          PbtOptions(numTests: 300, seed: BigInt.from(1701)),
          (rng) => Gen.integer(BigInt.zero, BigInt.from(1 << 30)).sample(rng),
          (seed) {
            final rng = SplitMix64(seed);
            final counts = countsGen().sample(rng);
            final len = rng.bounded(60);
            final symbols = symbolsGen(counts.length, len).sample(rng);
            final got = roundTrip(counts, symbols);
            if (got.length != symbols.length) return false;
            for (var i = 0; i < symbols.length; i++) {
              if (got[i] != symbols[i]) return false;
            }
            return true;
          },
        ),
      );
    });

    test('table laws hold', () {
      check(
        'table-laws',
        checkProperty<BigInt>(
          BigInt.from(1702),
          PbtOptions(numTests: 300, seed: BigInt.from(1702)),
          (rng) => Gen.integer(BigInt.zero, BigInt.from(1 << 30)).sample(rng),
          (seed) {
            final rng = SplitMix64(seed * BigInt.two + BigInt.one);
            final counts = countsGen().sample(rng);
            final t = AnsTable(counts);
            if (t.m & (t.m - 1) != 0) return false;
            if (t.alphabetSize != counts.length) return false;
            var sum = 0;
            var cum = 0;
            for (var i = 0; i < counts.length; i++) {
              final f = t.freq(i)!;
              if (f < 1) return false;
              if (t.cumfreq(i) != cum) return false;
              sum += f;
              cum += f;
            }
            if (sum != t.m) return false;
            // log2m matches M.
            var m = t.m;
            var log = 0;
            while (m > 1) {
              m ~/= 2;
              log++;
            }
            return log == t.log2m;
          },
        ),
      );
    });

    test('encoding is deterministic', () {
      check(
        'encode-det',
        checkProperty<BigInt>(
          BigInt.from(1703),
          PbtOptions(numTests: 200, seed: BigInt.from(1703)),
          (rng) => Gen.integer(BigInt.zero, BigInt.from(1 << 30)).sample(rng),
          (seed) {
            final rng = SplitMix64(seed);
            final counts = countsGen().sample(rng);
            final symbols =
                symbolsGen(counts.length, rng.bounded(60)).sample(rng);
            List<int> run() {
              final table = AnsTable(counts);
              final enc = RansEncoder(table);
              for (final s in symbols.reversed) {
                enc.put(s);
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
  });
}
