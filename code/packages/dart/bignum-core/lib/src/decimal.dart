/// An exact base-10 number, built on [BigInteger]. The Dart lane of the
/// `bignum-core` NUM-3 rung: `mantissa × 10^(-scale)`, canonicalized by
/// stripping trailing mantissa zeros (zero is always `(0, 0)`).
library;

import 'big_integer.dart';
import 'rational.dart';

/// How to round when a value cannot be represented exactly at the requested
/// scale. The `half*` modes decide only the exact-halfway case.
enum RoundingMode {
  /// Toward zero — drop the extra digits (truncate).
  down,

  /// Away from zero — round up in magnitude if anything is dropped.
  up,

  /// Toward negative infinity.
  floor,

  /// Toward positive infinity.
  ceiling,

  /// Nearest; ties round away from zero (the schoolbook rule).
  halfUp,

  /// Nearest; ties round toward zero.
  halfDown,

  /// Nearest; ties round to the even neighbor ("banker's rounding").
  halfEven,
}

/// The largest scale magnitude accepted from untrusted input: a security
/// budget bounding every power-of-ten materialization on parsed values.
const int maxScale = 1000000;

/// The hard ceiling every constructor enforces — deliberately wider than
/// [maxScale] so `+ − ×` of two parse-budget operands never trips it.
/// Exported as documented test support (mirrors the in-crate access the
/// reference tests enjoy).
const int internalScaleLimit = 8000000;

/// The error thrown when a string cannot be parsed as a [BigDecimal].
sealed class ParseDecimalError implements Exception {
  const ParseDecimalError();
}

/// The input was empty, or had no digits where digits were required.
final class ParseDecimalEmpty extends ParseDecimalError {
  const ParseDecimalEmpty();

  @override
  bool operator ==(Object other) => other is ParseDecimalEmpty;

  @override
  int get hashCode => 0xdec0;

  @override
  String toString() => 'empty decimal literal';
}

/// The input contained a character that is not part of a decimal literal.
final class ParseDecimalInvalidDigit extends ParseDecimalError {
  const ParseDecimalInvalidDigit();

  @override
  bool operator ==(Object other) => other is ParseDecimalInvalidDigit;

  @override
  int get hashCode => 0xdec1;

  @override
  String toString() => 'invalid character in decimal literal';
}

/// The input had more than one `.`, or more than one `e`/`E`.
final class ParseDecimalMalformedShape extends ParseDecimalError {
  const ParseDecimalMalformedShape();

  @override
  bool operator ==(Object other) => other is ParseDecimalMalformedShape;

  @override
  int get hashCode => 0xdec2;

  @override
  String toString() => "malformed decimal literal (stray '.' or 'e')";
}

/// The exponent did not fit in the supported range.
final class ParseDecimalExponentOverflow extends ParseDecimalError {
  const ParseDecimalExponentOverflow();

  @override
  bool operator ==(Object other) => other is ParseDecimalExponentOverflow;

  @override
  int get hashCode => 0xdec3;

  @override
  String toString() => 'exponent out of range';
}

/// `10^n` as a [BigInteger].
BigInteger _tenPow(int n) => BigInteger.fromInt(10).pow(n);

/// Narrows a non-negative scale difference to the materializable range.
/// Throws a [StateError] carrying the reference panic text on a negative
/// difference (a caller bug) or one past `2^32 - 1`.
int _scaleDiffToU32(BigInt diff) {
  // PROOF (unreachable): every call site passes a maximum-minus-part
  // difference (aligned scales), a guarded non-negative exponent, or an
  // explicitly sign-split value — always >= 0 by construction.
  // coverage:ignore-start
  if (diff < BigInt.zero) {
    throw StateError('internal error: negative scale difference');
  }
  // coverage:ignore-end
  if (diff > BigInt.from(0xFFFFFFFF)) {
    throw StateError(
        'scale difference too large to materialize (over ~4 billion digits)');
  }
  return diff.toInt();
}

/// An arbitrary-precision exact base-10 number: `mantissa × 10^(-scale)`.
final class BigDecimal implements Comparable<BigDecimal> {
  const BigDecimal._(this._mant, this._scale);

  final BigInteger _mant;
  final int _scale;

  /// The value `0`.
  factory BigDecimal.zero() => BigDecimal._(BigInteger.zero(), 0);

  /// The value `1`.
  factory BigDecimal.one() => BigDecimal._(BigInteger.one(), 0);

  /// Builds `mantissa × 10^(-scale)` in canonical form. Throws a [StateError]
  /// if the canonical scale magnitude would exceed the internal ceiling.
  factory BigDecimal.fromParts(BigInteger mant, int scale) {
    final built = BigDecimal.checkedFromParts(mant, scale);
    if (built == null) {
      throw StateError(
          'BigDecimal scale magnitude exceeds the internal ceiling');
    }
    return built;
  }

  /// Builds `mantissa × 10^(-scale)`, or `null` if the canonical scale
  /// magnitude would exceed the internal ceiling.
  static BigDecimal? checkedFromParts(BigInteger mant, int scale) {
    final d = BigDecimal._(mant, scale)._normalized();
    if (BigInt.from(d._scale).abs() > BigInt.from(internalScaleLimit)) {
      return null;
    }
    return d;
  }

  /// Promotes a whole [BigInteger] (scale `0`).
  factory BigDecimal.fromInteger(BigInteger n) => BigDecimal.fromParts(n, 0);

  /// Builds from a primitive integer.
  factory BigDecimal.fromInt(int n) =>
      BigDecimal.fromParts(BigInteger.fromInt(n), 0);

  /// Builds from a wide [BigInt].
  factory BigDecimal.fromBigInt(BigInt n) =>
      BigDecimal.fromParts(BigInteger.fromBigInt(n), 0);

  /// The unscaled integer mantissa (carries the sign).
  BigInteger get mantissa => _mant;

  /// The base-10 scale: the value is `mantissa × 10^(-scale)`.
  int get scale => _scale;

  /// Reduces to canonical form: strips trailing zero digits (lowering the
  /// scale to preserve the value) and pins zero to `(0, 0)`.
  BigDecimal _normalized() {
    if (_mant.isZero) return BigDecimal.zero();
    final ten = BigInteger.fromInt(10);
    var mant = _mant;
    var scale = _scale;
    for (;;) {
      final (q, r) = mant.divRem(ten);
      if (!r.isZero) break;
      mant = q;
      // Saturating decrement: a pathological near-minimum scale must not
      // wrap (the caller's budget check rejects such scales anyway).
      if (scale > -9223372036854775808) scale -= 1;
    }
    return BigDecimal._(mant, scale);
  }

  /// Is this exactly zero?
  bool get isZero => _mant.isZero;

  /// Is this strictly negative?
  bool get isNegative => _mant.isNegative;

  /// Is this strictly positive?
  bool get isPositive => _mant.isPositive;

  /// `-1`, `0`, or `+1` according to the sign.
  int signum() => _mant.signum();

  /// How many significant digits the value carries: the digit count of the
  /// (trailing-zero-free) mantissa, `0` for zero.
  int significantDigits() {
    if (_mant.isZero) return 0;
    return _mant.abs().toString().length;
  }

  /// The absolute value `|this|`.
  BigDecimal abs() => BigDecimal._(_mant.abs(), _scale);

  /// The two mantissas re-expressed at the common (finer) scale, with that
  /// scale. Exact — only appends zeros. Throws a [StateError] when either
  /// gap exceeds [maxScale]: materializing 10^gap is quadratic, and
  /// opposite-extreme scales turn short inputs into minute-long
  /// alignments. (Deliberate hardening beyond the reference, which
  /// budgets only parsing; see the README trust-boundary notes.)
  (BigInteger, BigInteger, int) _alignedMantissas(BigDecimal other) {
    final target = _scale > other._scale ? _scale : other._scale;
    final gapA = target - _scale;
    final gapB = target - other._scale;
    if (gapA > maxScale || gapB > maxScale) {
      throw StateError('scale alignment gap exceeds the cost budget');
    }
    final a = _mant.mul(
        _tenPow(_scaleDiffToU32(BigInt.from(target) - BigInt.from(_scale))));
    final b = other._mant.mul(_tenPow(
        _scaleDiffToU32(BigInt.from(target) - BigInt.from(other._scale))));
    return (a, b, target);
  }

  /// A lossy narrowing to the nearest [double] — the labeled lossy boundary.
  /// Routes through the plain-decimal string and the correctly-rounded float
  /// parser; out-of-range magnitudes saturate exactly as the parser does.
  double toDouble() => double.parse(toString());

  /// The exact value as a [BigRational] — no rounding, no [double] hop.
  /// Throws a [StateError] past [maxScale] (same cost budget as
  /// [_alignedMantissas]).
  BigRational toRational() {
    if (_scale > maxScale || _scale < -maxScale) {
      throw StateError('decimal scale exceeds the conversion budget');
    }
    if (_scale > 0) {
      final denom = _tenPow(_scaleDiffToU32(BigInt.from(_scale)));
      return BigRational(_mant, denom);
    }
    final factor = _tenPow(_scaleDiffToU32(-BigInt.from(_scale)));
    return BigRational.fromInteger(_mant.mul(factor));
  }

  /// The exact base-10 expansion of a rational, when a finite one exists
  /// (the reduced denominator's only prime factors are 2 and 5); `null` for
  /// repeating expansions or scales past the internal budget.
  static BigDecimal? fromRationalExact(BigRational r) {
    final two = BigInteger.fromInt(2);
    final five = BigInteger.fromInt(5);
    var den = r.denominator;
    var twos = 0;
    var fives = 0;
    for (;;) {
      final (q, rem) = den.divRem(two);
      if (rem.isZero) {
        den = q;
        twos += 1;
      } else {
        break;
      }
    }
    for (;;) {
      final (q, rem) = den.divRem(five);
      if (rem.isZero) {
        den = q;
        fives += 1;
      } else {
        break;
      }
    }
    if (den != BigInteger.one()) return null;
    final scale = twos > fives ? twos : fives;
    var mant = r.numerator;
    if (scale > twos) mant = mant.mul(two.pow(scale - twos));
    if (scale > fives) mant = mant.mul(five.pow(scale - fives));
    return BigDecimal.checkedFromParts(mant, scale);
  }

  /// Exact sum: align to the finer scale, add mantissas, renormalize.
  BigDecimal add(BigDecimal other) {
    final (a, b, scale) = _alignedMantissas(other);
    return BigDecimal.fromParts(a.add(b), scale);
  }

  /// Exact difference.
  BigDecimal sub(BigDecimal other) {
    final (a, b, scale) = _alignedMantissas(other);
    return BigDecimal.fromParts(a.sub(b), scale);
  }

  /// Exact product: multiply mantissas, add scales.
  BigDecimal mul(BigDecimal other) {
    final sum = BigInt.from(_scale) + BigInt.from(other._scale);
    // PROOF (unreachable): every stored scale is within +/-8M (all
    // constructors enforce the ceiling), so their sum always fits.
    // coverage:ignore-start
    if (sum < BigInt.from(-9223372036854775808) ||
        sum > BigInt.from(9223372036854775807)) {
      throw StateError('scale overflow in multiplication');
    }
    // coverage:ignore-end
    return BigDecimal.fromParts(_mant.mul(other._mant), sum.toInt());
  }

  /// Raises to a non-negative integer power (exact). Throws a
  /// [StateError] on a negative exponent (unrepresentable in the
  /// reference's `u32` domain).
  BigDecimal pow(int exp) {
    if (exp < 0) {
      throw StateError('pow exponent must be non-negative');
    }
    final product = BigInt.from(_scale) * BigInt.from(exp);
    if (product < BigInt.from(-9223372036854775808) ||
        product > BigInt.from(9223372036854775807)) {
      throw StateError('scale overflow in pow');
    }
    return BigDecimal.fromParts(_mant.pow(exp), product.toInt());
  }

  /// Divides, rounding to exactly [targetScale] places with [mode]. Throws a
  /// [StateError] if [other] is zero.
  BigDecimal divRound(BigDecimal other, int targetScale, RoundingMode mode) {
    final q = checkedDivRound(other, targetScale, mode);
    if (q == null) throw StateError('division by zero');
    return q;
  }

  /// Divides with rounding, or `null` if [other] is zero.
  BigDecimal? checkedDivRound(
      BigDecimal other, int targetScale, RoundingMode mode) {
    if (other.isZero) return null;
    final e = BigInt.from(targetScale) +
        BigInt.from(other._scale) -
        BigInt.from(_scale);
    if (e < BigInt.from(-9223372036854775808) ||
        e > BigInt.from(9223372036854775807)) {
      throw StateError('scale overflow in division');
    }
    final shift = _scaleDiffToU32(e >= BigInt.zero ? e : -e);
    // Fail fast before materializing 10^shift below: fromParts would
    // reject an over-ceiling targetScale anyway (after unbounded
    // work). Compared without .abs() (it wraps on MIN).
    if (targetScale > internalScaleLimit || targetScale < -internalScaleLimit) {
      throw StateError(
          'BigDecimal scale magnitude exceeds the internal ceiling');
    }
    // The shift itself is budgeted like alignment: it combines the
    // target with both operand scales, so it can be huge even for a
    // modest target (same cost family as _alignedMantissas).
    if (shift > maxScale) {
      throw StateError('scale alignment gap exceeds the cost budget');
    }
    final rounded = e >= BigInt.zero
        ? _roundDiv(_mant.mul(_tenPow(shift)), other._mant, mode)
        : _roundDiv(_mant, other._mant.mul(_tenPow(shift)), mode);
    return BigDecimal.fromParts(rounded, targetScale);
  }

  /// Rounds to [targetScale] places with [mode]. Increasing the scale is
  /// exact (a no-op).
  BigDecimal roundToScale(int targetScale, RoundingMode mode) {
    if (targetScale >= _scale) return BigDecimal._(_mant, _scale);
    final drop =
        _scaleDiffToU32(BigInt.from(_scale) - BigInt.from(targetScale));
    // Fail fast before materializing 10^drop below (same rationale
    // as checkedDivRound). Compared without .abs() (MIN would wrap).
    if (targetScale > internalScaleLimit || targetScale < -internalScaleLimit) {
      throw StateError(
          'BigDecimal scale magnitude exceeds the internal ceiling');
    }
    // The drop itself is budgeted like alignment (same cost family
    // as _alignedMantissas).
    if (drop > maxScale) {
      throw StateError('scale alignment gap exceeds the cost budget');
    }
    return BigDecimal.fromParts(
        _roundDiv(_mant, _tenPow(drop), mode), targetScale);
  }

  /// Parses plain (`"123.45"`, `"-0.001"`, `"42"`) and scientific (`"1.5e-3"`)
  /// notation. Whitespace is not trimmed.
  static BigDecimal parse(String s) {
    if (s.isEmpty) throw const ParseDecimalEmpty();
    var i = 0;
    var negative = false;
    if (s.codeUnitAt(0) == 0x2B || s.codeUnitAt(0) == 0x2D) {
      negative = s.codeUnitAt(0) == 0x2D;
      i = 1;
    }
    final rest = s.substring(i);
    final eIndex = rest.indexOf(RegExp('[eE]'));
    final digitsPart = eIndex < 0 ? rest : rest.substring(0, eIndex);
    final expPart = eIndex < 0 ? null : rest.substring(eIndex + 1);
    final dot = digitsPart.indexOf('.');
    final intDigits = dot < 0 ? digitsPart : digitsPart.substring(0, dot);
    final fracDigits = dot < 0 ? '' : digitsPart.substring(dot + 1);
    if (fracDigits.contains('.')) {
      throw const ParseDecimalMalformedShape();
    }
    if (intDigits.isEmpty && fracDigits.isEmpty) {
      throw const ParseDecimalEmpty();
    }
    if (!_isAsciiDigits(intDigits) || !_isAsciiDigits(fracDigits)) {
      throw const ParseDecimalInvalidDigit();
    }
    var exp = 0;
    if (expPart != null) {
      final parsed = int.tryParse(expPart);
      if (parsed == null) {
        if (expPart.isNotEmpty &&
            expPart.codeUnits.every(
                (c) => (c >= 0x30 && c <= 0x39) || c == 0x2B || c == 0x2D)) {
          throw const ParseDecimalExponentOverflow();
        }
        throw const ParseDecimalInvalidDigit();
      }
      exp = parsed;
    }
    var allDigits = intDigits + fracDigits;
    if (negative) allDigits = '-$allDigits';
    BigInteger mant;
    // PROOF (unreachable arm): both-empty inputs are rejected above and
    // both digit groups are validated ASCII digits, so allDigits is always
    // [-]digit+ here (same defensive shape as the reference).
    // coverage:ignore-start
    if (allDigits.isEmpty || allDigits == '-') {
      mant = BigInteger.zero();
    } else {
      // coverage:ignore-end
      try {
        mant = BigInteger.parse(allDigits);
      } on ParseBigIntError {
        // Reachable via ParseBigIntTooLong on over-budget mantissas:
        // surfaced as InvalidDigit to keep decimal parse errors in
        // one hierarchy (fail-closed either way).
        throw const ParseDecimalInvalidDigit();
      }
    }
    final scale = BigInt.from(fracDigits.length) - BigInt.from(exp);
    // frac >= 0 and exp <= maxInt64 pin scale >= -maxInt64, so only the top
    // can overflow (same one-sided reachability as the reference).
    if (scale > BigInt.from(9223372036854775807)) {
      throw const ParseDecimalExponentOverflow();
    }
    // Enforce the strict budget on the *canonical* scale: normalization can
    // push a negative scale further out (e.g. "100e999999" → -1000001).
    final d = BigDecimal.checkedFromParts(mant, scale.toInt());
    if (d == null) throw const ParseDecimalExponentOverflow();
    if (BigInt.from(d._scale).abs() > BigInt.from(maxScale)) {
      throw const ParseDecimalExponentOverflow();
    }
    return d;
  }

  /// Renders in plain decimal notation (never scientific).
  @override
  String toString() {
    if (_mant.isZero) return '0';
    final neg = _mant.isNegative;
    final digits = _mant.abs().toString();
    final String out;
    if (_scale <= 0) {
      out = digits + '0' * BigInt.from(_scale).abs().toInt();
    } else if (digits.length > _scale) {
      final cut = digits.length - _scale;
      out = '${digits.substring(0, cut)}.${digits.substring(cut)}';
    } else {
      out = '0.${'0' * (_scale - digits.length)}$digits';
    }
    return neg ? '-$out' : out;
  }

  @override
  int compareTo(BigDecimal other) {
    // Short-circuit before alignment: different signs, then different
    // decimal exponents, decide without materializing 10^gap (which
    // is quadratic in adversarially opposed scales). On equal
    // exponents the gap is bounded by the held digit counts. (The
    // aligned mantissas stay signed, so the fallback needs no
    // negation.)
    final sa = signum(), sb = other.signum();
    if (sa != sb) return sa.compareTo(sb);
    if (sa == 0) return 0;
    final expA = significantDigits() - 1 - _scale;
    final expB = other.significantDigits() - 1 - other._scale;
    if (expA != expB) {
      return sa > 0 ? expA.compareTo(expB) : expB.compareTo(expA);
    }
    final (a, b, _) = _alignedMantissas(other);
    return a.compareTo(b);
  }

  @override
  bool operator ==(Object other) =>
      other is BigDecimal && other._mant == _mant && other._scale == _scale;

  @override
  int get hashCode => Object.hash(_mant, _scale);

  /// Exact sum (see [add]).
  BigDecimal operator +(BigDecimal other) => add(other);

  /// Exact difference (see [sub]).
  BigDecimal operator -(BigDecimal other) => sub(other);

  /// Exact product (see [mul]).
  BigDecimal operator *(BigDecimal other) => mul(other);

  /// `-this`.
  BigDecimal operator -() => BigDecimal._(-_mant, _scale);

  /// `this < other`.
  bool operator <(BigDecimal other) => compareTo(other) < 0;

  /// `this <= other`.
  bool operator <=(BigDecimal other) => compareTo(other) <= 0;

  /// `this > other`.
  bool operator >(BigDecimal other) => compareTo(other) > 0;

  /// `this >= other`.
  bool operator >=(BigDecimal other) => compareTo(other) >= 0;
}

/// Whether [s] is all ASCII digits (vacuously true when empty).
bool _isAsciiDigits(String s) {
  for (var i = 0; i < s.length; i++) {
    final c = s.codeUnitAt(i);
    if (c < 0x30 || c > 0x39) return false;
  }
  return true;
}

/// Rounds the exact quotient `n / d` (`d != 0`) to the nearest integer under
/// [mode], decided from the truncating quotient and remainder of the
/// magnitudes.
BigInteger _roundDiv(BigInteger n, BigInteger d, RoundingMode mode) {
  final sign = n.signum() * d.signum();
  if (sign == 0) return BigInteger.zero();
  final na = n.abs();
  final da = d.abs();
  final (q, r) = na.divRem(da);
  if (r.isZero) return sign < 0 ? -q : q;
  final twoR = r.mul(BigInteger.fromInt(2));
  final halfCmp = twoR.compareTo(da).sign;
  final qIsOdd = !q.rem(BigInteger.fromInt(2)).isZero;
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
      roundAway = halfCmp >= 0;
    case RoundingMode.halfDown:
      roundAway = halfCmp > 0;
    case RoundingMode.halfEven:
      roundAway = halfCmp > 0 || (halfCmp == 0 && qIsOdd);
  }
  final magnitude = roundAway ? q.add(BigInteger.one()) : q;
  return sign < 0 ? -magnitude : magnitude;
}
