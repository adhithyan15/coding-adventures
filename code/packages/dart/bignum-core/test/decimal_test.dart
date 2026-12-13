/// Unit tests for [BigDecimal], mirroring the reference `decimal.rs`
/// suite test-for-test (34 tests).
library;

import 'package:coding_adventures_bignum_core/bignum_core.dart';
import 'package:test/test.dart';

import 'test_support.dart';

BigDecimal d(String s) => BigDecimal.parse(s);

BigInt _tenPowBigInt(int n) {
  var r = BigInt.one;
  for (var i = 0; i < n; i++) {
    r *= BigInt.from(10);
  }
  return r;
}

/// Strips trailing zeros into canonical form, then builds the decimal —
/// the reference `oracle` helper.
BigDecimal _oracle(BigInt m, int s) {
  if (m == BigInt.zero) return BigDecimal.zero();
  while (m % BigInt.from(10) == BigInt.zero) {
    m ~/= BigInt.from(10);
    s -= 1;
  }
  return BigDecimal.fromParts(BigInteger.fromBigInt(m), s);
}

/// Reference rounding of `n/d` to an integer, mirroring `round_div` on
/// [BigInt] (the reference `round_div_i128`).
BigInt _roundDivBigInt(BigInt n, BigInt d, RoundingMode mode) {
  final sign = n.sign * d.sign;
  if (sign == 0) return BigInt.zero;
  final na = n.abs(), da = d.abs();
  final q = na ~/ da;
  final r = na - q * da;
  if (r == BigInt.zero) return BigInt.from(sign) * q;
  final twoR = r * BigInt.from(2);
  final bool roundAway;
  switch (mode) {
    case RoundingMode.down:
      roundAway = false;
    case RoundingMode.up:
      roundAway = true;
    case RoundingMode.floor:
      roundAway = sign < 0;
    case RoundingMode.ceiling:
      roundAway = sign > 0;
    case RoundingMode.halfUp:
      roundAway = twoR >= da;
    case RoundingMode.halfDown:
      roundAway = twoR > da;
    case RoundingMode.halfEven:
      roundAway = twoR > da || (twoR == da && q % BigInt.from(2) == BigInt.one);
  }
  return BigInt.from(sign) * (roundAway ? q + BigInt.one : q);
}

void main() {
  group('lossy and exact exports', () {
    test('toDouble is the correctly rounded nearest', () {
      expect(d('0.5').toDouble(), equals(0.5));
      expect(d('100.00').toDouble(), equals(100.0));
      expect(d('-2.25').toDouble(), equals(-2.25));
      expect(d('0').toDouble(), equals(0.0));
      expect(d('0.1').toDouble(), equals(0.1));
      expect(d('0.3').toDouble(), equals(0.3));
      expect(d('123.456').toDouble(), equals(123.456));
      expect(d('6.02214076e23').toDouble(), equals(6.02214076e23));
      final huge = '1${'0' * 400}';
      expect(d(huge).toDouble(), equals(double.infinity));
    });

    test('toRational is exact for fractional decimals', () {
      var r = d('2.54').toRational();
      expect(r.numerator.toString(), equals('127'));
      expect(r.denominator.toString(), equals('50'));
      r = d('0.3048').toRational();
      expect(r.numerator.toString(), equals('381'));
      expect(r.denominator.toString(), equals('1250'));
    });

    test('toRational handles integers and zero and signs', () {
      expect(d('100').toRational(), equals(BigRational.fromInts(100, 1)));
      expect(d('7').toRational(), equals(BigRational.fromInts(7, 1)));
      expect(d('12300').toRational(), equals(BigRational.fromInts(12300, 1)));
      expect(d('0').toRational(), equals(BigRational.zero()));
      final r = d('-2.5').toRational();
      expect(r.numerator.toString(), equals('-5'));
      expect(r.denominator.toString(), equals('2'));
      expect(r.isNegative, isTrue);
    });

    test('toRational is exact for 39 digit pi', () {
      final pi = d('3.141592653589793238462643383279502884197');
      final r = pi.toRational();
      expect(r.numerator.toString(),
          equals('3141592653589793238462643383279502884197'));
      expect(r.denominator.toString(),
          equals('1000000000000000000000000000000000000000'));
      expect(r.numerator.toString().length, equals(40));
      expect(r.denominator.toString().length, equals(40));
    });
  });

  group('canonical form and display', () {
    test('canonical strips trailing zeros', () {
      expect(d('1.230').toString(), equals('1.23'));
      expect(d('1.230').scale, equals(2));
      final hundred = d('100');
      expect(hundred.mantissa.toString(), equals('1'));
      expect(hundred.scale, equals(-2));
      expect(hundred.toString(), equals('100'));
      expect(d('12300').toString(), equals('12300'));
    });

    test('significant digits counts meaningful mantissa digits', () {
      expect(d('0').significantDigits(), equals(0));
      expect(d('0.000').significantDigits(), equals(0));
      expect(d('20.180').significantDigits(), equals(4));
      expect(d('100').significantDigits(), equals(1));
      expect(d('1000').significantDigits(), equals(1));
      expect(d('12300').significantDigits(), equals(3));
      expect(d('0.001').significantDigits(), equals(1));
      expect(d('0.0123').significantDigits(), equals(3));
      expect(d('1.23').significantDigits(), equals(3));
      expect(d('-3.14').significantDigits(), equals(3));
      expect(d('42').significantDigits(), equals(2));
      expect(d('1.2345678901234567').significantDigits(), equals(17));
      expect(d('1.23456789012345678').significantDigits(), equals(18));
      expect(d('3.141592653589793238462643383279502884197').significantDigits(),
          equals(40));
      expect(d('6.02214076e23').significantDigits(), equals(9));
      expect(d('1e3').significantDigits(), equals(1));
    });

    test('display places the point correctly', () {
      expect(d('123.45').toString(), equals('123.45'));
      expect(d('0.001').toString(), equals('0.001'));
      expect(d('0.0123').toString(), equals('0.0123'));
      expect(d('-0.5').toString(), equals('-0.5'));
      expect(d('0').toString(), equals('0'));
      expect(d('-0').toString(), equals('0'));
      expect(BigDecimal.fromInt(42).toString(), equals('42'));
    });

    test('zero is canonical', () {
      expect(d('0.00'), equals(d('0')));
      expect(d('0e5'), equals(d('0')));
      expect(d('-0.0'), equals(BigDecimal.zero()));
      expect(d('0.000').isZero, isTrue);
      expect(d('0').scale, equals(0));
    });

    test('equality and hash follow value', () {
      expect(d('1.20'), equals(d('1.2')));
      expect(d('100'), equals(d('1e2')));
      final m = <BigDecimal, String>{};
      m[d('1.20')] = 'buck-twenty';
      expect(m[d('1.2')], equals('buck-twenty'));
      expect(m[d('1.3')], isNull);
    });
  });

  group('parsing', () {
    test('parse plain and scientific', () {
      expect(d('1.5e-3').toString(), equals('0.0015'));
      expect(d('6.022E23').toString(), equals('602200000000000000000000'));
      expect(d('1e3').toString(), equals('1000'));
      expect(d('-0.001').toString(), equals('-0.001'));
      expect(d('+42').toString(), equals('42'));
      expect(d('.5').toString(), equals('0.5'));
      expect(d('5.').toString(), equals('5'));
    });

    test('parse round trips', () {
      for (final s in [
        '0.1',
        '0.2',
        '99.99',
        '-3.14159',
        '1000',
        '0.0015',
        '0'
      ]) {
        final parsed = d(s);
        expect(BigDecimal.parse(parsed.toString()), equals(parsed));
      }
    });

    test('parse errors are typed', () {
      expect(() => BigDecimal.parse(''),
          throwsA(equals(const ParseDecimalEmpty())));
      expect(() => BigDecimal.parse('1.2.3'),
          throwsA(equals(const ParseDecimalMalformedShape())));
      expect(() => BigDecimal.parse('1x2'),
          throwsA(equals(const ParseDecimalInvalidDigit())));
      expect(() => BigDecimal.parse('.'),
          throwsA(equals(const ParseDecimalEmpty())));
      expect(() => BigDecimal.parse('1e'),
          throwsA(equals(const ParseDecimalInvalidDigit())));
      expect(() => BigDecimal.parse('abc'),
          throwsA(equals(const ParseDecimalInvalidDigit())));
    });
  });

  group('exact arithmetic', () {
    test('exact add sub mul', () {
      expect(d('0.1').add(d('0.2')).toString(), equals('0.3'));
      expect(d('1.23').add(d('4.5')).toString(), equals('5.73'));
      expect(d('100').sub(d('0.01')).toString(), equals('99.99'));
      expect(d('1.5').mul(d('1.5')).toString(), equals('2.25'));
      expect(d('2.5').mul(d('4')).toString(), equals('10'));
      expect(d('12345.678').mul(d('1000')).toString(), equals('12345678'));
      expect(d('-1.5').mul(d('0.2')).toString(), equals('-0.3'));
    });

    test('operators and methods agree', () {
      expect(d('0.1') + d('0.2'), equals(d('0.1').add(d('0.2'))));
      expect(d('1.5') * d('1.5'), equals(d('1.5').mul(d('1.5'))));
      expect(-d('1.25'), equals(d('-1.25')));
    });

    test('pow is exact', () {
      expect(d('1.1').pow(2).toString(), equals('1.21'));
      expect(d('2').pow(10).toString(), equals('1024'));
      expect(d('0.5').pow(3).toString(), equals('0.125'));
      expect(d('10').pow(0).toString(), equals('1'));
    });
  });

  group('rounding', () {
    test('rounding modes on halves', () {
      final cases = [
        ('2.5', RoundingMode.halfUp, '3'),
        ('2.5', RoundingMode.halfEven, '2'),
        ('2.5', RoundingMode.halfDown, '2'),
        ('2.5', RoundingMode.down, '2'),
        ('2.5', RoundingMode.up, '3'),
        ('2.5', RoundingMode.floor, '2'),
        ('2.5', RoundingMode.ceiling, '3'),
        ('-2.5', RoundingMode.halfUp, '-3'),
        ('-2.5', RoundingMode.halfEven, '-2'),
        ('-2.5', RoundingMode.halfDown, '-2'),
        ('-2.5', RoundingMode.down, '-2'),
        ('-2.5', RoundingMode.up, '-3'),
        ('-2.5', RoundingMode.floor, '-3'),
        ('-2.5', RoundingMode.ceiling, '-2'),
      ];
      for (final (val, mode, want) in cases) {
        expect(d(val).roundToScale(0, mode).toString(), equals(want),
            reason: '$val $mode');
      }
    });

    test('rounding to one place', () {
      expect(d('1.25').roundToScale(1, RoundingMode.halfUp).toString(),
          equals('1.3'));
      expect(d('1.25').roundToScale(1, RoundingMode.halfEven).toString(),
          equals('1.2'));
      expect(d('1.35').roundToScale(1, RoundingMode.halfEven).toString(),
          equals('1.4'));
      expect(d('1.35').roundToScale(1, RoundingMode.halfUp).toString(),
          equals('1.4'));
    });

    test('round to larger scale is a noop', () {
      expect(d('1.5').roundToScale(5, RoundingMode.halfUp), equals(d('1.5')));
      expect(d('100').roundToScale(3, RoundingMode.down), equals(d('100')));
    });

    test('div round matches python', () {
      expect(d('10').divRound(d('3'), 4, RoundingMode.halfEven).toString(),
          equals('3.3333'));
      expect(d('2').divRound(d('3'), 2, RoundingMode.halfUp).toString(),
          equals('0.67'));
      expect(d('1').divRound(d('8'), 3, RoundingMode.halfEven).toString(),
          equals('0.125'));
      expect(d('100').divRound(d('7'), 6, RoundingMode.down).toString(),
          equals('14.285714'));
      expect(d('-10').divRound(d('3'), 2, RoundingMode.floor).toString(),
          equals('-3.34'));
      expect(d('1').divRound(d('3'), 0, RoundingMode.halfUp).toString(),
          equals('0'));
      expect(d('1').divRound(d('4'), 10, RoundingMode.halfEven).toString(),
          equals('0.25'));
    });

    test('checked div round handles zero', () {
      expect(d('1').checkedDivRound(d('0'), 2, RoundingMode.halfUp), isNull);
      expect(d('1').checkedDivRound(d('3'), 2, RoundingMode.halfUp), isNotNull);
    });

    test('div round by zero throws', () {
      expect(
          () => d('1').divRound(d('0'), 2, RoundingMode.halfUp),
          throwsA(isA<StateError>().having(
              (e) => e.message, 'message', contains('division by zero'))));
    });
  });

  group('scale budgets', () {
    test('parse rejects scale amplification payloads', () {
      expect(() => BigDecimal.parse('1e-2000000000'),
          throwsA(equals(const ParseDecimalExponentOverflow())));
      expect(() => BigDecimal.parse('1e2000000000'),
          throwsA(equals(const ParseDecimalExponentOverflow())));
      expect(() => BigDecimal.parse('1e99999999999999999999'),
          throwsA(equals(const ParseDecimalExponentOverflow())));
      expect(() => BigDecimal.parse('100e999999'),
          throwsA(equals(const ParseDecimalExponentOverflow())));
      expect(BigDecimal.parse('1e-1000000'), isNotNull);
      expect(() => BigDecimal.parse('100e9223372036854775807'),
          throwsA(equals(const ParseDecimalExponentOverflow())));
      expect(() => BigDecimal.parse('1000e9223372036854775806'),
          throwsA(equals(const ParseDecimalExponentOverflow())));
    });

    test('checkedFromParts enforces the internal ceiling', () {
      expect(BigDecimal.checkedFromParts(BigInteger.one(), maxScale + 1),
          isNotNull);
      expect(BigDecimal.checkedFromParts(BigInteger.one(), internalScaleLimit),
          isNotNull);
      expect(BigDecimal.checkedFromParts(BigInteger.one(), -internalScaleLimit),
          isNotNull);
      expect(
          BigDecimal.checkedFromParts(BigInteger.one(), internalScaleLimit + 1),
          isNull);
      expect(
          BigDecimal.checkedFromParts(BigInteger.one(), -9223372036854775808),
          isNull);
    });

    test('fromParts throws past the internal ceiling', () {
      expect(
          () => BigDecimal.fromParts(BigInteger.one(), internalScaleLimit + 1),
          throwsA(isA<StateError>().having(
              (e) => e.message, 'message', contains('internal ceiling'))));
    });

    test('arithmetic on parse budget operands never throws', () {
      final a = BigDecimal.parse('1e-600000');
      final prod = a.mul(a);
      expect(prod.scale, equals(1200000));
      expect(prod.isPositive, isTrue);
      final big = BigDecimal.parse('5e1000000');
      final sum = big.add(big);
      expect(sum.scale, equals(-1000001));
      expect(sum.isPositive, isTrue);
    });

    test('wide scale gaps align without overflow', () {
      const gap = 10000;
      final big = BigDecimal.fromParts(BigInteger.one(), -gap);
      final tiny = BigDecimal.fromParts(BigInteger.one(), gap);
      expect(tiny.compareTo(big) < 0, isTrue);
      expect(big.add(tiny).isPositive, isTrue);
      expect(big.toString().length, equals(gap + 1));
    });
  });

  group('ordering sign conversions', () {
    test('ordering and sign', () {
      expect(d('0.1').compareTo(d('0.2')) < 0, isTrue);
      expect(d('100').compareTo(d('99.99')) > 0, isTrue);
      expect(d('-0.5').compareTo(d('0')) < 0, isTrue);
      expect(d('1.20').compareTo(d('1.2')), equals(0));
      final xs = [d('1.5'), d('-0.5'), d('0'), d('100'), d('0.001')]..sort();
      expect(xs.map((x) => x.toString()).toList(),
          equals(['-0.5', '0', '0.001', '1.5', '100']));
      expect(d('-3.14').signum(), equals(-1));
      expect(d('0').signum(), equals(0));
      expect(d('-3.14').abs().toString(), equals('3.14'));
      expect(d('-1').isNegative, isTrue);
      expect(d('1').isPositive, isTrue);
    });

    test('conversions from primitives', () {
      expect(BigDecimal.fromInt(250).toString(), equals('250'));
      expect(BigDecimal.fromBigInt(BigInt.from(7)).toString(), equals('7'));
      expect(BigDecimal.fromBigInt(BigInt.from(-9)).toString(), equals('-9'));
      expect(BigDecimal.fromInteger(BigInteger.fromInt(42)).toString(),
          equals('42'));
    });
  });

  group('differential', () {
    test('against BigInt decimal oracle', () {
      final rng = rawSeed('d1ce5eed12345678');
      BigInt mant() => rng.next() % BigInt.from(200001) - BigInt.from(100000);
      int scale() => (rng.next() % BigInt.from(7)).toInt();
      for (var i = 0; i < 40000; i++) {
        final m1 = mant();
        final s1 = scale();
        final m2 = mant();
        final s2 = scale();
        final a = BigDecimal.fromParts(BigInteger.fromBigInt(m1), s1);
        final b = BigDecimal.fromParts(BigInteger.fromBigInt(m2), s2);
        final s = s1 > s2 ? s1 : s2;
        final aAl = m1 * _tenPowBigInt(s - s1);
        final bAl = m2 * _tenPowBigInt(s - s2);
        expect(a + b, equals(_oracle(aAl + bAl, s)),
            reason: 'add ${m1}e-$s1 + ${m2}e-$s2');
        expect(a - b, equals(_oracle(aAl - bAl, s)),
            reason: 'sub ${m1}e-$s1 - ${m2}e-$s2');
        expect(a * b, equals(_oracle(m1 * m2, s1 + s2)),
            reason: 'mul ${m1}e-$s1 * ${m2}e-$s2');
        expect(a.compareTo(b).sign, equals(aAl.compareTo(bAl).sign),
            reason: 'cmp ${m1}e-$s1 vs ${m2}e-$s2');
      }
    });

    test('div round vs BigInt', () {
      const modes = RoundingMode.values;
      final rng = rawSeed('0badf00dcafebabe');
      BigInt mant() => rng.next() % BigInt.from(200001) - BigInt.from(100000);
      for (var i = 0; i < 20000; i++) {
        final n = mant();
        var dd = mant();
        if (dd == BigInt.zero) dd = BigInt.one;
        final target = (rng.next() % BigInt.from(5)).toInt();
        final mode = modes[(rng.next() % BigInt.from(modes.length)).toInt()];
        final num = n * _tenPowBigInt(target);
        final expectR = _roundDivBigInt(num, dd, mode);
        final got = BigDecimal.fromInt(n.toInt())
            .divRound(BigDecimal.fromInt(dd.toInt()), target, mode);
        expect(got, equals(_oracle(expectR, target)),
            reason: '$n/$dd @s$target $mode');
      }
    });
  });

  group('fromRationalExact', () {
    test('renders terminating decimals', () {
      final cases = [
        (1, 4, '0.25'),
        (3, 8, '0.375'),
        (7, 20, '0.35'),
        (1, 2, '0.5'),
        (1, 1, '1'),
        (0, 1, '0'),
        (5463, 20, '273.15'),
        (1013248623, 10000, '101324.8623'),
        (-3, 8, '-0.375'),
      ];
      for (final (n, den, want) in cases) {
        final r = BigRational.fromInts(n, den);
        final got = BigDecimal.fromRationalExact(r);
        expect(got, isNotNull, reason: '$n/$den should terminate');
        expect(got.toString(), equals(want), reason: '$n/$den');
      }
    });

    test('rejects repeating decimals', () {
      for (final (n, den) in [(1, 3), (2, 7), (5, 6), (1, 11), (22, 7)]) {
        final r = BigRational.fromInts(n, den);
        expect(BigDecimal.fromRationalExact(r), isNull,
            reason: '$n/$den repeats and must return null');
      }
    });

    test('round trips high precision pi times two', () {
      final pi2 = BigRational(
        BigInteger.parseRadix('6283185307179586476925286766559005768394', 10),
        BigInteger.fromInt(10).pow(39),
      );
      final got = BigDecimal.fromRationalExact(pi2);
      expect(got, isNotNull);
      expect(
          got.toString(), equals('6.283185307179586476925286766559005768394'));
    });

    test('inverts toRational', () {
      for (final s in [
        '0.25',
        '273.15',
        '101324.8623',
        '-0.375',
        '1000',
        '0'
      ]) {
        final dec = BigDecimal.parse(s);
        final back = BigDecimal.fromRationalExact(dec.toRational());
        expect(back, isNotNull);
        expect(back, equals(dec), reason: 'round-trip $s');
      }
    });
  });
}
