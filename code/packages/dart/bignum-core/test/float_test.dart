/// Unit tests for [BigDouble], mirroring the reference `float.rs` suite
/// test-for-test (23 tests) — including the headline f64 bit-for-bit
/// differential.
library;

import 'dart:math' as math;

import 'package:coding_adventures_bignum_core/bignum_core.dart';
import 'package:test/test.dart';

import 'test_support.dart';

BigDouble bd(double x) => BigDouble.fromDouble(x);

BigDouble parts(int mant, int exp, int prec) => BigDouble.fromParts(
    BigInteger.fromInt(mant), exp, prec, RoundingMode.halfEven);

/// A random normal f64 in a moderate magnitude range, exactly like the
/// reference `normal_f64`.
double normalF64(LcgRaw rng) {
  final sign = rng.next() & BigInt.one;
  final v = rng.next() % BigInt.from(121);
  var exp = (BigInt.from(1023) + (v - BigInt.from(60))) & BigInt.from(0x7ff);
  if (exp < BigInt.one) exp = BigInt.one;
  if (exp > BigInt.from(2046)) exp = BigInt.from(2046);
  final frac = rng.next() & BigInt.parse('fffffffffffff', radix: 16);
  return bitsToDouble((sign << 63) | (exp << 52) | frac);
}

void main() {
  group('f64 round trip', () {
    test('f64 round trips exactly', () {
      for (final x in [
        0.0,
        1.0,
        -1.0,
        0.5,
        0.1,
        0.2,
        3.625,
        -2.5,
        1e300,
        1e-300,
        12345.678
      ]) {
        expect(BigDouble.fromDouble(x).toDouble(), equals(x),
            reason: 'round-trip $x');
      }
    });
  });

  group('hardware differential', () {
    test('matches f64 hardware bit for bit', () {
      final rng = rawSeed('00c0ffee12345678');
      var nAdd = 0, nMul = 0, nDiv = 0, nSqrt = 0;
      for (var i = 0; i < 40000; i++) {
        final a = normalF64(rng);
        final b = normalF64(rng);
        final s = a + b;
        if (isNormalDouble(s)) {
          expect(
              bd(a).add(bd(b), 53, RoundingMode.halfEven).toDouble(), equals(s),
              reason: 'add $a + $b');
          nAdd += 1;
        }
        final d = a - b;
        if (isNormalDouble(d)) {
          expect(
              bd(a).sub(bd(b), 53, RoundingMode.halfEven).toDouble(), equals(d),
              reason: 'sub $a - $b');
        }
        final p = a * b;
        if (isNormalDouble(p)) {
          expect(
              bd(a).mul(bd(b), 53, RoundingMode.halfEven).toDouble(), equals(p),
              reason: 'mul $a * $b');
          nMul += 1;
        }
        if (b != 0.0) {
          final q = a / b;
          if (isNormalDouble(q)) {
            expect(bd(a).div(bd(b), 53, RoundingMode.halfEven).toDouble(),
                equals(q),
                reason: 'div $a / $b');
            nDiv += 1;
          }
        }
        final r = a.abs();
        final rs = math.sqrt(r);
        if (isNormalDouble(rs)) {
          expect(bd(r).sqrt(53, RoundingMode.halfEven).toDouble(), equals(rs),
              reason: 'sqrt $r');
          nSqrt += 1;
        }
      }
      expect(nAdd > 30000 && nMul > 20000 && nDiv > 20000 && nSqrt > 30000,
          isTrue);
    });
  });

  group('precision beyond f64', () {
    test('sqrt high precision matches python', () {
      final r2 = BigDouble.fromInt(2)
          .sqrt(200, RoundingMode.halfEven)
          .toDecimal()
          .toString();
      expect(r2.startsWith('1.41421356237309504880168872420969807856'), isTrue);
      final r3 = BigDouble.fromInt(3)
          .sqrt(200, RoundingMode.halfEven)
          .toDecimal()
          .toString();
      expect(r3.startsWith('1.73205080756887729352744634150587236694'), isTrue);
      final r10 = BigDouble.fromInt(10)
          .sqrt(200, RoundingMode.halfEven)
          .toDecimal()
          .toString();
      expect(
          r10.startsWith('3.16227766016837933199889354443271853371'), isTrue);
    });

    test('sqrt of perfect squares is exact', () {
      expect(
          BigDouble.fromInt(4)
              .sqrt(53, RoundingMode.halfEven)
              .toDecimal()
              .toString(),
          equals('2'));
      expect(
          BigDouble.fromInt(144)
              .sqrt(53, RoundingMode.halfEven)
              .toDecimal()
              .toString(),
          equals('12'));
      final big = BigDouble.fromBigInteger(
          BigInteger.fromInt(10).pow(30), 120, RoundingMode.halfEven);
      expect(big.sqrt(120, RoundingMode.halfEven).toDecimal().toString(),
          equals('1000000000000000'));
    });
  });

  group('decimal conversion', () {
    test('toDecimal is exact', () {
      expect(bd(0.5).toDecimal().toString(), equals('0.5'));
      expect(bd(0.25).toDecimal().toString(), equals('0.25'));
      expect(bd(3.0).toDecimal().toString(), equals('3'));
      expect(bd(0.1).toDecimal().toString(),
          equals('0.1000000000000000055511151231257827021181583404541015625'));
    });
  });

  group('ordering sign precision', () {
    test('ordering by value ignores precision', () {
      expect(bd(0.1).compareTo(bd(0.2)) < 0, isTrue);
      expect(bd(-1.0).compareTo(bd(0.0)) < 0, isTrue);
      expect(bd(1e100).compareTo(bd(1e-100)) > 0, isTrue);
      final a = BigDouble.fromInt(3);
      final b = a.withPrecision(200, RoundingMode.halfEven);
      expect(a.compareTo(b), equals(0));
      expect(a, equals(b));
      final xs = [bd(3.5), bd(-0.5), bd(0.0), bd(100.0), bd(0.001)]..sort();
      expect(xs.map((x) => x.toDouble()).toList(),
          equals([-0.5, 0.0, 0.001, 3.5, 100.0]));
    });

    test('sign and precision queries', () {
      expect(bd(-2.5).signum(), equals(-1));
      expect(bd(0.0).signum(), equals(0));
      expect(bd(2.5).signum(), equals(1));
      expect(bd(-2.5).abs().toDouble(), equals(2.5));
      expect(bd(2.5).neg().toDouble(), equals(-2.5));
      expect(bd(-1.0).isNegative, isTrue);
      expect(BigDouble.zero(53).isZero, isTrue);
      expect(BigDouble.fromInt(2).sqrt(120, RoundingMode.halfEven).precision,
          equals(120));
      expect(BigDouble.fromInt(1).precision, equals(64));
    });
  });

  group('panics and checked forms', () {
    test('div by zero throws', () {
      expect(
          () => bd(1.0).div(BigDouble.zero(53), 53, RoundingMode.halfEven),
          throwsA(isA<StateError>().having(
              (e) => e.message, 'message', contains('division by zero'))));
    });

    test('checkedDiv handles zero', () {
      expect(bd(1.0).checkedDiv(BigDouble.zero(53), 53, RoundingMode.halfEven),
          isNull);
      expect(bd(1.0).checkedDiv(bd(2.0), 53, RoundingMode.halfEven), isNotNull);
    });

    test('sqrt of negative throws', () {
      expect(
          () => bd(-1.0).sqrt(53, RoundingMode.halfEven),
          throwsA(isA<StateError>().having(
              (e) => e.message, 'message', contains('sqrt of a negative'))));
    });

    test('fromDouble rejects infinity', () {
      expect(
          () => BigDouble.fromDouble(double.infinity),
          throwsA(isA<StateError>()
              .having((e) => e.message, 'message', contains('finite'))));
    });
  });

  group('exponent budgets', () {
    test('toDecimal refuses extreme exponents without oom', () {
      expect(parts(1, 2000000000, 53).toDecimal(), isNull);
      expect(parts(1, -2000000000, 53).toDecimal(), isNull);
      expect(parts(1, 1000, 53).toDecimal(), isNotNull);
      expect(parts(1, -1000, 53).toDecimal(), isNotNull);
    });

    test('toDouble saturates on extreme exponents', () {
      expect(parts(1, 2000000000, 53).toDouble(), equals(double.infinity));
      expect(parts(-1, 2000000000, 53).toDouble(),
          equals(double.negativeInfinity));
      expect(parts(1, -2000000000, 53).toDouble(), equals(0.0));
    });

    test('arithmetic survives large but in range exponents', () {
      final big = parts(3, 1000000000000, 80);
      final small = parts(5, -1000000000000, 80);
      expect(big.mul(big, 80, RoundingMode.halfEven).isPositive, isTrue);
      expect(big.add(small, 80, RoundingMode.halfEven).isPositive, isTrue);
      expect(big.div(small, 80, RoundingMode.halfEven).isPositive, isTrue);
      expect(big.add(small, 80, RoundingMode.halfEven).exponent,
          equals(big.exponent));
    });

    test('fromParts rejects out of range exponent', () {
      expect(
          () => parts(1, 9223372036854775807, 53),
          throwsA(isA<StateError>()
              .having((e) => e.message, 'message', contains('out of range'))));
    });

    test('multiply overflowing the exponent band throws clearly', () {
      final ceil = parts(1, maxExponent, 53);
      expect(
          () => ceil.mul(ceil, 53, RoundingMode.halfEven),
          throwsA(isA<StateError>()
              .having((e) => e.message, 'message', contains('out of range'))));
    });
  });

  group('rounding modes', () {
    test('rounding modes break a binary tie', () {
      final three = BigDouble.fromInt(3);
      expect(
          three.withPrecision(1, RoundingMode.halfUp).toDouble(), equals(4.0));
      expect(three.withPrecision(1, RoundingMode.halfDown).toDouble(),
          equals(2.0));
      expect(three.withPrecision(1, RoundingMode.halfEven).toDouble(),
          equals(4.0));
      expect(three.withPrecision(1, RoundingMode.down).toDouble(), equals(2.0));
      expect(three.withPrecision(1, RoundingMode.up).toDouble(), equals(4.0));
      expect(
          three.withPrecision(1, RoundingMode.floor).toDouble(), equals(2.0));
      expect(
          three.withPrecision(1, RoundingMode.ceiling).toDouble(), equals(4.0));
      expect(
          BigDouble.fromInt(5)
              .withPrecision(1, RoundingMode.halfEven)
              .toDouble(),
          equals(4.0));
      expect(
          BigDouble.fromInt(-3).withPrecision(1, RoundingMode.floor).toDouble(),
          equals(-4.0));
      expect(
          BigDouble.fromInt(-3)
              .withPrecision(1, RoundingMode.ceiling)
              .toDouble(),
          equals(-2.0));
    });
  });

  group('fromRational', () {
    test('of an integer is exact', () {
      final r = BigRational.fromInts(3, 1);
      expect(
          BigDouble.fromRational(r, 64, RoundingMode.halfEven)
              .toDecimal()
              .toString(),
          equals('3'));
    });

    test('of zero is zero', () {
      final r = BigRational.fromInts(0, 5);
      expect(
          BigDouble.fromRational(r, 64, RoundingMode.halfEven).isZero, isTrue);
    });

    test('is negative for a negative rational', () {
      final r = BigRational.fromInts(-3, 4);
      expect(BigDouble.fromRational(r, 64, RoundingMode.halfEven).isNegative,
          isTrue);
    });

    test('matches toDouble at 53 bits', () {
      for (final (n, den) in [
        (1, 3),
        (22, 7),
        (1, 1000000),
        (-5, 8),
        (7, 2),
        (1, 2)
      ]) {
        final r = BigRational.fromInts(n, den);
        final viaFromRational =
            BigDouble.fromRational(r, 53, RoundingMode.halfEven).toDouble();
        expect(viaFromRational, equals(r.toDouble()), reason: '$n/$den');
      }
    });

    test('one third at high precision matches known digits', () {
      final third = BigRational.fromInts(1, 3);
      final rendered = BigDouble.fromRational(third, 200, RoundingMode.halfEven)
          .toDecimal()
          .toString();
      expect(rendered.startsWith('0.3333333333333333333'), isTrue);
    });

    test('handles a numerator far larger than the requested precision', () {
      final bignum = BigInteger.fromInt(2).pow(4000);
      final r = BigRational(bignum, BigInteger.fromInt(3));
      final result = BigDouble.fromRational(r, 64, RoundingMode.halfEven);
      expect(result.isZero, isFalse);
      expect(result.isNegative, isFalse);
    });
  });
}
