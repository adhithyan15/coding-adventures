/// Property tests for the bignum-core lane over the in-lane `pbt`
/// package: every rung differentially checked against an independent oracle
/// ([BigInt] arithmetic, exact fraction math, hardware `double`) on seeded
/// wide inputs. Fixed seeds, so each property reproduces exactly.
library;

import 'package:coding_adventures_bignum_core/bignum_core.dart';
import 'package:coding_adventures_pbt/coding_adventures_pbt.dart';
import 'package:test/test.dart';

import 'test_support.dart';

void check(String name, Verdict verdict) {
  if (verdict is Fail) {
    fail('$name falsified: [${verdict.failureId}] ${verdict.message}');
  }
}

final BigInt _b200 = BigInt.one << 200;

/// A wide signed integer generator (well past 128 bits).
Gen<BigInt> wideInt() => Gen.integer(-_b200, _b200);

/// A small non-negative shift amount.
Gen<int> shiftAmt() =>
    Gen.integer(BigInt.zero, BigInt.from(400)).map((i) => i.toInt());

void main() {
  group('properties', () {
    test('add sub mul match BigInt', () {
      check(
        'int-arith',
        checkProperty<(BigInt, BigInt)>(
          BigInt.from(101),
          PbtOptions(numTests: 500, seed: BigInt.from(101)),
          (rng) => Gen.tuple2(wideInt(), wideInt()).sample(rng),
          (ab) {
            final a = BigInteger.fromBigInt(ab.$1);
            final b = BigInteger.fromBigInt(ab.$2);
            return a.add(b) == BigInteger.fromBigInt(ab.$1 + ab.$2) &&
                a.sub(b) == BigInteger.fromBigInt(ab.$1 - ab.$2) &&
                a.mul(b) == BigInteger.fromBigInt(ab.$1 * ab.$2);
          },
        ),
      );
    });

    test('divRem matches truncating BigInt oracle', () {
      check(
        'int-divrem',
        checkProperty<(BigInt, BigInt)>(
          BigInt.from(102),
          PbtOptions(numTests: 500, seed: BigInt.from(102)),
          (rng) => Gen.tuple2(wideInt(), wideInt()).sample(rng),
          (ab) {
            if (ab.$2 == BigInt.zero) return true;
            final (q, r) = BigInteger.fromBigInt(ab.$1)
                .divRem(BigInteger.fromBigInt(ab.$2));
            final (eq, er) = truncDivRem(ab.$1, ab.$2);
            if (q != BigInteger.fromBigInt(eq) ||
                r != BigInteger.fromBigInt(er)) {
              return false;
            }
            // Identity + bound, independent of the oracle's own division.
            return q.mul(BigInteger.fromBigInt(ab.$2)).add(r) ==
                    BigInteger.fromBigInt(ab.$1) &&
                r.abs().compareTo(BigInteger.fromBigInt(ab.$2).abs()) < 0;
          },
        ),
      );
    });

    test('pow and gcd match BigInt', () {
      check(
        'int-pow-gcd',
        checkProperty<(BigInt, BigInt)>(
          BigInt.from(103),
          PbtOptions(numTests: 300, seed: BigInt.from(103)),
          (rng) => Gen.tuple2(Gen.integer(BigInt.zero, BigInt.from(1000000)),
                  Gen.integer(BigInt.zero, BigInt.from(1000000)))
              .sample(rng),
          (ab) {
            final exp = (ab.$2 % BigInt.from(64)).toInt();
            if (BigInteger.fromBigInt(ab.$1).pow(exp) !=
                BigInteger.fromBigInt(ab.$1.pow(exp))) {
              return false;
            }
            return BigInteger.fromBigInt(ab.$1)
                    .gcd(BigInteger.fromBigInt(ab.$2)) ==
                BigInteger.fromBigInt(ab.$1.gcd(ab.$2));
          },
        ),
      );
    });

    test('bitwise ops match BigInt', () {
      check(
        'int-bitwise',
        checkProperty<(BigInt, BigInt, int)>(
          BigInt.from(104),
          PbtOptions(numTests: 500, seed: BigInt.from(104)),
          (rng) => Gen.tuple3(Gen.integer(BigInt.zero, _b200),
                  Gen.integer(BigInt.zero, _b200), shiftAmt())
              .sample(rng),
          (t) {
            final a = BigInteger.fromBigInt(t.$1);
            final b = BigInteger.fromBigInt(t.$2);
            if (a.and(b) != BigInteger.fromBigInt(t.$1 & t.$2)) return false;
            if (a.or(b) != BigInteger.fromBigInt(t.$1 | t.$2)) return false;
            if (a.xor(b) != BigInteger.fromBigInt(t.$1 ^ t.$2)) return false;
            if (a.shl(t.$3) != BigInteger.fromBigInt(t.$1 << t.$3)) {
              return false;
            }
            // BigInt `>>` is arithmetic; non-negative inputs make it exact.
            if (a.shr(t.$3) != BigInteger.fromBigInt(t.$1 >> t.$3)) {
              return false;
            }
            return a.log2() == (t.$1 == BigInt.zero ? 0 : t.$1.bitLength - 1);
          },
        ),
      );
    });

    test('radix roundtrips all bases', () {
      check(
        'int-radix',
        checkProperty<BigInt>(
          BigInt.from(105),
          PbtOptions(numTests: 300, seed: BigInt.from(105)),
          (rng) => wideInt().sample(rng),
          (v) {
            final n = BigInteger.fromBigInt(v);
            for (final radix in [2, 8, 10, 16, 36]) {
              if (BigInteger.parseRadix(n.toStringRadix(radix), radix) != n) {
                return false;
              }
            }
            return true;
          },
        ),
      );
    });

    test('rational ops match exact fraction oracle', () {
      BigInt frac(int i) => BigInt.from(i);
      check(
        'rational-arith',
        checkProperty<(BigInt, BigInt, BigInt, BigInt)>(
          BigInt.from(106),
          PbtOptions(numTests: 300, seed: BigInt.from(106)),
          (rng) => Gen.tuple3(
                  Gen.integer(-frac(1000000), frac(1000000)),
                  Gen.integer(frac(1), frac(1000000)),
                  Gen.integer(-frac(1000000), frac(1000000)))
              .map((t) => (
                    t.$1,
                    t.$2,
                    t.$3,
                    Gen.integer(frac(1), frac(1000000)).sample(rng)
                  ))
              .sample(rng),
          (t) {
            BigRational norm(BigInt n, BigInt d) =>
                BigRational(BigInteger.fromBigInt(n), BigInteger.fromBigInt(d));
            final a = norm(t.$1, t.$2);
            final b = norm(t.$3, t.$4);
            if (a + b != norm(t.$1 * t.$4 + t.$3 * t.$2, t.$2 * t.$4)) {
              return false;
            }
            if (a - b != norm(t.$1 * t.$4 - t.$3 * t.$2, t.$2 * t.$4)) {
              return false;
            }
            if (a * b != norm(t.$1 * t.$3, t.$2 * t.$4)) return false;
            if (t.$3 != BigInt.zero &&
                a / b != norm(t.$1 * t.$4, t.$2 * t.$3)) {
              return false;
            }
            return true;
          },
        ),
      );
    });

    test('decimal ops match scaled BigInt oracle', () {
      check(
        'decimal-arith',
        checkProperty<(BigInt, BigInt, int, int)>(
          BigInt.from(107),
          PbtOptions(numTests: 300, seed: BigInt.from(107)),
          (rng) => Gen.tuple3(
                  Gen.integer(-BigInt.from(1000000), BigInt.from(1000000)),
                  Gen.integer(-BigInt.from(1000000), BigInt.from(1000000)),
                  Gen.integer(BigInt.zero, BigInt.from(6))
                      .map((i) => i.toInt()))
              .map((t) => (
                    t.$1,
                    t.$2,
                    t.$3,
                    Gen.integer(BigInt.zero, BigInt.from(6)).sample(rng).toInt()
                  ))
              .sample(rng),
          (t) {
            BigDecimal dec(BigInt m, int s) =>
                BigDecimal.fromParts(BigInteger.fromBigInt(m), s);
            BigInt tenPow(int n) {
              var r = BigInt.one;
              for (var i = 0; i < n; i++) {
                r *= BigInt.from(10);
              }
              return r;
            }

            final a = dec(t.$1, t.$3);
            final b = dec(t.$2, t.$4);
            final s = t.$3 > t.$4 ? t.$3 : t.$4;
            final aAl = t.$1 * tenPow(s - t.$3);
            final bAl = t.$2 * tenPow(s - t.$4);
            if (a + b != dec(aAl + bAl, s)) return false;
            if (a - b != dec(aAl - bAl, s)) return false;
            if (a * b != dec(t.$1 * t.$2, t.$3 + t.$4)) return false;
            return true;
          },
        ),
      );
    });

    test('double add mul match hardware at 53 bits', () {
      check(
        'double-hardware',
        checkProperty<(double, double)>(
          BigInt.from(108),
          PbtOptions(numTests: 300, seed: BigInt.from(108)),
          (rng) {
            double gen() {
              final m = Gen.integer(BigInt.from(-1000000), BigInt.from(1000000))
                  .sample(rng)
                  .toDouble();
              final e = Gen.integer(BigInt.from(-20), BigInt.from(20))
                  .sample(rng)
                  .toInt();
              return m * _pow10(e);
            }

            return (gen(), gen());
          },
          (ab) {
            bool closeEnough(double got, double want) {
              if (want.isNaN) return false;
              if (want.isInfinite)
                return got.isInfinite && got.sign == want.sign;
              if (!isNormalDouble(want) && want != 0.0) return true;
              return got == want;
            }

            final a = BigDouble.fromDouble(ab.$1);
            final b = BigDouble.fromDouble(ab.$2);
            if (!closeEnough(a.add(b, 53, RoundingMode.halfEven).toDouble(),
                ab.$1 + ab.$2)) {
              return false;
            }
            return closeEnough(
                a.mul(b, 53, RoundingMode.halfEven).toDouble(), ab.$1 * ab.$2);
          },
        ),
      );
    });

    test('parse failures are typed only', () {
      check(
        'parse-fail-closed',
        checkProperty<String>(
          BigInt.from(109),
          PbtOptions(numTests: 500, seed: BigInt.from(109)),
          (rng) {
            const alphabet = '0123456789+-/eE. xqZ';
            final len =
                Gen.integer(BigInt.zero, BigInt.from(12)).sample(rng).toInt();
            final chars = List<int>.generate(len, (_) {
              final i =
                  Gen.integer(BigInt.zero, BigInt.from(alphabet.length - 1))
                      .sample(rng)
                      .toInt();
              return alphabet.codeUnitAt(i);
            });
            return String.fromCharCodes(chars);
          },
          (s) {
            try {
              BigInteger.parse(s);
            } on ParseBigIntError {
              // Expected typed failure.
            }
            try {
              BigRational.parse(s);
            } on ParseRatioError {
              // Expected typed failure.
            }
            try {
              BigDecimal.parse(s);
            } on ParseDecimalError {
              // Expected typed failure.
            }
            // Reaching here means only typed errors escaped (anything else
            // fails the property via property-panic).
            return true;
          },
        ),
      );
    });
  });
}

double _pow10(int e) {
  var r = 1.0;
  if (e >= 0) {
    for (var i = 0; i < e; i++) {
      r *= 10.0;
    }
  } else {
    for (var i = 0; i < -e; i++) {
      r /= 10.0;
    }
  }
  return r;
}
