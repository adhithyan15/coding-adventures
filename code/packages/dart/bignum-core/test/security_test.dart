/// Regression tests for the pre-release security review: fail-fast
/// scale guards, unsigned-domain enforcement on powers/shifts, and
/// the comparison short-circuit. Each test pins behavior that was
/// verified broken (hang/OOM or silent wrong value) before the fix.
library;

import 'package:coding_adventures_bignum_core/bignum_core.dart';
import 'package:test/test.dart';

void main() {
  group('scale guards fail fast', () {
    test('divRound rejects over-ceiling target scales up front', () {
      final one = BigDecimal.fromInteger(BigInteger.fromInt(1));
      // Would materialize 10^4e9 before throwing; must throw at once.
      expect(() => one.divRound(one, 4000000000, RoundingMode.down),
          throwsA(isA<StateError>()));
      expect(() => one.divRound(one, -4000000000, RoundingMode.down),
          throwsA(isA<StateError>()));
      expect(one.divRound(one, 10, RoundingMode.down).toString(), equals('1'));
    });

    test('roundToScale rejects over-ceiling target scales up front', () {
      final v = BigDecimal.parse('1.5');
      expect(() => v.roundToScale(-4000000000, RoundingMode.down),
          throwsA(isA<StateError>()));
      // Raising the scale is an exact no-op and never consults the
      // ceiling — even past it.
      expect(v.roundToScale(4000000000, RoundingMode.down), equals(v));
    });
  });

  group('unsigned domains reject negatives', () {
    test('integer powers and shifts throw on negative counts', () {
      final two = BigInteger.fromInt(2);
      expect(() => two.pow(-1), throwsA(isA<StateError>()));
      expect(() => two.tryPow(-1, 100), throwsA(isA<StateError>()));
      expect(() => BigInteger.fromInt(8).shl(-1), throwsA(isA<StateError>()));
      expect(() => BigInteger.fromInt(8).tryShl(-1, 100),
          throwsA(isA<StateError>()));
      expect(() => BigInteger.fromInt(8).shr(-1), throwsA(isA<StateError>()));
      expect(two.pow(3), equals(BigInteger.fromInt(8)));
    });

    test('decimal pow throws on negative exponents', () {
      final two = BigDecimal.fromInteger(BigInteger.fromInt(2));
      expect(() => two.pow(-3), throwsA(isA<StateError>()));
      expect(two.pow(3).toString(), equals('8'));
    });

    test('rational pow enforces the i32 exponent domain', () {
      final two = BigRational(BigInteger.fromInt(2), BigInteger.fromInt(1));
      expect(() => two.pow(-9223372036854775808), throwsA(isA<StateError>()));
      expect(() => two.pow(2147483648), throwsA(isA<StateError>()));
      expect(() => two.tryPow(-9223372036854775808, 100),
          throwsA(isA<StateError>()));
      // i32::MIN itself is exactly representable (|min| fits int64):
      // 1^n stays 1 without hanging or wrapping.
      expect(BigRational.one().pow(-2147483648), equals(BigRational.one()));
      expect(two.pow(-1).toString(), equals('1/2'));
    });
  });

  group('comparison short-circuit', () {
    test('signs decide without aligning', () {
      final neg = BigDecimal.parse('-1e1000000');
      final pos = BigDecimal.parse('1e-1000000');
      final sw = Stopwatch()..start();
      expect(neg.compareTo(pos), lessThan(0));
      expect(pos.compareTo(neg), greaterThan(0));
      sw.stop();
      // Aligning these would materialize 10^2000000 (~a minute);
      // the sign check answers in microseconds. Bound is generous.
      expect(sw.elapsedMilliseconds, lessThan(10000));
    });

    test('exponents decide without aligning', () {
      expect(BigDecimal.parse('100').compareTo(BigDecimal.parse('2')),
          greaterThan(0));
      expect(BigDecimal.parse('-100').compareTo(BigDecimal.parse('-2')),
          lessThan(0));
      expect(BigDecimal.parse('2').compareTo(BigDecimal.parse('100')),
          lessThan(0));
    });

    test('equal exponents fall through to aligned compare', () {
      expect(BigDecimal.parse('100').compareTo(BigDecimal.parse('101')),
          lessThan(0));
      expect(BigDecimal.parse('-100').compareTo(BigDecimal.parse('-101')),
          greaterThan(0));
      expect(
          BigDecimal.parse('42').compareTo(BigDecimal.parse('42')), equals(0));
    });

    test('zero compares equal to zero', () {
      expect(BigDecimal.parse('0').compareTo(BigDecimal.parse('0')), equals(0));
      expect(
          BigDecimal.parse('0').compareTo(BigDecimal.parse('5')), lessThan(0));
      expect(BigDecimal.parse('5').compareTo(BigDecimal.parse('0')),
          greaterThan(0));
    });
  });

  group('alignment cost budget', () {
    test('opposed extremes refuse to align', () {
      final hi = BigDecimal.parse('1e1000000');
      final lo = BigDecimal.parse('1e-1000000');
      expect(() => hi.add(lo), throwsA(isA<StateError>()));
      expect(() => hi.sub(lo), throwsA(isA<StateError>()));
      // Comparison short-circuits on the exponent instead.
      expect(hi.compareTo(lo), greaterThan(0));
      // Ordinary scales are unaffected.
      expect(BigDecimal.parse('1.5').add(BigDecimal.parse('2.5')).toString(),
          equals('4'));
    });

    test('division shifts are budgeted too', () {
      final hi = BigDecimal.parse('1e1000000');
      final lo = BigDecimal.parse('1e-1000000');
      // shift = |0 + 1M - (-1M)| = 2M with a modest target of 0.
      expect(() => hi.divRound(lo, 0, RoundingMode.down),
          throwsA(isA<StateError>()));
      expect(
          BigDecimal.parse('20')
              .divRound(BigDecimal.parse('4'), 0, RoundingMode.down)
              .toString(),
          equals('5'));
    });

    test('rounding drops are budgeted too', () {
      final v = BigDecimal.parse('1e-1000000');
      // drop = 1M + 8M = 9M with a modest target.
      expect(() => v.roundToScale(-8000000, RoundingMode.down),
          throwsA(isA<StateError>()));
      expect(
          BigDecimal.parse('1.2').roundToScale(0, RoundingMode.down).toString(),
          equals('1'));
    });

    test('toRational honors the same budget', () {
      final big = BigDecimal.fromParts(BigInteger.fromInt(1), 1000001);
      expect(() => big.toRational(), throwsA(isA<StateError>()));
      final neg = BigDecimal.fromParts(BigInteger.fromInt(1), -1000001);
      expect(() => neg.toRational(), throwsA(isA<StateError>()));
      final ok = BigDecimal.fromParts(BigInteger.fromInt(1), 3);
      expect(ok.toRational().toString(), equals('1/1000'));
    });
  });

  group('parse digit budget', () {
    test('over-long literals are rejected', () {
      final long = '9' * 100001;
      expect(
          () => BigInteger.parse(long),
          throwsA(predicate(
              (e) => e is ParseBigIntTooLong && e.maxDigits == 100000)));
      expect(
          () => BigInteger.parse('12345', maxDigits: 3),
          throwsA(
              predicate((e) => e is ParseBigIntTooLong && e.maxDigits == 3)));
      expect(
          BigInteger.parse('12345', maxDigits: 5).toString(), equals('12345'));
    });

    test('exactly the default budget still parses', () {
      final atCap = '9' * 100000;
      expect(BigInteger.parse(atCap).toString().length, equals(100000));
    });

    test('too-long error compares hashes and renders', () {
      expect(const ParseBigIntTooLong(100000),
          equals(const ParseBigIntTooLong(100000)));
      expect(const ParseBigIntTooLong(100000) == const ParseBigIntTooLong(3),
          isFalse);
      expect(const ParseBigIntTooLong(100000).hashCode,
          equals(const ParseBigIntTooLong(100000).hashCode));
      expect(const ParseBigIntTooLong(100000).toString(), contains('100000'));
    });

    test('over-budget decimal mantissas fail closed', () {
      // Surfaces as InvalidDigit (the decimal hierarchy keeps one
      // error family for bigint failures).
      expect(() => BigDecimal.parse('9' * 100001),
          throwsA(isA<ParseDecimalInvalidDigit>()));
      expect(BigDecimal.parse('9' * 1000).toString().length, equals(1000));
    });

    test('narrow cancellation rounds correctly, not zero', () {
      // Reviewer repro 1: 1106 - 1056 = 50 at prec 1 was 0 in all
      // modes (window too narrow, sticky discarded with mag 0).
      final a = BigDouble.fromDouble(1106.0);
      final b = BigDouble.fromDouble(1056.0);
      final expected = {
        RoundingMode.down: '32',
        RoundingMode.up: '64',
        RoundingMode.floor: '32',
        RoundingMode.ceiling: '64',
        RoundingMode.halfUp: '64',
        RoundingMode.halfDown: '64',
        RoundingMode.halfEven: '64',
      };
      expected.forEach((mode, text) {
        expect(a.sub(b, 1, mode).toString(), equals(text), reason: '$mode');
      });
    });

    test('exact narrow differences survive', () {
      // Reviewer repro 2 (adapted: fromParts takes a mode):
      // 1088 - 1056 = 32 exactly, representable at prec 1.
      final a = BigDouble.fromParts(
          BigInteger.fromInt(17), 6, 100, RoundingMode.halfEven);
      final b = BigDouble.fromParts(
          BigInteger.fromInt(33), 5, 100, RoundingMode.halfEven);
      for (final mode in RoundingMode.values) {
        expect(a.sub(b, 1, mode).toString(), equals('32'), reason: '$mode');
      }
    });

    test('far-below bits are not lost to cancellation', () {
      // Reviewer repro 3: (2^40 + 2^-12) - 2^40 = 2^-12 exactly.
      final a = BigDouble.fromDouble((1 << 40) + 1 / 4096);
      final b = BigDouble.fromDouble((1 << 40).toDouble());
      for (final mode in RoundingMode.values) {
        expect(a.sub(b, 32, mode).toString(), equals('0.000244140625'),
            reason: '$mode');
      }
    });

    test('ultra-disparate magnitudes resolve without retry storms', () {
      // 1 + 2^-9000000: single lost fraction, so the first window
      // already determines the rounding — no retry, no cap trip.
      final a = BigDouble.fromDouble(1.0);
      final b = BigDouble.fromParts(
          BigInteger.one(), -9000000, 53, RoundingMode.halfEven);
      expect(a.add(b, 53, RoundingMode.halfEven), equals(a));
      expect(a.add(b, 53, RoundingMode.up) == a, isFalse);
    });

    test('deep-but-bounded cancellation still resolves', () {
      // Same shape inside the cap: retries to exactness and back.
      final a = BigDouble.fromDouble(1.0);
      final b = BigDouble.fromParts(
          BigInteger.one(), -4000000, 53, RoundingMode.halfEven);
      expect(a.add(b, 53, RoundingMode.halfEven).toString(), equals('1'));
    });

    test('rational parts honor the budget', () {
      expect(() => BigRational.parse('${'9' * 100001}/1'),
          throwsA(isA<ParseRatioInvalidInteger>()));
      expect(() => BigRational.parse('12/34', maxDigits: 1),
          throwsA(isA<ParseRatioInvalidInteger>()));
      expect(
          BigRational.parse('12/34', maxDigits: 2).toString(), equals('6/17'));
    });
  });
}
