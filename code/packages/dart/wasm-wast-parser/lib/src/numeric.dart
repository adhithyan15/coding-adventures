/// WAT numeric literals: richer than plain number parsing.
/// See the reference module docs; behavior mirrors it exactly.
library;

import 'dart:typed_data';

import 'errors.dart';

/// Strip WAT's `_` digit-separator syntax. Placement must already have
/// been checked by [validUnderscoreRun] on the RAW run first.
String _stripUnderscores(String s) => s.replaceAll('_', '');

bool _isDigit(int unit, int radix) {
  if (unit >= 0x30 && unit <= 0x39) return true;
  if (radix == 16) {
    if (unit >= 0x41 && unit <= 0x46) return true;
    if (unit >= 0x61 && unit <= 0x66) return true;
  }
  return false;
}

int _digitValue(int unit) {
  if (unit >= 0x30 && unit <= 0x39) return unit - 0x30;
  if (unit >= 0x41 && unit <= 0x46) return unit - 0x41 + 10;
  return unit - 0x61 + 10;
}

/// Parse [s] (no sign, no underscores) as an unsigned magnitude in
/// [radix], failing past 2^128 - 1 exactly like Rust's
/// `u128::from_str_radix`/`parse::<u128>` (including rejecting the
/// empty string). Manual accumulation rather than `int.tryParse` so
/// huge-but-valid-prefix inputs exit early instead of allocating.
bool validUnderscoreRun(String run) {
  if (run.isEmpty) return true;
  final units = run.codeUnits;
  if (units.first == 0x5F || units.last == 0x5F) return false;
  return !run.contains('__');
}

bool validFloatGrammar(String rest, String m0, String m1) {
  var expIdx = -1;
  for (var i = 0; i < rest.length; i++) {
    final c = rest[i];
    if (c == m0 || c == m1) {
      expIdx = i;
      break;
    }
  }
  final String mantissa;
  final String exp;
  if (expIdx < 0) {
    mantissa = rest;
    exp = '';
  } else {
    mantissa = rest.substring(0, expIdx);
    exp = rest.substring(expIdx + 1);
  }
  if (expIdx >= 0) {
    var expDigits = exp;
    if (expDigits.startsWith('+') || expDigits.startsWith('-')) {
      expDigits = expDigits.substring(1);
    }
    if (expDigits.isNotEmpty && !validUnderscoreRun(expDigits)) {
      return false;
    }
  }
  final dotIdx = mantissa.indexOf('.');
  final String intPart;
  final String fracPart;
  if (dotIdx < 0) {
    intPart = mantissa;
    fracPart = '';
  } else {
    intPart = mantissa.substring(0, dotIdx);
    fracPart = mantissa.substring(dotIdx + 1);
  }
  if (intPart.isEmpty) return false;
  return validUnderscoreRun(intPart) && validUnderscoreRun(fracPart);
}

(bool, BigInt) _parseIntMagnitude(String text, int pos) {
  final bool neg;
  final String rest;
  if (text.startsWith('-')) {
    neg = true;
    rest = text.substring(1);
  } else if (text.startsWith('+')) {
    neg = false;
    rest = text.substring(1);
  } else {
    neg = false;
    rest = text;
  }
  final BigInt magnitude;
  if (rest.startsWith('0x') || rest.startsWith('0X')) {
    final hex = rest.substring(2);
    if (!validUnderscoreRun(hex)) {
      throw InvalidNumericLiteral(pos, text);
    }
    magnitude = _parseMagnitude(_stripUnderscores(hex), 16, pos, text);
  } else {
    if (!validUnderscoreRun(rest)) {
      throw InvalidNumericLiteral(pos, text);
    }
    magnitude = _parseMagnitude(_stripUnderscores(rest), 10, pos, text);
  }
  return (neg, magnitude);
}

final BigInt _i32min = BigInt.from(-2147483648);
final BigInt _u32maxPlus1 = BigInt.from(4294967296);
final BigInt _i8min = BigInt.from(-128);
final BigInt _u8maxPlus1 = BigInt.from(256);
final BigInt _i16min = BigInt.from(-32768);
final BigInt _u16maxPlus1 = BigInt.from(65536);
final BigInt _u64max = (BigInt.one << 64) - BigInt.one;
final BigInt _u32max = BigInt.from(0xFFFFFFFF);

int _signedTo(int bits, BigInt magnitude, bool neg) {
  final signed = neg ? -magnitude : magnitude;
  return signed.toSigned(bits).toInt();
}

int parseI32(String text, int pos) {
  final (neg, mag) = _parseIntMagnitude(text, pos);
  final signed = neg ? -mag : mag;
  if (signed < _i32min || signed >= _u32maxPlus1) {
    throw InvalidNumericLiteralForType(pos, text, 'i32');
  }
  return _signedTo(32, mag, neg);
}

int parseU32(String text, int pos) {
  final (neg, mag) = _parseIntMagnitude(text, pos);
  if (neg || mag > _u32max) {
    throw InvalidNumericLiteralForType(pos, text, 'u32 limit');
  }
  return mag.toInt();
}

BigInt parseU64(String text, int pos) {
  final (neg, mag) = _parseIntMagnitude(text, pos);
  if (neg || mag > _u64max) {
    throw InvalidNumericLiteralForType(pos, text, 'u64 limit');
  }
  return mag;
}

int parseI8(String text, int pos) {
  final (neg, mag) = _parseIntMagnitude(text, pos);
  final signed = neg ? -mag : mag;
  if (signed < _i8min || signed >= _u8maxPlus1) {
    throw InvalidNumericLiteralForType(pos, text, 'i8');
  }
  return _signedTo(8, mag, neg);
}

int parseI16(String text, int pos) {
  final (neg, mag) = _parseIntMagnitude(text, pos);
  final signed = neg ? -mag : mag;
  if (signed < _i16min || signed >= _u16maxPlus1) {
    throw InvalidNumericLiteralForType(pos, text, 'i16');
  }
  return _signedTo(16, mag, neg);
}

int parseI64(String text, int pos) {
  final (neg, mag) = _parseIntMagnitude(text, pos);
  if (neg) {
    if (mag > (BigInt.one << 63)) {
      throw InvalidNumericLiteralForType(pos, text, 'i64');
    }
    return (-mag).toInt();
  } else {
    if (mag > _u64max) {
      throw InvalidNumericLiteralForType(pos, text, 'i64');
    }
    return mag.toSigned(64).toInt();
  }
}

int parseLaneIndex(String text, int pos) {
  // The lane-index grammar allows no sign at all, not even `+`.
  if (text.startsWith('+') || text.startsWith('-')) {
    throw InvalidNumericLiteral(pos, text);
  }
  // NOTE: no underscore-placement check here — the reference strips
  // first and checks the prefix second in exactly this function
  // (unlike every other integer path), so mirror it precisely.
  final cleaned = _stripUnderscores(text);
  final BigInt magnitude;
  if (cleaned.startsWith('0x') || cleaned.startsWith('0X')) {
    magnitude =
        _parseMagnitude(cleaned.substring(2), 16, pos, text, maxBits: 32);
  } else {
    magnitude = _parseMagnitude(cleaned, 10, pos, text, maxBits: 32);
  }
  if (magnitude > BigInt.from(0xFF)) {
    throw InvalidNumericLiteralForType(pos, text, 'lane index');
  }
  return magnitude.toInt();
}

/// Parse [s] (underscores already stripped) as an unsigned magnitude
/// in [radix], failing past 2^128 - 1 (or 2^32 - 1 for [maxBits] 32)
/// exactly like Rust's `u128::from_str_radix`/`u32::from_str_radix`
/// (including rejecting the empty string AND any sign -- callers strip
/// at most one leading sign first, exactly like the reference, so a
/// second sign here is malformed, never skipped).
BigInt _parseMagnitude(String s, int radix, int pos, String text,
    {int maxBits = 128}) {
  final digits = s;
  if (digits.startsWith('-') || digits.startsWith('+')) {
    throw InvalidNumericLiteral(pos, text);
  }
  if (digits.isEmpty) {
    throw InvalidNumericLiteral(pos, text);
  }
  var value = BigInt.zero;
  for (var i = 0; i < digits.length; i++) {
    final unit = digits.codeUnitAt(i);
    if (!_isDigit(unit, radix)) {
      throw InvalidNumericLiteral(pos, text);
    }
    value = value * BigInt.from(radix) + BigInt.from(_digitValue(unit));
    if (value.bitLength > maxBits) {
      throw InvalidNumericLiteral(pos, text);
    }
  }
  return value;
}

// ─────────────────────────────────────────────────────────────────────────
// Hex floats
// ─────────────────────────────────────────────────────────────────────────

const int _satI64Max = 9223372036854775807;
const int _satI64Min = -9223372036854775808;

(int, List<int>, int) _splitHexFloatParts(
    String stripped, String text, int pos) {
  var expIdx = -1;
  for (var i = 0; i < stripped.length; i++) {
    final c = stripped[i];
    if (c == 'p' || c == 'P') {
      expIdx = i;
      break;
    }
  }
  final String mantissaStr;
  final String expStr;
  if (expIdx < 0) {
    mantissaStr = stripped;
    expStr = '0';
  } else {
    mantissaStr = stripped.substring(0, expIdx);
    expStr = stripped.substring(expIdx + 1);
  }
  final dotIdx = mantissaStr.indexOf('.');
  final String intPart;
  final String fracPart;
  if (dotIdx < 0) {
    intPart = mantissaStr;
    fracPart = '';
  } else {
    intPart = mantissaStr.substring(0, dotIdx);
    fracPart = mantissaStr.substring(dotIdx + 1);
  }
  if (intPart.isEmpty && fracPart.isEmpty) {
    throw InvalidNumericLiteral(pos, text);
  }
  final digits = <int>[];
  void pushDigits(String part) {
    for (var i = 0; i < part.length; i++) {
      final unit = part.codeUnitAt(i);
      if (!_isDigit(unit, 16)) {
        throw InvalidNumericLiteral(pos, text);
      }
      digits.add(_digitValue(unit));
    }
  }

  pushDigits(intPart);
  pushDigits(fracPart);
  final exponent = _parseI64(expStr, pos, text);
  // Saturating: `exponent` is attacker-controlled i64; plain
  // subtraction near i64::MIN would wrap (the reference saturates
  // for the same security-review reason).
  final shift = 4 * fracPart.length;
  final baseExp2 =
      exponent >= _satI64Min + shift ? exponent - shift : _satI64Min;
  return (baseExp2, digits, fracPart.length);
}

int _parseI64(String s, int pos, String text) {
  if (s.isEmpty) {
    throw InvalidNumericLiteral(pos, text);
  }
  var neg = false;
  var digits = s;
  if (digits.startsWith('-')) {
    neg = true;
    digits = digits.substring(1);
  } else if (digits.startsWith('+')) {
    digits = digits.substring(1);
  }
  if (digits.isEmpty) {
    throw InvalidNumericLiteral(pos, text);
  }
  var value = BigInt.zero;
  for (var i = 0; i < digits.length; i++) {
    final unit = digits.codeUnitAt(i);
    if (unit < 0x30 || unit > 0x39) {
      throw InvalidNumericLiteral(pos, text);
    }
    value = value * BigInt.from(10) + BigInt.from(unit - 0x30);
    final limit = neg ? BigInt.one << 63 : BigInt.from(_satI64Max);
    if (value > limit) {
      throw InvalidNumericLiteral(pos, text);
    }
  }
  return neg ? -value.toInt() : value.toInt();
}

/// Round an arbitrary-length hex-float mantissa to the nearest
/// representable IEEE-754 value, correctly (round-to-nearest,
/// ties-to-even). Returns `(expField, mantissa)` bit fields.
/// Ports `round_hex_mantissa` exactly, including its saturating
/// arithmetic and DoS-guard early returns.
(int, int) roundHexMantissa(
    List<int> digits, int baseExp2, int mantissaBits, int expBias) {
  final minNormalExp = 1 - expBias;
  final reservedField = 2 * expBias + 1;

  var first = -1;
  for (var i = 0; i < digits.length; i++) {
    if (digits[i] != 0) {
      first = i;
      break;
    }
  }
  if (first < 0) {
    return (0, 0);
  }
  final sig = digits.sublist(first);
  final n = sig.length;
  final leadBits = sig[0].bitLength;
  final bitlen = (n - 1) * 4 + leadBits;

  int bitAt(int k) {
    if (k < 0) return 0;
    final nibbleFromEnd = k ~/ 4;
    if (nibbleFromEnd >= n) return 0;
    final nibble = sig[n - 1 - nibbleFromEnd];
    return (nibble >> (k % 4)) & 1;
  }

  // e = baseExp2 + bitlen - 1, saturating (Dart ints wrap; the
  // reference saturates to keep the guards below meaningful).
  var e = baseExp2 > _satI64Max - bitlen ? _satI64Max : baseExp2 + bitlen;
  e = e == _satI64Min ? _satI64Min : e - 1;

  if (e < minNormalExp - mantissaBits - 1) {
    return (0, 0);
  }
  if (e > expBias) {
    return (reservedField, 0);
  }

  final refExp = e > minNormalExp ? e : minNormalExp;
  final isNormal = e >= minNormalExp;

  var mantissa = 0;
  for (var i = 0; i < mantissaBits; i++) {
    mantissa = (mantissa << 1) | bitAt(refExp - 1 - i - baseExp2);
  }
  final guard = bitAt(refExp - 1 - mantissaBits - baseExp2);
  var sticky = false;
  final stickyTop = refExp - 2 - mantissaBits - baseExp2;
  // Bounded: past the early returns, this span is digit-count-sized
  // (same argument as the reference's DoS-guard comment).
  for (var k = stickyTop; k >= 0; k--) {
    if (bitAt(k) != 0) {
      sticky = true;
      break;
    }
  }
  final roundUp = guard == 1 && (sticky || (mantissa & 1) == 1);

  var expField = isNormal ? e + expBias : 0;
  if (roundUp) {
    mantissa += 1;
    if (mantissa == (1 << mantissaBits)) {
      mantissa = 0;
      expField += 1;
    }
  }

  if (expField >= reservedField) {
    return (reservedField, 0);
  }
  return (expField, mantissa);
}

// ─────────────────────────────────────────────────────────────────────────
// Decimal floats
// ─────────────────────────────────────────────────────────────────────────

int _doubleToBits(double value) {
  final data = ByteData(8)..setFloat64(0, value);
  // setFloat64/getUint64 share an endianness, so this round-trips the
  // exact bit pattern regardless of which it is.
  return data.getUint64(0);
}

bool _isAsciiWhitespace(int unit) =>
    unit == 0x20 || unit == 0x09 || unit == 0x0A || unit == 0x0D;

/// Decimal magnitude to f64 bits. `double.tryParse` is correctly
/// rounded, matching Rust's parse; the pre-checks below close the
/// two acceptance gaps (Dart tolerates surrounding whitespace,
/// which Rust rejects; and Dart only knows `Infinity`/`NaN` while
/// Rust takes any case of `inf`/`infinity`/`nan`).
int _decimalToF64Bits(String stripped, int pos, String text) {
  for (var i = 0; i < stripped.length; i++) {
    if (_isAsciiWhitespace(stripped.codeUnitAt(i))) {
      throw InvalidNumericLiteral(pos, text);
    }
  }
  final lowered = stripped.toLowerCase();
  if (lowered == 'inf' || lowered == 'infinity') {
    return 0x7FF0000000000000;
  }
  if (lowered == 'nan') {
    return 0x7FF8000000000000;
  }
  final value = double.tryParse(stripped);
  if (value == null) {
    throw InvalidNumericLiteral(pos, text);
  }
  return _doubleToBits(value);
}

/// Correctly-rounded decimal string to f32 bits — single rounding,
/// never via an f64 intermediate (which would double-round).
///
/// Exact BigInt rational arithmetic: the value is M × 10^F (M from
/// the significant digits), short-circuited to ±inf below/above the
/// f32 range, else rounded to nearest-even from exact bits. At most
/// 64 significant digits are kept with a sticky flag for the rest —
/// provably exact for f32 (the dropped tail sits 2^200+ below the
/// kept ULP), and it bounds all BigInts to a few hundred bits no
/// matter how absurd the input.
int _decimalToF32Bits(String stripped, int pos, String text) {
  for (var i = 0; i < stripped.length; i++) {
    if (_isAsciiWhitespace(stripped.codeUnitAt(i))) {
      throw InvalidNumericLiteral(pos, text);
    }
  }
  final lowered = stripped.toLowerCase();
  if (lowered == 'inf' || lowered == 'infinity') {
    return 0x7F800000;
  }
  if (lowered == 'nan') {
    return 0x7FC00000;
  }
  // Split mantissa / exponent at the first e/E.
  var expIdx = -1;
  for (var i = 0; i < stripped.length; i++) {
    final c = stripped.codeUnitAt(i);
    if (c == 0x65 || c == 0x45) {
      expIdx = i;
      break;
    }
  }
  final String mantissa;
  final String expPart;
  if (expIdx < 0) {
    mantissa = stripped;
    expPart = '';
  } else {
    mantissa = stripped.substring(0, expIdx);
    expPart = stripped.substring(expIdx + 1);
  }
  final dotIdx = mantissa.indexOf('.');
  final String intPart;
  final String fracPart;
  if (dotIdx < 0) {
    intPart = mantissa;
    fracPart = '';
  } else {
    intPart = mantissa.substring(0, dotIdx);
    fracPart = mantissa.substring(dotIdx + 1);
    if (fracPart.contains('.')) {
      throw InvalidNumericLiteral(pos, text);
    }
  }
  if (!_isAllAsciiDigits(intPart) ||
      intPart.isEmpty ||
      !_isAllAsciiDigits(fracPart)) {
    throw InvalidNumericLiteral(pos, text);
  }
  var expValue = 0;
  if (expIdx >= 0) {
    var digits = expPart;
    var neg = false;
    if (digits.startsWith('+')) {
      digits = digits.substring(1);
    } else if (digits.startsWith('-')) {
      neg = true;
      digits = digits.substring(1);
    }
    if (digits.isEmpty || !_isAllAsciiDigits(digits)) {
      throw InvalidNumericLiteral(pos, text);
    }
    for (var i = 0; i < digits.length; i++) {
      expValue = expValue * 10 + (digits.codeUnitAt(i) - 0x30);
      if (expValue > 2000000) {
        expValue = 2000000;
        break;
      }
    }
    if (neg) expValue = -expValue;
  }
  // Normalize: strip leading zeros, keep 64 significant digits plus
  // a sticky flag for anything dropped.
  final allDigits = intPart + fracPart;
  var firstNonZero = 0;
  while (firstNonZero < allDigits.length &&
      allDigits.codeUnitAt(firstNonZero) == 0x30) {
    firstNonZero += 1;
  }
  if (firstNonZero == allDigits.length) {
    return 0x00000000; // +0.0 (sign applied by the caller)
  }
  const maxSig = 64;
  final sigEnd = firstNonZero + maxSig < allDigits.length
      ? firstNonZero + maxSig
      : allDigits.length;
  var m = BigInt.zero;
  for (var i = firstNonZero; i < sigEnd; i++) {
    m = m * BigInt.from(10) + BigInt.from(allDigits.codeUnitAt(i) - 0x30);
  }
  var sticky = false;
  for (var i = sigEnd; i < allDigits.length; i++) {
    if (allDigits.codeUnitAt(i) != 0x30) {
      sticky = true;
      break;
    }
  }
  final keptLen = sigEnd - firstNonZero;
  final fPrime =
      expValue - fracPart.length + (allDigits.length - firstNonZero - keptLen);
  // value = M × 10^F' + R, 0 ≤ R < 10^F', R > 0 ⟺ sticky.
  if (fPrime >= 39) {
    return 0x7F800000; // ≥ 1e39 > f32 max midpoint
  }
  if (fPrime + 65 <= -46) {
    return 0x00000000; // < 1e-46 < 2^-150, flushes to zero
  }
  if (fPrime >= 0) {
    final v = m * BigInt.from(10).pow(fPrime);
    final bitlen = v.bitLength;
    final e2 = bitlen - 1;
    if (e2 > 127) return 0x7F800000;
    // e2 ≥ 0 always here (V ≥ 1): normal, never subnormal.
    final shift = bitlen - 24;
    final keptBig = shift > 0 ? v >> shift : v << -shift;
    final mantissa0 = (keptBig & BigInt.from(0xFFFFFF)).toInt();
    final guard = shift > 0 ? ((v >> (shift - 1)) & BigInt.one).toInt() : 0;
    var stickyBit = sticky;
    if (shift > 1) {
      final mask = (BigInt.one << (shift - 1)) - BigInt.one;
      if ((v & mask) != BigInt.zero) stickyBit = true;
    }
    var mantissa = mantissa0;
    if (guard == 1 && (stickyBit || (mantissa & 1) == 1)) {
      mantissa += 1;
    }
    var expField = e2 + 127;
    var mantissaField = mantissa & 0x7FFFFF;
    if (mantissa >= (1 << 24)) {
      mantissaField = 0;
      expField += 1;
    }
    if (expField >= 255) return 0x7F800000;
    return (expField << 23) | mantissaField;
  } else {
    final dPrime = -fPrime;
    // value × 2^t with t chosen so the quotient carries the top
    // bits plus guard: Q0 = (M << t) ~/ 10^D', R0 the remainder.
    // t = 4D'+64 keeps everything small (D' ≤ ~110 here).
    final t = 4 * dPrime + 64;
    final den = BigInt.from(10).pow(dPrime);
    final num = m << t;
    final q0 = num ~/ den;
    final r0 = num % den;
    // q0 ≥ 1 always: M ≥ 1 and 2^t = 16^D' × 2^64 > 10^D', so the
    // quotient is strictly positive and bitlen ≥ 1.
    final bitlen = q0.bitLength;
    final e2 = bitlen - 1 - t;
    if (e2 > 127) return 0x7F800000;
    if (e2 < -150) return 0x00000000;
    if (e2 >= -126) {
      // Normal: top 24 bits of Q0, guard + sticky below, plus the
      // division remainder and dropped digits as sticky.
      final shift = bitlen - 24;
      final kept = (q0 >> (shift > 0 ? shift : 0)).toInt() & 0xFFFFFF;
      final guard = shift > 0 ? ((q0 >> (shift - 1)) & BigInt.one).toInt() : 0;
      var stickyBit = sticky || r0 != BigInt.zero;
      if (shift > 1) {
        final mask = (BigInt.one << (shift - 1)) - BigInt.one;
        if ((q0 & mask) != BigInt.zero) stickyBit = true;
      }
      var mantissa = kept;
      if (guard == 1 && (stickyBit || (mantissa & 1) == 1)) {
        mantissa += 1;
      }
      var expField = e2 + 127;
      var mantissaField = mantissa & 0x7FFFFF;
      if (mantissa >= (1 << 24)) {
        mantissaField = 0;
        expField += 1;
      }
      if (expField >= 255) return 0x7F800000;
      return (expField << 23) | mantissaField;
    } else {
      // Subnormal or zero: value × 2^149 rounded to an integer is
      // the mantissa field directly. Q0 = floor(value × 2^t);
      // want round(value × 2^149) = round(Q0 / 2^(t-149)) with the
      // remainder + dropped digits as sticky.
      final down = t - 149;
      BigInt q;
      bool rem;
      if (down >= 0) {
        q = q0 >> down;
        final mask =
            down == 0 ? BigInt.zero : (BigInt.one << down) - BigInt.one;
        rem = (q0 & mask) != BigInt.zero || r0 != BigInt.zero || sticky;
        // Unreachable: this subnormal path implies value < 2^-126,
        // hence D' >= 38, hence down = 4D'-85 > 0. Kept defensive.
        // coverage:ignore-start
      } else {
        q = q0 << -down;
        rem = r0 != BigInt.zero || sticky;
        // coverage:ignore-end
      }
      var mfield = q.toInt();
      // Round-half-even on the dropped bit: guard is bit 0 of the
      // pre-shift... reconstruct: we want round(Q0/2^down + frac).
      // Take guard = lowest dropped bit, sticky = rest + rem.
      int guard;
      bool st;
      if (down <= 0) {
        guard = 0;
        st = rem;
      } else {
        guard = ((q0 >> (down - 1)) & BigInt.one).toInt();
        final mask =
            down <= 1 ? BigInt.zero : (BigInt.one << (down - 1)) - BigInt.one;
        st = ((q0 & mask) != BigInt.zero) || rem;
      }
      if (guard == 1 && (st || (mfield & 1) == 1)) {
        mfield += 1;
      }
      if (mfield >= (1 << 23)) {
        // Rounded up across the subnormal/normal boundary.
        return (1 << 23);
      }
      return mfield & 0x7FFFFF;
    }
  }
  // Unused, but keeps the shape obvious.
  // ignore: dead_code
  // ignore_for_file: unused_element
}

bool _isAllAsciiDigits(String s) {
  for (var i = 0; i < s.length; i++) {
    final c = s.codeUnitAt(i);
    if (c < 0x30 || c > 0x39) return false;
  }
  return true;
}

int parseF64Bits(String text, int pos) {
  final bool neg;
  final String rest;
  if (text.startsWith('-')) {
    neg = true;
    rest = text.substring(1);
  } else if (text.startsWith('+')) {
    neg = false;
    rest = text.substring(1);
  } else {
    neg = false;
    rest = text;
  }
  final int bits;
  if (rest == 'inf') {
    bits = 0x7FF0000000000000;
  } else if (rest == 'nan') {
    bits = 0x7FF8000000000000;
  } else if (rest.startsWith('nan:0x') || rest.startsWith('nan:0X')) {
    final payloadStr = rest.substring('nan:0x'.length);
    final payload =
        _parseMagnitude(_stripUnderscores(payloadStr), 16, pos, text);
    if (payload == BigInt.zero || payload > BigInt.from(0x000FFFFFFFFFFFFF)) {
      throw InvalidNumericLiteral(pos, text);
    }
    bits = 0x7FF0000000000000 | payload.toInt();
  } else {
    bits = _parseFloatMagnitudeF64Bits(rest, pos, text);
  }
  return neg ? bits | 0x8000000000000000 : bits;
}

int parseF32Bits(String text, int pos) {
  final bool neg;
  final String rest;
  if (text.startsWith('-')) {
    neg = true;
    rest = text.substring(1);
  } else if (text.startsWith('+')) {
    neg = false;
    rest = text.substring(1);
  } else {
    neg = false;
    rest = text;
  }
  final int bits;
  if (rest == 'inf') {
    bits = 0x7F800000;
  } else if (rest == 'nan') {
    bits = 0x7FC00000;
  } else if (rest.startsWith('nan:0x') || rest.startsWith('nan:0X')) {
    final payloadStr = rest.substring('nan:0x'.length);
    final payload =
        _parseMagnitude(_stripUnderscores(payloadStr), 16, pos, text);
    if (payload == BigInt.zero || payload > BigInt.from(0x007FFFFF)) {
      throw InvalidNumericLiteral(pos, text);
    }
    bits = 0x7F800000 | payload.toInt();
  } else {
    bits = _parseFloatMagnitudeF32Bits(rest, pos, text);
  }
  return neg ? bits | 0x80000000 : bits;
}

int _parseFloatMagnitudeF64Bits(String rest, int pos, String text) {
  final int bits;
  if (rest.startsWith('0x') || rest.startsWith('0X')) {
    final hex = rest.substring(2);
    if (!validFloatGrammar(hex, 'p', 'P')) {
      throw InvalidNumericLiteral(pos, text);
    }
    final stripped = _stripUnderscores(hex);
    final parts = _splitHexFloatParts(stripped, text, pos);
    final rounded = roundHexMantissa(parts.$2, parts.$1, 52, 1023);
    bits = (rounded.$1 << 52) | rounded.$2;
  } else {
    if (!validFloatGrammar(rest, 'e', 'E')) {
      throw InvalidNumericLiteral(pos, text);
    }
    bits = _decimalToF64Bits(_stripUnderscores(rest), pos, text);
  }
  if (bits == 0x7FF0000000000000) {
    throw InvalidNumericLiteralForType(pos, text, 'f64');
  }
  return bits;
}

int _parseFloatMagnitudeF32Bits(String rest, int pos, String text) {
  final int bits;
  if (rest.startsWith('0x') || rest.startsWith('0X')) {
    final hex = rest.substring(2);
    if (!validFloatGrammar(hex, 'p', 'P')) {
      throw InvalidNumericLiteral(pos, text);
    }
    final stripped = _stripUnderscores(hex);
    final parts = _splitHexFloatParts(stripped, text, pos);
    final rounded = roundHexMantissa(parts.$2, parts.$1, 23, 127);
    bits = ((rounded.$1 << 23) | rounded.$2) & 0xFFFFFFFF;
  } else {
    if (!validFloatGrammar(rest, 'e', 'E')) {
      throw InvalidNumericLiteral(pos, text);
    }
    bits = _decimalToF32Bits(_stripUnderscores(rest), pos, text);
  }
  if (bits == 0x7F800000) {
    throw InvalidNumericLiteralForType(pos, text, 'f32');
  }
  return bits;
}
