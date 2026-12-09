/// Property tests for `coding_adventures_vos_pool_contract`
/// over the in-lane `pbt` package: Id Debug round-trips over
/// the full u8 band, validation boundaries, and enum
/// equivalence. Fixed seeds.
library;

import 'package:coding_adventures_pbt/coding_adventures_pbt.dart';
import 'package:coding_adventures_vos_pool_contract/vos_pool_contract.dart';
import 'package:test/test.dart';

void _check(String name, Verdict verdict) {
  if (verdict is Fail) {
    fail('$name falsified: [${verdict.failureId}] ${verdict.message}');
  }
}

BigInt _b(int v) => BigInt.from(v);

void main() {
  group('properties', () {
    test('Id debug spells every u8 value', () {
      _check(
        'id debug',
        checkProperty<BigInt>(
          _b(18601),
          PbtOptions(numTests: 300, seed: _b(18601)),
          (rng) => Gen.integer(_b(0), _b(255)).sample(rng),
          (i) => Alloc.id(i.toInt()).toString() == 'Id(${i.toInt()})',
        ),
      );
    });

    test('validation accepts exactly 0..255', () {
      _check(
        'validation band',
        checkProperty<BigInt>(
          _b(18602),
          PbtOptions(numTests: 300, seed: _b(18602)),
          (rng) => Gen.integer(_b(-300), _b(600)).sample(rng),
          (i) {
            final v = i.toInt();
            var threw = false;
            try {
              Alloc.id(v);
            } on ArgumentError {
              threw = true;
            }
            return threw == (v < 0 || v > 255);
          },
        ),
      );
    });

    test('Alloc equality matches the value model', () {
      _check(
        'alloc equality',
        checkProperty<(BigInt, BigInt)>(
          _b(18603),
          PbtOptions(numTests: 300, seed: _b(18603)),
          (rng) => Gen.tuple2(
            Gen.integer(_b(-1), _b(256)),
            Gen.integer(_b(-1), _b(256)),
          ).sample(rng),
          (t) {
            final x = t.$1.toInt().clamp(0, 255);
            final y = t.$2.toInt().clamp(0, 255);
            final a = Alloc.id(x);
            final b = Alloc.id(y);
            // hashCode is the id itself: no collisions in-band.
            return (a == b) == (x == y) &&
                (a.hashCode == b.hashCode) == (x == y);
          },
        ),
      );
    });
  });
}
