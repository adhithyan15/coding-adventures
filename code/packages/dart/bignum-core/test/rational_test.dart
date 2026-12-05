/// Unit tests for [BigRational], mirroring the reference `rational.rs`
/// suite test-for-test (23 tests).
library;

import 'package:coding_adventures_bignum_core/bignum_core.dart';
import 'package:test/test.dart';

import 'test_support.dart';

BigRational r(int n, int d) => BigRational.fromInts(n, d);

BigInt _gcdBigInt(BigInt a, BigInt b) {
  a = a.abs();
  b = b.abs();
  while (b != BigInt.zero) {
    final t = a % b;
    a = b;
    b = t;
  }
  return a;
}

/// Reduces a fraction to canonical form (positive denominator, lowest
/// terms), exactly like the reference `norm_i128`.
(BigInt, BigInt) _normFrac(BigInt n, BigInt d) {
  assert(d != BigInt.zero);
  if (d < BigInt.zero) {
    n = -n;
    d = -d;
  }
  final g = _gcdBigInt(n, d);
  if (g == BigInt.zero) return (BigInt.zero, BigInt.one);
  return (n ~/ g, d ~/ g);
}

void main() {
  group('lossy double export', () {
    test('toDouble is exact for dyadic and integer values', () {
      expect(r(0, 1).toDouble(), equals(0.0));
      expect(r(1, 2).toDouble(), equals(0.5));
      expect(r(-3, 4).toDouble(), equals(-0.75));
      expect(r(10, 1).toDouble(), equals(10.0));
      expect(r(160, 7).toDouble(), equals(160.0 / 7.0));
      expect(r(1, 3).toDouble(), equals(1.0 / 3.0));
      expect(r(2, 3).toDouble(), equals(2.0 / 3.0));
    });

    test('toDouble matches hardware division across random ratios', () {
      final rng = rawSeed('9e3779b97f4a7c15');
      for (var i = 0; i < 5000; i++) {
        final n = (rng.next() % BigInt.from(2000000)).toInt() - 1000000;
        final d = (rng.next() % BigInt.from(999999)).toInt() + 1;
        expect(r(n, d).toDouble(), equals(n.toDouble() / d.toDouble()),
            reason: '$n/$d');
      }
    });

    test('toDouble handles extreme magnitudes', () {
      final huge = BigRational.fromInteger(BigInteger.fromInt(10).pow(400));
      expect(huge.toDouble(), equals(double.infinity));
      final tiny = huge.recip();
      expect(tiny.toDouble(), equals(0.0));
      expect(r(1, 1).div(huge).toDouble() >= 0.0, isTrue);
    });
  });

  group('canonical form', () {
    test('reduces to lowest terms', () {
      expect(r(50, 100).toString(), equals('1/2'));
      expect(r(462, 1071).toString(), equals('22/51'));
      expect(r(6, 3).toString(), equals('2'));
    });

    test('sign lives in numerator', () {
      expect(r(3, -4).toString(), equals('-3/4'));
      expect(r(-3, -4).toString(), equals('3/4'));
      expect(r(-3, 4).toString(), equals('-3/4'));
    });

    test('zero is canonical regardless of denominator', () {
      expect(r(0, 5), equals(r(0, 999)));
      expect(r(0, 5).toString(), equals('0'));
      expect(r(0, 5).isZero, isTrue);
      expect(r(0, -7).denominator.toString(), equals('1'));
    });

    test('equality and hash follow value not spelling', () {
      expect(r(2, 4), equals(r(1, 2)));
      expect(r(10, 20), equals(r(1, 2)));
      final m = <BigRational, String>{};
      m[r(2, 4)] = 'half';
      expect(m[r(1, 2)], equals('half'));
      expect(m[r(1, 3)], isNull);
    });

    test('zero denominator throws', () {
      expect(
          () => BigRational(BigInteger.fromInt(1), BigInteger.zero()),
          throwsA(isA<StateError>()
              .having((e) => e.message, 'message', contains('non-zero'))));
    });

    test('checkedNew rejects zero denominator', () {
      expect(
          BigRational.checkedNew(BigInteger.one(), BigInteger.zero()), isNull);
      expect(BigRational.checkedNew(BigInteger.one(), BigInteger.fromInt(2)),
          isNotNull);
    });
  });

  group('arithmetic', () {
    test('exact small arithmetic', () {
      expect(r(1, 3).add(r(1, 6)).toString(), equals('1/2'));
      expect(r(2, 7).mul(r(14, 3)).toString(), equals('4/3'));
      expect(r(355, 113).sub(r(22, 7)).toString(), equals('-1/791'));
      expect(r(1, 2).div(r(3, 4)).toString(), equals('2/3'));
      expect(r(1, 10).add(r(2, 10)).toString(), equals('3/10'));
    });

    test('operators and methods agree', () {
      // Dart has no owned/borrowed split; operators must match the methods.
      expect(r(1, 3) + r(1, 6), equals(r(1, 3).add(r(1, 6))));
      expect(r(2, 7) * r(14, 3), equals(r(2, 7).mul(r(14, 3))));
      expect(r(1, 2) / r(3, 4), equals(r(1, 2).div(r(3, 4))));
      expect(-r(3, 4), equals(r(-3, 4)));
    });

    test('matches python fraction oracle on big operands', () {
      final a = BigRational.parse(
          '1000000000000000000000000000001/100000000000000000000');
      final b =
          BigRational.parse('6366805760909027985741435139224001/847288609443');
      expect(
          a.add(b).toString(),
          equals(
              '636680576091750087183586513922400100000000847288609443/84728860944300000000000000000000'));
      expect(
          a.sub(b).toString(),
          equals(
              '-636680576090055509964700513922400099999999152711390557/84728860944300000000000000000000'));
      expect(
          a.mul(b).toString(),
          equals(
              '6366805760909027985741435139230367805760909027985741435139224001/84728860944300000000000000000000'));
      expect(
          a.div(b).toString(),
          equals(
              '847288609443000000000000000000847288609443/636680576090902798574143513922400100000000000000000000'));
      expect(
          a.pow(3).toString(),
          equals(
              '1000000000000000000000000000003000000000000000000000000000003000000000000000000000000000001/1000000000000000000000000000000000000000000000000000000000000'));
      expect(
          b.pow(-2).toString(),
          equals(
              '717897987691852588770249/40536215597144386832065866109016673800875222251012083746192454448001'));
    });

    test('ordering by cross multiplication', () {
      expect(r(22, 7).compareTo(r(355, 113)) > 0, isTrue);
      expect(r(-1, 3).compareTo(r(-1, 2)) > 0, isTrue);
      expect(r(2, 4).compareTo(r(1, 2)), equals(0));
      final xs = [r(3, 2), r(-1, 2), r(0, 1), r(22, 7), r(1, 3)]..sort();
      expect(xs.map((x) => x.toString()).toList(),
          equals(['-1/2', '0', '1/3', '3/2', '22/7']));
    });
  });

  group('sign reciprocal predicates', () {
    test('sign reciprocal and predicates', () {
      expect(r(-3, 4).abs().toString(), equals('3/4'));
      expect(r(-3, 4).signum(), equals(-1));
      expect(r(0, 1).signum(), equals(0));
      expect(r(3, 4).signum(), equals(1));
      expect(r(-3, 4).isNegative, isTrue);
      expect(r(3, 4).isPositive, isTrue);
      expect(r(6, 3).isInteger, isTrue);
      expect(r(1, 2).isInteger, isFalse);
      expect(r(-3, 4).recip().toString(), equals('-4/3'));
      expect(r(7, 1).recip().toString(), equals('1/7'));
      expect(r(0, 1).checkedRecip(), isNull);
    });

    test('reciprocal of zero throws', () {
      expect(
          () => r(0, 1).recip(),
          throwsA(isA<StateError>().having(
              (e) => e.message, 'message', contains('reciprocal of zero'))));
    });

    test('division by zero throws', () {
      expect(
          () => r(1, 2).div(r(0, 1)),
          throwsA(isA<StateError>().having(
              (e) => e.message, 'message', contains('division by zero'))));
    });
  });

  group('pow', () {
    test('pow positive negative zero', () {
      expect(r(2, 3).pow(0).toString(), equals('1'));
      expect(r(2, 3).pow(3).toString(), equals('8/27'));
      expect(r(2, 3).pow(-3).toString(), equals('27/8'));
      expect(r(-2, 3).pow(2).toString(), equals('4/9'));
      expect(r(-2, 3).pow(3).toString(), equals('-8/27'));
      expect(r(0, 1).pow(5).toString(), equals('0'));
    });

    test('negative power of zero throws', () {
      expect(() => r(0, 1).pow(-2), throwsA(isA<StateError>()));
    });

    test('tryPow guards oversized results', () {
      expect(r(2, 1).tryPow(10, 64).toString(), equals('1024'));
      expect(() => r(10, 3).tryPow(1000000, 4096),
          throwsA(isA<PowTooLargeError>()));
      expect(() => r(10, 3).tryPow(-1000000, 4096),
          throwsA(isA<PowTooLargeError>()));
    });
  });

  group('parsing', () {
    test('parse and display round trip', () {
      for (final s in [
        '22/7',
        '-3/4',
        '5',
        '0',
        '-8/27',
        '1/1000000000000000000000'
      ]) {
        final parsed = BigRational.parse(s);
        expect(BigRational.parse(parsed.toString()), equals(parsed));
      }
      expect(BigRational.parse('42').toString(), equals('42'));
      expect(BigRational.parse('50/100').toString(), equals('1/2'));
      expect(BigRational.parse('3/-4').toString(), equals('-3/4'));
    });

    test('parse errors are typed', () {
      expect(() => BigRational.parse(''),
          throwsA(equals(const ParseRatioEmpty())));
      expect(() => BigRational.parse('/3'),
          throwsA(equals(const ParseRatioEmpty())));
      expect(() => BigRational.parse('5/'),
          throwsA(equals(const ParseRatioEmpty())));
      expect(() => BigRational.parse('1/2/3'),
          throwsA(equals(const ParseRatioTooManySlashes())));
      expect(() => BigRational.parse('5/0'),
          throwsA(equals(const ParseRatioZeroDenominator())));
      expect(() => BigRational.parse('x/2'),
          throwsA(equals(const ParseRatioInvalidInteger())));
      expect(() => BigRational.parse('1/y'),
          throwsA(equals(const ParseRatioInvalidInteger())));
    });

    test('conversions from primitives and bigint', () {
      expect(BigRational.fromInt(5).toString(), equals('5'));
      expect(BigRational.fromBigInt(BigInt.from(5)).toString(), equals('5'));
      expect(BigRational.fromBigInt(BigInt.from(-5)).toString(), equals('-5'));
      expect(BigRational.fromInteger(BigInteger.fromInt(9)).toString(),
          equals('9'));
      expect(BigRational.one().toString(), equals('1'));
      expect(BigRational.zero().toString(), equals('0'));
    });
  });

  group('differential', () {
    test('against BigInt oracle', () {
      final rng = rawSeed('9e3779b97f4a7c15');
      const range = 30000;
      BigInt small() =>
          rng.next() % BigInt.from(2 * range + 1) - BigInt.from(range);
      for (var i = 0; i < 40000; i++) {
        var an = small();
        var ad = small();
        var cn = small();
        var cd = small();
        if (ad == BigInt.zero) ad = BigInt.one;
        if (cd == BigInt.zero) cd = BigInt.one;
        final a = BigRational.fromInts(an.toInt(), ad.toInt());
        final c = BigRational.fromInts(cn.toInt(), cd.toInt());
        final normA = _normFrac(an, ad);
        an = normA.$1;
        ad = normA.$2;
        final normC = _normFrac(cn, cd);
        cn = normC.$1;
        cd = normC.$2;

        var e = _normFrac(an * cd + cn * ad, ad * cd);
        expect(a + c, equals(BigRational.fromInts(e.$1.toInt(), e.$2.toInt())),
            reason: 'add $an/$ad + $cn/$cd');
        e = _normFrac(an * cd - cn * ad, ad * cd);
        expect(a - c, equals(BigRational.fromInts(e.$1.toInt(), e.$2.toInt())),
            reason: 'sub $an/$ad - $cn/$cd');
        e = _normFrac(an * cn, ad * cd);
        expect(a * c, equals(BigRational.fromInts(e.$1.toInt(), e.$2.toInt())),
            reason: 'mul $an/$ad * $cn/$cd');
        if (cn != BigInt.zero) {
          e = _normFrac(an * cd, ad * cn);
          expect(
              a / c, equals(BigRational.fromInts(e.$1.toInt(), e.$2.toInt())),
              reason: 'div $an/$ad / $cn/$cd');
        }
        final expected = (an * cd).compareTo(cn * ad);
        expect(a.compareTo(c).sign, equals(expected.sign),
            reason: 'cmp $an/$ad vs $cn/$cd');
      }
    });
  });
}
