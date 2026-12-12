/// Differential test for [BigDouble.add]/[BigDouble.sub]: random
/// operands against an exact-rational oracle, plus a hardware-`double`
/// cross-check of the oracle itself.
///
/// The oracle path (exact [BigRational] sum, then [BigDouble.fromRational])
/// shares no summation code with the windowed add under test — only the
/// final rounding, which the hardware cross-check pins independently.
/// All sums here are dyadic, so the oracle stays exact end to end.
/// Fixed seed, so the campaign reproduces exactly.
library;

import 'dart:math' show Random;

import 'package:coding_adventures_bignum_core/bignum_core.dart';
import 'package:test/test.dart';

/// Exact sum of two dyadic values as a [BigRational].
BigRational _exactSum(BigInteger ma, int ea, BigInteger mb, int eb) {
  var shift = 0;
  if (ea < 0 && ea < shift) shift = ea;
  if (eb < 0 && eb < shift) shift = eb;
  shift = -shift;
  // Via mul (shl rejects negatives).
  final num = ma
      .mul(BigInteger.one().shl(shift + ea))
      .add(mb.mul(BigInteger.one().shl(shift + eb)));
  final den = BigInteger.one().shl(shift);
  return BigRational(num, den);
}

/// Oracle: correctly-rounded `a + b` via exact rationals. Dyadic
/// inputs only (exact end to end; see the file doc).
BigDouble _oracle(BigRational exact, int prec, RoundingMode mode) =>
    BigDouble.fromRational(exact, prec, mode);

void main() {
  group('float add differential', () {
    test('oracle agrees with hardware doubles', () {
      // Establishes the oracle (and fromRational/div) against IEEE
      // ground truth before using it to judge add/sub.
      final rng = Random(90210);
      for (var i = 0; i < 300; i++) {
        final x = (rng.nextDouble() - 0.5) * 200.0;
        final y = (rng.nextDouble() - 0.5) * 200.0;
        if (x == 0.0 || y == 0.0) continue;
        final a = BigDouble.fromDouble(x);
        final b = BigDouble.fromDouble(y);
        // Exact rationals via the shortest round-trip-free path:
        // doubles are dyadic, so fromParts at full width is exact.
        final exact = _exactFromDoubles(x, y);
        final got = BigDouble.fromRational(exact, 53, RoundingMode.halfEven);
        final want = BigDouble.fromDouble(x + y);
        expect(got == want, isTrue,
            reason: 'oracle/hardware mismatch on $x + $y: got $got want $want');
        expect(a.add(b, 53, RoundingMode.halfEven) == want, isTrue,
            reason: 'lane/hardware mismatch on $x + $y');
      }
    });

    test('add and sub match the exact oracle', () {
      final rng = Random(90211);
      const modes = RoundingMode.values;
      for (var i = 0; i < 3000; i++) {
        // Small mantissas, rich exponent shapes: same-scale,
        // disparate, and cancelling pairs; precs skewed narrow to
        // force the retry paths (plus 53 for the hardware slice).
        final ma = rng.nextInt(1 << 30) - (1 << 29);
        final mb = rng.nextInt(1 << 30) - (1 << 29);
        if (ma == 0 || mb == 0) continue;
        final shape = rng.nextInt(10);
        int ea, eb;
        if (shape < 5) {
          ea = rng.nextInt(21) - 10;
          eb = rng.nextInt(21) - 10;
        } else if (shape < 8) {
          // Cancellation shape: shared prefix, small difference.
          ea = 0;
          eb = 0;
        } else {
          // Disparate magnitudes (bounded: cap path is unit-tested).
          ea = 0;
          eb = -(rng.nextInt(300) + 60);
        }
        var prec = rng.nextInt(64) + 1;
        if (rng.nextBool()) prec = rng.nextInt(8) + 1;
        if (i % 10 == 0) prec = 53;
        final mode = modes[rng.nextInt(modes.length)];

        BigInteger bigA = BigInteger.fromInt(ma);
        BigInteger bigB = BigInteger.fromInt(mb);
        if (shape >= 5 && shape < 8) {
          // Force cancellation: b = -(a + delta), tiny delta.
          bigB = (-bigA).add(BigInteger.fromInt(rng.nextInt(7) - 3));
          if (bigB.isZero) continue;
        }
        final a = BigDouble.fromParts(bigA, ea, 200, RoundingMode.halfEven);
        final b = BigDouble.fromParts(bigB, eb, 200, RoundingMode.halfEven);
        final exact = _exactSum(bigA, ea, bigB, eb);

        final laneAdd = a.add(b, prec, mode);
        final oracleAdd = _oracle(exact, prec, mode);
        expect(laneAdd == oracleAdd, isTrue,
            reason: 'add mismatch: a=$a b=$b prec=$prec mode=$mode: '
                'lane=$laneAdd oracle=$oracleAdd');

        final laneSub = a.sub(b, prec, mode);
        final exactSub = _exactSum(bigA, ea, -bigB, eb);
        final oracleSub = _oracle(exactSub, prec, mode);
        expect(laneSub == oracleSub, isTrue,
            reason: 'sub mismatch: a=$a b=$b prec=$prec mode=$mode: '
                'lane=$laneSub oracle=$oracleSub');
      }
    });
  });
}

/// Exact sum of two hardware doubles as a rational, via integer
/// decomposition (doubles are dyadic, so this is exact).
BigRational _exactFromDoubles(double x, double y) {
  BigRational of(double v) {
    if (v == 0.0) return BigRational.one().sub(BigRational.one());
    var mant = v.abs();
    var exp = 0;
    while (mant != mant.truncateToDouble()) {
      mant *= 2.0;
      exp -= 1;
    }
    while (mant >= 9007199254740992.0) {
      mant /= 2.0;
      exp += 1;
    }
    final m = BigInteger.fromInt(mant.truncate());
    final num = v.isNegative ? -m : m;
    if (exp >= 0) {
      return BigRational(num.shl(exp), BigInteger.one());
    }
    return BigRational(num, BigInteger.one().shl(-exp));
  }

  return of(x).add(of(y));
}
