/// Property tests for the bounded-json lane over the in-lane `pbt`
/// package: round-trips, depth laws, error shapes, and determinism.
/// Fixed seeds.
library;

import 'package:coding_adventures_bounded_json/bounded_json.dart' as bj;
import 'package:coding_adventures_pbt/coding_adventures_pbt.dart';
import 'package:test/test.dart';

void check(String name, Verdict verdict) {
  if (verdict is Fail) {
    fail('$name falsified: [${verdict.failureId}] ${verdict.message}');
  }
}

Gen<bj.JsonValue> valueGen(int depth) => Gen((rng) {
      bj.JsonValue gen(int d) {
        if (d <= 0) {
          switch (rng.bounded(6)) {
            case 0:
              return const bj.BoolValue(true);
            case 1:
              return const bj.BoolValue(false);
            case 2:
              return const bj.NullValue();
            case 3:
              return bj.NumberValue(bj.IntegerNumber(
                  Gen.integer(BigInt.from(-1000000), BigInt.from(1000000))
                      .sample(rng)
                      .toInt()));
            case 4:
              return bj.StringValue('s${rng.bounded(5)}');
            default:
              return bj.NumberValue(
                  bj.FloatNumber(rng.bounded(2000) / 13.0 - 75.0));
          }
        }
        switch (rng.bounded(4)) {
          case 0:
            return gen(0);
          case 1:
            return bj.ArrayValue(
                [for (var i = 0, n = rng.bounded(4); i < n; i++) gen(d - 1)]);
          case 2:
            return bj.ObjectValue([
              for (var i = 0, n = rng.bounded(4); i < n; i++)
                ('k${rng.bounded(3)}', gen(d - 1)),
            ]);
          default:
            return gen(0);
        }
      }

      return gen(depth);
    });

void main() {
  group('properties', () {
    test('parse after serialize is identity', () {
      check(
        'round-trip',
        checkProperty<bj.JsonValue>(
          BigInt.from(1901),
          PbtOptions(numTests: 300, seed: BigInt.from(1901)),
          (rng) => valueGen(4).sample(rng),
          (value) => bj.parse(bj.serialize(value)) == value,
        ),
      );
    });

    test('nesting depth is exact', () {
      check(
        'depth-law',
        checkProperty<BigInt>(
          BigInt.from(1902),
          PbtOptions(numTests: 100, seed: BigInt.from(1902)),
          (rng) => Gen.integer(BigInt.zero, BigInt.from(30)).sample(rng),
          (n) {
            final d = n.toInt();
            final src = '${'[' * d}0${']' * d}';
            // Parses exactly when maxDepth > deepest container (d-1).
            for (final max in [d - 1, d, d + 1]) {
              if (max < 0) continue;
              var ok = true;
              try {
                bj.parseWithDepthLimit(src, max);
              } on bj.JsonError {
                ok = false;
              }
              if (ok != (d == 0 || max >= d)) return false;
            }
            return true;
          },
        ),
      );
    });

    test('error offsets stay in range', () {
      check(
        'offset-law',
        checkProperty<BigInt>(
          BigInt.from(1903),
          PbtOptions(numTests: 300, seed: BigInt.from(1903)),
          (rng) => Gen.integer(BigInt.zero, BigInt.from(1 << 20)).sample(rng),
          (seed) {
            // Deterministic hostile-ish inputs from the seed.
            final rng = SplitMix64(seed);
            const alphabet = [
              '[',
              ']',
              '{',
              '}',
              '"',
              ':',
              ',',
              'a',
              '0',
              ' ',
              '\\'
            ];
            final len = rng.bounded(24);
            final sb = StringBuffer();
            for (var i = 0; i < len; i++) {
              sb.write(alphabet[rng.bounded(alphabet.length)]);
            }
            final input = sb.toString();
            try {
              bj.parse(input);
              return true;
            } on bj.JsonError catch (e) {
              return e.offset >= 0 && e.offset <= input.length;
            }
          },
        ),
      );
    });

    test('error texts never copy input', () {
      check(
        'no-leak',
        checkProperty<BigInt>(
          BigInt.from(1904),
          PbtOptions(numTests: 300, seed: BigInt.from(1904)),
          (rng) => Gen.integer(BigInt.zero, BigInt.from(1 << 20)).sample(rng),
          (seed) {
            final rng = SplitMix64(seed * BigInt.two + BigInt.one);
            const alphabet = [
              '[',
              ']',
              '{',
              '}',
              '"secret"',
              ':',
              ',',
              'x',
              '9',
              'e',
              '-',
              ' ',
              'nullx'
            ];
            final len = rng.bounded(24);
            final sb = StringBuffer();
            for (var i = 0; i < len; i++) {
              sb.write(alphabet[rng.bounded(alphabet.length)]);
            }
            final input = sb.toString();
            try {
              bj.parse(input);
              return true;
            } on bj.JsonError catch (e) {
              // Closed shape: kind label + offset only.
              final text = e.toString();
              if (!RegExp(r'^json parse \w+ at byte \d+$').hasMatch(text)) {
                return false;
              }
              return !text.contains('secret');
            }
          },
        ),
      );
    });

    test('parse and serialize are deterministic', () {
      check(
        'det',
        checkProperty<bj.JsonValue>(
          BigInt.from(1905),
          PbtOptions(numTests: 200, seed: BigInt.from(1905)),
          (rng) => valueGen(4).sample(rng),
          (value) {
            final a = bj.serialize(value);
            final b = bj.serialize(value);
            if (a != b) return false;
            return bj.parse(a) == bj.parse(b);
          },
        ),
      );
    });
  });
}
