/// Bitwise-operation tests, mirroring `tests/bitwise.rs` (13 tests):
/// every op against the naive bit-vector oracle plus the Lean-definition
/// unit cases and refusals.
library;

import 'package:coding_adventures_bignum_core/bignum_core.dart';
import 'package:test/test.dart';

import 'test_support.dart';

const int _maxInt64 = 9223372036854775807;

BigInteger pow2(int k) => BigInteger.fromInt(2).pow(k);

List<BigInteger> edgeValues() {
  final v = <BigInteger>[BigInteger.zero(), BigInteger.one()];
  for (final k in [
    1,
    2,
    8,
    31,
    32,
    33,
    63,
    64,
    65,
    95,
    96,
    97,
    127,
    128,
    129,
    200
  ]) {
    v.add(pow2(k).sub(BigInteger.one()));
    v.add(pow2(k));
    v.add(pow2(k).add(BigInteger.one()));
  }
  v.add(fromBits(List<bool>.generate(150, (i) => i % 2 == 0)));
  v.add(fromBits(List<bool>.generate(150, (i) => i % 2 == 1)));
  return v;
}

/// A random value with at most [maxBits] bits (short values common).
BigInteger rngValue(LcgMixed rng, int maxBits) {
  final width = (rng.nextU64() % BigInt.from(maxBits + 1)).toInt();
  final bits = List<bool>.generate(
      width, (_) => rng.nextU64() & BigInt.one == BigInt.one);
  return fromBits(bits);
}

List<BigInteger> allSamples() {
  final v = edgeValues();
  final rng = mixedSeed('c0ffee');
  for (var i = 0; i < 60; i++) {
    v.add(rngValue(rng, 300));
  }
  for (var i = 0; i < 4; i++) {
    v.add(rngValue(rng, 4000));
  }
  return v;
}

void main() {
  group('differential vs bit vector', () {
    test('reference round trips', () {
      for (final n in allSamples()) {
        expect(fromBits(toBits(n)), equals(n));
      }
    });

    test('and or xor match reference on all pairs', () {
      final samples = allSamples();
      for (final a in samples) {
        for (final b in samples) {
          final ba = toBits(a), bb = toBits(b);
          expect(a.and(b), equals(fromBits(zipBits(ba, bb, (x, y) => x && y))),
              reason: 'and $a $b');
          expect(a.or(b), equals(fromBits(zipBits(ba, bb, (x, y) => x || y))),
              reason: 'or $a $b');
          expect(a.xor(b), equals(fromBits(zipBits(ba, bb, (x, y) => x != y))),
              reason: 'xor $a $b');
        }
      }
    });

    test('shifts match reference', () {
      const amounts = [0, 1, 2, 7, 31, 32, 33, 63, 64, 65, 96, 100, 129, 5000];
      for (final a in allSamples()) {
        final ba = toBits(a);
        for (final k in amounts) {
          expect(a.shl(k), equals(fromBits(refShl(ba, k))),
              reason: 'shl $a $k');
          expect(a.shr(k), equals(fromBits(refShr(ba, k))),
              reason: 'shr $a $k');
        }
      }
    });

    test('log2 matches reference', () {
      for (final a in allSamples()) {
        expect(a.log2(), equals(refLog2(toBits(a))), reason: 'log2 $a');
      }
    });
  });

  group('lean definitions', () {
    test('small known values', () {
      BigInteger n(int v) => BigInteger.fromInt(v);
      expect(n(12).and(n(10)), equals(n(8)));
      expect(n(12).or(n(10)), equals(n(14)));
      expect(n(12).xor(n(10)), equals(n(6)));
      expect(n(1).shl(100), equals(pow2(100)));
      expect(pow2(100).shr(100), equals(n(1)));
      expect(pow2(100).shr(101), equals(n(0)));
    });

    test('identities and zero', () {
      final z = BigInteger.zero();
      for (final a in allSamples()) {
        expect(a.and(z), equals(z));
        expect(a.or(z), equals(a));
        expect(a.xor(z), equals(a));
        expect(a.xor(a).isZero, isTrue);
        expect(a.and(a), equals(a));
        expect(a.or(a), equals(a));
        expect(a.shl(0), equals(a));
        expect(a.shr(0), equals(a));
        expect(a.shl(77).shr(77), equals(a));
        expect(a.shl(77), equals(a.mul(pow2(77))));
        expect(a.shr(45), equals(a.div(pow2(45))));
      }
    });

    test('results are normalized', () {
      final hi = pow2(200).add(BigInteger.one());
      final lo = BigInteger.one();
      expect(hi.xor(pow2(200)), equals(lo));
      expect(hi.and(lo), equals(lo));
      expect(hi.and(pow2(200)), equals(pow2(200)));
      expect(pow2(64).shr(64).numLimbs(), equals(1));
      expect(pow2(64).shr(33), equals(pow2(31)));
      expect(pow2(32).shl(0).numLimbs(), equals(2));
    });

    test('log2 values', () {
      BigInteger n(int v) => BigInteger.fromInt(v);
      expect(n(0).log2(), equals(0));
      expect(n(1).log2(), equals(0));
      expect(n(2).log2(), equals(1));
      expect(n(3).log2(), equals(1));
      expect(n(255).log2(), equals(7));
      expect(n(256).log2(), equals(8));
      expect(pow2(1000).log2(), equals(1000));
      expect(pow2(1000).sub(n(1)).log2(), equals(999));
    });

    test('huge right shift is zero without allocating', () {
      expect(pow2(200).shr(_maxInt64).isZero, isTrue);
      expect(BigInteger.zero().shr(_maxInt64).isZero, isTrue);
    });
  });

  group('refusals', () {
    test('negative operands are refused', () {
      final neg = BigInteger.fromInt(-5);
      final pos = BigInteger.fromInt(5);
      const e = BitwiseNegativeOperand();
      expect(() => neg.and(pos), throwsA(equals(e)));
      expect(() => pos.and(neg), throwsA(equals(e)));
      expect(() => neg.or(pos), throwsA(equals(e)));
      expect(() => pos.or(neg), throwsA(equals(e)));
      expect(() => neg.xor(pos), throwsA(equals(e)));
      expect(() => pos.xor(neg), throwsA(equals(e)));
      expect(() => neg.shl(1), throwsA(equals(e)));
      expect(() => neg.shr(1), throwsA(equals(e)));
      expect(() => neg.tryShl(1, 100), throwsA(equals(e)));
      expect(() => neg.log2(), throwsA(equals(e)));
    });

    test('bounded shift checks projected size', () {
      final a = BigInteger.fromInt(3);
      expect(a.tryShl(10, 12), equals(a.shl(10)));
      expect(
          () => a.tryShl(11, 12),
          throwsA(equals(
              const BitwiseResultTooLarge(projectedBits: 13, maxBits: 12))));
      expect(() => a.tryShl(_maxInt64, 1 << 20),
          throwsA(isA<BitwiseResultTooLarge>()));
      expect(BigInteger.zero().tryShl(_maxInt64, 1).isZero, isTrue);
    });

    test('error display is informative', () {
      expect(
          const BitwiseNegativeOperand().toString(), contains('non-negative'));
      const e = BitwiseResultTooLarge(projectedBits: 13, maxBits: 12);
      expect(e.toString(), contains('13'));
      expect(e.toString(), contains('12'));
    });

    test('unrepresentable shift is a typed error without allocating', () {
      final a = BigInteger.fromInt(3);
      expect(() => a.tryShl(_maxInt64, _maxInt64 ~/ 2),
          throwsA(isA<BitwiseResultTooLarge>()));
      // The reference's 32-bit-only `shl` usize arm has no Dart counterpart:
      // a Dart shift count is already an `int`, so the limb count always fits.
      expect(BigInteger.zero().shl(_maxInt64).isZero, isTrue);
    });
  });
}
