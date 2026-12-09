/// Property tests for `coding_adventures_vos_probe_ready`
/// over the in-lane `pbt` package: insert/pick against plain
/// arithmetic models, and validation bands. Fixed seeds.
library;

import 'package:coding_adventures_pbt/coding_adventures_pbt.dart';
import 'package:coding_adventures_vos_probe_ready/vos_probe_ready.dart';
import 'package:test/test.dart';

void _check(String name, Verdict verdict) {
  if (verdict is Fail) {
    fail('$name falsified: [${verdict.failureId}] ${verdict.message}');
  }
}

BigInt _b(int v) => BigInt.from(v);

void main() {
  group('properties', () {
    test('insert8 matches the bit model', () {
      _check(
        'insert8 model',
        checkProperty<(BigInt, BigInt)>(
          _b(19601),
          PbtOptions(numTests: 500, seed: _b(19601)),
          (rng) => Gen.tuple2(
            Gen.integer(_b(0), _b(255)),
            Gen.integer(_b(0), _b(255)),
          ).sample(rng),
          (t) {
            final mask = t.$1.toInt();
            final id = t.$2.toInt();
            final want = id < 8 ? mask | (1 << id) : mask;
            return insert8(mask, id) == want;
          },
        ),
      );
    });

    test('insert10 matches the bit model without touching high bits', () {
      _check(
        'insert10 model',
        checkProperty<(BigInt, BigInt)>(
          _b(19602),
          PbtOptions(numTests: 500, seed: _b(19602)),
          (rng) => Gen.tuple2(
            Gen.integer(_b(0), _b(0xffff)),
            Gen.integer(_b(0), _b(255)),
          ).sample(rng),
          (t) {
            final mask = t.$1.toInt();
            final id = t.$2.toInt();
            final got = insert10(mask, id);
            if (got & ~0x3ff != mask & ~0x3ff) {
              return false;
            }
            final want = id < 10 ? mask | (1 << id) : mask;
            return got == want;
          },
        ),
      );
    });

    test('pick8 matches the scan model', () {
      _check(
        'pick8 model',
        checkProperty<BigInt>(
          _b(19603),
          PbtOptions(numTests: 300, seed: _b(19603)),
          (rng) => Gen.integer(_b(0), _b(255)).sample(rng),
          (m) {
            final mask = m.toInt();
            var want = 255;
            for (var b = 7; b >= 0; b--) {
              if (mask >> b & 1 == 1) {
                want = b;
                break;
              }
            }
            return pick8(mask) == want;
          },
        ),
      );
    });

    test('validation bands are exact', () {
      _check(
        'validation band',
        checkProperty<BigInt>(
          _b(19604),
          PbtOptions(numTests: 300, seed: _b(19604)),
          (rng) => Gen.integer(_b(-300), _b(70000)).sample(rng),
          (i) {
            final v = i.toInt();
            final bad8 = v < 0 || v > 255;
            final bad16 = v < 0 || v > 0xffff;
            bool throws(Object Function() f) {
              try {
                f();
              } on ArgumentError {
                return true;
              }
              return false;
            }

            return throws(() => insert8(v, 0)) == bad8 &&
                throws(() => insert8(0, v)) == bad8 &&
                throws(() => insert10(v, 0)) == bad16 &&
                throws(() => insert10(0, v)) == bad8 &&
                throws(() => pick8(v)) == bad8;
          },
        ),
      );
    });
  });
}
