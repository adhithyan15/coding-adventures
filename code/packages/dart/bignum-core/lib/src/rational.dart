/// An exact fraction, built on [BigInteger]. The Dart lane of the
/// `bignum-core` NUM-2 rung: numerator and denominator kept in the one
/// canonical form (lowest terms, sign in the numerator, zero is `0/1`).
library;

import 'big_integer.dart';
import 'decimal.dart';
import 'float.dart';

/// The error thrown when a string cannot be parsed as a [BigRational].
sealed class ParseRatioError implements Exception {
  const ParseRatioError();
}

/// The input was empty, or a side of the `/` was empty.
final class ParseRatioEmpty extends ParseRatioError {
  const ParseRatioEmpty();

  @override
  bool operator ==(Object other) => other is ParseRatioEmpty;

  @override
  int get hashCode => 0x2a110;

  @override
  String toString() => 'empty numerator or denominator';
}

/// The numerator or denominator was not a valid base-10 integer.
final class ParseRatioInvalidInteger extends ParseRatioError {
  const ParseRatioInvalidInteger();

  @override
  bool operator ==(Object other) => other is ParseRatioInvalidInteger;

  @override
  int get hashCode => 0x2a111;

  @override
  String toString() => 'numerator or denominator is not an integer';
}

/// The input had more than one `/`.
final class ParseRatioTooManySlashes extends ParseRatioError {
  const ParseRatioTooManySlashes();

  @override
  bool operator ==(Object other) => other is ParseRatioTooManySlashes;

  @override
  int get hashCode => 0x2a112;

  @override
  String toString() => "more than one '/' in rational literal";
}

/// The denominator parsed to zero.
final class ParseRatioZeroDenominator extends ParseRatioError {
  const ParseRatioZeroDenominator();

  @override
  bool operator ==(Object other) => other is ParseRatioZeroDenominator;

  @override
  int get hashCode => 0x2a113;

  @override
  String toString() => 'denominator is zero';
}

/// An arbitrary-precision exact rational number: a [BigInteger] numerator
/// over a strictly positive [BigInteger] denominator, always in lowest terms.
final class BigRational implements Comparable<BigRational> {
  const BigRational._(this._num, this._den);

  final BigInteger _num;
  final BigInteger _den;

  /// The fraction `0/1`.
  factory BigRational.zero() =>
      BigRational._(BigInteger.zero(), BigInteger.one());

  /// The fraction `1/1`.
  factory BigRational.one() =>
      BigRational._(BigInteger.one(), BigInteger.one());

  /// Builds a fraction from a numerator and denominator, reduced to canonical
  /// form. Throws a [StateError] carrying the reference panic text if [den]
  /// is zero.
  factory BigRational(BigInteger num, BigInteger den) {
    final built = BigRational.checkedNew(num, den);
    if (built == null) {
      throw StateError('BigRational denominator must be non-zero');
    }
    return built;
  }

  /// Builds a fraction, or `null` if [den] is zero. Canonicalizes: sign onto
  /// the numerator, lowest terms via gcd, zero collapses to `0/1`.
  static BigRational? checkedNew(BigInteger num, BigInteger den) {
    if (den.isZero) return null;
    final BigInteger n, d;
    if (den.isNegative) {
      n = -num;
      d = -den;
    } else {
      n = num;
      d = den;
    }
    final g = n.gcd(d);
    return BigRational._(n.div(g), d.div(g));
  }

  /// Builds a fraction directly from two primitive integers.
  factory BigRational.fromInts(int num, int den) =>
      BigRational(BigInteger.fromInt(num), BigInteger.fromInt(den));

  /// Promotes a whole [BigInteger] to the fraction `n/1`.
  factory BigRational.fromInteger(BigInteger n) =>
      BigRational._(n, BigInteger.one());

  /// Promotes a primitive integer to `n/1`.
  factory BigRational.fromInt(int n) =>
      BigRational.fromInteger(BigInteger.fromInt(n));

  /// Promotes a wide [BigInt] to `n/1`.
  factory BigRational.fromBigInt(BigInt n) =>
      BigRational.fromInteger(BigInteger.fromBigInt(n));

  /// The numerator (carries the fraction's sign).
  BigInteger get numerator => _num;

  /// The denominator (always strictly positive).
  BigInteger get denominator => _den;

  /// Is this exactly zero (`0/1`)?
  bool get isZero => _num.isZero;

  /// Is this a whole number (denominator `1`)?
  bool get isInteger => _den == BigInteger.one();

  /// Is this strictly less than zero?
  bool get isNegative => _num.isNegative;

  /// Is this strictly greater than zero?
  bool get isPositive => _num.isPositive;

  /// `-1`, `0`, or `+1` according to the sign.
  int signum() => _num.signum();

  /// A lossy narrowing to the nearest [double] (round-half-even) — the
  /// labeled lossy boundary. Goes through [BigDouble] at guard-bit width so
  /// the result is correctly rounded; out-of-range magnitudes saturate.
  double toDouble() {
    if (_num.isZero) return 0.0;
    // Non-zero parts have bit length >= 1, so only the top of the
    // reference's clamp(1, MAX_PRECISION) can bind.
    var np = _num.bitLen();
    if (np > maxPrecision) np = maxPrecision;
    var dp = _den.bitLen();
    if (dp > maxPrecision) dp = maxPrecision;
    final n = BigDouble.fromBigInteger(_num, np, RoundingMode.halfEven);
    final d = BigDouble.fromBigInteger(_den, dp, RoundingMode.halfEven);
    return n.div(d, 64, RoundingMode.halfEven).toDouble();
  }

  /// The absolute value `|this|`.
  BigRational abs() => BigRational._(_num.abs(), _den);

  /// The reciprocal `1/this`. Throws a [StateError] on zero.
  BigRational recip() {
    final r = checkedRecip();
    if (r == null) throw StateError('cannot take the reciprocal of zero');
    return r;
  }

  /// The reciprocal `1/this`, or `null` if zero.
  BigRational? checkedRecip() {
    if (isZero) return null;
    return BigRational(_den, _num);
  }

  /// Exact sum: `a/b + c/d = (a·d + c·b) / (b·d)`, then reduced.
  BigRational add(BigRational other) => BigRational(
      _num.mul(other._den).add(other._num.mul(_den)), _den.mul(other._den));

  /// Exact difference.
  BigRational sub(BigRational other) => BigRational(
      _num.mul(other._den).sub(other._num.mul(_den)), _den.mul(other._den));

  /// Exact product.
  BigRational mul(BigRational other) =>
      BigRational(_num.mul(other._num), _den.mul(other._den));

  /// Exact quotient. Throws a [StateError] if [other] is zero.
  BigRational div(BigRational other) {
    final q = checkedDiv(other);
    if (q == null) throw StateError('division by zero');
    return q;
  }

  /// Exact quotient, or `null` if [other] is zero.
  BigRational? checkedDiv(BigRational other) {
    if (other.isZero) return null;
    return BigRational.checkedNew(_num.mul(other._den), _den.mul(other._num));
  }

  /// Raises to an integer power (negative exponents take the reciprocal).
  /// `x.pow(0)` is `1` for every `x`. Unbounded — use [tryPow] for an
  /// untrusted exponent. Throws a [StateError] outside the reference's
  /// `i32` exponent domain.
  BigRational pow(int exp) {
    if (exp == 0) return BigRational.one();
    if (exp < -2147483648 || exp > 2147483647) {
      throw StateError('pow exponent outside the i32 range');
    }
    // Exact: |i32::MIN| fits int64 (the reference's unsigned_abs).
    final n = exp.abs();
    final numPow = _num.pow(n);
    final denPow = _den.pow(n);
    if (exp > 0) return BigRational._(numPow, denPow);
    return BigRational(denPow, numPow);
  }

  /// The DoS-safe form of [pow]: refuses up front when either part of the
  /// result would exceed [maxBits]. Still throws [StateError] on a negative
  /// exponent of zero (a domain error, not a size error).
  BigRational tryPow(int exp, int maxBits) {
    if (exp == 0) return BigRational.one();
    if (exp < -2147483648 || exp > 2147483647) {
      throw StateError('pow exponent outside the i32 range');
    }
    // Exact: |i32::MIN| fits int64 (the reference's unsigned_abs).
    final n = exp.abs();
    final numPow = _num.tryPow(n, maxBits);
    final denPow = _den.tryPow(n, maxBits);
    if (exp > 0) return BigRational._(numPow, denPow);
    return BigRational(denPow, numPow);
  }

  /// Parses `"num/den"` or a bare integer `"num"` (base 10). Whitespace is
  /// not trimmed. Each part honors [BigInteger.defaultMaxParseDigits]
  /// (over-long parts surface as [ParseRatioInvalidInteger]).
  static BigRational parse(String s,
      {int maxDigits = BigInteger.defaultMaxParseDigits}) {
    final parts = s.split('/');
    final numStr = parts[0];
    final denStr = parts.length > 1 ? parts[1] : null;
    if (parts.length > 2) throw const ParseRatioTooManySlashes();
    if (numStr.isEmpty) throw const ParseRatioEmpty();
    BigInteger num;
    try {
      num = BigInteger.parse(numStr, maxDigits: maxDigits);
    } on ParseBigIntError {
      throw const ParseRatioInvalidInteger();
    }
    if (denStr == null) return BigRational.fromInteger(num);
    if (denStr.isEmpty) throw const ParseRatioEmpty();
    BigInteger den;
    try {
      den = BigInteger.parse(denStr, maxDigits: maxDigits);
    } on ParseBigIntError {
      throw const ParseRatioInvalidInteger();
    }
    final built = BigRational.checkedNew(num, den);
    if (built == null) throw const ParseRatioZeroDenominator();
    return built;
  }

  /// Renders as `numerator/denominator`, or just `numerator` for whole
  /// numbers.
  @override
  String toString() =>
      isInteger ? _num.toString() : '${_num.toString()}/${_den.toString()}';

  @override
  int compareTo(BigRational other) =>
      _num.mul(other._den).compareTo(other._num.mul(_den));

  @override
  bool operator ==(Object other) =>
      other is BigRational && other._num == _num && other._den == _den;

  @override
  int get hashCode => Object.hash(_num, _den);

  /// Exact sum (see [add]).
  BigRational operator +(BigRational other) => add(other);

  /// Exact difference (see [sub]).
  BigRational operator -(BigRational other) => sub(other);

  /// Exact product (see [mul]).
  BigRational operator *(BigRational other) => mul(other);

  /// Exact quotient (see [div]).
  BigRational operator /(BigRational other) => div(other);

  /// `-this`.
  BigRational operator -() => BigRational._(-_num, _den);

  /// `this < other`.
  bool operator <(BigRational other) => compareTo(other) < 0;

  /// `this <= other`.
  bool operator <=(BigRational other) => compareTo(other) <= 0;

  /// `this > other`.
  bool operator >(BigRational other) => compareTo(other) > 0;

  /// `this >= other`.
  bool operator >=(BigRational other) => compareTo(other) >= 0;
}
