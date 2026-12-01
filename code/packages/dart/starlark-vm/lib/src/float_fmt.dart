/// Exact port of Rust `core::fmt::Display` for `f64` (shortest mode).
///
/// Transcribes `core::num::imp::flt2dec` — `strategy::grisu::format_shortest`
/// with `strategy::dragon` fallback — plus the `to_shortest_str` rendering for
/// `Sign::Minus` with zero fractional digits. All `u64` arithmetic uses
/// [BigInt] masked to 64 bits, matching the reference's release (wrapping)
/// semantics; the reference's debug-only overflow panics have no Dart
/// equivalent and are deliberately not reproduced.
library;

import 'dart:typed_data';

/// A 64-bit float mantissa/exponent pair (`f * 2^e`), like `diy_float::Fp`.
typedef _Fp = ({BigInt f, int e});

/// A decoded finite value: the value equals `mant * 2^exp`, and anything in
/// `[(mant - minus) * 2^exp, (mant + plus) * 2^exp]` rounds to it, with the
/// bounds inclusive iff [inclusive] is true (i.e. the original mantissa was
/// even).
typedef _Decoded = ({
  BigInt mant,
  BigInt minus,
  BigInt plus,
  int exp,
  bool inclusive
});

final BigInt _mask64 = (BigInt.one << 64) - BigInt.one;
final BigInt _mask32 = (BigInt.one << 32) - BigInt.one;

/// Wrapping `u64` semantics (release builds wrap; debug may panic, which this
/// port does not reproduce).
BigInt _u64(BigInt x) => x & _mask64;

// ---------------------------------------------------------------------------
// DiyFloat
// ---------------------------------------------------------------------------

/// Correctly rounded product of [a] and [b].
_Fp _fpMul(_Fp a, _Fp b) {
  final p = a.f * b.f;
  final lo = p & _mask64;
  final hi = p >> 64;
  return (f: _u64(hi + (lo >> 63)), e: a.e + b.e + 64);
}

/// Normalize so the mantissa is at least `2^63`.
_Fp _normalize(_Fp v) {
  final lz = 64 - v.f.bitLength;
  return (f: _u64(v.f << lz), e: v.e - lz);
}

/// Normalize to the shared exponent [e] (only decreases the exponent).
_Fp _normalizeTo(_Fp v, int e) {
  final edelta = v.e - e;
  return (f: _u64(v.f << edelta), e: e);
}

// ---------------------------------------------------------------------------
// Decoder
// ---------------------------------------------------------------------------

_Decoded _decode(double f) {
  final bd = ByteData(8)..setFloat64(0, f);
  final bits =
      (BigInt.from(bd.getUint32(0)) << 32) | BigInt.from(bd.getUint32(4));
  final expBits = ((bits >> 52) & BigInt.from(0x7ff)).toInt();
  final mantBits = bits & ((BigInt.one << 52) - BigInt.one);
  if (expBits == 0) {
    // Subnormal (nonzero; zero is handled by the caller). `integer_decode`
    // doubles the mantissa to preserve the exponent, so subnormals are
    // always `inclusive`.
    final mant = mantBits << 1;
    final even = (mant & BigInt.one) == BigInt.zero;
    return (
      mant: mant,
      minus: BigInt.one,
      plus: BigInt.one,
      exp: -1075,
      inclusive: even
    );
  }
  final mant = mantBits | (BigInt.one << 52);
  final exp = expBits - 1075;
  final even = (mant & BigInt.one) == BigInt.zero;
  if (mant == BigInt.one << 52) {
    // Smallest normal mantissa: asymmetric neighbors.
    return (
      mant: mant << 2,
      minus: BigInt.one,
      plus: BigInt.from(2),
      exp: exp - 2,
      inclusive: even
    );
  }
  return (
    mant: mant << 1,
    minus: BigInt.one,
    plus: BigInt.one,
    exp: exp - 1,
    inclusive: even
  );
}

// ---------------------------------------------------------------------------
// Grisu cached powers of 10: (f, e, k) with value `f * 2^e = 10^k`.
// ---------------------------------------------------------------------------

const int _alpha = -60;
const int _gamma = -32;

final List<(BigInt, int, int)> _cachedPow10 = [
  (BigInt.parse('e61acf033d1a45df', radix: 16), -1087, -308),
  (BigInt.parse('ab70fe17c79ac6ca', radix: 16), -1060, -300),
  (BigInt.parse('ff77b1fcbebcdc4f', radix: 16), -1034, -292),
  (BigInt.parse('be5691ef416bd60c', radix: 16), -1007, -284),
  (BigInt.parse('8dd01fad907ffc3c', radix: 16), -980, -276),
  (BigInt.parse('d3515c2831559a83', radix: 16), -954, -268),
  (BigInt.parse('9d71ac8fada6c9b5', radix: 16), -927, -260),
  (BigInt.parse('ea9c227723ee8bcb', radix: 16), -901, -252),
  (BigInt.parse('aecc49914078536d', radix: 16), -874, -244),
  (BigInt.parse('823c12795db6ce57', radix: 16), -847, -236),
  (BigInt.parse('c21094364dfb5637', radix: 16), -821, -228),
  (BigInt.parse('9096ea6f3848984f', radix: 16), -794, -220),
  (BigInt.parse('d77485cb25823ac7', radix: 16), -768, -212),
  (BigInt.parse('a086cfcd97bf97f4', radix: 16), -741, -204),
  (BigInt.parse('ef340a98172aace5', radix: 16), -715, -196),
  (BigInt.parse('b23867fb2a35b28e', radix: 16), -688, -188),
  (BigInt.parse('84c8d4dfd2c63f3b', radix: 16), -661, -180),
  (BigInt.parse('c5dd44271ad3cdba', radix: 16), -635, -172),
  (BigInt.parse('936b9fcebb25c996', radix: 16), -608, -164),
  (BigInt.parse('dbac6c247d62a584', radix: 16), -582, -156),
  (BigInt.parse('a3ab66580d5fdaf6', radix: 16), -555, -148),
  (BigInt.parse('f3e2f893dec3f126', radix: 16), -529, -140),
  (BigInt.parse('b5b5ada8aaff80b8', radix: 16), -502, -132),
  (BigInt.parse('87625f056c7c4a8b', radix: 16), -475, -124),
  (BigInt.parse('c9bcff6034c13053', radix: 16), -449, -116),
  (BigInt.parse('964e858c91ba2655', radix: 16), -422, -108),
  (BigInt.parse('dff9772470297ebd', radix: 16), -396, -100),
  (BigInt.parse('a6dfbd9fb8e5b88f', radix: 16), -369, -92),
  (BigInt.parse('f8a95fcf88747d94', radix: 16), -343, -84),
  (BigInt.parse('b94470938fa89bcf', radix: 16), -316, -76),
  (BigInt.parse('8a08f0f8bf0f156b', radix: 16), -289, -68),
  (BigInt.parse('cdb02555653131b6', radix: 16), -263, -60),
  (BigInt.parse('993fe2c6d07b7fac', radix: 16), -236, -52),
  (BigInt.parse('e45c10c42a2b3b06', radix: 16), -210, -44),
  (BigInt.parse('aa242499697392d3', radix: 16), -183, -36),
  (BigInt.parse('fd87b5f28300ca0e', radix: 16), -157, -28),
  (BigInt.parse('bce5086492111aeb', radix: 16), -130, -20),
  (BigInt.parse('8cbccc096f5088cc', radix: 16), -103, -12),
  (BigInt.parse('d1b71758e219652c', radix: 16), -77, -4),
  (BigInt.parse('9c40000000000000', radix: 16), -50, 4),
  (BigInt.parse('e8d4a51000000000', radix: 16), -24, 12),
  (BigInt.parse('ad78ebc5ac620000', radix: 16), 3, 20),
  (BigInt.parse('813f3978f8940984', radix: 16), 30, 28),
  (BigInt.parse('c097ce7bc90715b3', radix: 16), 56, 36),
  (BigInt.parse('8f7e32ce7bea5c70', radix: 16), 83, 44),
  (BigInt.parse('d5d238a4abe98068', radix: 16), 109, 52),
  (BigInt.parse('9f4f2726179a2245', radix: 16), 136, 60),
  (BigInt.parse('ed63a231d4c4fb27', radix: 16), 162, 68),
  (BigInt.parse('b0de65388cc8ada8', radix: 16), 189, 76),
  (BigInt.parse('83c7088e1aab65db', radix: 16), 216, 84),
  (BigInt.parse('c45d1df942711d9a', radix: 16), 242, 92),
  (BigInt.parse('924d692ca61be758', radix: 16), 269, 100),
  (BigInt.parse('da01ee641a708dea', radix: 16), 295, 108),
  (BigInt.parse('a26da3999aef774a', radix: 16), 322, 116),
  (BigInt.parse('f209787bb47d6b85', radix: 16), 348, 124),
  (BigInt.parse('b454e4a179dd1877', radix: 16), 375, 132),
  (BigInt.parse('865b86925b9bc5c2', radix: 16), 402, 140),
  (BigInt.parse('c83553c5c8965d3d', radix: 16), 428, 148),
  (BigInt.parse('952ab45cfa97a0b3', radix: 16), 455, 156),
  (BigInt.parse('de469fbd99a05fe3', radix: 16), 481, 164),
  (BigInt.parse('a59bc234db398c25', radix: 16), 508, 172),
  (BigInt.parse('f6c69a72a3989f5c', radix: 16), 534, 180),
  (BigInt.parse('b7dcbf5354e9bece', radix: 16), 561, 188),
  (BigInt.parse('88fcf317f22241e2', radix: 16), 588, 196),
  (BigInt.parse('cc20ce9bd35c78a5', radix: 16), 614, 204),
  (BigInt.parse('98165af37b2153df', radix: 16), 641, 212),
  (BigInt.parse('e2a0b5dc971f303a', radix: 16), 667, 220),
  (BigInt.parse('a8d9d1535ce3b396', radix: 16), 694, 228),
  (BigInt.parse('fb9b7cd9a4a7443c', radix: 16), 720, 236),
  (BigInt.parse('bb764c4ca7a44410', radix: 16), 747, 244),
  (BigInt.parse('8bab8eefb6409c1a', radix: 16), 774, 252),
  (BigInt.parse('d01fef10a657842c', radix: 16), 800, 260),
  (BigInt.parse('9b10a4e5e9913129', radix: 16), 827, 268),
  (BigInt.parse('e7109bfba19c0c9d', radix: 16), 853, 276),
  (BigInt.parse('ac2820d9623bf429', radix: 16), 880, 284),
  (BigInt.parse('80444b5e7aa7cf85', radix: 16), 907, 292),
  (BigInt.parse('bf21e44003acdd2d', radix: 16), 933, 300),
  (BigInt.parse('8e679c2f5e44ff8f', radix: 16), 960, 308),
  (BigInt.parse('d433179d9c8cb841', radix: 16), 986, 316),
  (BigInt.parse('9e19db92b4e31ba9', radix: 16), 1013, 324),
  (BigInt.parse('eb96bf6ebadf77d9', radix: 16), 1039, 332),
];

(int, _Fp) _cachedPower(int alpha, int gamma) {
  const offset = -1087;
  const range = 80; // CACHED_POW10.len() - 1
  const domain = 2126; // CACHED_POW10_LAST_E - CACHED_POW10_FIRST_E
  final idx = ((gamma - offset) * range) ~/ domain;
  final entry = _cachedPow10[idx];
  return (entry.$3, (f: entry.$1, e: entry.$2));
}

/// Given `x > 0`, returns `(k, 10^k)` with `10^k <= x < 10^(k+1)`.
(int, int) _maxPow10(int x) {
  const x9 = 1000000000;
  const x8 = 100000000;
  const x7 = 10000000;
  const x6 = 1000000;
  const x5 = 100000;
  const x4 = 10000;
  const x3 = 1000;
  const x2 = 100;
  const x1 = 10;
  if (x < x4) {
    if (x < x2) {
      if (x < x1) {
        return (0, 1);
      } else {
        return (1, x1);
      }
    } else {
      if (x < x3) {
        return (2, x2);
      } else {
        return (3, x3);
      }
    }
  } else {
    if (x < x6) {
      if (x < x5) {
        return (4, x4);
      } else {
        return (5, x5);
      }
    } else if (x < x8) {
      if (x < x7) {
        return (6, x6);
      } else {
        return (7, x7);
      }
    } else {
      if (x < x9) {
        return (8, x8);
      } else {
        return (9, x9);
      }
    }
  }
}

// ---------------------------------------------------------------------------
// Grisu shortest mode (with Dragon fallback in [formatShortest]).
// ---------------------------------------------------------------------------

/// The shortest mode implementation for Grisu.
///
/// Returns `null` when it would return an inexact representation otherwise.
(List<int>, int)? _grisuShortest(_Decoded d) {
  final buf = <int>[];
  // Start with the normalized values with the shared exponent.
  var plus = _normalize((f: _u64(d.mant + d.plus), e: d.exp));
  var minus = _normalizeTo((f: _u64(d.mant - d.minus), e: d.exp), plus.e);
  var v = _normalizeTo((f: _u64(d.mant), e: d.exp), plus.e);

  final pow = _cachedPower(_alpha - plus.e - 64, _gamma - plus.e - 64);
  final minusk = pow.$1;
  final cached = pow.$2;

  // Scale. This gives the maximal error of 1 ulp.
  plus = _fpMul(plus, cached);
  minus = _fpMul(minus, cached);
  v = _fpMul(v, cached);

  final plus1 = _u64(plus.f + BigInt.one);
  final minus1 = _u64(minus.f - BigInt.one);
  final e = -plus.e; // shared exponent

  // Divide `plus1` into integral and fractional parts.
  final plus1int = ((plus1 >> e) & _mask32).toInt();
  final plus1frac = plus1 & ((BigInt.one << e) - BigInt.one);

  // Largest `10^maxKappa` no more than `plus1`.
  final maxk = _maxPow10(plus1int);
  final maxKappa = maxk.$1;
  var tenKappa = maxk.$2;

  final exp = maxKappa - minusk + 1;

  final delta1 = _u64(plus1 - minus1);
  final delta1frac = delta1 & ((BigInt.one << e) - BigInt.one);

  // Render integral parts, checking accuracy at each step.
  var remainder = plus1int; // digits yet to be rendered
  while (true) {
    final q = remainder ~/ tenKappa;
    final r = remainder % tenKappa;
    buf.add(0x30 + q);

    final plus1rem = _u64((BigInt.from(r) << e) + plus1frac);
    if (plus1rem < delta1) {
      final tk = _u64(BigInt.from(tenKappa) << e);
      return _roundAndWeed(
          buf, exp, plus1rem, delta1, _u64(plus1 - v.f), tk, BigInt.one);
    }

    // Break once all integral digits are rendered.
    if (buf.length > maxKappa) break;

    tenKappa ~/= 10;
    remainder = r;
  }

  // Render fractional parts via repeated multiplication.
  var fracRemainder = plus1frac;
  var threshold = delta1frac;
  var ulp = BigInt.one;
  while (true) {
    fracRemainder = _u64(fracRemainder * BigInt.from(10));
    threshold = _u64(threshold * BigInt.from(10));
    ulp = _u64(ulp * BigInt.from(10));

    final q = (fracRemainder >> e).toInt();
    final r = fracRemainder & ((BigInt.one << e) - BigInt.one);
    buf.add(0x30 + q);

    if (r < threshold) {
      final tk = BigInt.one << e; // implicit divisor
      return _roundAndWeed(
          buf, exp, r, threshold, _u64((plus1 - v.f) * ulp), tk, ulp);
    }

    fracRemainder = r;
  }
}

/// Rounding phase (successively decrease the last digit toward the closest
/// representation to `v + 1 ulp`) then weeding phase (reject unless also
/// closest to `v - 1 ulp` and strictly inside the safe region).
///
/// All arguments are scaled by a common implicit `k`:
/// - `remainder = (plus1 % 10^kappa) * k`
/// - `threshold = (plus1 - minus1) * k` (and `remainder < threshold`)
/// - `plus1v = (plus1 - v) * k`
/// - `tenKappa = 10^kappa * k`
/// - `ulp = 2^-e * k`
(List<int>, int)? _roundAndWeed(List<int> buf, int exp, BigInt remainder,
    BigInt threshold, BigInt plus1v, BigInt tenKappa, BigInt ulp) {
  final plus1vDown = _u64(plus1v + ulp); // plus1 - (v - 1 ulp)
  final plus1vUp = _u64(plus1v - ulp); // plus1 - (v + 1 ulp)

  var plus1w = remainder; // plus1 - w(n)
  // Stop when `TC1 || TC2 || (TC3a && TC3b)` (see the reference comments);
  // the loop condition below is its inverse.
  while (plus1w < plus1vUp &&
      _u64(threshold - plus1w) >= tenKappa &&
      (_u64(plus1w + tenKappa) < plus1vUp ||
          _u64(plus1vUp - plus1w) >= _u64(plus1w + tenKappa - plus1vUp))) {
    buf[buf.length - 1] -= 1;
    plus1w = _u64(plus1w + tenKappa);
  }

  // The representation must also be closest to `v - 1 ulp`.
  if (plus1w < plus1vDown &&
      _u64(threshold - plus1w) >= tenKappa &&
      (_u64(plus1w + tenKappa) < plus1vDown ||
          _u64(plus1vDown - plus1w) >= _u64(plus1w + tenKappa - plus1vDown))) {
    return null;
  }

  // Reject any representation outside [minus0, plus0].
  if (_u64(ulp << 1) <= plus1w && plus1w <= _u64(threshold - _u64(ulp << 2))) {
    return (buf, exp);
  }
  return null;
}

// ---------------------------------------------------------------------------
// Dragon shortest mode (exact fallback).
// ---------------------------------------------------------------------------

/// Finds `k0` with `10^(k0-1) < mant * 2^exp <= 10^(k0+1)`.
int _estimateScalingFactor(BigInt mant, int exp) {
  final nbits = (mant - BigInt.one).bitLength;
  // 1292913986 = floor(2^32 * log_10 2); always underestimates (or is exact).
  return ((nbits + exp) * 1292913986) >> 32;
}

/// When [digits] holds decimal digit codes, increase the last digit and
/// propagate the carry. Returns an extra trailing digit when the length
/// changes (`999..` -> `1000..` with increased exponent, or `1` for empty).
int? _roundUp(List<int> digits) {
  var i = digits.length - 1;
  while (i >= 0 && digits[i] == 0x39) {
    i--; // coverage:ignore-line
  }
  // The carry paths below never fire in practice: no hit in a 2M-input
  // hunt over 10k Dragon fallbacks (the reference calls the all-nines
  // case "possibly impossible"). Transcribed for safety, excluded here.
  // coverage:ignore-start
  if (i < 0) {
    if (digits.isEmpty) return 0x31; // '1'
    digits[0] = 0x31; // '1'
    for (var j = 1; j < digits.length; j++) {
      digits[j] = 0x30;
    }
    return 0x30; // '0'
  }
  // coverage:ignore-end
  digits[i] += 1;
  for (var j = i + 1; j < digits.length; j++) {
    digits[j] = 0x30; // coverage:ignore-line
  }
  return null;
}

/// The shortest mode implementation for Dragon (Burger-Dybvig).
(List<int>, int) _dragonShortest(_Decoded d) {
  // `a.cmp(&b) < rounding` is `a <= b` when inclusive, `a < b` otherwise.
  bool within(BigInt a, BigInt b) =>
      d.inclusive ? a.compareTo(b) <= 0 : a.compareTo(b) < 0;

  var k = _estimateScalingFactor(d.mant + d.plus, d.exp);

  // Convert to fractional form: v = mant / scale etc.
  var mant = d.mant;
  var minus = d.minus;
  var plus = d.plus;
  var scale = BigInt.one;
  if (d.exp < 0) {
    scale <<= -d.exp;
  } else {
    mant <<= d.exp;
    minus <<= d.exp;
    plus <<= d.exp;
  }

  // Divide `mant` by `10^k`.
  if (k >= 0) {
    scale *= BigInt.from(10).pow(k);
  } else {
    final p = BigInt.from(10).pow(-k);
    mant *= p;
    minus *= p;
    plus *= p;
  }

  final buf = <int>[];
  if (within(scale, mant + plus)) {
    // Equivalent to scaling `scale` by 10.
    k += 1;
  } else {
    mant *= BigInt.from(10);
    minus *= BigInt.from(10);
    plus *= BigInt.from(10);
  }

  final scale2 = scale << 1;
  final scale4 = scale << 2;
  final scale8 = scale << 3;

  while (true) {
    var digit = 0;
    if (mant >= scale8) {
      mant -= scale8;
      digit += 8;
    }
    if (mant >= scale4) {
      mant -= scale4;
      digit += 4;
    }
    if (mant >= scale2) {
      mant -= scale2;
      digit += 2;
    }
    if (mant >= scale) {
      mant -= scale;
      digit += 1;
    }
    buf.add(0x30 + digit);

    final down = within(mant, minus);
    final up = within(scale, mant + plus);
    if (down || up) {
      if (up && (!down || (mant << 1) >= scale)) {
        final c = _roundUp(buf);
        if (c != null) {
          buf.add(c); // coverage:ignore-line
          k += 1; // coverage:ignore-line
        }
      }
      return (buf, k);
    }

    mant *= BigInt.from(10);
    minus *= BigInt.from(10);
    plus *= BigInt.from(10);
  }
}

// ---------------------------------------------------------------------------
// Rendering (`to_shortest_str` with `Sign::Minus`, zero fractional digits).
// ---------------------------------------------------------------------------

/// Format `0.<digits> * 10^exp` in plain decimal form.
String _renderDec(List<int> digits, int exp) {
  final s = String.fromCharCodes(digits);
  if (exp <= 0) return '0.${'0' * (-exp)}$s';
  if (exp < s.length) return '${s.substring(0, exp)}.${s.substring(exp)}';
  return '$s${'0' * (exp - s.length)}';
}

/// Format [f] exactly like Rust's `{}` Display for `f64`: shortest
/// round-trip digits in plain decimal notation, `inf`/`-inf`/`NaN` spellings.
String formatShortest(double f) {
  if (f.isNaN) return 'NaN';
  if (f.isInfinite) return f.isNegative ? '-inf' : 'inf';
  final bd = ByteData(8)..setFloat64(0, f);
  final negative = bd.getUint8(0) & 0x80 != 0;
  if (f == 0.0) return negative ? '-0' : '0';
  final decoded = _decode(f);
  final result = _grisuShortest(decoded) ?? _dragonShortest(decoded);
  final body = _renderDec(result.$1, result.$2);
  return negative ? '-$body' : body;
}
