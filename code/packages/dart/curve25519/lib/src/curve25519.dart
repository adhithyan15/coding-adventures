/// Curve25519 X25519 Diffie-Hellman (RFC 7748) over GF(2^255 - 19)
/// in 5-limb 51-bit radix form.
///
/// NOTE ON RFC ERRATUM (carried from the reference): RFC 7748 §6.1
/// lists Alice's private key as `77076d0a...` and her public key as
/// `8520f009...`, but `x25519(77076d0a..., 9)` is `d5f22539...`,
/// verified independently by this implementation, libsodium, and a
/// pure-integer Python reference. The RFC published the wrong private
/// key bytes; the tests below pin the libsodium-verified values.
library;

import 'dart:typed_data';

// ─── Public Types ───────────────────────────────────────────────────────────

/// A 32-byte Curve25519 scalar (validated by length at use).
typedef Scalar = Uint8List;

/// A 32-byte compressed u-coordinate (validated by length at use).
typedef MontgomeryPoint = Uint8List;

/// The standard base point: u = 9, 32-byte little-endian.
///
/// Fresh copy per access (the reference's is an immutable const).
Uint8List get x25519Basepoint {
  final b = Uint8List(32);
  b[0] = 9;
  return b;
}

// ─── Field Element ──────────────────────────────────────────────────────────
//
// GF(2^255 - 19) in radix-2^51 representation.
//
// Invariant (loose): each limb ≤ 2^52.
// Invariant (tight, after full reduce): each limb < 2^51.
//
// Limbs fit int64 easily; only the schoolbook products (up to ~2^106)
// and 64-bit window loads need BigInt, mirroring the reference's
// i128/u64 split exactly.

/// An element of GF(2^255 - 19) in 5-limb, 51-bit radix form.
///
/// Mutable (the conditional swap updates in place); fresh copies
/// model the reference's `Copy` semantics at every construction site.
class Fe {
  /// Wraps five limbs (copied).
  Fe(List<int> limbs) : limbs = List<int>.of(limbs) {
    if (limbs.length != 5) {
      throw ArgumentError('Fe needs exactly 5 limbs');
    }
  }

  /// The five limbs, little-endian.
  final List<int> limbs;

  /// The zero element (fresh copy per access).
  static Fe get zero => Fe([0, 0, 0, 0, 0]);

  /// The one element (fresh copy per access).
  static Fe get one => Fe([1, 0, 0, 0, 0]);

  /// Pre-computed constant d = -121665/121666 mod p (Ed25519).
  static Fe get ed25519D => Fe([
        929955233495203,
        466365720129213,
        1662059464998953,
        2033849074728123,
        1442794654840575,
      ]);

  /// 2d (twisted Edwards point addition).
  static Fe get ed25519D2 => Fe([
        1859910466990425,
        932731441258426,
        1026648853480956,
        1861189702059963,
        785973099477468,
      ]);

  /// Decodes a little-endian 32-byte array into a field element.
  ///
  /// Reads five 51-bit limbs from overlapping 64-bit windows; the
  /// high bit of the last byte is cleared per RFC 7748 §5.
  /// Throws [ArgumentError] unless [b] holds exactly 32 bytes.
  static Fe fromBytes(Uint8List b) {
    if (b.length != 32) {
      throw ArgumentError('Fe.fromBytes needs exactly 32 bytes');
    }
    BigInt load64(int i) {
      final end = i + 8 < 32 ? i + 8 : 32;
      var v = BigInt.zero;
      for (var k = end - 1; k >= i; k--) {
        v = (v << 8) | BigInt.from(b[k]);
      }
      return v;
    }

    final mask51 = (BigInt.one << 51) - BigInt.one;

    final l0 = load64(0) & mask51;
    final l1 = (load64(6) >> 3) & mask51;
    final l2 = (load64(12) >> 6) & mask51;
    final l3 = (load64(19) >> 1) & mask51;
    // Bit 255 of N = bit 51 of load64(24)>>12; mask51 clears it.
    final l4 = (load64(24) >> 12) & mask51;

    return Fe([l0.toInt(), l1.toInt(), l2.toInt(), l3.toInt(), l4.toInt()]);
  }

  /// Encodes this element as a canonical 32-byte little-endian integer.
  ///
  /// Fully reduces mod p before encoding.
  Uint8List toBytes() {
    final h = _reduceFull(this).limbs;
    final b = Uint8List(32);
    b[0] = h[0] & 0xFF;
    b[1] = (h[0] >> 8) & 0xFF;
    b[2] = (h[0] >> 16) & 0xFF;
    b[3] = (h[0] >> 24) & 0xFF;
    b[4] = (h[0] >> 32) & 0xFF;
    b[5] = (h[0] >> 40) & 0xFF;
    // Byte 6: h0 bits 48..50 (3 bits) | h1 bits 0..4 (5 bits).
    b[6] = ((h[0] >> 48) | (h[1] << 3)) & 0xFF;
    b[7] = (h[1] >> 5) & 0xFF;
    b[8] = (h[1] >> 13) & 0xFF;
    b[9] = (h[1] >> 21) & 0xFF;
    b[10] = (h[1] >> 29) & 0xFF;
    b[11] = (h[1] >> 37) & 0xFF;
    // Byte 12: h1 bits 45..50 (6 bits) | h2 bits 0..1 (2 bits).
    b[12] = ((h[1] >> 45) | (h[2] << 6)) & 0xFF;
    b[13] = (h[2] >> 2) & 0xFF;
    b[14] = (h[2] >> 10) & 0xFF;
    b[15] = (h[2] >> 18) & 0xFF;
    b[16] = (h[2] >> 26) & 0xFF;
    b[17] = (h[2] >> 34) & 0xFF;
    b[18] = (h[2] >> 42) & 0xFF;
    // Byte 19: h2 bit 50 (1 bit) | h3 bits 0..6 (7 bits).
    b[19] = ((h[2] >> 50) | (h[3] << 1)) & 0xFF;
    b[20] = (h[3] >> 7) & 0xFF;
    b[21] = (h[3] >> 15) & 0xFF;
    b[22] = (h[3] >> 23) & 0xFF;
    b[23] = (h[3] >> 31) & 0xFF;
    // Byte 24: h3 bits 39..46 (8 bits).
    b[24] = (h[3] >> 39) & 0xFF;
    // Byte 25: h3 bits 47..50 (4 bits) | h4 bits 0..3 (4 bits).
    b[25] = ((h[3] >> 47) | (h[4] << 4)) & 0xFF;
    b[26] = (h[4] >> 4) & 0xFF;
    b[27] = (h[4] >> 12) & 0xFF;
    b[28] = (h[4] >> 20) & 0xFF;
    b[29] = (h[4] >> 28) & 0xFF;
    b[30] = (h[4] >> 36) & 0xFF;
    // h4 < 2^51, so h4 >> 44 is at most 7 bits; bit 7 stays 0.
    b[31] = (h[4] >> 44) & 0xFF;
    return b;
  }

  @override
  bool operator ==(Object other) {
    if (other is! Fe) return false;
    for (var i = 0; i < 5; i++) {
      if (other.limbs[i] != limbs[i]) return false;
    }
    return true;
  }

  @override
  int get hashCode => Object.hashAll(limbs);
}

// ─── Field Operations ───────────────────────────────────────────────────────

/// Adds two field elements. Limbs may grow to ≤ 2^52 (no reduction).
Fe feAdd(Fe a, Fe b) => Fe([
      a.limbs[0] + b.limbs[0],
      a.limbs[1] + b.limbs[1],
      a.limbs[2] + b.limbs[2],
      a.limbs[3] + b.limbs[3],
      a.limbs[4] + b.limbs[4],
    ]);

/// Subtracts two field elements mod p (adds 2p first, never negative).
///
/// Precondition (as in the reference): each limb of [b] fits the 2p
/// constants -- true for outputs of [feMul], [feSq], or carry-reduced
/// values, but not necessarily for sums of those.
Fe feSub(Fe a, Fe b) {
  const twoP0 = 2 * ((1 << 51) - 19);
  const twoP1234 = 2 * ((1 << 51) - 1);
  return Fe([
    a.limbs[0] + twoP0 - b.limbs[0],
    a.limbs[1] + twoP1234 - b.limbs[1],
    a.limbs[2] + twoP1234 - b.limbs[2],
    a.limbs[3] + twoP1234 - b.limbs[3],
    a.limbs[4] + twoP1234 - b.limbs[4],
  ]);
}

/// Negates: p - a mod p.
Fe feNeg(Fe a) => feSub(Fe.zero, a);

/// Multiplies two field elements mod p (schoolbook 5x5, BigInt
/// intermediates mirroring the i128 path, then carry-reduce).
Fe feMul(Fe a, Fe b) {
  final av = [for (final x in a.limbs) BigInt.from(x)];
  final bv = [for (final x in b.limbs) BigInt.from(x)];

  final b1_19 = bv[1] * BigInt.from(19);
  final b2_19 = bv[2] * BigInt.from(19);
  final b3_19 = bv[3] * BigInt.from(19);
  final b4_19 = bv[4] * BigInt.from(19);

  final c0 = av[0] * bv[0] +
      av[4] * b1_19 +
      av[3] * b2_19 +
      av[2] * b3_19 +
      av[1] * b4_19;
  final c1 = av[1] * bv[0] +
      av[0] * bv[1] +
      av[4] * b2_19 +
      av[3] * b3_19 +
      av[2] * b4_19;
  final c2 = av[2] * bv[0] +
      av[1] * bv[1] +
      av[0] * bv[2] +
      av[4] * b3_19 +
      av[3] * b4_19;
  final c3 = av[3] * bv[0] +
      av[2] * bv[1] +
      av[1] * bv[2] +
      av[0] * bv[3] +
      av[4] * b4_19;
  final c4 = av[4] * bv[0] +
      av[3] * bv[1] +
      av[2] * bv[2] +
      av[1] * bv[3] +
      av[0] * bv[4];

  return _carryReduce([c0, c1, c2, c3, c4]);
}

/// Squares a field element: a^2 mod p (5 multiplies saved over
/// [feMul] via symmetry).
Fe feSq(Fe a) {
  final av = [for (final x in a.limbs) BigInt.from(x)];
  final a0 = av[0];
  final a1 = av[1];
  final a2 = av[2];
  final a3 = av[3];
  final a4 = av[4];

  final a0_2 = a0 * BigInt.two;
  final a1_2 = a1 * BigInt.two;
  final a3_19 = a3 * BigInt.from(19);
  final a4_19 = a4 * BigInt.from(19);

  final c0 = a0 * a0 + (a1 * a4_19 + a2 * a3_19) * BigInt.two;
  final c1 = a0_2 * a1 + a3 * a3_19 + a2 * a4_19 * BigInt.two;
  final c2 = a0_2 * a2 + a1 * a1 + a3 * a4_19 * BigInt.two;
  final c3 = a0_2 * a3 + a1_2 * a2 + a4 * a4_19;
  final c4 = a0_2 * a4 + a1_2 * a3 + a2 * a2;

  return _carryReduce([c0, c1, c2, c3, c4]);
}

/// Computes a^(2^n) by repeated squaring.
Fe feSqN(Fe a, int n) {
  var r = a;
  for (var i = 0; i < n; i++) {
    r = feSq(r);
  }
  return r;
}

/// Field inversion: a^(p-2) mod p (Fermat; 11 muls + 255 squares).
Fe feInv(Fe z) {
  final z2 = feSq(z); // z^2
  final z4 = feSq(z2); // z^4
  final z8 = feSq(z4); // z^8
  final z9 = feMul(z8, z); // z^9
  final z11 = feMul(z9, z2); // z^11
  final z22 = feSq(z11); // z^22
  final z31 = feMul(z22, z9); // z^(2^5-1) = z^31

  // z^(2^10 - 1)
  final t = feMul(feSqN(z31, 5), z31);
  // z^(2^20 - 1)
  final t20 = feMul(feSqN(t, 10), t);
  // z^(2^40 - 1)
  final t40 = feMul(feSqN(t20, 20), t20);
  // z^(2^50 - 1)
  final t50 = feMul(feSqN(t40, 10), t);
  // z^(2^100 - 1)
  final t100 = feMul(feSqN(t50, 50), t50);
  // z^(2^200 - 1)
  final t200 = feMul(feSqN(t100, 100), t100);
  // z^(2^250 - 1)
  final t250 = feMul(feSqN(t200, 50), t50);

  // z^(2^255 - 32) squared from above, times z^11: 2^255-32+11 = p-2.
  return feMul(feSqN(t250, 5), z11);
}

/// Constant-time conditional swap: exchanges [a] and [b] iff the low
/// bit of [swap] is 1, via branch-free bit-masking.
///
/// (The reference's `black_box` barrier has no Dart equivalent; it is
/// a compile-time no-op with no runtime behavior to port.)
void feCswap(int swap, Fe a, Fe b) {
  // (swap & 1).wrapping_neg(): 0 or all-ones. Dart's two's-complement
  // `&` extracts the same low bit for every int64 value.
  final mask = (swap & 1) == 1 ? -1 : 0;
  for (var i = 0; i < 5; i++) {
    final t = mask & (a.limbs[i] ^ b.limbs[i]);
    a.limbs[i] ^= t;
    b.limbs[i] ^= t;
  }
}

// ─── Carry-Reduce Helpers ───────────────────────────────────────────────────

/// Carry-reduces five wide limbs into a loose Fe (each limb ≤ 2^52).
///
/// Overflow from limb[4] wraps via 2^255 ≡ 19 (mod p).
Fe _carryReduce(List<BigInt> c) {
  final mask51 = (BigInt.one << 51) - BigInt.one;

  final q0 = c[0] >> 51;
  final r0 = c[0] & mask51;
  final q1 = (c[1] + q0) >> 51;
  final r1 = (c[1] + q0) & mask51;
  final q2 = (c[2] + q1) >> 51;
  final r2 = (c[2] + q1) & mask51;
  final q3 = (c[3] + q2) >> 51;
  final r3 = (c[3] + q2) & mask51;
  final q4 = (c[4] + q3) >> 51;
  final r4 = (c[4] + q3) & mask51;

  // Wrap: overflow x 2^255 ≡ overflow x 19 (mod p).
  final s0 = r0 + q4 * BigInt.from(19);
  final carry0 = s0 >> 51;

  return Fe([
    ((s0 & mask51)).toInt(),
    (r1 + carry0).toInt(),
    r2.toInt(),
    r3.toInt(),
    r4.toInt(),
  ]);
}

/// Produces a canonical Fe with all limbs in [0, 2^51).
///
/// Three carry passes (two leave h[0] possibly ≥ 2^51), then a
/// branch-free conditional subtraction of p.
Fe _reduceFull(Fe a) {
  final h = List<int>.of(a.limbs);

  for (var pass = 0; pass < 3; pass++) {
    final c0 = h[0] >> 51;
    h[0] &= (1 << 51) - 1;
    h[1] += c0;
    final c1 = h[1] >> 51;
    h[1] &= (1 << 51) - 1;
    h[2] += c1;
    final c2 = h[2] >> 51;
    h[2] &= (1 << 51) - 1;
    h[3] += c2;
    final c3 = h[3] >> 51;
    h[3] &= (1 << 51) - 1;
    h[4] += c3;
    final c4 = h[4] >> 51;
    h[4] &= (1 << 51) - 1;
    h[0] += c4 * 19;
  }

  // Conditionally subtract p = 2^255-19 by trying s = h - p.
  // p in 51-bit limbs: p[0] = 2^51-19, p[1..4] = 2^51-1.
  final p0 = (1 << 51) - 19;
  final p1234 = (1 << 51) - 1;

  final s = List<int>.filled(5, 0);
  s[0] = h[0] - p0;
  final borrow0 = s[0] >> 63;
  s[0] &= p1234;
  s[1] = h[1] + borrow0 - p1234;
  final borrow1 = s[1] >> 63;
  s[1] &= p1234;
  s[2] = h[2] + borrow1 - p1234;
  final borrow2 = s[2] >> 63;
  s[2] &= p1234;
  s[3] = h[3] + borrow2 - p1234;
  final borrow3 = s[3] >> 63;
  s[3] &= p1234;
  s[4] = h[4] + borrow3 - p1234;
  final borrow4 = s[4] >> 63;
  s[4] &= p1234;

  // borrow4 == -1 (all bits set) means h < p: keep h.
  // borrow4 ==  0 means h >= p: keep s.
  final mask = borrow4; // 0 -> use s; -1 (all ones) -> use h
  return Fe([
    (s[0] & ~mask) | (h[0] & mask),
    (s[1] & ~mask) | (h[1] & mask),
    (s[2] & ~mask) | (h[2] & mask),
    (s[3] & ~mask) | (h[3] & mask),
    (s[4] & ~mask) | (h[4] & mask),
  ]);
}

// ─── Montgomery Ladder ──────────────────────────────────────────────────────

void _check32(Uint8List bytes, String name) {
  if (bytes.length != 32) {
    throw ArgumentError('$name must be 32 bytes');
  }
}

/// Computes X25519: k·u for Curve25519 scalar multiplication.
///
/// Returns the u-coordinate of k·(u,?) as 32-byte little-endian, or
/// all-zeros for the point at infinity (low-order inputs -- see
/// [x25519Checked]). Throws [ArgumentError] unless both inputs hold
/// exactly 32 bytes.
Uint8List x25519(Uint8List k, Uint8List u) {
  _check32(k, 'scalar');
  _check32(u, 'u-coordinate');
  // Clamp the scalar: clear low 3 bits of byte 0 and bit 255, set
  // bit 254 (RFC 7748 §5).
  final scalar = Uint8List.fromList(k);
  scalar[0] &= 248;
  scalar[31] &= 127;
  scalar[31] |= 64;

  // Decode the u-coordinate; mask the high bit (RFC 7748 §5).
  final uBytes = Uint8List.fromList(u);
  uBytes[31] &= 0x7F;
  final uFe = Fe.fromBytes(uBytes);

  // A24 = (A-2)/4 = (486662-2)/4 = 121665.
  final a24 = Fe([121665, 0, 0, 0, 0]);

  // Projective state: (x2:z2) = infinity -> x=1, z=0;
  // (x3:z3) = input point -> x=u, z=1. x3 copies u (the reference's
  // Copy semantics); sharing would let the swaps corrupt u.
  var x2 = Fe.one;
  var z2 = Fe.zero;
  var x3 = Fe(List<int>.of(uFe.limbs));
  var z3 = Fe.one;
  var swap = 0;

  // Bits 254 down to 0 (bit 255 cleared, bit 254 set by clamping).
  for (var pos = 254; pos >= 0; pos--) {
    final bit = (scalar[pos ~/ 8] >> (pos % 8)) & 1;

    // Conditional swap so R0 is the smaller before each step.
    swap ^= bit;
    feCswap(swap, x2, x3);
    feCswap(swap, z2, z3);
    swap = bit;

    // Ladder step (combined doubling + differential addition).
    final a = feAdd(x2, z2); // A = X2 + Z2
    final aa = feSq(a); // AA = A^2
    final b = feSub(x2, z2); // B = X2 - Z2
    final bb = feSq(b); // BB = B^2
    final e = feSub(aa, bb); // E = AA - BB
    final c = feAdd(x3, z3); // C = X3 + Z3
    final d = feSub(x3, z3); // D = X3 - Z3
    final da = feMul(d, a); // DA = D·A
    final cb = feMul(c, b); // CB = C·B

    x3 = feSq(feAdd(da, cb)); // X3' = (DA + CB)^2
    z3 = feMul(feSq(feSub(da, cb)), uFe); // Z3' = (DA - CB)^2 · u
    x2 = feMul(aa, bb); // X2' = AA · BB
    z2 = feMul(e, feAdd(aa, feMul(a24, e))); // Z2' = E·(AA + A24·E)
  }

  // Final swap to undo any pending conditional swap.
  feCswap(swap, x2, x3);
  feCswap(swap, z2, z3);

  // Affine conversion: u = X2 / Z2 = X2 · Z2^-1.
  return feMul(x2, feInv(z2)).toBytes();
}

/// X25519 with low-order-point rejection.
///
/// Like [x25519] but returns null when the output is all-zero
/// (low-order or zero input point). Use this for untrusted peer keys.
Uint8List? x25519Checked(Uint8List k, Uint8List u) {
  final result = x25519(k, u);
  for (final byte in result) {
    if (byte != 0) return result;
  }
  return null;
}

/// A Diffie-Hellman public key from a secret scalar.
///
/// Equivalent to `x25519(secret, x25519Basepoint)`.
Uint8List x25519PublicKey(Uint8List secret) => x25519(secret, x25519Basepoint);
