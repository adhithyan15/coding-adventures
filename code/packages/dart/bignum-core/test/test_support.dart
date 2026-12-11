/// Shared differential-test support for the bignum-core lane: the
/// reference's deterministic generators reproduced bit-for-bit (via [BigInt]
/// masking, since Dart `int` is 63 value bits), the naive bit-vector oracle,
/// and the `i128` oracle helpers.
library;

import 'dart:typed_data';

import 'package:coding_adventures_bignum_core/bignum_core.dart';

/// Mask keeping 64-bit LCG state exact.
final BigInt _mask64 = (BigInt.one << 64) - BigInt.one;

/// The reference's splitmix-finalized LCG (lib.rs `Lcg`, tests/bitwise.rs
/// `Lcg`): identical streams, bit for bit.
class LcgMixed {
  LcgMixed(int seed) : _state = BigInt.from(seed) & _mask64;

  BigInt _state;

  BigInt nextU64() {
    _state = (_state * BigInt.from(6364136223846793005) +
            BigInt.from(1442695040888963407)) &
        _mask64;
    var x = _state;
    x = ((x ^ (x >> 31)) * BigInt.parse('2545f4914f6cdd1d', radix: 16)) &
        _mask64;
    return (x ^ (x >> 29)) & _mask64;
  }

  /// A signed value with magnitude in `[0, 2^bits)` and a random sign.
  BigInt nextI128(int bits) {
    final hi = nextU64();
    final lo = nextU64();
    final mask = (BigInt.one << bits) - BigInt.one;
    final mag = (((hi << 64) | lo) & mask);
    return nextU64() & BigInt.one == BigInt.one ? -mag : mag;
  }
}

/// The reference's raw LCG (rational/decimal/float tests): state update only,
/// no output mixing.
class LcgRaw {
  LcgRaw(int seed) : _state = BigInt.from(seed) & _mask64;

  BigInt _state;

  BigInt next() {
    _state = (_state * BigInt.from(6364136223846793005) +
            BigInt.from(1442695040888963407)) &
        _mask64;
    return _state;
  }
}

final BigInt minI128 = -(BigInt.one << 127);
final BigInt maxI128 = (BigInt.one << 127) - BigInt.one;

bool inI128(BigInt v) => v >= minI128 && v <= maxI128;

/// Truncating quotient/remainder of [a] by [b] (Rust `/`/`%` semantics).
/// Dart `~/` already truncates toward zero, so this is direct.
(BigInt, BigInt) truncDivRem(BigInt a, BigInt b) {
  final q = a ~/ b;
  return (q, a - q * b);
}

BigInteger big(BigInt v) => BigInteger.fromBigInt(v);

/// The reference's interesting-values table, verbatim (as [BigInt]).
List<BigInt> interestingValues() {
  final v = <BigInt>[
    BigInt.zero,
    BigInt.one,
    -BigInt.one,
    BigInt.from(2),
    -BigInt.from(2),
    BigInt.from(10),
    -BigInt.from(10),
    BigInt.from(255),
    BigInt.from(256),
    BigInt.from(65535),
    BigInt.from(65536),
    BigInt.parse('9223372036854775807'),
    BigInt.parse('-9223372036854775808'),
    BigInt.parse('18446744073709551615'),
    BigInt.from(1000003),
    BigInt.from(999999937),
    BigInt.from(2147483647),
    BigInt.from(4294967295),
    BigInt.from(4294967296),
    BigInt.from(4294967297),
  ];
  for (final p in [31, 32, 33, 63, 64, 65, 95, 96, 97, 120]) {
    final val = BigInt.one << p;
    v.addAll([val, val - BigInt.one, val + BigInt.one, -val]);
  }
  return v;
}

/// Builds a "wide" BigInteger (typically several limbs) from the LCG.
BigInteger makeWide(LcgMixed rng) {
  final limbs = (rng.nextU64() % BigInt.from(5)).toInt() + 1;
  var acc = BigInteger.zero();
  final base = BigInteger.fromInt(1 << 32);
  for (var i = 0; i < limbs; i++) {
    acc = acc.mul(base).add(BigInteger.fromBigInt(rng.nextU64()));
  }
  return rng.nextU64() & BigInt.one == BigInt.one ? -acc : acc;
}

/// A `u64` seed that may exceed the `int` range (written as hex text).
LcgMixed mixedSeed(String hex) =>
    LcgMixed(0).._state = BigInt.parse(hex, radix: 16);

LcgRaw rawSeed(String hex) => LcgRaw(0).._state = BigInt.parse(hex, radix: 16);

// ---------------------------------------------------------------------------
// Naive bit-vector reference (tests/bitwise.rs, verbatim logic).
// ---------------------------------------------------------------------------

List<bool> _trimBits(List<bool> b) {
  final out = List<bool>.of(b);
  while (out.isNotEmpty && !out.last) {
    out.removeLast();
  }
  return out;
}

List<bool> toBits(BigInteger n) {
  final s = n.toStringRadix(2);
  if (s == '0') return <bool>[];
  return s.split('').reversed.map((c) => c == '1').toList();
}

BigInteger fromBits(List<bool> b) {
  final t = _trimBits(b);
  if (t.isEmpty) return BigInteger.zero();
  final s = t.reversed.map((x) => x ? '1' : '0').join();
  return BigInteger.parseRadix(s, 2);
}

List<bool> zipBits(List<bool> a, List<bool> b, bool Function(bool, bool) f) {
  final n = a.length > b.length ? a.length : b.length;
  return List<bool>.generate(
      n, (i) => f(i < a.length ? a[i] : false, i < b.length ? b[i] : false));
}

List<bool> refShl(List<bool> a, int k) {
  if (a.isEmpty) return <bool>[];
  return [...List<bool>.filled(k, false), ...a];
}

List<bool> refShr(List<bool> a, int k) =>
    k >= a.length ? <bool>[] : a.sublist(k);

int refLog2(List<bool> a) {
  final t = _trimBits(a);
  return t.isEmpty ? 0 : t.length - 1;
}

// ---------------------------------------------------------------------------
// f64 bit helpers.
// ---------------------------------------------------------------------------

int doubleToBits(double x) {
  final bytes = ByteData(8)..setFloat64(0, x);
  return bytes.getUint64(0);
}

double bitsToDouble(BigInt bits) {
  var v = bits & _mask64;
  // Re-sign for `setUint64`'s signed-int parameter (same bit pattern).
  if (v > BigInt.parse('7fffffffffffffff', radix: 16)) {
    v -= BigInt.one << 64;
  }
  final bytes = ByteData(8)..setUint64(0, v.toInt());
  return bytes.getFloat64(0);
}

/// Whether [x] is a normal f64 (exponent bits 1..=2046).
bool isNormalDouble(double x) {
  if (x == 0.0 || !x.isFinite) return false;
  final exp =
      (BigInt.from(doubleToBits(x)) & _mask64) >> 52 & BigInt.from(0x7ff);
  final e = exp.toInt();
  return e >= 1 && e <= 2046;
}
