/// Bit-blasting: fixed-width integers as circuits.
///
/// A `w`-bit integer is `w` Boolean signals, least significant bit
/// first. Semantics are SMT-LIB `QF_BV`'s, including its edge cases:
/// shifts by the width or more give all zeros (all copies of the
/// sign bit for `ashr`), and everything wraps.
library;

import 'aig.dart';

/// A fixed-width bit-vector: AIG edges, least significant bit first.
class BitVec {
  BitVec({required List<Edge> bits}) : bits = List<Edge>.of(bits);

  /// The bits, `bits[0]` least significant.
  final List<Edge> bits;

  /// A copy.
  BitVec copy() => BitVec(bits: bits);

  /// [width] fresh inputs.
  static BitVec input(Aig aig, int width) =>
      BitVec(bits: [for (var i = 0; i < width; i++) aig.input()]);

  /// The constant [value] truncated to [width] bits (bits above 128
  /// are 0). Values are read as unsigned, like the reference's
  /// `u128`.
  static BitVec constant(int width, BigInt value) => BitVec(bits: [
        for (var i = 0; i < width; i++)
          Edge.constant(i < 128 && ((value >> i) & BigInt.one) == BigInt.one)
      ]);

  /// A constant from explicit bits, least significant first.
  static BitVec fromBools(List<bool> bits) =>
      BitVec(bits: [for (final b in bits) Edge.constant(b)]);

  /// The width in bits.
  int width() => bits.length;

  /// The most significant (sign) bit.
  Edge msb() {
    if (bits.isEmpty) {
      throw StateError('bit-vectors have width ≥ 1');
    }
    return bits.last;
  }

  @override
  bool operator ==(Object other) =>
      other is BitVec && _bitsEqual(other.bits, bits);

  @override
  int get hashCode => Object.hashAll(bits);
}

bool _bitsEqual(List<Edge> a, List<Edge> b) {
  if (a.length != b.length) return false;
  for (var i = 0; i < a.length; i++) {
    if (a[i] != b[i]) return false;
  }
  return true;
}

void _sameWidth(BitVec a, BitVec b) {
  if (a.width() != b.width()) {
    throw ArgumentError(
        'bit-vector width mismatch (${a.width()} vs ${b.width()})');
  }
}

/// Applies a two-input gate bit by bit.
BitVec _bitwise(
    Aig aig, BitVec a, BitVec b, Edge Function(Aig, Edge, Edge) gate) {
  _sameWidth(a, b);
  return BitVec(bits: [
    for (var i = 0; i < a.bits.length; i++) gate(aig, a.bits[i], b.bits[i])
  ]);
}

/// Bitwise NOT: free, just inverted edges.
BitVec not(BitVec a) => BitVec(bits: [for (final x in a.bits) x.negate()]);

/// Bitwise AND.
BitVec and(Aig aig, BitVec a, BitVec b) =>
    _bitwise(aig, a, b, (g, x, y) => g.and(x, y));

/// Bitwise OR.
BitVec or(Aig aig, BitVec a, BitVec b) =>
    _bitwise(aig, a, b, (g, x, y) => g.or(x, y));

/// Bitwise XOR.
BitVec xor(Aig aig, BitVec a, BitVec b) =>
    _bitwise(aig, a, b, (g, x, y) => g.xor(x, y));

/// `a + b + carry_in`, returning the sum and the carry out of the
/// top bit.
(BitVec, Edge) _addWithCarry(Aig aig, BitVec a, BitVec b, Edge carryIn) {
  _sameWidth(a, b);
  var carry = carryIn;
  final bits = <Edge>[];
  for (var i = 0; i < a.bits.length; i++) {
    final x = a.bits[i], y = b.bits[i];
    final half = aig.xor(x, y);
    bits.add(aig.xor(half, carry));
    final both = aig.and(x, y);
    final propagated = aig.and(carry, half);
    carry = aig.or(both, propagated);
  }
  return (BitVec(bits: bits), carry);
}

/// `a + b` modulo 2^w (ripple carry).
BitVec add(Aig aig, BitVec a, BitVec b) =>
    _addWithCarry(aig, a, b, Edge.False).$1;

/// `a − b` modulo 2^w, as `a + ¬b + 1`.
BitVec sub(Aig aig, BitVec a, BitVec b) =>
    _addWithCarry(aig, a, not(b), Edge.True).$1;

/// `−a` modulo 2^w, as `0 − a`.
BitVec neg(Aig aig, BitVec a) =>
    sub(aig, BitVec.constant(a.width(), BigInt.zero), a);

/// `a · b` modulo 2^w: shift-and-add, keeping the low `w` bits.
///
/// Row `i` is `a << i`, kept only where `b[i]` is 1; the rows are
/// summed. That is `w` adders of `w` bits: quadratic, the price of
/// exactness.
BitVec mul(Aig aig, BitVec a, BitVec b) {
  _sameWidth(a, b);
  final w = a.width();
  var acc = BitVec.constant(w, BigInt.zero);
  for (var i = 0; i < b.bits.length; i++) {
    final bBit = b.bits[i];
    final shifted = shlConst(a, i);
    final row = BitVec(bits: [
      for (final x in shifted.bits) aig.and(x, bBit),
    ]);
    acc = add(aig, acc, row);
  }
  return acc;
}

/// `a << k` for a constant `k`: rewiring, no gates. `k ≥ w` gives
/// zero.
BitVec shlConst(BitVec a, int k) {
  final w = a.width();
  return BitVec(bits: [
    for (var i = 0; i < w; i++) i >= k ? a.bits[i - k] : Edge.False,
  ]);
}

/// Logical `a >> k` for a constant `k` (zeros shift in).
BitVec lshrConst(BitVec a, int k) {
  final w = a.width();
  return BitVec(bits: [
    for (var i = 0; i < w; i++)
      _saturatingAdd(i, k) < w ? a.bits[i + k] : Edge.False,
  ]);
}

/// Arithmetic `a >> k` for a constant `k` (copies of the sign bit
/// shift in).
BitVec ashrConst(BitVec a, int k) {
  final w = a.width();
  final sign = a.msb();
  return BitVec(bits: [
    for (var i = 0; i < w; i++) _saturatingAdd(i, k) < w ? a.bits[i + k] : sign,
  ]);
}

const int _maxInt64 = 0x7FFFFFFFFFFFFFFF;

int _saturatingAdd(int a, int b) => a > _maxInt64 - b ? _maxInt64 : a + b;

/// A shift by a variable amount: a **barrel shifter**.
///
/// The amount is a bit-vector `s`. Stage `k` shifts by `2^k` when
/// `s[k]` is 1, so the stages together shift by exactly `s`. Bits of
/// `s` whose weight `2^k` is at least `w` mean "shifted out
/// entirely"; they force the overflow value (zero, or all sign
/// bits).
BitVec _barrel(Aig aig, BitVec a, BitVec s,
    BitVec Function(BitVec, int) byConst, Edge overflowBit) {
  _sameWidth(a, s);
  final w = a.width();
  var x = a.copy();
  var overflow = Edge.False;
  for (var k = 0; k < s.bits.length; k++) {
    final bit = s.bits[k];
    if (k < 64 && (BigInt.one << k) < BigInt.from(w)) {
      final shifted = byConst(x, 1 << k);
      x = BitVec(bits: [
        for (var i = 0; i < x.bits.length; i++)
          aig.mux(bit, shifted.bits[i], x.bits[i]),
      ]);
    } else {
      overflow = aig.or(overflow, bit);
    }
  }
  return BitVec(bits: [
    for (final b in x.bits) aig.mux(overflow, overflowBit, b),
  ]);
}

/// `a << s` (SMT-LIB `bvshl`).
BitVec shl(Aig aig, BitVec a, BitVec s) =>
    _barrel(aig, a, s, shlConst, Edge.False);

/// Logical `a >> s` (SMT-LIB `bvlshr`).
BitVec lshr(Aig aig, BitVec a, BitVec s) =>
    _barrel(aig, a, s, lshrConst, Edge.False);

/// Arithmetic `a >> s` (SMT-LIB `bvashr`).
BitVec ashr(Aig aig, BitVec a, BitVec s) {
  final sign = a.msb();
  return _barrel(aig, a, s, ashrConst, sign);
}

/// `a = b`: every bit equal.
Edge eq(Aig aig, BitVec a, BitVec b) {
  _sameWidth(a, b);
  final same = <Edge>[];
  for (var i = 0; i < a.bits.length; i++) {
    same.add(aig.xnor(a.bits[i], b.bits[i]));
  }
  return aig.andAll(same);
}

/// Unsigned `a < b`: no carry out of `a + ¬b + 1` (it borrowed).
Edge ult(Aig aig, BitVec a, BitVec b) =>
    _addWithCarry(aig, a, not(b), Edge.True).$2.negate();

/// Unsigned `a ≤ b`, as `¬(b < a)`.
Edge ule(Aig aig, BitVec a, BitVec b) => ult(aig, b, a).negate();

/// Unsigned `a > b`.
Edge ugt(Aig aig, BitVec a, BitVec b) => ult(aig, b, a);

/// Unsigned `a ≥ b`.
Edge uge(Aig aig, BitVec a, BitVec b) => ule(aig, b, a);

/// Flips the sign bit. Signed order on `w` bits is unsigned order
/// after adding 2^(w−1), which flips the top bit: −128..127 becomes
/// 0..255.
BitVec _flipSign(BitVec a) {
  if (a.width() < 1) {
    throw StateError('bit-vectors have width ≥ 1');
  }
  final bits = List<Edge>.of(a.bits);
  bits[bits.length - 1] = bits.last.negate();
  return BitVec(bits: bits);
}

/// Signed `a < b`.
Edge slt(Aig aig, BitVec a, BitVec b) => ult(aig, _flipSign(a), _flipSign(b));

/// Signed `a ≤ b`.
Edge sle(Aig aig, BitVec a, BitVec b) => ule(aig, _flipSign(a), _flipSign(b));

/// Signed `a > b`.
Edge sgt(Aig aig, BitVec a, BitVec b) => slt(aig, b, a);

/// Signed `a ≥ b`.
Edge sge(Aig aig, BitVec a, BitVec b) => sle(aig, b, a);

/// `if c then t else e`, bit by bit.
BitVec ite(Aig aig, Edge c, BitVec t, BitVec e) {
  _sameWidth(t, e);
  return BitVec(bits: [
    for (var i = 0; i < t.bits.length; i++) aig.mux(c, t.bits[i], e.bits[i]),
  ]);
}

/// Restoring long division: `(⌊a / b⌋, a mod b)` for unsigned `a`,
/// `b` (schoolbook division in binary).
///
/// `r` is kept in `w + 1` bits because `2r + bit` can reach
/// `2^(w+1) − 2` before the subtraction; after it, `r < b < 2^w`
/// again.
///
/// Division by zero needs no special case and lands exactly on
/// SMT-LIB's total definition: `r ≥ 0` always holds, so every
/// quotient bit is 1 (`bvudiv a 0 = 2^w − 1`) and nothing is ever
/// subtracted, so the remainder is `a` itself (`bvurem a 0 = a`).
(BitVec, BitVec) _udivrem(Aig aig, BitVec a, BitVec b) {
  _sameWidth(a, b);
  final w = a.width();
  if (w < 1) {
    throw StateError('bit-vectors have width ≥ 1');
  }
  final bWide = zext(b, 1);
  var r = BitVec.constant(w + 1, BigInt.zero);
  final q = List<Edge>.filled(w, Edge.False);
  for (var i = w - 1; i >= 0; i--) {
    // r ← (r << 1) | a[i]; the old top bit is always 0 (see above).
    final bits = <Edge>[a.bits[i], ...r.bits.sublist(0, w)];
    final shifted = BitVec(bits: bits);
    final ge = uge(aig, shifted, bWide);
    final diff = sub(aig, shifted, bWide);
    r = ite(aig, ge, diff, shifted);
    q[i] = ge;
  }
  return (BitVec(bits: q), extract(r, w - 1, 0));
}

/// Unsigned `a / b` (SMT-LIB `bvudiv`; `a / 0 = 2^w − 1`).
BitVec udiv(Aig aig, BitVec a, BitVec b) => _udivrem(aig, a, b).$1;

/// Unsigned `a mod b` (SMT-LIB `bvurem`; `a mod 0 = a`).
BitVec urem(Aig aig, BitVec a, BitVec b) => _udivrem(aig, a, b).$2;

/// `|a|` read as an unsigned value: `−a` if the sign bit is set. The
/// most negative number maps to itself, which read unsigned is
/// `2^(w−1)`: right.
BitVec _abs(Aig aig, BitVec a) => _negateIf(aig, a.msb(), a);

/// `if flip then −x else x`.
BitVec _negateIf(Aig aig, Edge flip, BitVec x) {
  final negated = neg(aig, x);
  return ite(aig, flip, negated, x);
}

/// Signed `a / b`, truncating toward zero (SMT-LIB `bvsdiv`).
///
/// Divides the magnitudes, then negates when the signs differ. `a /
/// 0` is `−1` for `a ≥ 0` and `1` for `a < 0`, which this
/// construction yields without a special case.
BitVec sdiv(Aig aig, BitVec a, BitVec b) {
  final absA = _abs(aig, a), absB = _abs(aig, b);
  final q = udiv(aig, absA, absB);
  final differ = aig.xor(a.msb(), b.msb());
  return _negateIf(aig, differ, q);
}

/// Signed remainder; the sign follows the dividend (SMT-LIB
/// `bvsrem`).
BitVec srem(Aig aig, BitVec a, BitVec b) {
  final absA = _abs(aig, a), absB = _abs(aig, b);
  final r = urem(aig, absA, absB);
  return _negateIf(aig, a.msb(), r);
}

/// Bits `hi` down to `lo` of `a` (SMT-LIB `(_ extract hi lo)`),
/// width `hi − lo + 1`.
BitVec extract(BitVec a, int hi, int lo) {
  if (!(lo <= hi && hi < a.width())) {
    throw RangeError('extract needs lo ≤ hi < width');
  }
  return BitVec(bits: a.bits.sublist(lo, hi + 1));
}

/// `hi · 2^w_lo + lo` (SMT-LIB `concat`): `lo` supplies the low
/// bits.
BitVec concat(BitVec hi, BitVec lo) => BitVec(bits: [...lo.bits, ...hi.bits]);

/// `a` widened by [extra] zero bits (SMT-LIB `zero_extend`).
BitVec zext(BitVec a, int extra) =>
    BitVec(bits: [...a.bits, for (var i = 0; i < extra; i++) Edge.False]);

/// `a` widened by [extra] copies of its sign bit (SMT-LIB
/// `sign_extend`).
BitVec sext(BitVec a, int extra) {
  final sign = a.msb();
  return BitVec(bits: [...a.bits, for (var i = 0; i < extra; i++) sign]);
}
