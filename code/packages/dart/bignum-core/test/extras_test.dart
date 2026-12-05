/// Coverage-closing extras beyond the reference mirrors: error value
/// semantics, operator surfaces, guard throws, subnormal doubles, value
/// hashing, and the directed sticky-pad rounding paths.
library;

import 'dart:math' as math;

import 'package:coding_adventures_bignum_core/bignum_core.dart';
import 'package:test/test.dart';

void main() {
  group('error values', () {
    test('bigint errors compare hash and render exactly', () {
      expect(const ParseBigIntEmpty(), equals(const ParseBigIntEmpty()));
      expect(const ParseBigIntEmpty() == const ParseBigIntInvalidDigit('x'),
          isFalse);
      expect(const ParseBigIntInvalidDigit('x'),
          equals(const ParseBigIntInvalidDigit('x')));
      expect(
          const ParseBigIntInvalidDigit('x') ==
              const ParseBigIntInvalidDigit('y'),
          isFalse);
      expect(const ParseBigIntInvalidRadix(1),
          equals(const ParseBigIntInvalidRadix(1)));
      expect(
          const ParseBigIntInvalidRadix(1) == const ParseBigIntInvalidRadix(2),
          isFalse);
      final set = <ParseBigIntError>{};
      set.add(const ParseBigIntEmpty());
      set.add(const ParseBigIntEmpty());
      set.add(const ParseBigIntInvalidDigit('x'));
      expect(set.length, equals(2));
      expect(const ParseBigIntEmpty().toString(),
          equals('cannot parse an empty integer string'));
      expect(const ParseBigIntInvalidDigit('x').toString(),
          equals("invalid digit 'x' for the requested radix"));
      expect(const ParseBigIntInvalidRadix(1).toString(),
          equals('invalid radix 1: must be in 2..=36'));

      const powErr =
          PowTooLargeError(projectedBits: 8000000000, maxBits: 1048576);
      expect(
          powErr,
          equals(const PowTooLargeError(
              projectedBits: 8000000000, maxBits: 1048576)));
      expect(
          powErr == const PowTooLargeError(projectedBits: 7, maxBits: 1048576),
          isFalse);
      expect(
          powErr ==
              const PowTooLargeError(projectedBits: 8000000000, maxBits: 7),
          isFalse);
      expect(powErr == const BitwiseNegativeOperand(), isFalse);
      final powSet = <PowTooLargeError>{};
      powSet.add(powErr);
      powSet.add(powErr);
      expect(powSet.length, equals(1));
      expect(
          powErr.toString(),
          equals('pow result would be ~8000000000 bits, '
              'exceeding the 1048576-bit ceiling'));

      expect(const BitwiseNegativeOperand(),
          equals(const BitwiseNegativeOperand()));
      expect(const BitwiseNegativeOperand() == powErr, isFalse);
      expect(
          const BitwiseNegativeOperand().toString(),
          equals(
              'bitwise operations are defined on non-negative integers only'));
      const shlErr = BitwiseResultTooLarge(projectedBits: 13, maxBits: 12);
      expect(shlErr,
          equals(const BitwiseResultTooLarge(projectedBits: 13, maxBits: 12)));
      expect(
          shlErr == const BitwiseResultTooLarge(projectedBits: 14, maxBits: 12),
          isFalse);
      final bitSet = <BitwiseError>{};
      bitSet.add(shlErr);
      bitSet.add(shlErr);
      expect(bitSet.length, equals(1));
      expect(
          shlErr.toString(),
          equals('shift result would be 13 bits, '
              'exceeding the 12-bit ceiling'));
    });

    test('ratio errors compare hash and render exactly', () {
      expect(const ParseRatioEmpty(), equals(const ParseRatioEmpty()));
      expect(
          const ParseRatioEmpty() == const ParseRatioInvalidInteger(), isFalse);
      expect(const ParseRatioInvalidInteger(),
          equals(const ParseRatioInvalidInteger()));
      expect(const ParseRatioTooManySlashes(),
          equals(const ParseRatioTooManySlashes()));
      expect(const ParseRatioZeroDenominator(),
          equals(const ParseRatioZeroDenominator()));
      final ratioSet = <ParseRatioError>{};
      ratioSet.add(const ParseRatioEmpty());
      ratioSet.add(const ParseRatioEmpty());
      ratioSet.add(const ParseRatioZeroDenominator());
      expect(ratioSet.length, equals(2));
      expect(const ParseRatioEmpty().toString(),
          equals('empty numerator or denominator'));
      expect(const ParseRatioInvalidInteger().toString(),
          equals('numerator or denominator is not an integer'));
      expect(const ParseRatioTooManySlashes().toString(),
          equals("more than one '/' in rational literal"));
      expect(const ParseRatioZeroDenominator().toString(),
          equals('denominator is zero'));
    });

    test('decimal errors compare hash and render exactly', () {
      expect(const ParseDecimalEmpty(), equals(const ParseDecimalEmpty()));
      expect(const ParseDecimalEmpty() == const ParseDecimalInvalidDigit(),
          isFalse);
      expect(const ParseDecimalInvalidDigit(),
          equals(const ParseDecimalInvalidDigit()));
      expect(const ParseDecimalMalformedShape(),
          equals(const ParseDecimalMalformedShape()));
      expect(const ParseDecimalExponentOverflow(),
          equals(const ParseDecimalExponentOverflow()));
      final decSet = <ParseDecimalError>{};
      decSet.add(const ParseDecimalEmpty());
      decSet.add(const ParseDecimalEmpty());
      decSet.add(const ParseDecimalMalformedShape());
      expect(decSet.length, equals(2));
      expect(const ParseDecimalEmpty().toString(),
          equals('empty decimal literal'));
      expect(const ParseDecimalInvalidDigit().toString(),
          equals('invalid character in decimal literal'));
      expect(const ParseDecimalMalformedShape().toString(),
          equals("malformed decimal literal (stray '.' or 'e')"));
      expect(const ParseDecimalExponentOverflow().toString(),
          equals('exponent out of range'));
    });
  });

  group('error equality pairwise', () {
    test('bigint errors compare by variant both directions', () {
      final errs = <ParseBigIntError>[
        const ParseBigIntEmpty(),
        const ParseBigIntInvalidDigit('x'),
        const ParseBigIntInvalidDigit('y'),
        const ParseBigIntInvalidRadix(1),
        const ParseBigIntInvalidRadix(2),
      ];
      for (var i = 0; i < errs.length; i++) {
        for (var j = 0; j < errs.length; j++) {
          expect(errs[i] == errs[j], equals(i == j));
        }
      }
      final set = <ParseBigIntError>{};
      for (final e in errs) {
        set.add(e);
      }
      expect(set.length, equals(5));
      const neg = BitwiseNegativeOperand();
      expect(
          neg == const PowTooLargeError(projectedBits: 1, maxBits: 1), isFalse);
      const rtl = BitwiseResultTooLarge(projectedBits: 13, maxBits: 12);
      expect(rtl == neg, isFalse);
      final bitSet = <BitwiseError>{};
      bitSet.add(neg);
      bitSet.add(rtl);
      expect(bitSet.length, equals(2));
    });

    test('ratio errors compare by variant both directions', () {
      final errs = <ParseRatioError>[
        const ParseRatioEmpty(),
        const ParseRatioInvalidInteger(),
        const ParseRatioTooManySlashes(),
        const ParseRatioZeroDenominator(),
      ];
      for (var i = 0; i < errs.length; i++) {
        for (var j = 0; j < errs.length; j++) {
          expect(errs[i] == errs[j], equals(i == j));
        }
      }
      final set = <ParseRatioError>{};
      for (final e in errs) {
        set.add(e);
      }
      expect(set.length, equals(4));
    });

    test('decimal errors compare by variant both directions', () {
      final errs = <ParseDecimalError>[
        const ParseDecimalEmpty(),
        const ParseDecimalInvalidDigit(),
        const ParseDecimalMalformedShape(),
        const ParseDecimalExponentOverflow(),
      ];
      for (var i = 0; i < errs.length; i++) {
        for (var j = 0; j < errs.length; j++) {
          expect(errs[i] == errs[j], equals(i == j));
        }
      }
      final set = <ParseDecimalError>{};
      for (final e in errs) {
        set.add(e);
      }
      expect(set.length, equals(4));
    });
  });

  group('rational extras', () {
    test('comparison operators', () {
      final a = BigRational.fromInts(22, 7);
      final b = BigRational.fromInts(355, 113);
      expect(a > b, isTrue);
      expect(b < a, isTrue);
      expect(a >= b, isTrue);
      expect(b <= a, isTrue);
      expect(a <= a, isTrue);
      expect(a >= a, isTrue);
    });

    test('tryPow negative exponent success', () {
      expect(BigRational.fromInts(2, 3).tryPow(-2, 64),
          equals(BigRational.fromInts(9, 4)));
    });

    test('tryPow zero exponent is one', () {
      expect(BigRational.fromInts(10, 3).tryPow(0, 4096),
          equals(BigRational.one()));
    });

    test('toDouble clamps million-bit parts', () {
      final huge = BigInteger.fromBigInt(BigInt.one << 1000001);
      expect(BigRational(huge, BigInteger.one()).toDouble(),
          equals(double.infinity));
      expect(BigRational(BigInteger.one(), huge).toDouble(), equals(0.0));
    });
  });

  group('decimal extras', () {
    test('one and comparison operators', () {
      expect(BigDecimal.one().toString(), equals('1'));
      final a = BigDecimal.parse('100');
      final b = BigDecimal.parse('99.99');
      expect(a > b, isTrue);
      expect(b < a, isTrue);
      expect(a >= b, isTrue);
      expect(b <= a, isTrue);
      expect(a <= a, isTrue);
      expect(a >= a, isTrue);
    });

    test('pow rejects scale overflow from huge exponents', () {
      final wide = BigDecimal.checkedFromParts(BigInteger.one(), 8000000)!;
      expect(
          () => wide.pow(9223372036854775807),
          throwsA(isA<StateError>().having(
              (e) => e.message, 'message', contains('scale overflow in pow'))));
    });

    test('divRound of zero is zero', () {
      expect(
          BigDecimal.parse('0')
              .divRound(BigDecimal.parse('3'), 2, RoundingMode.halfUp),
          equals(BigDecimal.zero()));
    });

    test('parse rejects minimum-int64 exponent overflow', () {
      expect(() => BigDecimal.parse('0.5e-9223372036854775808'),
          throwsA(equals(const ParseDecimalExponentOverflow())));
    });

    test('divRound rejects unmaterializable target scales', () {
      expect(
          () => BigDecimal.parse('1').divRound(
              BigDecimal.parse('3'), 9223372036854775807, RoundingMode.halfUp),
          throwsA(isA<StateError>().having((e) => e.message, 'message',
              contains('scale difference too large'))));
      expect(
          () => BigDecimal.parse('1').divRound(BigDecimal.parse('1e-8'),
              9223372036854775807, RoundingMode.halfUp),
          throwsA(isA<StateError>().having((e) => e.message, 'message',
              contains('scale overflow in division'))));
    });
  });

  group('double extras', () {
    test('precision guards throw', () {
      expect(
          () => BigDouble.zero(0),
          throwsA(isA<StateError>().having(
              (e) => e.message, 'message', contains('at least 1 bit'))));
      expect(
          () => BigDouble.zero(maxPrecision + 1),
          throwsA(isA<StateError>()
              .having((e) => e.message, 'message', contains('MAX_PRECISION'))));
    });

    test('one and mantissa and comparisons', () {
      expect(BigDouble.one(53).toDouble(), equals(1.0));
      expect(BigDouble.fromDouble(3.0).mantissa.toString(),
          equals('6755399441055744'));
      final a = BigDouble.fromDouble(0.1);
      final b = BigDouble.fromDouble(0.2);
      expect(a < b, isTrue);
      expect(b > a, isTrue);
      expect(a <= b, isTrue);
      expect(b >= a, isTrue);
      expect(a <= a, isTrue);
      expect(a >= a, isTrue);
    });

    test('subnormal doubles round trip', () {
      expect(BigDouble.fromDouble(5e-324).toDouble(), equals(5e-324));
      expect(BigDouble.fromDouble(1e-310).toDouble(), equals(1e-310));
    });

    test('toString renders decimal or binary fallback', () {
      expect(BigDouble.fromDouble(0.5).toString(), equals('0.5'));
      final extreme = BigDouble.fromParts(
          BigInteger.fromInt(1), 2000000000, 53, RoundingMode.halfEven);
      expect(extreme.toString(), equals('4503599627370496p1999999948'));
    });

    test('hash follows value across precisions', () {
      final a = BigDouble.fromInt(3);
      final b = a.withPrecision(200, RoundingMode.halfEven);
      expect(a, equals(b));
      expect(a.hashCode, equals(b.hashCode));
      final dblSet = <BigDouble>{};
      dblSet.add(a);
      dblSet.add(b);
      expect(dblSet.length, equals(1));
      expect(BigDouble.zero(53).hashCode, equals(BigDouble.zero(200).hashCode));
    });

    test('zero operands short circuit', () {
      final z53 = BigDouble.zero(53);
      final one = BigDouble.fromDouble(1.5);
      expect(z53.add(one, 53, RoundingMode.halfEven), equals(one));
      expect(one.add(z53, 53, RoundingMode.halfEven), equals(one));
      expect(one.sub(one, 53, RoundingMode.halfEven).isZero, isTrue);
      expect(z53.mul(one, 53, RoundingMode.halfEven).isZero, isTrue);
      expect(one.mul(z53, 53, RoundingMode.halfEven).isZero, isTrue);
      expect(z53.div(one, 53, RoundingMode.halfEven).isZero, isTrue);
      expect(z53.sqrt(53, RoundingMode.halfEven).isZero, isTrue);
      expect(z53 == BigDouble.zero(200), isTrue);
    });

    test('sqrt of wide values skips upscaling', () {
      final wide = BigDouble.fromBigInteger(
          BigInteger.fromBigInt(BigInt.one << 1000),
          200,
          RoundingMode.halfEven);
      expect(wide.sqrt(53, RoundingMode.halfEven).isPositive, isTrue);
    });

    test('fromRational clamps million-bit parts', () {
      final huge = BigInteger.fromBigInt(BigInt.one << 1000001);
      final big = BigDouble.fromRational(
          BigRational(huge, BigInteger.fromInt(3)), 64, RoundingMode.halfEven);
      expect(big.isZero, isFalse);
      expect(big.isNegative, isFalse);
      final tiny = BigDouble.fromRational(
          BigRational(BigInteger.fromInt(3), huge), 64, RoundingMode.halfEven);
      expect(tiny.isZero, isFalse);
      expect(tiny.isNegative, isFalse);
    });

    test('sticky pad rounds by directed mode', () {
      // a = 1 + 2^-50 + 2^-60, b = -(1 - 2^-50): the sum keeps a sub-ULP
      // sticky fraction below a small magnitude, so directed modes nudge one
      // ULP and the rest leave it alone.
      BigDouble pa(BigInt m) => BigDouble.fromParts(
          BigInteger.fromBigInt(m), -60, 100, RoundingMode.halfEven);
      final a = pa((BigInt.one << 60) + (BigInt.one << 10) + BigInt.one);
      final b = pa(-((BigInt.one << 60) - (BigInt.one << 10)));
      BigDouble at53(RoundingMode mode) => a.add(b, 53, mode);
      // The directed bump lands after padding to 53 bits (one ULP at the
      // padded scale), exactly like the reference.
      final up = BigDouble.fromParts(
          BigInteger.fromBigInt((BigInt.one << 52) + BigInt.one),
          -101,
          53,
          RoundingMode.halfEven);
      final down = BigDouble.fromParts(
          BigInteger.fromInt(128), -56, 53, RoundingMode.halfEven);
      expect(at53(RoundingMode.up), equals(up));
      expect(at53(RoundingMode.ceiling), equals(up));
      expect(at53(RoundingMode.down), equals(down));
      expect(at53(RoundingMode.floor), equals(down));
      expect(at53(RoundingMode.halfUp), equals(down));
      expect(at53(RoundingMode.halfDown), equals(down));
      expect(at53(RoundingMode.halfEven), equals(down));
      expect(
          at53(RoundingMode.up).toDouble(),
          equals((((BigInt.one << 52) + BigInt.one).toDouble()) *
              math.pow(2, -101)));
      // Negated: floor now rounds away, ceiling stays.
      BigDouble nat53(RoundingMode mode) => BigDouble.fromParts(
              BigInteger.fromBigInt(
                  -((BigInt.one << 60) + (BigInt.one << 10) + BigInt.one)),
              -60,
              100,
              RoundingMode.halfEven)
          .add(
              BigDouble.fromParts(
                  BigInteger.fromBigInt(
                      (BigInt.one << 60) - (BigInt.one << 10)),
                  -60,
                  100,
                  RoundingMode.halfEven),
              53,
              mode);
      final nUp = BigDouble.fromParts(
          BigInteger.fromBigInt(-((BigInt.one << 52) + BigInt.one)),
          -101,
          53,
          RoundingMode.halfEven);
      final nDown = BigDouble.fromParts(
          BigInteger.fromInt(-128), -56, 53, RoundingMode.halfEven);
      expect(nat53(RoundingMode.floor), equals(nUp));
      expect(nat53(RoundingMode.up), equals(nUp));
      expect(nat53(RoundingMode.ceiling), equals(nDown));
      expect(nat53(RoundingMode.down), equals(nDown));
    });

    test('sticky pad carry renormalizes', () {
      // Operands engineered so the borrow leaves 2^53 - 1 with a sticky
      // fraction: directed-Up rounds into a carry, which halves back.
      final a = BigDouble.fromParts(
          BigInteger.fromBigInt((BigInt.one << 70) +
              (BigInt.one << 67) -
              (BigInt.one << 14) +
              BigInt.one),
          -70,
          100,
          RoundingMode.halfEven);
      final b = BigDouble.fromParts(
          BigInteger.fromBigInt(-((BigInt.one << 70) - BigInt.one)),
          -70,
          100,
          RoundingMode.halfEven);
      expect(a.add(b, 53, RoundingMode.up).toDouble(), equals(0.125));
    });
  });
}
