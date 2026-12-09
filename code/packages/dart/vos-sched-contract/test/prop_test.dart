/// Property tests for `coding_adventures_vos_sched_contract`
/// over the in-lane `pbt` package: Run Debug round-trips,
/// validation bands, and payload equality. Fixed seeds.
library;

import 'package:coding_adventures_pbt/coding_adventures_pbt.dart';
import 'package:coding_adventures_vos_sched_contract/vos_sched_contract.dart';
import 'package:test/test.dart';

void _check(String name, Verdict verdict) {
  if (verdict is Fail) {
    fail('$name falsified: [${verdict.failureId}] ${verdict.message}');
  }
}

BigInt _b(int v) => BigInt.from(v);

void main() {
  group('properties', () {
    test('Run debug spells every u8 value', () {
      _check(
        'run debug',
        checkProperty<BigInt>(
          _b(18801),
          PbtOptions(numTests: 300, seed: _b(18801)),
          (rng) => Gen.integer(_b(0), _b(255)).sample(rng),
          (i) => Pick.run(i.toInt()).toString() == 'Run(${i.toInt()})',
        ),
      );
    });

    test('validation accepts exactly 0..255', () {
      _check(
        'validation band',
        checkProperty<BigInt>(
          _b(18802),
          PbtOptions(numTests: 300, seed: _b(18802)),
          (rng) => Gen.integer(_b(-300), _b(600)).sample(rng),
          (i) {
            final v = i.toInt();
            var threw = false;
            try {
              Pick.run(v);
            } on ArgumentError {
              threw = true;
            }
            return threw == (v < 0 || v > 255);
          },
        ),
      );
    });

    test('Pick equality matches the value model', () {
      _check(
        'pick equality',
        checkProperty<(BigInt, BigInt)>(
          _b(18803),
          PbtOptions(numTests: 300, seed: _b(18803)),
          (rng) => Gen.tuple2(
            Gen.integer(_b(0), _b(255)),
            Gen.integer(_b(0), _b(255)),
          ).sample(rng),
          (t) {
            final x = t.$1.toInt();
            final y = t.$2.toInt();
            final a = Pick.run(x);
            final b = Pick.run(y);
            // hashCode is the id itself: no collisions in-band.
            return (a == b) == (x == y) &&
                (a.hashCode == b.hashCode) == (x == y);
          },
        ),
      );
    });
  });
}
