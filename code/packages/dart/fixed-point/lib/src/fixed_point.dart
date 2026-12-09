// SPDX-License-Identifier: Apache-2.0
//
// Deterministic signed Q16.16 arithmetic over the complete
// `i32` raw domain.
//
// A raw value denotes the exact rational `raw / 65_536`; no
// operation passes through floating point. [BigInt]
// intermediates contain every `i32` product and scaled
// division numerator before the rounded result is range
// checked, exactly mirroring the reference `i128` arithmetic.

final BigInt _scale = BigInt.from(65536);
final BigInt _i32Min = BigInt.from(-2147483648);
final BigInt _i32Max = BigInt.from(2147483647);

/// One signed Q16.16 value: the exact rational `raw / 65_536`.
final class Q16 {
  const Q16._(this.raw);

  /// Retain one exact raw value. Values outside the `i32`
  /// domain are unrepresentable as the reference `i32` input.
  factory Q16.fromRaw(int raw) {
    if (raw < -2147483648 || raw > 2147483647) {
      throw ArgumentError.value(raw, 'raw', 'must fit in 32 bits');
    }
    return Q16._(raw);
  }

  /// The exact raw value.
  final int raw;

  @override
  bool operator ==(Object other) => other is Q16 && other.raw == raw;

  @override
  int get hashCode => raw;

  @override
  String toString() => 'Q16 { raw: $raw }';
}

/// Rounding policies for inexact quotients.
enum RoundingMode {
  /// Round toward zero.
  towardZero,

  /// Round toward negative infinity.
  floor,

  /// Round toward positive infinity.
  ceil,

  /// Round to nearest, ties to even.
  nearestEven,
}

/// Stable Q16.16 failures.
///
/// The rendering carries the reference `{:?}` spelling: the
/// reference type has no `Display`, so `{:?}` is its only
/// rendering (Dart has a single rendering channel).
enum Q16Error implements Exception {
  /// The rounded exact result escaped the `i32` raw domain.
  overflow,

  /// A divisor was zero.
  divisionByZero;

  @override
  String toString() => switch (this) {
        Q16Error.overflow => 'Overflow',
        Q16Error.divisionByZero => 'DivisionByZero',
      };
}

/// One saturated result with its overflow flag.
final class SaturatingResult {
  const SaturatingResult({required this.value, required this.overflowed});

  /// The clamped value.
  final Q16 value;

  /// Whether the rounded exact value escaped the `i32` domain.
  final bool overflowed;

  @override
  bool operator ==(Object other) =>
      other is SaturatingResult &&
      other.value == value &&
      other.overflowed == overflowed;

  @override
  int get hashCode => Object.hash(value, overflowed);

  @override
  String toString() =>
      'SaturatingResult { value: $value, overflowed: $overflowed }';
}

BigInt _roundedRatio(BigInt numerator, BigInt denominator, RoundingMode mode) {
  // Signed division truncates toward zero and leaves the
  // remainder with the numerator's sign. Dart's `~/` truncates
  // like Rust's `/`, but `%` takes the divisor's sign, so the
  // remainder must come from `remainder`.
  final q = numerator ~/ denominator;
  final r = numerator.remainder(denominator);
  switch (mode) {
    case RoundingMode.towardZero:
      return q;
    case RoundingMode.floor:
      return r.isNegative ? q - BigInt.one : q;
    case RoundingMode.ceil:
      return r > BigInt.zero ? q + BigInt.one : q;
    case RoundingMode.nearestEven:
      // Comparing distances via doubled remainder keeps exact
      // ties visible; odd quotients move one step to the
      // adjacent even value. Both steps below run only when
      // the remainder is nonzero (hence the numerator is too),
      // so the two-way sign is exact.
      final step = numerator.isNegative ? -BigInt.one : BigInt.one;
      final order = (BigInt.two * r.abs()).compareTo(denominator);
      if (order < 0) {
        return q;
      }
      if (order > 0) {
        return q + step;
      }
      return q.isOdd ? q + step : q;
  }
}

Q16 _checkedRaw(BigInt raw) {
  if (raw < _i32Min || raw > _i32Max) {
    throw Q16Error.overflow;
  }
  return Q16._(raw.toInt());
}

SaturatingResult _saturatedRaw(BigInt raw) {
  // Set the flag from the rounded exact value, before
  // clamping it. In-range endpoint results therefore retain
  // `overflowed = false`.
  final overflowed = raw < _i32Min || raw > _i32Max;
  final bounded = raw < _i32Min
      ? _i32Min
      : raw > _i32Max
          ? _i32Max
          : raw;
  return SaturatingResult(
    value: Q16._(bounded.toInt()),
    overflowed: overflowed,
  );
}

/// Convert one integer, failing when it escapes the Q16 range.
///
/// Integers outside the `i32` domain flow through the same
/// range check: values the reference signature cannot express
/// fail here as overflow, which is exactly their status as
/// Q16 values.
Q16 fromInteger(int value) => _checkedRaw(BigInt.from(value) * _scale);

/// Add exactly, failing on escape from the `i32` raw domain.
Q16 checkedAdd(Q16 a, Q16 b) =>
    _checkedRaw(BigInt.from(a.raw) + BigInt.from(b.raw));

/// Subtract exactly, failing on escape from the `i32` raw domain.
Q16 checkedSub(Q16 a, Q16 b) =>
    _checkedRaw(BigInt.from(a.raw) - BigInt.from(b.raw));

/// Add with saturation, flagging escape from the `i32` raw domain.
SaturatingResult saturatingAdd(Q16 a, Q16 b) =>
    _saturatedRaw(BigInt.from(a.raw) + BigInt.from(b.raw));

/// Subtract with saturation, flagging escape from the `i32` raw domain.
SaturatingResult saturatingSub(Q16 a, Q16 b) =>
    _saturatedRaw(BigInt.from(a.raw) - BigInt.from(b.raw));

/// Multiply and round, failing on escape from the `i32` raw domain.
Q16 checkedMul(Q16 a, Q16 b, RoundingMode mode) => _checkedRaw(
      _roundedRatio(
        BigInt.from(a.raw) * BigInt.from(b.raw),
        _scale,
        mode,
      ),
    );

/// Multiply and round with saturation.
SaturatingResult saturatingMul(Q16 a, Q16 b, RoundingMode mode) =>
    _saturatedRaw(
      _roundedRatio(
        BigInt.from(a.raw) * BigInt.from(b.raw),
        _scale,
        mode,
      ),
    );

/// Divide and round, failing on escape from the `i32` raw domain.
///
/// Division by zero wins before rounding and range checks for
/// every mode.
Q16 checkedDiv(Q16 a, Q16 b, RoundingMode mode) {
  if (b.raw == 0) {
    throw Q16Error.divisionByZero;
  }
  var numerator = BigInt.from(a.raw) * _scale;
  var denominator = BigInt.from(b.raw);
  if (denominator.isNegative) {
    numerator = -numerator;
    denominator = -denominator;
  }
  return _checkedRaw(_roundedRatio(numerator, denominator, mode));
}

/// Divide and round with saturation.
///
/// Saturation applies after rounding a nonzero quotient; it
/// never converts division by zero into a clamped value.
SaturatingResult saturatingDiv(Q16 a, Q16 b, RoundingMode mode) {
  if (b.raw == 0) {
    throw Q16Error.divisionByZero;
  }
  var numerator = BigInt.from(a.raw) * _scale;
  var denominator = BigInt.from(b.raw);
  if (denominator.isNegative) {
    numerator = -numerator;
    denominator = -denominator;
  }
  return _saturatedRaw(_roundedRatio(numerator, denominator, mode));
}

/// Round to the nearest integer under [mode].
///
/// The rounded quotient is in [-32_768, 32_768], so the
/// conversion is exact.
int toInteger(Q16 value, RoundingMode mode) =>
    _roundedRatio(BigInt.from(value.raw), _scale, mode).toInt();
