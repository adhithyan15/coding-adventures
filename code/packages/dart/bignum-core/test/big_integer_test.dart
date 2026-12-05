/// Unit tests for [BigInteger], mirroring the reference `lib.rs` suite
/// test-for-test (27 tests), with the `i128` oracle replayed over [BigInt].
library;

import 'package:coding_adventures_bignum_core/bignum_core.dart';
import 'package:test/test.dart';

import 'test_support.dart';

BigInteger factorial(int n) {
  var acc = BigInteger.one();
  for (var i = 2; i <= n; i++) {
    acc = acc * BigInteger.fromInt(i);
  }
  return acc;
}

void main() {
  group('construction and queries', () {
    test('zero is canonical', () {
      final z = BigInteger.zero();
      expect(z.isZero, isTrue);
      expect(z.signum(), equals(0));
      expect(z.numLimbs(), equals(0));
      expect(z.bitLen(), equals(0));
      expect(z.toString(), equals('0'));
      expect(z, equals(big(BigInt.zero)));
      expect(z, equals(BigInteger.fromInt(5).sub(BigInteger.fromInt(5))));
      expect(z, equals(BigInteger.parseRadix('-0', 10)));
      expect(z, equals(BigInteger.parseRadix('+000', 10)));
      expect(z, equals(-BigInteger.zero()));
    });

    test('constructors agree', () {
      expect(BigInteger.fromInt(255).toString(), equals('255'));
      expect(BigInteger.fromInt(-255).toString(), equals('-255'));
      expect(
          BigInteger.fromBigInt(
                  BigInt.parse('340282366920938463463374607431768211455'))
              .toString(),
          equals('340282366920938463463374607431768211455'));
      expect(
          BigInteger.fromBigInt(
                  BigInt.parse('-170141183460469231731687303715884105728'))
              .toString(),
          equals('-170141183460469231731687303715884105728'));
      expect(
          BigInteger.fromBigInt(
                  BigInt.parse('170141183460469231731687303715884105727'))
              .toString(),
          equals('170141183460469231731687303715884105727'));
      expect(BigInteger.fromInt(-9223372036854775808).toString(),
          equals('-9223372036854775808'));
      expect(BigInteger.one().toString(), equals('1'));
      expect(BigInteger.fromInt(-7), equals(big(BigInt.from(-7))));
      expect(BigInteger.fromInt(7), equals(big(BigInt.from(7))));
      expect(
          BigInteger.fromBigInt(BigInt.from(-7)), equals(big(BigInt.from(-7))));
      expect(
          BigInteger.fromBigInt(BigInt.from(7)), equals(big(BigInt.from(7))));
    });

    test('queries report correctly', () {
      final n = BigInteger.fromInt(-42);
      expect(n.isNegative, isTrue);
      expect(n.isPositive, isFalse);
      expect(n.signum(), equals(-1));
      expect(n.abs().toString(), equals('42'));

      final p = BigInteger.fromInt(42);
      expect(p.isPositive, isTrue);
      expect(p.signum(), equals(1));

      expect(BigInteger.fromInt(255).bitLen(), equals(8));
      expect(BigInteger.fromInt(256).bitLen(), equals(9));
      expect(BigInteger.fromInt(1).bitLen(), equals(1));
      expect(
          BigInteger.fromBigInt(BigInt.parse('18446744073709551615')).bitLen(),
          equals(64));
      expect(BigInteger.fromInt(2).pow(96).bitLen(), equals(97));
      expect(BigInteger.fromInt(2).pow(96).numLimbs(), equals(4));
    });
  });

  group('differential vs BigInt oracle', () {
    test('table add sub mul cmp', () {
      final vals = interestingValues();
      for (final a in vals) {
        for (final b in vals) {
          final ba = big(a), bb = big(b);
          expect(ba.compareTo(bb).sign, equals(a.compareTo(b).sign),
              reason: 'cmp $a ? $b');
          final s = a + b;
          if (inI128(s)) {
            expect(ba.add(bb), equals(big(s)), reason: '$a + $b');
          }
          final d = a - b;
          if (inI128(d)) {
            expect(ba.sub(bb), equals(big(d)), reason: '$a - $b');
          }
          final p = a * b;
          if (inI128(p)) {
            expect(ba.mul(bb), equals(big(p)), reason: '$a * $b');
          }
        }
      }
    });

    test('table div rem', () {
      final vals = interestingValues();
      for (final a in vals) {
        for (final b in vals) {
          if (b == BigInt.zero) continue;
          if (a == minI128 && b == -BigInt.one) continue;
          final ba = big(a), bb = big(b);
          final (q, r) = ba.divRem(bb);
          final (eq, er) = truncDivRem(a, b);
          expect(q, equals(big(eq)), reason: '$a / $b quotient');
          expect(r, equals(big(er)), reason: '$a % $b remainder');
          expect(ba.rem(bb), equals(big(er)), reason: '$a rem $b');
          expect(q * bb + r, equals(ba), reason: 'reconstruct $a from q,b,r');
          expect(r.abs() < bb.abs(), isTrue, reason: '|r| < |b| for $a / $b');
        }
      }
    });

    test('random arithmetic', () {
      final rng = mixedSeed('00c0ffee12345678');
      for (var i = 0; i < 20000; i++) {
        final a = rng.nextI128(60);
        final b = rng.nextI128(60);
        final ba = big(a), bb = big(b);
        expect(ba.compareTo(bb).sign, equals(a.compareTo(b).sign));
        expect(ba.add(bb), equals(big(a + b)));
        expect(ba.sub(bb), equals(big(a - b)));
        expect(ba.mul(bb), equals(big(a * b)));
        if (b != BigInt.zero) {
          final (q, r) = ba.divRem(bb);
          final (eq, er) = truncDivRem(a, b);
          expect(q, equals(big(eq)), reason: 'rng $a / $b');
          expect(r, equals(big(er)), reason: 'rng $a % $b');
          expect(q * bb + r, equals(ba));
          expect(r.abs() < bb.abs(), isTrue);
        }
      }
    });

    test('random small divisor', () {
      final rng = mixedSeed('abcdef01');
      for (var i = 0; i < 10000; i++) {
        final a = rng.nextI128(100);
        final b = rng.nextI128(20);
        if (b == BigInt.zero || (a == minI128 && b == -BigInt.one)) {
          continue;
        }
        final (q, r) = big(a).divRem(big(b));
        final (eq, er) = truncDivRem(a, b);
        expect(q, equals(big(eq)), reason: 'small-div $a / $b');
        expect(r, equals(big(er)), reason: 'small-div $a % $b');
      }
    });
  });

  group('beyond 128 bits', () {
    test('factorials match known decimals', () {
      expect(
          factorial(50).toString(),
          equals(
              '30414093201713378043612608166064768844377641568960512000000000000'));
      expect(
          factorial(100).toString(),
          equals(
              '9332621544394415268169923885626670049071596826438162146859296389'
              '5217599993229915608941463976156518286253697920827223758251185210916864'
              '000000000000000000000000'));
    });

    test('powers beyond i128', () {
      expect(BigInteger.fromInt(2).pow(128).toString(),
          equals('340282366920938463463374607431768211456'));
      expect(BigInteger.fromInt(10).pow(50).toString(),
          equals('100000000000000000000000000000000000000000000000000'));
      expect(BigInteger.fromInt(-2).pow(7), equals(big(BigInt.from(-128))));
      expect(BigInteger.fromInt(-2).pow(8), equals(big(BigInt.from(256))));
      expect(BigInteger.zero().pow(0), equals(BigInteger.one()));
      expect(BigInteger.zero().pow(5), equals(BigInteger.zero()));
    });

    test('parse huge then reformat roundtrips', () {
      const s =
          '9332621544394415268169923885626670049071596826438162146859296389'
          '5217599993229915608941463976156518286253697920827223758251185210916864'
          '000000000000000000000000';
      final parsed = BigInteger.parse(s);
      expect(parsed.toString(), equals(s));
      expect(parsed, equals(factorial(100)));
      final neg = '-$s';
      final parsedNeg = BigInteger.parse(neg);
      expect(parsedNeg.toString(), equals(neg));
      expect(parsedNeg, equals(-parsed));
    });

    test('consecutive fibonaccis are coprime', () {
      var a = BigInteger.zero();
      var b = BigInteger.one();
      for (var i = 0; i < 300; i++) {
        final c = a.add(b);
        a = b;
        b = c;
      }
      expect(b.bitLen() > 128, isTrue, reason: 'F(n) should be huge by now');
      expect(a.gcd(b), equals(BigInteger.one()));
      expect(BigInteger.fromInt(48).gcd(BigInteger.fromInt(-36)),
          equals(BigInteger.fromInt(12)));
      expect(BigInteger.fromInt(-48).gcd(BigInteger.fromInt(-36)),
          equals(BigInteger.fromInt(12)));
      expect(
          BigInteger.zero().gcd(BigInteger.zero()), equals(BigInteger.zero()));
      expect(BigInteger.zero().gcd(big(BigInt.from(7))),
          equals(big(BigInt.from(7))));
    });
  });

  group('radix', () {
    test('roundtrip all bases', () {
      final rng = mixedSeed('5eed5eed');
      for (var i = 0; i < 2000; i++) {
        final v = rng.nextI128(110);
        final n = big(v);
        for (final radix in [2, 3, 8, 10, 16, 36]) {
          final s = n.toStringRadix(radix);
          final back = BigInteger.parseRadix(s, radix);
          expect(back, equals(n), reason: 'roundtrip $v in base $radix via $s');
        }
      }
    });

    test('known renderings', () {
      expect(BigInteger.fromInt(255).toStringRadix(16), equals('ff'));
      expect(BigInteger.fromInt(255).toStringRadix(2), equals('11111111'));
      expect(BigInteger.fromInt(-42).toStringRadix(2), equals('-101010'));
      expect(BigInteger.fromInt(35).toStringRadix(36), equals('z'));
      expect(BigInteger.zero().toStringRadix(16), equals('0'));
      expect(BigInteger.parseRadix('FF', 16), equals(big(BigInt.from(255))));
      expect(BigInteger.parseRadix('ff', 16), equals(big(BigInt.from(255))));
      expect(BigInteger.parseRadix('+7B', 16), equals(big(BigInt.from(123))));
    });

    test('parse rejects bad input', () {
      expect(() => BigInteger.parse(''),
          throwsA(equals(const ParseBigIntEmpty())));
      expect(() => BigInteger.parse('-'),
          throwsA(equals(const ParseBigIntEmpty())));
      expect(() => BigInteger.parse('+'),
          throwsA(equals(const ParseBigIntEmpty())));
      expect(() => BigInteger.parse('12x3'),
          throwsA(equals(const ParseBigIntInvalidDigit('x'))));
      expect(() => BigInteger.parse('1 2'),
          throwsA(equals(const ParseBigIntInvalidDigit(' '))));
      expect(() => BigInteger.parseRadix('102', 2),
          throwsA(equals(const ParseBigIntInvalidDigit('2'))));
      expect(() => BigInteger.parseRadix('10', 1),
          throwsA(equals(const ParseBigIntInvalidRadix(1))));
      expect(() => BigInteger.parseRadix('10', 37),
          throwsA(equals(const ParseBigIntInvalidRadix(37))));
      expect(const ParseBigIntInvalidDigit('q').toString(), contains('q'));
      expect(const ParseBigIntEmpty().toString().isNotEmpty, isTrue);
      expect(const ParseBigIntInvalidRadix(99).toString(), contains('99'));
    });
  });

  group('edge cases', () {
    test('operations with zero', () {
      final z = BigInteger.zero();
      final n = big(BigInt.from(12345));
      expect(n.add(z), equals(n));
      expect(z.add(n), equals(n));
      expect(n.sub(z), equals(n));
      expect(z.sub(n), equals(-n));
      expect(n.mul(z), equals(z));
      expect(z.mul(n), equals(z));
      expect(z.divRem(n), equals((BigInteger.zero(), BigInteger.zero())));
      expect(n - n, equals(z));
    });

    test('negatives in every op', () {
      final a = big(BigInt.from(-123456789));
      final b = big(BigInt.from(987654321));
      expect(a + b, equals(big(BigInt.from(-123456789 + 987654321))));
      expect(a - b, equals(big(BigInt.from(-123456789 - 987654321))));
      expect(
          a * b, equals(big(BigInt.from(-123456789) * BigInt.from(987654321))));
      expect(a ~/ b,
          equals(big(BigInt.from(-123456789) ~/ BigInt.from(987654321))));
      expect(a % b, equals(big(BigInt.from(-123456789))));
      expect(-a, equals(big(BigInt.from(123456789))));
      expect(a.abs(), equals(big(BigInt.from(123456789))));
      expect(big(BigInt.from(-5)) + big(BigInt.from(3)),
          equals(big(BigInt.from(-2))));
      expect(big(BigInt.from(-5)) - big(BigInt.from(3)),
          equals(big(BigInt.from(-8))));
      expect(big(BigInt.from(-5)) * big(BigInt.from(3)),
          equals(big(BigInt.from(-15))));
      expect(big(BigInt.from(-17)) ~/ big(BigInt.from(5)),
          equals(big(BigInt.from(-3))));
      expect(big(BigInt.from(-17)) % big(BigInt.from(5)),
          equals(big(BigInt.from(-2))));
      expect(-big(BigInt.from(9)), equals(big(BigInt.from(-9))));
    });

    test('single and multi limb boundaries', () {
      final maxLimb = big(BigInt.from(4294967295));
      expect(maxLimb + big(BigInt.one), equals(big(BigInt.one << 32)));
      expect((maxLimb + big(BigInt.one)).numLimbs(), equals(2));
      expect(big(BigInt.one << 32) - big(BigInt.one), equals(maxLimb));
      expect((big(BigInt.one << 32) - big(BigInt.one)).numLimbs(), equals(1));
      expect(maxLimb * maxLimb,
          equals(big(BigInt.from(4294967295) * BigInt.from(4294967295))));
    });

    test('division correction step paths', () {
      final cases = [
        (BigInteger.fromInt(2).pow(128), BigInteger.fromInt(3).pow(40)),
        (factorial(40), factorial(20)),
        (
          BigInteger.parse('340282366920938463463374607431768211455'),
          BigInteger.parse('18446744073709551616'),
        ),
        (
          BigInteger.parse('100000000000000000000000000000001'),
          BigInteger.parse('99999999999999999999'),
        ),
      ];
      for (final (a, b) in cases) {
        final (q, r) = a.divRem(b);
        expect(q * b + r, equals(a));
        expect(r < b, isTrue);
        expect(r.isNegative, isFalse);
      }
    });

    test('division by zero throws', () {
      expect(
          () => big(BigInt.from(5)).divRem(BigInteger.zero()),
          throwsA(isA<StateError>().having(
              (e) => e.message, 'message', contains('division by zero'))));
    });

    test('rem by zero throws', () {
      expect(
          () => big(BigInt.from(5)).rem(BigInteger.zero()),
          throwsA(isA<StateError>().having(
              (e) => e.message, 'message', contains('division by zero'))));
    });
  });

  group('ordering equality display', () {
    test('ordering across signs', () {
      final xs = [
        big(BigInt.from(-1000000000000)),
        big(-BigInt.one),
        big(BigInt.zero),
        big(BigInt.one),
        big(BigInt.one << 40),
        big(BigInt.one << 80),
      ]..sort();
      expect(
          xs.map((x) => x.toString()).toList(),
          equals([
            '-1000000000000',
            '-1',
            '0',
            '1',
            '1099511627776',
            '1208925819614629174706176',
          ]));
      expect(big(BigInt.from(-5)).compareTo(big(BigInt.from(-4))) < 0, isTrue);
      expect(big(BigInt.from(-4)).compareTo(big(BigInt.zero)) < 0, isTrue);
      expect(big(BigInt.zero).compareTo(big(BigInt.one)) < 0, isTrue);
      expect(big(BigInt.from(7)), equals(big(BigInt.from(7))));
      expect(big(BigInt.from(7)) == big(BigInt.from(-7)), isFalse);
      expect(big(BigInt.from(-5)) <= big(BigInt.from(-4)), isTrue);
      expect(big(BigInt.from(-4)) <= big(BigInt.from(-4)), isTrue);
      expect(big(BigInt.from(0)) >= big(BigInt.from(-1)), isTrue);
      expect(big(BigInt.from(1)) >= big(BigInt.from(1)), isTrue);
      expect(big(BigInt.from(7)) > big(BigInt.from(-7)), isTrue);
    });

    test('hash and eq are consistent', () {
      final set = <BigInteger>{};
      set.add(big(BigInt.from(42)));
      set.add(BigInteger.fromInt(42));
      set.add(big(BigInt.from(6)).mul(big(BigInt.from(7))));
      set.add(big(BigInt.from(-42)));
      expect(set.length, equals(2));
      expect(set.contains(big(BigInt.from(42))), isTrue);
      expect(set.contains(big(BigInt.from(-42))), isTrue);
    });

    test('display forms', () {
      // Dart has no separate debug representation; the everyday form is it.
      expect(big(BigInt.from(-123)).toString(), equals('-123'));
      expect(BigInteger.zero().toString(), equals('0'));
    });

    test('toStringRadix bad radix throws', () {
      expect(
          () => big(BigInt.from(10)).toStringRadix(40),
          throwsA(isA<StateError>().having((e) => e.message, 'message',
              contains('radix must be in 2..=36'))));
    });
  });

  group('identities and oracle', () {
    test('algebraic identities hold', () {
      final rng = mixedSeed('13579bdf');
      for (var i = 0; i < 3000; i++) {
        final a = makeWide(rng);
        final b = makeWide(rng);
        final c = makeWide(rng);
        expect(a + b, equals(b + a));
        expect(a * b, equals(b * a));
        expect((a + b) + c, equals(a + (b + c)));
        expect((a * b) * c, equals(a * (b * c)));
        expect(a * (b + c), equals((a * b) + (a * c)));
        expect(a + (-a), equals(BigInteger.zero()));
        expect(-(-a), equals(a));
        expect(a - b, equals(a + (-b)));
        if (!b.isZero) {
          final (q, r) = a.divRem(b);
          expect(q * b + r, equals(a));
          expect(r.abs() < b.abs(), isTrue);
          if (!r.isZero) {
            expect(r.isNegative, equals(a.isNegative));
          }
        }
      }
    });

    test('matches python arbitrary precision oracle', () {
      final a = BigInteger.parse('123456789012345678901234567890123456789');
      final b = BigInteger.parse('98765432109876543210987654321');
      expect(
          (a * b).toString(),
          equals(
              '12193263113702179522618503273374485596336229233322374638011112635269'));
      final (q, r) = a.divRem(b);
      expect(q.toString(), equals('1249999988'));
      expect(r.toString(), equals('60185185206018518520725308641'));
      final (nq, nr) = (-a).divRem(b);
      expect(nq.toString(), equals('-1249999988'));
      expect(nr.toString(), equals('-60185185206018518520725308641'));
      expect(a.gcd(b).toString(), equals('9'));
      expect(
          BigInteger.fromInt(7).pow(99).toString(),
          equals(
              '462068072803536855906378252728602401551029028414946485847699333055955922805275437143'));
      expect(b.toStringRadix(16), equals('13f20d9c2fff89d38e1c70cb1'));
      expect(b.toStringRadix(36), equals('9kpsz865lt7jkxk0gq9'));
      expect(BigInteger.parseRadix('13f20d9c2fff89d38e1c70cb1', 16), equals(b));
      expect(BigInteger.fromInt(2).pow(200).toStringRadix(36),
          equals('bnklg118comha6gqury14067gur54n8won6guf4'));
    });

    test('tryPow guards oversized results', () {
      final two = BigInteger.fromInt(2);
      try {
        two.tryPow(4000000000, 1 << 20);
        fail('expected PowTooLargeError');
      } on PowTooLargeError catch (e) {
        expect(e.maxBits, equals(1 << 20));
        expect(e.projectedBits > e.maxBits, isTrue);
      }
      expect(two.tryPow(200, 4096), equals(two.pow(200)));
      expect(BigInteger.fromInt(2).tryPow(100, 200), isNotNull);
      expect(() => BigInteger.fromInt(2).tryPow(100, 199),
          throwsA(isA<PowTooLargeError>()));
      expect(BigInteger.one().tryPow(4294967295, 1), equals(BigInteger.one()));
      expect(
          (-BigInteger.one()).tryPow(4294967295, 1), equals(-BigInteger.one()));
      expect(
          BigInteger.zero().tryPow(4294967295, 1), equals(BigInteger.zero()));
      expect(BigInteger.fromInt(999).tryPow(0, 1), equals(BigInteger.one()));
    });
  });
}
