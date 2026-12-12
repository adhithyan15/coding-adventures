/// An arbitrary-precision signed integer, from scratch. The Dart lane of
/// the `bignum-core` NUM-1 rung: sign-magnitude representation over
/// little-endian base-2^32 limbs with the reference's canonical form (no
/// trailing zero limb; zero is always the empty magnitude, never `-0`).
library;

/// The error thrown when a string cannot be parsed into a [BigInteger].
///
/// Parsing never throws anything else; every rejection is one of these typed
/// variants, mirroring the reference `ParseBigIntError`.
sealed class ParseBigIntError implements Exception {
  const ParseBigIntError();
}

/// The input was empty, or was only a sign (`"+"`, `"-"`) with no digits.
final class ParseBigIntEmpty extends ParseBigIntError {
  const ParseBigIntEmpty();

  @override
  bool operator ==(Object other) => other is ParseBigIntEmpty;

  @override
  int get hashCode => 0x51e7;

  @override
  String toString() => 'cannot parse an empty integer string';
}

/// A character was not a valid digit in the requested radix. Carries the
/// offender (always a single Latin-1 character: parsing walks input bytes).
final class ParseBigIntInvalidDigit extends ParseBigIntError {
  const ParseBigIntInvalidDigit(this.digit);

  /// The offending character.
  final String digit;

  @override
  bool operator ==(Object other) =>
      other is ParseBigIntInvalidDigit && other.digit == digit;

  @override
  int get hashCode => Object.hash(0x51d1, digit);

  @override
  String toString() =>
      'invalid digit ${_debugChar(digit)} for the requested radix';
}

/// The requested radix was outside the supported `2..=36` range.
final class ParseBigIntInvalidRadix extends ParseBigIntError {
  const ParseBigIntInvalidRadix(this.radix);

  /// The offending radix.
  final int radix;

  @override
  bool operator ==(Object other) =>
      other is ParseBigIntInvalidRadix && other.radix == radix;

  @override
  int get hashCode => Object.hash(0x51ad, radix);

  @override
  String toString() => 'invalid radix $radix: must be in 2..=36';
}

/// The digit string exceeded the parse budget. Horner accumulation
/// is quadratic in digits, so unbounded input is a denial-of-service
/// vector (cf. CVE-2020-10735); pass a larger `maxDigits` explicitly
/// when huge inputs are legitimate.
final class ParseBigIntTooLong extends ParseBigIntError {
  const ParseBigIntTooLong(this.maxDigits);

  /// The budget that was exceeded.
  final int maxDigits;

  @override
  bool operator ==(Object other) =>
      other is ParseBigIntTooLong && other.maxDigits == maxDigits;

  @override
  int get hashCode => Object.hash(0x51c9, maxDigits);

  @override
  String toString() =>
      'integer literal exceeds the $maxDigits-digit parse budget';
}

/// Renders a single Latin-1 character exactly like Rust's `{:?}` for `char`:
/// short escapes for NUL/TAB/CR/LF/backslash/single-quote, passthrough for
/// printables (including `"`), lowercase minimal-digit `\u{h...}` otherwise.
/// Probe-verified against the reference over all 256 byte values.
String _debugChar(String c) {
  final code = c.codeUnitAt(0);
  switch (code) {
    case 0x00:
      return r"'\0'";
    case 0x09:
      return r"'\t'";
    case 0x0D:
      return r"'\r'";
    case 0x0A:
      return r"'\n'";
    case 0x5C:
      return r"'\\'";
    case 0x27:
      return r"'\''";
  }
  if (_isDebugPrintable(code)) return "'$c'";
  return "'\\u{${code.toRadixString(16)}}'";
}

/// Rust `char::is_printable` over Latin-1, as observed by the probe:
/// controls and 0x7F-0xA0 escape, as does soft hyphen (0xAD); everything
/// else passes (printable ASCII, `"`, and 0xA1-0xFF minus 0xAD).
bool _isDebugPrintable(int code) =>
    (code >= 0x20 && code < 0x7F) || (code >= 0xA1 && code != 0xAD);

/// The error thrown by [BigInteger.tryPow] when the projected result would
/// exceed the caller's size ceiling. Mirrors `PowTooLargeError`.
final class PowTooLargeError implements Exception {
  const PowTooLargeError({required this.projectedBits, required this.maxBits});

  /// The upper-bound bit length the result would have had.
  final int projectedBits;

  /// The ceiling the caller supplied.
  final int maxBits;

  @override
  bool operator ==(Object other) =>
      other is PowTooLargeError &&
      other.projectedBits == projectedBits &&
      other.maxBits == maxBits;

  @override
  int get hashCode => Object.hash(0x90a7, projectedBits, maxBits);

  @override
  String toString() => 'pow result would be ~$projectedBits bits, '
      'exceeding the $maxBits-bit ceiling';
}

/// The error thrown by the bitwise operations ([BigInteger.and],
/// [BigInteger.or], [BigInteger.xor], [BigInteger.shl], [BigInteger.shr],
/// [BigInteger.log2]) when they refuse to guess. Mirrors `BitwiseError`.
sealed class BitwiseError implements Exception {
  const BitwiseError();
}

/// An operand was negative. The bitwise API is defined on non-negative
/// values only.
final class BitwiseNegativeOperand extends BitwiseError {
  const BitwiseNegativeOperand();

  @override
  bool operator ==(Object other) => other is BitwiseNegativeOperand;

  @override
  int get hashCode => 0xb17e;

  @override
  String toString() =>
      'bitwise operations are defined on non-negative integers only';
}

/// A bounded shift ([BigInteger.tryShl]) would have produced a result wider
/// than the caller's ceiling.
final class BitwiseResultTooLarge extends BitwiseError {
  const BitwiseResultTooLarge(
      {required this.projectedBits, required this.maxBits});

  /// The bit length the result would have had.
  final int projectedBits;

  /// The ceiling the caller supplied.
  final int maxBits;

  @override
  bool operator ==(Object other) =>
      other is BitwiseResultTooLarge &&
      other.projectedBits == projectedBits &&
      other.maxBits == maxBits;

  @override
  int get hashCode => Object.hash(0xb317, projectedBits, maxBits);

  @override
  String toString() => 'shift result would be $projectedBits bits, '
      'exceeding the $maxBits-bit ceiling';
}

/// The sign of a [BigInteger]. `zero` is a distinct third state, not
/// "positive zero" — this is what makes zero canonical and unique.
enum _Sign { minus, zero, plus }

/// All-ones 32-bit mask for limb extraction.
const int _limbMask = 0xFFFFFFFF;

/// `2^32` as an exact integer.
const int _limbBase = 0x100000000;

/// Maximum Dart integer: saturates `u64` projections (the reference
/// saturates at `u64::MAX`; Dart integers top out one bit lower).
const int _maxInt64 = 9223372036854775807;

/// Trims trailing zero limbs so the magnitude is canonical.
void _normalize(List<int> mag) {
  while (mag.isNotEmpty && mag.last == 0) {
    mag.removeLast();
  }
}

/// Compares two normalized magnitudes: longer wins; ties compare limbs from
/// the most significant down.
int _magCmp(List<int> a, List<int> b) {
  if (a.length != b.length) return a.length.compareTo(b.length);
  for (var i = a.length - 1; i >= 0; i--) {
    if (a[i] != b[i]) return a[i].compareTo(b[i]);
  }
  return 0;
}

/// Adds two magnitudes (paper column addition, `u64` scratch fits `int`).
List<int> _magAdd(List<int> a, List<int> b) {
  final long = a.length >= b.length ? a : b;
  final short = a.length >= b.length ? b : a;
  final result = <int>[];
  var carry = 0;
  for (var i = 0; i < long.length; i++) {
    var sum = long[i] + carry;
    if (i < short.length) sum += short[i];
    result.add(sum & _limbMask);
    carry = sum >> 32;
  }
  if (carry != 0) result.add(carry);
  return result;
}

/// Subtracts magnitudes (`a - b`, requires `a >= b`). Normalizes.
List<int> _magSub(List<int> a, List<int> b) {
  final result = List<int>.filled(a.length, 0, growable: true);
  var borrow = 0;
  for (var i = 0; i < a.length; i++) {
    final lo = i < b.length ? b[i] : 0;
    var diff = a[i] - lo - borrow;
    if (diff < 0) {
      diff += _limbBase;
      borrow = 1;
    } else {
      borrow = 0;
    }
    result[i] = diff;
  }
  _normalize(result);
  return result;
}

/// Multiplies two `u32` values into a (high, low) limb pair via 16-bit
/// halves: every intermediate fits `int`, unlike the raw 64-bit product.
(int, int) _mulU32(int a, int b) {
  final aLo = a & 0xFFFF, aHi = a >> 16;
  final bLo = b & 0xFFFF, bHi = b >> 16;
  final lo = aLo * bLo;
  final mid = aLo * bHi + aHi * bLo;
  final hi = aHi * bHi;
  final carry = (lo >> 16) + (mid & 0xFFFF);
  return (
    hi + (mid >> 16) + (carry >> 16),
    ((carry << 16) | (lo & 0xFFFF)) & _limbMask,
  );
}

/// Schoolbook `O(n*m)` magnitude multiplication. Normalized.
List<int> _magMul(List<int> a, List<int> b) {
  // PROOF (unreachable): the only caller (`_multiply`) returns early on any
  // zero operand, so magnitudes here are never empty (same defensive shape
  // as the reference).
  // coverage:ignore-start
  if (a.isEmpty || b.isEmpty) return <int>[];
  // coverage:ignore-end
  final result = List<int>.filled(a.length + b.length, 0, growable: true);
  for (var i = 0; i < a.length; i++) {
    var carry = 0;
    for (var j = 0; j < b.length; j++) {
      final (pHi, pLo) = _mulU32(a[i], b[j]);
      // slot + carry + product-low all fit; the product-high joins the carry.
      final t = result[i + j] + carry + pLo;
      result[i + j] = t & _limbMask;
      carry = (t >> 32) + pHi;
    }
    result[i + b.length] = (result[i + b.length] + carry) & _limbMask;
  }
  _normalize(result);
  return result;
}

/// Multiplies a magnitude by a single small factor (`< 2^32`).
List<int> _magMulSmall(List<int> mag, int factor) {
  if (factor == 0 || mag.isEmpty) return <int>[];
  final result = <int>[];
  var carry = 0;
  for (final limb in mag) {
    final (pHi, pLo) = _mulU32(limb, factor);
    // limb*factor + carry, split so every piece fits `int`.
    final t = pLo + carry;
    result.add(t & _limbMask);
    carry = (t >> 32) + pHi;
  }
  if (carry != 0) result.add(carry);
  return result;
}

/// Adds a single small addend (`< 2^32`) to a magnitude.
List<int> _magAddSmall(List<int> mag, int addend) {
  final result = List<int>.of(mag);
  var carry = addend;
  var i = 0;
  while (carry != 0) {
    if (i < result.length) {
      final cur = result[i] + carry;
      result[i] = cur & _limbMask;
      carry = cur >> 32;
      i += 1;
    } else {
      result.add(carry);
      carry = 0;
    }
  }
  return result;
}

/// Divides the two-limb value `hi·2^32 + lo` by `d`, given `hi < d` (so the
/// quotient fits one limb). Done in two 16-bit steps so every intermediate
/// fits `int`; returns `(quotient, remainder)`.
(int, int) _divmod2by1(int hi, int lo, int d) {
  // Step 1 divides the top 48 bits; step 2 folds in the bottom 16.
  final t1 = hi * 0x10000 + (lo >> 16);
  final q1 = t1 ~/ d;
  final r1 = t1 % d;
  final t2 = r1 * 0x10000 + (lo & 0xFFFF);
  final q2 = t2 ~/ d;
  return (q1 * 0x10000 + q2, t2 % d);
}

/// Divides a magnitude by a single small divisor, returning
/// `(quotient, remainder)` — long division, most-significant limb first.
(List<int>, int) _magDivmodSmall(List<int> mag, int divisor) {
  final q = List<int>.filled(mag.length, 0, growable: true);
  var rem = 0;
  for (var i = mag.length - 1; i >= 0; i--) {
    // `rem < divisor` holds at every step (0 initially, then a remainder),
    // which is exactly `_divmod2by1`'s precondition.
    final (qi, ri) = _divmod2by1(rem, mag[i], divisor);
    q[i] = qi;
    rem = ri;
  }
  _normalize(q);
  return (q, rem);
}

/// Shifts a magnitude left by `bits` (0..32). May grow by one limb.
List<int> _shlSmall(List<int> a, int bits) {
  if (bits == 0) return List<int>.of(a);
  final result = <int>[];
  var carry = 0;
  for (final limb in a) {
    // `limb << bits` tops out below 2^63, so no `int` overflow.
    final v = (limb << bits) | carry;
    result.add(v & _limbMask);
    carry = (v >> 32) & _limbMask;
  }
  if (carry != 0) result.add(carry);
  return result;
}

/// Shifts a magnitude right by `bits` (0..32). Normalized.
List<int> _shrSmall(List<int> a, int bits) {
  if (bits == 0) {
    final r = List<int>.of(a);
    _normalize(r);
    return r;
  }
  final result = List<int>.filled(a.length, 0, growable: true);
  var carry = 0;
  for (var i = a.length - 1; i >= 0; i--) {
    final cur = a[i];
    result[i] = (cur >> bits) | carry;
    carry = (cur << (32 - bits)) & _limbMask;
  }
  _normalize(result);
  return result;
}

/// Leading zero bits of a 32-bit limb.
int _clz32(int limb) {
  var n = 0;
  for (var bit = 0x80000000; bit != 0; bit >>= 1) {
    if (limb & bit != 0) break;
    n += 1;
  }
  return n;
}

/// Divides magnitudes (`u / v`), returning `(quotient, remainder)` — Knuth's
/// Algorithm D (TAOCP Vol. 2, §4.3.1), exactly as the reference: D1 normalize
/// the divisor, D3 estimate each quotient limb (refined to at most one too
/// big), D4 multiply-and-subtract, D5/D6 add back on over-estimate, D8
/// unshift the remainder.
///
/// The D3 estimate needs 64-bit scratch the reference takes from `u64`; Dart
/// `int` tops out at 63 value bits, so only that step uses [BigInt] — the
/// same arithmetic, bit for bit.
(List<int>, List<int>) _magDivmod(List<int> uIn, List<int> vIn) {
  if (_magCmp(uIn, vIn) < 0) {
    final r = List<int>.of(uIn);
    _normalize(r);
    return (<int>[], r);
  }

  final n = vIn.length;
  if (n == 1) {
    final (q, rem) = _magDivmodSmall(uIn, vIn[0]);
    final r = <int>[rem];
    _normalize(r);
    return (q, r);
  }

  // D1: normalize so the divisor's top limb has its high bit set.
  final shift = _clz32(vIn[n - 1]);
  final v = _shlSmall(vIn, shift);
  final u = _shlSmall(uIn, shift);
  while (u.length < uIn.length + 1) {
    u.add(0);
  }
  final m = uIn.length - n;
  final vTop = v[n - 1];
  final vNext = v[n - 2];

  final q = List<int>.filled(m + 1, 0, growable: true);
  for (var j = m; j >= 0; j--) {
    // D3: estimate from the window's top two limbs over the divisor's top.
    var qHat = ((BigInt.from(u[j + n]) << 32) | BigInt.from(u[j + n - 1])) ~/
        BigInt.from(vTop);
    var rHat = ((BigInt.from(u[j + n]) << 32) | BigInt.from(u[j + n - 1])) %
        BigInt.from(vTop);
    // Refine while provably too big; at most two passes.
    while (qHat >= BigInt.from(_limbBase) ||
        qHat * BigInt.from(vNext) > (rHat << 32) + BigInt.from(u[j + n - 2])) {
      qHat -= BigInt.one;
      rHat += BigInt.from(vTop);
      if (rHat >= BigInt.from(_limbBase)) break;
    }
    final qHatInt = qHat.toInt();

    // D4: u[j..=j+n] -= qHat * v (Hacker's Delight signed-borrow form).
    // `k` stays within ±2^33: every value here fits `int`.
    var k = 0;
    for (var i = 0; i < n; i++) {
      final (pHi, pLo) = _mulU32(qHatInt, v[i]);
      final t = u[j + i] - k - pLo;
      u[j + i] = t & _limbMask;
      // `(t >> 32)` is the arithmetic shift, matching Rust exactly.
      k = pHi - (t >> 32);
    }
    final t = u[j + n] - k;
    u[j + n] = t & _limbMask;

    var qDigit = qHatInt;
    if (t < 0) {
      // D5/D6: one too large — decrement and add `v` back once.
      qDigit -= 1;
      var carry = 0;
      for (var i = 0; i < n; i++) {
        final sum = u[j + i] + v[i] + carry;
        u[j + i] = sum & _limbMask;
        carry = sum >> 32;
      }
      u[j + n] = (u[j + n] + carry) & _limbMask;
    }
    q[j] = qDigit;
  }

  _normalize(q);
  // D8: the remainder is the low `n` limbs of `u`, still shifted.
  final rem = _shrSmall(u.sublist(0, n), shift);
  return (q, rem);
}

/// Combines two normalized magnitudes limb by limb with [f], padding the
/// shorter with zero limbs. Normalized.
List<int> _magZipWith(
    List<int> a, List<int> b, int len, int Function(int, int) f) {
  final out = List<int>.generate(
      len, (i) => f(i < a.length ? a[i] : 0, i < b.length ? b[i] : 0));
  _normalize(out);
  return out;
}

/// An arbitrary-precision signed integer.
///
/// Sign-magnitude over little-endian base-2^32 limbs, always in canonical
/// form: no trailing zero limb, and zero is the empty magnitude (never `-0`).
/// Because the form is canonical, equality is structural.
final class BigInteger implements Comparable<BigInteger> {
  const BigInteger._(this._sign, this._mag);

  final _Sign _sign;
  final List<int> _mag;

  /// The value `0` in canonical form.
  factory BigInteger.zero() => const BigInteger._(_Sign.zero, <int>[]);

  /// The value `1`.
  factory BigInteger.one() => BigInteger.fromInt(1);

  /// Builds from a sign and an already-normalized magnitude. An empty
  /// magnitude yields canonical zero whatever sign is passed — the single
  /// funnel every arithmetic result flows through.
  factory BigInteger._fromParts(_Sign sign, List<int> mag) =>
      mag.isEmpty ? BigInteger.zero() : BigInteger._(sign, mag);

  /// Constructs from a 64-bit [int] (handles the minimum value correctly).
  factory BigInteger.fromInt(int value) {
    if (value == 0) return BigInteger.zero();
    final negative = value < 0;
    // Work with the unsigned magnitude so the minimum value needs no negation.
    var x = negative ? BigInt.from(value).abs() : BigInt.from(value);
    final mag = <int>[];
    while (x != BigInt.zero) {
      mag.add((x & BigInt.from(_limbMask)).toInt());
      x >>= 32;
    }
    return BigInteger._(negative ? _Sign.minus : _Sign.plus, mag);
  }

  /// Constructs from an arbitrary [BigInt] — the wide rung covering the
  /// reference's `u64`/`u128`/`i128` constructors.
  factory BigInteger.fromBigInt(BigInt value) {
    if (value == BigInt.zero) return BigInteger.zero();
    final negative = value < BigInt.zero;
    var x = negative ? -value : value;
    final mag = <int>[];
    while (x != BigInt.zero) {
      mag.add((x & BigInt.from(_limbMask)).toInt());
      x >>= 32;
    }
    return BigInteger._(negative ? _Sign.minus : _Sign.plus, mag);
  }

  /// Is this exactly zero?
  bool get isZero => _sign == _Sign.zero;

  /// Is this strictly negative?
  bool get isNegative => _sign == _Sign.minus;

  /// Is this strictly positive?
  bool get isPositive => _sign == _Sign.plus;

  /// The sign as an `int`: `-1`, `0`, or `+1`.
  int signum() {
    switch (_sign) {
      case _Sign.minus:
        return -1;
      case _Sign.zero:
        return 0;
      case _Sign.plus:
        return 1;
    }
  }

  /// The number of base-2^32 limbs in the magnitude (`0` for zero).
  int numLimbs() => _mag.length;

  /// The number of bits in the magnitude (`floor(log2(|self|)) + 1`, `0` for
  /// zero).
  int bitLen() {
    if (_mag.isEmpty) return 0;
    final top = _mag.last;
    return (_mag.length - 1) * 32 + (32 - _clz32(top));
  }

  /// Returns `-this`. Zero negates to itself (never `-0`).
  BigInteger _negated() {
    switch (_sign) {
      case _Sign.zero:
        return BigInteger.zero();
      case _Sign.plus:
        return BigInteger._(_Sign.minus, List<int>.of(_mag));
      case _Sign.minus:
        return BigInteger._(_Sign.plus, List<int>.of(_mag));
    }
  }

  /// Returns `|this|`, always non-negative.
  BigInteger abs() => _sign == _Sign.minus
      ? BigInteger._(_Sign.plus, List<int>.of(_mag))
      : BigInteger._(_sign, List<int>.of(_mag));

  /// Signed addition: like signs add magnitudes; unlike signs subtract the
  /// smaller from the larger and take its sign.
  BigInteger _combineAdd(BigInteger other) {
    if (_sign == _Sign.zero) return other._clone();
    if (other._sign == _Sign.zero) return _clone();
    if (_sign == other._sign) {
      return BigInteger._fromParts(_sign, _magAdd(_mag, other._mag));
    }
    final cmp = _magCmp(_mag, other._mag);
    if (cmp == 0) return BigInteger.zero();
    if (cmp > 0) {
      return BigInteger._fromParts(_sign, _magSub(_mag, other._mag));
    }
    return BigInteger._fromParts(other._sign, _magSub(other._mag, _mag));
  }

  BigInteger _clone() => BigInteger._(_sign, List<int>.of(_mag));

  /// Signed subtraction, defined as `this + (-other)`.
  BigInteger _combineSub(BigInteger other) => _combineAdd(other._negated());

  /// Signed multiplication: magnitudes multiply, sign follows the rule of
  /// signs, zero absorbs.
  BigInteger _multiply(BigInteger other) {
    if (isZero || other.isZero) return BigInteger.zero();
    final sign = _sign == other._sign ? _Sign.plus : _Sign.minus;
    return BigInteger._fromParts(sign, _magMul(_mag, other._mag));
  }

  /// Truncating division returning `(quotient, remainder)`, matching the
  /// reference exactly: the quotient truncates toward zero, the remainder
  /// takes the dividend's sign, `dividend == quotient * divisor + remainder`.
  ///
  /// Throws a [StateError] carrying the reference panic text on division
  /// by zero.
  (BigInteger, BigInteger) _divideRem(BigInteger other) {
    if (other.isZero) {
      throw StateError('BigInteger division by zero');
    }
    if (isZero) return (BigInteger.zero(), BigInteger.zero());
    final (qmag, rmag) = _magDivmod(_mag, other._mag);
    final qsign = _sign == other._sign ? _Sign.plus : _Sign.minus;
    return (
      BigInteger._fromParts(qsign, qmag),
      BigInteger._fromParts(_sign, rmag),
    );
  }

  /// `this + other`.
  BigInteger add(BigInteger other) => _combineAdd(other);

  /// `this - other`.
  BigInteger sub(BigInteger other) => _combineSub(other);

  /// `this * other`.
  BigInteger mul(BigInteger other) => _multiply(other);

  /// Truncating division returning `(quotient, remainder)`.
  (BigInteger, BigInteger) divRem(BigInteger other) => _divideRem(other);

  /// The truncating quotient `this ~/ other`.
  BigInteger div(BigInteger other) => _divideRem(other).$1;

  /// The remainder `this % other` (takes the sign of `this`).
  BigInteger rem(BigInteger other) => _divideRem(other).$2;

  /// Raises to a non-negative integer power by squaring. `x.pow(0) == 1`
  /// for every `x`, including zero.
  ///
  /// The result grows linearly in [exp]; with an untrusted exponent use
  /// [tryPow] instead.
  BigInteger pow(int exp) {
    if (exp < 0) {
      throw StateError('pow exponent must be non-negative');
    }
    var result = BigInteger.one();
    var base = _clone();
    var e = exp;
    while (e > 0) {
      if (e & 1 == 1) result = result._multiply(base);
      e >>= 1;
      if (e > 0) base = base._multiply(base);
    }
    return result;
  }

  /// [pow] with a size guard: refuses up front (no allocation) when the
  /// projected bit length `bit_len(base) * exp` exceeds [maxBits].
  /// A zero/one/minus-one base or `exp == 0` never grows and always succeeds.
  ///
  /// Projections saturate at the maximum `int` (the reference saturates at
  /// `u64::MAX`); everyday magnitudes are exact.
  BigInteger tryPow(int exp, int maxBits) {
    if (exp < 0) {
      throw StateError('pow exponent must be non-negative');
    }
    final BigInt projected;
    if (exp == 0 || isZero || bitLen() <= 1) {
      projected = BigInt.one;
    } else {
      projected = BigInt.from(bitLen()) * BigInt.from(exp);
    }
    if (projected > BigInt.from(maxBits)) {
      throw PowTooLargeError(
        projectedBits:
            projected > BigInt.from(_maxInt64) ? _maxInt64 : projected.toInt(),
        maxBits: maxBits,
      );
    }
    return pow(exp);
  }

  /// The greatest common divisor, always non-negative (Euclidean algorithm).
  /// `gcd(0, 0) == 0`.
  BigInteger gcd(BigInteger other) {
    var a = abs();
    var b = other.abs();
    while (!b.isZero) {
      final r = a._divideRem(b).$2;
      a = b;
      b = r;
    }
    return a;
  }

  /// The shared guard of every bitwise operation: negatives are refused.
  void _requireNonNegative() {
    if (isNegative) throw const BitwiseNegativeOperand();
  }

  /// Wraps a limb vector as a non-negative value, normalizing first.
  static BigInteger _fromNonnegMag(List<int> mag) {
    _normalize(mag);
    return BigInteger._(mag.isEmpty ? _Sign.zero : _Sign.plus, mag);
  }

  /// Bitwise AND (Lean `Nat.land`). Throws on a negative operand.
  BigInteger and(BigInteger other) {
    _requireNonNegative();
    other._requireNonNegative();
    final len =
        _mag.length < other._mag.length ? _mag.length : other._mag.length;
    return BigInteger._fromNonnegMag(
        _magZipWith(_mag, other._mag, len, (x, y) => x & y));
  }

  /// Bitwise OR (Lean `Nat.lor`). Throws on a negative operand.
  BigInteger or(BigInteger other) {
    _requireNonNegative();
    other._requireNonNegative();
    final len =
        _mag.length > other._mag.length ? _mag.length : other._mag.length;
    return BigInteger._fromNonnegMag(
        _magZipWith(_mag, other._mag, len, (x, y) => x | y));
  }

  /// Bitwise XOR (Lean `Nat.xor`). Throws on a negative operand.
  BigInteger xor(BigInteger other) {
    _requireNonNegative();
    other._requireNonNegative();
    final len =
        _mag.length > other._mag.length ? _mag.length : other._mag.length;
    return BigInteger._fromNonnegMag(
        _magZipWith(_mag, other._mag, len, (x, y) => x ^ y));
  }

  /// Shifts left by [bits] (Lean `Nat.shiftLeft`): exactly `this * 2^bits`.
  /// Throws on a negative `this`. Untrusted callers must use [tryShl].
  ///
  /// The reference's `usize`-exhaustion error is unrepresentable here: a Dart
  /// shift count is already an `int`, so the limb count always fits.
  BigInteger shl(int bits) {
    _requireNonNegative();
    if (bits < 0) {
      throw StateError('shl bits must be non-negative');
    }
    if (isZero || bits == 0) return _clone();
    final limbShift = bits ~/ 32;
    final bitShift = bits % 32;
    final out = List<int>.filled(limbShift, 0, growable: true);
    if (bitShift == 0) {
      out.addAll(_mag);
    } else {
      var carry = 0;
      for (final limb in _mag) {
        out.add(((limb << bitShift) | carry) & _limbMask);
        carry = limb >> (32 - bitShift);
      }
      out.add(carry);
    }
    return BigInteger._fromNonnegMag(out);
  }

  /// [shl] with a ceiling: refuses before allocating when the result would
  /// be wider than [maxBits].
  BigInteger tryShl(int bits, int maxBits) {
    _requireNonNegative();
    if (bits < 0) {
      throw StateError('shl bits must be non-negative');
    }
    if (isZero) return BigInteger.zero();
    final projected = BigInt.from(bitLen()) + BigInt.from(bits);
    if (projected > BigInt.from(maxBits)) {
      throw BitwiseResultTooLarge(
        projectedBits:
            projected > BigInt.from(_maxInt64) ? _maxInt64 : projected.toInt(),
        maxBits: maxBits,
      );
    }
    return shl(bits);
  }

  /// Shifts right by [bits] (Lean `Nat.shiftRight`): `floor(this / 2^bits)`,
  /// `0` once `bits >= bitLen`. Throws on a negative `this`.
  BigInteger shr(int bits) {
    _requireNonNegative();
    if (bits < 0) {
      throw StateError('shr bits must be non-negative');
    }
    if (bits >= bitLen()) return BigInteger.zero();
    final limbShift = bits ~/ 32;
    final bitShift = bits % 32;
    final src = _mag.sublist(limbShift);
    final List<int> out;
    if (bitShift == 0) {
      out = List<int>.of(src);
    } else {
      out = List<int>.generate(src.length, (i) {
        final hi = i + 1 < src.length ? src[i + 1] : 0;
        return ((src[i] >> bitShift) | (hi << (32 - bitShift))) & _limbMask;
      });
    }
    return BigInteger._fromNonnegMag(out);
  }

  /// `floor(log2(this))` (Lean `Nat.log2`), with `log2(0) == 0` exactly as
  /// Lean defines it. Throws on a negative value.
  int log2() {
    _requireNonNegative();
    final len = bitLen();
    return len == 0 ? 0 : len - 1;
  }

  /// The digit value of [codeUnit] in [radix], or -1 when it is not a digit.
  /// Digits are `0-9` then `a-z`/`A-Z` (case-insensitive), exactly like the
  /// reference `char::to_digit`.
  static int _digitValue(int codeUnit, int radix) {
    final int digit;
    if (codeUnit >= 0x30 && codeUnit <= 0x39) {
      digit = codeUnit - 0x30;
    } else if (codeUnit >= 0x61 && codeUnit <= 0x7A) {
      digit = codeUnit - 0x61 + 10;
    } else if (codeUnit >= 0x41 && codeUnit <= 0x5A) {
      digit = codeUnit - 0x41 + 10;
    } else {
      return -1;
    }
    return digit < radix ? digit : -1;
  }

  /// Parses [s] in [radix] (`2..=36`): optional leading `+`/`-`, then digits.
  /// `"0"`, `"-0"`, and `"+000"` all parse to canonical zero. Throws a
  /// [ParseBigIntError] — never anything else — on bad input.
  /// Default digit budget for [parseRadix]/[parse]: inputs past this
  /// many digits are rejected with [ParseBigIntTooLong] instead of
  /// running the quadratic Horner loop.
  static const int defaultMaxParseDigits = 100000;

  static BigInteger parseRadix(String s, int radix,
      {int maxDigits = defaultMaxParseDigits}) {
    if (radix < 2 || radix > 36) {
      throw ParseBigIntInvalidRadix(radix);
    }
    if (s.isEmpty) throw const ParseBigIntEmpty();
    var start = 0;
    var negative = false;
    if (s.codeUnitAt(0) == 0x2B) {
      start = 1;
    } else if (s.codeUnitAt(0) == 0x2D) {
      negative = true;
      start = 1;
    }
    if (start >= s.length) throw const ParseBigIntEmpty();
    if (s.length - start > maxDigits) {
      throw ParseBigIntTooLong(maxDigits);
    }
    // Horner accumulation: mag = mag * radix + digit.
    var mag = <int>[];
    for (var i = start; i < s.length; i++) {
      final unit = s.codeUnitAt(i);
      final digit = _digitValue(unit, radix);
      if (digit < 0) {
        // The reference walks bytes (`byte as char`), so a non-Latin-1 unit
        // is unreachable there; lone units still report faithfully here.
        throw ParseBigIntInvalidDigit(String.fromCharCode(unit));
      }
      mag = _magMulSmall(mag, radix);
      mag = _magAddSmall(mag, digit);
    }
    _normalize(mag);
    if (mag.isEmpty) return BigInteger.zero();
    return BigInteger._(negative ? _Sign.minus : _Sign.plus, mag);
  }

  /// Parses a base-10 string (see [parseRadix]).
  static BigInteger parse(String s, {int maxDigits = defaultMaxParseDigits}) =>
      BigInteger.parseRadix(s, 10, maxDigits: maxDigits);

  /// Renders the value in [radix] (`2..=36`), lowercase, with a leading `-`
  /// for negatives. Zero renders as `"0"`. Repeated division, exactly like
  /// the reference. Throws a [StateError] carrying the reference panic text
  /// on a bad radix.
  String toStringRadix(int radix) {
    if (radix < 2 || radix > 36) {
      throw StateError('radix must be in 2..=36, got $radix');
    }
    if (isZero) return '0';
    const digits = '0123456789abcdefghijklmnopqrstuvwxyz';
    final out = <String>[];
    var mag = List<int>.of(_mag);
    while (mag.isNotEmpty) {
      final (q, rem) = _magDivmodSmall(mag, radix);
      out.add(digits[rem]);
      mag = q;
    }
    final buf = StringBuffer();
    if (_sign == _Sign.minus) buf.write('-');
    for (var i = out.length - 1; i >= 0; i--) {
      buf.write(out[i]);
    }
    return buf.toString();
  }

  /// Base-10 rendering (the everyday form).
  @override
  String toString() => toStringRadix(10);

  @override
  int compareTo(BigInteger other) {
    if (_sign != other._sign) return _sign.index.compareTo(other._sign.index);
    if (_sign == _Sign.plus) return _magCmp(_mag, other._mag);
    if (_sign == _Sign.minus) return _magCmp(other._mag, _mag);
    return 0;
  }

  @override
  bool operator ==(Object other) =>
      other is BigInteger &&
      other._sign == _sign &&
      _magCmp(other._mag, _mag) == 0;

  @override
  int get hashCode => Object.hash(_sign, Object.hashAll(_mag));

  /// `this + other`.
  BigInteger operator +(BigInteger other) => _combineAdd(other);

  /// `this - other`.
  BigInteger operator -(BigInteger other) => _combineSub(other);

  /// `this * other`.
  BigInteger operator *(BigInteger other) => _multiply(other);

  /// The truncating quotient (see [div]).
  BigInteger operator ~/(BigInteger other) => _divideRem(other).$1;

  /// The truncating remainder (see [rem]): takes the sign of `this`, exactly
  /// like the reference — deliberately unlike Dart `int`'s `%`, whose sign
  /// follows the divisor.
  BigInteger operator %(BigInteger other) => _divideRem(other).$2;

  /// `-this`.
  BigInteger operator -() => _negated();

  /// `this < other`.
  bool operator <(BigInteger other) => compareTo(other) < 0;

  /// `this <= other`.
  bool operator <=(BigInteger other) => compareTo(other) <= 0;

  /// `this > other`.
  bool operator >(BigInteger other) => compareTo(other) > 0;

  /// `this >= other`.
  bool operator >=(BigInteger other) => compareTo(other) >= 0;
}
