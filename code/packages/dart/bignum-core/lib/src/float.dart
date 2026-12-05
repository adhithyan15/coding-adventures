/// An arbitrary-precision binary float that knows its own accuracy. The
/// Dart lane of the `bignum-core` NUM-4 rung: `mantissa × 2^exponent` with a
/// carried precision, correctly rounded under a stated [RoundingMode].
library;

import 'dart:typed_data';

import 'big_integer.dart';
import 'decimal.dart';
import 'rational.dart';

/// The largest working precision (in mantissa bits) a [BigDouble] may carry.
const int maxPrecision = 1000000;

/// The largest magnitude a [BigDouble]'s base-2 exponent may take.
const int maxExponent = 1 << 62;

/// The largest `|exponent|` for which [BigDouble.toDecimal] materializes the
/// exact decimal.
const int _maxDecimalExponent = 8000000;

/// Extra low-order bits kept during a rounded operation so the round/sticky
/// decision is exact.
const int _guard = 3;

/// Minimum Dart integer (the `i64` range floor, used as the zero sentinel).
const int _minInt64 = -9223372036854775808;

/// Narrows a computed exponent (carried exactly) into the stored field,
/// enforcing the [maxExponent] budget. Throws a [StateError] — never
/// truncates — when out of range.
int _fitExp(BigInt e) {
  if (e.abs() > BigInt.from(maxExponent)) {
    throw StateError('BigDouble exponent $e is out of range '
        '(|exponent| must be ≤ MAX_EXPONENT = $maxExponent)');
  }
  return e.toInt();
}

/// `2^k` as a [BigInteger].
BigInteger _pow2(int k) {
  // PROOF (unreachable): every call site passes a precision-, guard-, or
  // mantissa-width-bounded shift (all far below 2^32); the gap that could
  // exceed it short-circuits on bit length before narrowing to `int`.
  // coverage:ignore-start
  if (k > 0xFFFFFFFF) {
    throw StateError('bit shift exceeds the supported range');
  }
  // coverage:ignore-end
  return BigInteger.fromInt(2).pow(k);
}

/// Left-shifts a magnitude by `k` bits (exact).
BigInteger _shl(BigInteger mag, int k) => k == 0 ? mag : mag.mul(_pow2(k));

/// Right-shifts a non-negative magnitude by `k` bits, returning the shifted
/// value and whether any set bits fell off (the sticky flag). Takes the gap
/// exactly (it can exceed `int`) and short-circuits past the mantissa width
/// before narrowing, exactly like the reference.
(BigInteger, bool) _shrSticky(BigInteger mag, BigInt k) {
  // PROOF (unreachable): all callers pass k >= 1 (explicit 1s, or a strictly
  // positive exponent gap); same defensive shape as the reference.
  // coverage:ignore-start
  if (k == BigInt.zero) return (mag, false);
  // coverage:ignore-end
  if (k >= BigInt.from(mag.bitLen())) {
    return (BigInteger.zero(), !mag.isZero);
  }
  final (q, r) = mag.divRem(_pow2(k.toInt()));
  return (q, !r.isZero);
}

/// Rounds `sign · mag · 2^exp` (plus an extra [sticky] flag for bits already
/// dropped below `exp`) to exactly [prec] significant bits under [mode].
/// This is the one place rounding happens.
(BigInteger, int) _roundMagnitude(bool negative, BigInteger mag, BigInt exp,
    bool sticky, int prec, RoundingMode mode) {
  if (mag.isZero) return (BigInteger.zero(), 0);
  final bl = mag.bitLen();
  if (bl <= prec) {
    final pad = prec - bl;
    var m = _shl(mag, pad);
    var e = exp - BigInt.from(pad);
    if (sticky && _directedRoundsAway(mode, negative)) {
      m = m.add(BigInteger.one());
      if (m.bitLen() > prec) {
        m = _shrSticky(m, BigInt.one).$1;
        e += BigInt.one;
      }
    }
    return (_applySign(m, negative), _fitExp(e));
  }

  final drop = bl - prec;
  final (q, rem) = mag.divRem(_pow2(drop));
  final roundUp = _decideRoundUp(rem, drop, sticky, q, mode, negative);
  var qq = roundUp ? q.add(BigInteger.one()) : q;
  var e = exp + BigInt.from(drop);
  if (qq.bitLen() > prec) {
    qq = _shrSticky(qq, BigInt.one).$1;
    e += BigInt.one;
  }
  return (_applySign(qq, negative), _fitExp(e));
}

/// Would [mode] round a value with something below the last kept bit away
/// from zero?
bool _directedRoundsAway(RoundingMode mode, bool negative) {
  switch (mode) {
    case RoundingMode.up:
      return true;
    case RoundingMode.ceiling:
      return !negative;
    case RoundingMode.floor:
      return negative;
    case RoundingMode.down:
    case RoundingMode.halfUp:
    case RoundingMode.halfDown:
    case RoundingMode.halfEven:
      return false;
  }
}

/// Decides whether the truncated quotient [q] should be incremented, given
/// the dropped field [rem] (the low [drop] bits), the bits already dropped
/// below that field, and the mode.
bool _decideRoundUp(BigInteger rem, int drop, bool externalSticky, BigInteger q,
    RoundingMode mode, bool negative) {
  if (!externalSticky && rem.isZero) return false;
  switch (mode) {
    case RoundingMode.down:
      return false;
    case RoundingMode.up:
      return true;
    case RoundingMode.floor:
      return negative;
    case RoundingMode.ceiling:
      return !negative;
    case RoundingMode.halfUp:
    case RoundingMode.halfDown:
    case RoundingMode.halfEven:
      final half = _pow2(drop - 1);
      final cmp = rem.compareTo(half);
      if (cmp < 0) return false;
      if (cmp > 0) return true;
      if (externalSticky) return true;
      switch (mode) {
        case RoundingMode.halfUp:
          return true;
        case RoundingMode.halfDown:
          return false;
        default:
          return !q.rem(BigInteger.fromInt(2)).isZero;
      }
  }
}

BigInteger _applySign(BigInteger mag, bool negative) => negative ? -mag : mag;

int _checkPrec(int prec) {
  if (prec < 1) {
    throw StateError('BigDouble precision must be at least 1 bit');
  }
  if (prec > maxPrecision) {
    throw StateError('BigDouble precision exceeds MAX_PRECISION');
  }
  return prec;
}

/// Rounds a signed magnitude to a [BigDouble] of the given precision.
BigDouble _roundToBigdouble(bool negative, BigInteger mag, BigInt exp,
    bool sticky, int prec, RoundingMode mode) {
  final (mant, e) = _roundMagnitude(negative, mag, exp, sticky, prec, mode);
  return BigDouble._(mant, e, prec);
}

/// Floor of the integer square root of a non-negative [BigInteger], by
/// Newton's method converging from above.
BigInteger _isqrt(BigInteger n) {
  // PROOF (unreachable): the only caller (`sqrt`) returns early on zero and
  // scales the radicand past 1 bit, so `n > 1` always (same defensive shape
  // as the reference).
  if (n.isZero) return BigInteger.zero(); // coverage:ignore-line
  final one = BigInteger.one();
  if (n.compareTo(one) <= 0) return one; // coverage:ignore-line
  final two = BigInteger.fromInt(2);
  var x = _pow2((n.bitLen() + 1) ~/ 2);
  for (;;) {
    final y = x.add(n.div(x)).div(two);
    if (y.compareTo(x) >= 0) break;
    x = y;
  }
  return x;
}

/// An arbitrary-precision binary floating-point number:
/// `mantissa × 2^exponent`, carrying the significant-bit count it is
/// trustworthy to.
final class BigDouble implements Comparable<BigDouble> {
  const BigDouble._(this._mant, this._exp, this._prec);

  final BigInteger _mant;
  final int _exp;
  final int _prec;

  /// The value `0`, carried at [prec] bits.
  factory BigDouble.zero(int prec) =>
      BigDouble._(BigInteger.zero(), 0, _checkPrec(prec));

  /// The value `1`, carried at [prec] bits.
  factory BigDouble.one(int prec) =>
      BigDouble.fromBigInteger(BigInteger.one(), prec, RoundingMode.halfEven);

  /// Builds `mantissa × 2^exponent`, rounded to [prec] bits under [mode].
  factory BigDouble.fromParts(
      BigInteger mant, int exp, int prec, RoundingMode mode) {
    final checked = _checkPrec(prec);
    final negative = mant.isNegative;
    final (m, e) = _roundMagnitude(
        negative, mant.abs(), BigInt.from(exp), false, checked, mode);
    return BigDouble._(m, e, checked);
  }

  /// Promotes an exact integer at [prec] bits (rounding only past [prec]
  /// significant bits).
  factory BigDouble.fromBigInteger(BigInteger n, int prec, RoundingMode mode) =>
      BigDouble.fromParts(n, 0, prec, mode);

  /// Builds from a primitive integer at `prec = 64` bits (every `int` exact).
  factory BigDouble.fromInt(int n) => BigDouble.fromBigInteger(
      BigInteger.fromInt(n), 64, RoundingMode.halfEven);

  /// Converts a [double] exactly (a `double` already is a binary float),
  /// carried at 53 bits. Throws a [StateError] on a non-finite input.
  factory BigDouble.fromDouble(double x) {
    if (!x.isFinite) {
      throw StateError('BigDouble::from_f64 requires a finite value');
    }
    if (x == 0.0) return BigDouble.zero(53);
    final bytes = ByteData(8)..setFloat64(0, x);
    final bits = bytes.getUint64(0);
    final negative = bits < 0;
    final biased = ((bits >> 52) & 0x7ff).toInt();
    final frac = bits & 0x000FFFFFFFFFFFFF;
    final int mantU, exp;
    if (biased == 0) {
      mantU = frac;
      exp = -1074;
    } else {
      mantU = (1 << 52) | frac;
      exp = biased - 1075;
    }
    final mant = _applySign(BigInteger.fromInt(mantU), negative);
    return BigDouble.fromParts(mant, exp, 53, RoundingMode.halfEven);
  }

  /// Re-rounds this value to a different precision under [mode].
  BigDouble withPrecision(int prec, RoundingMode mode) =>
      BigDouble.fromParts(_mant, _exp, prec, mode);

  /// Promotes an exact rational, correctly rounded to [prec] bits: both
  /// parts enter exactly, then divide at [prec] bits.
  factory BigDouble.fromRational(BigRational r, int prec, RoundingMode mode) {
    final checked = _checkPrec(prec);
    if (r.numerator.isZero) return BigDouble.zero(checked);
    // Non-zero parts have bit length >= 1, so only the top of the
    // reference's clamp(1, MAX_PRECISION) can bind.
    var np = r.numerator.bitLen();
    if (np > maxPrecision) np = maxPrecision;
    var dp = r.denominator.bitLen();
    if (dp > maxPrecision) dp = maxPrecision;
    final n = BigDouble.fromBigInteger(r.numerator, np, mode);
    final d = BigDouble.fromBigInteger(r.denominator, dp, mode);
    return n.div(d, checked, mode);
  }

  /// The signed significand.
  BigInteger get mantissa => _mant;

  /// The base-2 exponent (`value = mantissa × 2^exponent`).
  int get exponent => _exp;

  /// The working precision, in significant bits.
  int get precision => _prec;

  /// Is this exactly zero?
  bool get isZero => _mant.isZero;

  /// Is this strictly negative?
  bool get isNegative => _mant.isNegative;

  /// Is this strictly positive?
  bool get isPositive => _mant.isPositive;

  /// `-1`, `0`, or `+1` according to the sign.
  int signum() => _mant.signum();

  /// The absolute value, at the same precision.
  BigDouble abs() => BigDouble._(_mant.abs(), _exp, _prec);

  /// The negation, at the same precision.
  BigDouble neg() => BigDouble._(-_mant, _exp, _prec);

  /// The most-significant-bit position (`floor(log2(|this|))`); the minimum
  /// integer for zero.
  BigInt _msbPosition() {
    // PROOF (unreachable): `add` returns early on zero operands and
    // `valueCmp` settles zero cases before magnitude comparison — both
    // callers guarantee non-zero.
    // coverage:ignore-start
    if (_mant.isZero) return BigInt.from(_minInt64);
    // coverage:ignore-end
    return BigInt.from(_exp) + BigInt.from(_mant.bitLen()) - BigInt.one;
  }

  /// Correctly-rounded sum, to [prec] bits under [mode]. Operands align to a
  /// window holding `prec + guard` bits; anything further down folds into a
  /// sticky bit, so the cost is `O(prec)`, not `O(exponent gap)`.
  BigDouble add(BigDouble other, int prec, RoundingMode mode) {
    final checked = _checkPrec(prec);
    if (isZero) return other.withPrecision(checked, mode);
    if (other.isZero) return withPrecision(checked, mode);
    final top = _msbPosition() > other._msbPosition()
        ? _msbPosition()
        : other._msbPosition();
    final keepExp = top + BigInt.one - BigInt.from(checked + _guard + 1);
    final (ca, sa) = _contributionAt(keepExp);
    final (cb, sb) = other._contributionAt(keepExp);
    final summed = ca.add(cb);
    final negative = summed.isNegative;
    var mag = summed.abs();
    // A lost fraction carries its own operand's sign: same-sign-as-result is
    // an ordinary sticky; opposite-sign is a borrow, rewritten as
    // `(|summed| − 1) + (1 − f)`.
    var sticky = false;
    final lost = [sa, sb];
    final negOps = [_mant.isNegative, other._mant.isNegative];
    for (var i = 0; i < 2; i++) {
      if (!lost[i]) continue;
      if (negOps[i] == negative || mag.isZero) {
        sticky = true;
      } else {
        mag = mag.sub(BigInteger.one());
        sticky = true;
      }
    }
    return _roundToBigdouble(negative, mag, keepExp, sticky, checked, mode);
  }

  /// Correctly-rounded difference.
  BigDouble sub(BigDouble other, int prec, RoundingMode mode) =>
      add(other.neg(), prec, mode);

  /// This value's mantissa expressed at exponent [keepExp], with a sticky
  /// flag for bits shifted off.
  (BigInteger, bool) _contributionAt(BigInt keepExp) {
    final negative = _mant.isNegative;
    final mag = _mant.abs();
    final exp = BigInt.from(_exp);
    if (exp >= keepExp) {
      // Left-shift distance is at most `prec + guard` by construction, so it
      // always fits `int`.
      return (_applySign(_shl(mag, (exp - keepExp).toInt()), negative), false);
    }
    final gap = keepExp - exp;
    // The gap can exceed `int`; `_shrSticky` short-circuits past the
    // mantissa width before narrowing, exactly like the reference.
    final (shifted, sticky) = _shrSticky(mag, gap);
    return (_applySign(shifted, negative), sticky);
  }

  /// Correctly-rounded product: the mantissa product is exact; only the
  /// final round can lose anything.
  BigDouble mul(BigDouble other, int prec, RoundingMode mode) {
    final checked = _checkPrec(prec);
    if (isZero || other.isZero) return BigDouble.zero(checked);
    final negative = _mant.isNegative != other._mant.isNegative;
    final mag = _mant.abs().mul(other._mant.abs());
    final exp = BigInt.from(_exp) + BigInt.from(other._exp);
    return _roundToBigdouble(negative, mag, exp, false, checked, mode);
  }

  /// Correctly-rounded quotient. Throws a [StateError] if [other] is zero.
  BigDouble div(BigDouble other, int prec, RoundingMode mode) {
    final q = checkedDiv(other, prec, mode);
    if (q == null) throw StateError('division by zero');
    return q;
  }

  /// Correctly-rounded quotient, or `null` if [other] is zero.
  BigDouble? checkedDiv(BigDouble other, int prec, RoundingMode mode) {
    final checked = _checkPrec(prec);
    if (other.isZero) return null;
    if (isZero) return BigDouble.zero(checked);
    final negative = _mant.isNegative != other._mant.isNegative;
    final na = _mant.abs();
    final nb = other._mant.abs();
    final want = checked + _guard + 1;
    var shift = want - (na.bitLen() - nb.bitLen());
    if (shift < 0) shift = 0;
    final (q, r) = _shl(na, shift).divRem(nb);
    final exp =
        BigInt.from(_exp) - BigInt.from(other._exp) - BigInt.from(shift);
    return _roundToBigdouble(negative, q, exp, !r.isZero, checked, mode);
  }

  /// The correctly-rounded square root. Throws a [StateError] on a negative
  /// value.
  BigDouble sqrt(int prec, RoundingMode mode) {
    final checked = _checkPrec(prec);
    if (isNegative) {
      throw StateError('sqrt of a negative BigDouble');
    }
    if (isZero) return BigDouble.zero(checked);
    // Make the exponent even so it halves cleanly.
    var m = _mant;
    var e = _exp;
    if (e % 2 != 0) {
      m = _shl(m, 1);
      e -= 1;
    }
    // Scale up (by an even shift) so isqrt yields ~prec+guard bits.
    var s = 2 * (checked + _guard + 1) - m.bitLen();
    if (s < 0) s = 0;
    if (s % 2 != 0) s += 1;
    final radicand = _shl(m, s);
    final root = _isqrt(radicand);
    final sticky = root.mul(root) != radicand;
    final resultExp = BigInt.from(e ~/ 2) - BigInt.from(s ~/ 2);
    return _roundToBigdouble(false, root, resultExp, sticky, checked, mode);
  }

  /// Compares by real value, independent of the stored precision.
  int _valueCmp(BigDouble other) {
    final sa = signum();
    final sb = other.signum();
    if (sa != sb) return sa.compareTo(sb);
    if (sa == 0) return 0;
    final mag = _cmpMagnitude(other);
    return sa < 0 ? -mag : mag;
  }

  /// Compares `|this|` and `|other|` (both non-zero): the leading-bit check
  /// settles different scales; ties align and compare mantissas.
  int _cmpMagnitude(BigDouble other) {
    final pa = _msbPosition();
    final pb = other._msbPosition();
    if (pa != pb) return pa.compareTo(pb);
    // Equal leading-bit positions pin the exponents within a mantissa width
    // of each other, so both differences below fit `int`.
    final e = _exp < other._exp ? _exp : other._exp;
    final a = _shl(_mant.abs(), _exp - e);
    final b = _shl(other._mant.abs(), other._exp - e);
    return a.compareTo(b);
  }

  /// The exact value as a [BigDecimal], or `null` if the exponent is so
  /// extreme the exact decimal would exceed the budget. Exact because every
  /// binary fraction terminates in base 10.
  BigDecimal? toDecimal() {
    if (BigInt.from(_exp).abs() > BigInt.from(_maxDecimalExponent)) {
      return null;
    }
    if (_exp >= 0) {
      final scaled = _shl(_mant.abs(), _exp);
      return BigDecimal.fromInteger(_applySign(scaled, _mant.isNegative));
    }
    final k = -_exp;
    final fiveK = BigInteger.fromInt(5).pow(k);
    final num = _applySign(_mant.abs().mul(fiveK), _mant.isNegative);
    return BigDecimal.checkedFromParts(num, k);
  }

  /// A lossy narrowing to [double] (nearest, ties to even). Goes through the
  /// exact decimal string and the correctly-rounded parser; extreme
  /// exponents saturate to `±infinity`/`0.0`.
  double toDouble() {
    if (isZero) return 0.0;
    final dec = toDecimal();
    if (dec != null) {
      final parsed = double.tryParse(dec.toString());
      if (parsed != null) return parsed;
    }
    final sign = _mant.isNegative ? -1.0 : 1.0;
    return _exp > 0 ? sign * double.infinity : sign * 0.0;
  }

  /// Renders the exact decimal value when the exponent is within range,
  /// otherwise a `mantissap exponent` binary form.
  @override
  String toString() {
    final dec = toDecimal();
    if (dec != null) return dec.toString();
    return '${_mant.toString()}p$_exp';
  }

  @override
  int compareTo(BigDouble other) => _valueCmp(other);

  @override
  bool operator ==(Object other) => other is BigDouble && _valueCmp(other) == 0;

  /// Value-consistent hash: equal values share the odd-mantissa canonical
  /// pair `(odd |mant|, adjusted exp)` (zero hashes as a constant), whatever
  /// precision each carries.
  @override
  int get hashCode {
    if (_mant.isZero) return 0xd061e;
    var m = _mant.abs();
    var e = BigInt.from(_exp);
    final two = BigInteger.fromInt(2);
    while (m.rem(two).isZero) {
      m = m.div(two);
      e += BigInt.one;
    }
    return Object.hash(m, e.toInt());
  }

  /// `this < other` (by real value).
  bool operator <(BigDouble other) => _valueCmp(other) < 0;

  /// `this <= other` (by real value).
  bool operator <=(BigDouble other) => _valueCmp(other) <= 0;

  /// `this > other` (by real value).
  bool operator >(BigDouble other) => _valueCmp(other) > 0;

  /// `this >= other` (by real value).
  bool operator >=(BigDouble other) => _valueCmp(other) >= 0;
}
