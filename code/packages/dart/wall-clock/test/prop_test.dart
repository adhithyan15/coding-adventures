/// Property tests for `coding_adventures_wall_clock`, using
/// the in-lane `pbt` package: arithmetic laws, advancing-clock
/// sequences, ordering consistency, and injection — all with
/// fixed seeds.
library;

import 'package:coding_adventures_pbt/coding_adventures_pbt.dart';
import 'package:coding_adventures_wall_clock/wall_clock.dart';
import 'package:test/test.dart';

void _check(String name, Verdict verdict) {
  if (verdict is Fail) {
    fail('$name falsified: [${verdict.failureId}] ${verdict.message}');
  }
}

void main() {
  group('properties', () {
    test('add_then_duration_round_trips', () {
      final gen = Gen.tuple2(
        Gen.integer(BigInt.from(-1000000), BigInt.from(2000000000)),
        Gen.integer(BigInt.from(-1000000), BigInt.from(1000000)),
      );
      _check(
        'round-trip',
        checkProperty<(BigInt, BigInt)>(
          BigInt.from(7401),
          PbtOptions(numTests: 300, seed: BigInt.from(7401)),
          (rng) => gen.sample(rng),
          (t) {
            final base = t.$1.toDouble();
            final delta = t.$2.toDouble();
            final a = Instant.fromSecs(base);
            final b = a.addSecs(delta);
            // Exact for integral values in float range.
            return b.secondsSinceEpoch == base + delta &&
                b.durationSince(a) == delta &&
                a.durationSince(b) == -delta;
          },
        ),
      );
    });

    test('advancing_clock_emits_arithmetic_progression', () {
      final gen = Gen.tuple2(
        Gen.integer(BigInt.from(-1000), BigInt.from(1000)),
        Gen.integer(BigInt.from(-100), BigInt.from(100)),
      );
      _check(
        'progression',
        checkProperty<(BigInt, BigInt)>(
          BigInt.from(7402),
          PbtOptions(numTests: 200, seed: BigInt.from(7402)),
          (rng) => gen.sample(rng),
          (t) {
            final start = t.$1.toDouble();
            final step = t.$2.toDouble();
            final clock = AdvancingClock(Instant.fromSecs(start), step);
            var expected = start;
            for (var i = 0; i < 10; i++) {
              if (clock.now().secondsSinceEpoch != expected) {
                return false;
              }
              expected += step;
            }
            return true;
          },
        ),
      );
    });

    test('ordering_agrees_with_subtraction', () {
      final gen = Gen.tuple2(
        Gen.integer(BigInt.from(-1000000), BigInt.from(1000000)),
        Gen.integer(BigInt.from(-1000000), BigInt.from(1000000)),
      );
      _check(
        'order',
        checkProperty<(BigInt, BigInt)>(
          BigInt.from(7403),
          PbtOptions(numTests: 300, seed: BigInt.from(7403)),
          (rng) => gen.sample(rng),
          (t) {
            final a = Instant.fromSecs(t.$1.toDouble());
            final b = Instant.fromSecs(t.$2.toDouble());
            final cmp = a.compareTo(b);
            final diff = a.durationSince(b);
            return (cmp < 0) == (diff < 0) &&
                (cmp == 0) == (diff == 0) &&
                (cmp > 0) == (diff > 0);
          },
        ),
      );
    });

    test('fixed_clock_is_constant_under_injection', () {
      final gen = Gen.integer(BigInt.from(-1000000), BigInt.from(2000000000));
      _check(
        'injection',
        checkProperty<BigInt>(
          BigInt.from(7404),
          PbtOptions(numTests: 300, seed: BigInt.from(7404)),
          (rng) => gen.sample(rng),
          (k) {
            double nowSecs(Clock clock) => clock.now().secondsSinceEpoch;
            final clock = FixedClock(Instant.fromSecs(k.toDouble()));
            for (var i = 0; i < 5; i++) {
              if (nowSecs(clock) != k.toDouble()) {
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
