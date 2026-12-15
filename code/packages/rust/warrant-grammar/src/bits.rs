//! # `Bits<N>`: the width rule and the value semantics of the hardware profile (VER04w)
//!
//! A `Bits<N>` value is an integer `v` with `0 <= v < 2^N`, `1 <= N <= 16`.  This
//! module is the **one** host-independent definition of what the operations on such
//! a value mean (VER04w section 7).  The checker uses it for every range test (a
//! written width, an `extract` bound, a literal `bits<N>(k)`), the evaluator of slice 4
//! uses it for every value, and the tests hold it against a `u128` reference.
//!
//! It is the sibling of [`crate::fixed`], and like `fixed` it is *total*: no function
//! here panics, overflows or depends on the host, whatever its arguments.
//!
//! ```text
//!   Bits<1>  .. Bits<16>     a width: a literal in 1 ..= MAX_BITS_WIDTH
//!   Bits<0>  Bits<17>        W0811: outside the range
//!   Bits<W>  Bits            W0811: not a literal / no argument
//! ```
//!
//! ## The operations, worked at `N = 4`
//!
//! ```text
//!   a = 1001 (9)   b = 1000 (8)
//!   add(a, b)      (9 + 8) mod 16            = 1      0001
//!   sub(3, 5)      (3 - 5) mod 16            = 14     1110
//!   shl(a, 1)      (9 * 2) mod 16            = 2      0010
//!   shl(a, 4)      n >= N                    = 0      (never a host shift)
//!   sar(a, 1)      sgn(a) = -7, floor(-7/2)  = -4  -> 12   1100
//!   extract<2,1>   floor(11 / 2) mod 4       = 1  (of 1011)   01
//!   concat(10, 101) 2 * 8 + 5                = 21     10101  (first argument high)
//!   sext<8>(a)     sgn(a) = -7, mod 256      = 249    11111001
//!   bit(a, 4)      i >= N                    = false
//! ```
//!
//! ## Why the range check comes before any narrowing
//!
//! The parser reads a width as a `u64`, because that is the widest integer a token
//! can name.  A width is then stored as a `u32`.  The two steps must happen in this
//! order: **range-check the `u64`, then narrow**.  Written the other way round, the
//! width `4294967297` (that is `2^32 + 1`) would first be truncated to `1`, a valid
//! width, and accepted: `Bits<4294967297>` would silently mean `Bits<1>`.
//!
//! ```text
//!   4294967297 as u32          == 1        (truncates: wrong)
//!   u32::try_from(4294967297)  == Err(..)  (refuses:   right)
//! ```
//!
//! [`checked_width`] and [`BitsTy::from_written`] do both in the one order that is
//! correct, so no caller has to remember it.  The same holds for a shift count or a
//! bit index, a `u64` of any size: it is compared with `N` as a `u64` and never cast.
//!
//! ## What is *not* here
//!
//! The evaluator's `EvalValue::Bits` (slice 4) and the circuit builder (slice 5).
//! Everything below is plain `u32` arithmetic, which is what lets the circuit side,
//! built from `bit-blaster`, be an *independent* second computation of the same
//! function (VER04w 8.3).

/// The widest `Bits<N>` a document may write (VER04w 3.3).
///
/// Sixteen is what the planned chips need, not a power of two chosen for comfort: a
/// 12-bit program counter, a 14-bit address, a 16-bit two-byte fetch.  Raising it is
/// a one-constant change here (and the sentences of VER04w 3.3, 12 and 13); lowering
/// it later would break documents that were accepted before.  Every bound that
/// depends on the width is written as a function of this constant, never as `16`.
pub const MAX_BITS_WIDTH: u32 = 16;

/// A written width, checked: `Some(w)` if `1 <= written <= MAX_BITS_WIDTH`, else `None`.
///
/// The argument is the `u64` the parser produced.  The comparison is made on the
/// `u64` and the narrowing uses `u32::try_from`, never `as` (VER04w 4.2, "No
/// narrowing before the range check").
///
/// ```text
///   checked_width(4)             == Some(4)
///   checked_width(0)             == None      (a zero-bit vector has no values)
///   checked_width(17)            == None      (over the cap)
///   checked_width(4294967297)    == None      (2^32 + 1 does not wrap to 1)
/// ```
pub fn checked_width(written: u64) -> Option<u32> {
    if written == 0 || written > u64::from(MAX_BITS_WIDTH) {
        return None;
    }
    u32::try_from(written).ok()
}

/// The largest value of an `extract` bound, an *index* (0 is allowed): `0..=15`.
pub const MAX_BITS_INDEX: u32 = MAX_BITS_WIDTH - 1;

/// A written `extract` bound, checked: `Some(b)` if `b <= MAX_BITS_INDEX`.
///
/// The comparison is made on the `u64` before any narrowing, as for a width.
///
/// ```text
///   checked_bound(0)            == Some(0)    (an index, so 0 is allowed)
///   checked_bound(15)           == Some(15)
///   checked_bound(16)           == None
///   checked_bound(4294967299)   == None       (2^32 + 3 does not wrap to 3)
/// ```
pub fn checked_bound(written: u64) -> Option<u32> {
    if written > u64::from(MAX_BITS_INDEX) {
        return None;
    }
    u32::try_from(written).ok()
}

/// The type `Bits<N>`: a width, always inside `1..=MAX_BITS_WIDTH`.
///
/// The field is private, so every `BitsTy` in the program holds a valid width and
/// every function below may rely on it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct BitsTy {
    width: u32,
}

impl BitsTy {
    /// `Bits<width>`, if `1 <= width <= MAX_BITS_WIDTH`.
    pub fn new(width: u32) -> Option<BitsTy> {
        (1..=MAX_BITS_WIDTH)
            .contains(&width)
            .then_some(BitsTy { width })
    }

    /// `Bits<written>` from a width as written in the source (a `u64`): range check
    /// first, narrowing second ([`checked_width`]).
    pub fn from_written(written: u64) -> Option<BitsTy> {
        checked_width(written).map(|width| BitsTy { width })
    }

    /// The width `N`.
    pub fn width(self) -> u32 {
        self.width
    }

    /// `2^N - 1`, the largest value (all ones).
    pub fn mask(self) -> u32 {
        mask(self.width)
    }

    /// Does the literal `k` fit, `0 <= k < 2^N`?  (The range test of `bits<N>(k)`,
    /// made on the `u64` the parser produced.)
    pub fn contains(self, k: u64) -> bool {
        k <= u64::from(self.mask())
    }

    /// The type of `extract<hi,lo>(a)` for `a: self`: `Bits<hi-lo+1>`, if
    /// `lo <= hi < N`.
    pub fn extract(self, hi: u32, lo: u32) -> Option<BitsTy> {
        if lo <= hi && hi < self.width {
            BitsTy::new(hi - lo + 1)
        } else {
            None
        }
    }

    /// The type of `concat(a, b)` for `a: self` (high) and `b: low`:
    /// `Bits<A+B>`, if `A + B <= MAX_BITS_WIDTH`.
    pub fn concat(self, low: BitsTy) -> Option<BitsTy> {
        BitsTy::new(self.width + low.width)
    }

    /// The type of `zext<M>(a)` or `sext<M>(a)` for `a: self`: `Bits<M>`, if
    /// `N <= M <= MAX_BITS_WIDTH`.  `M` is the **target** width.
    pub fn extend_to(self, target: u32) -> Option<BitsTy> {
        if target >= self.width {
            BitsTy::new(target)
        } else {
            None
        }
    }
}

/// `2^width - 1`.  Total: a width of 32 or more gives all ones, never a host shift.
pub fn mask(width: u32) -> u32 {
    if width >= u32::BITS {
        u32::MAX
    } else {
        (1u32 << width) - 1
    }
}

// ── Values ──────────────────────────────────────────────────────────────────
//
// Every value is a `u32` holding `v < 2^N` (the canonical form).  A function that
// returns a value returns a canonical one.  A function is *total*: for an argument
// that is not canonical it still returns without panicking (it masks), but its
// result is then only meaningful for canonical arguments.

/// `a + b` modulo `2^N`.  `a, b < 2^16`, so `a + b < 2^17` and no `u32` overflow.
pub fn add(ty: BitsTy, a: u32, b: u32) -> u32 {
    a.wrapping_add(b) & ty.mask()
}

/// `a - b` modulo `2^N`: `3 - 5 = -2 = 14` at `N = 4`.
pub fn sub(ty: BitsTy, a: u32, b: u32) -> u32 {
    a.wrapping_sub(b) & ty.mask()
}

/// Bitwise and.
pub fn bit_and(ty: BitsTy, a: u32, b: u32) -> u32 {
    a & b & ty.mask()
}

/// Bitwise or.
pub fn bit_or(ty: BitsTy, a: u32, b: u32) -> u32 {
    (a | b) & ty.mask()
}

/// Bitwise exclusive or.
pub fn bit_xor(ty: BitsTy, a: u32, b: u32) -> u32 {
    (a ^ b) & ty.mask()
}

/// Bitwise complement within the width: `2^N - 1 - a`.
pub fn bit_not(ty: BitsTy, a: u32) -> u32 {
    !a & ty.mask()
}

/// `a` shifted left by `n`, modulo `2^N`; `0` if `n >= N`.
///
/// `n` is an arbitrary `u64` (a source literal).  `n >= N` is decided **before** any
/// host shift, so `shl(a, 4294967296)` is `0` and not `a << 0`.
pub fn shl(ty: BitsTy, a: u32, n: u64) -> u32 {
    match u32::try_from(n) {
        Ok(n) if n < ty.width => (a << n) & ty.mask(),
        _ => 0,
    }
}

/// `a` shifted right by `n`, logical; `0` if `n >= N`.
pub fn shr(ty: BitsTy, a: u32, n: u64) -> u32 {
    match u32::try_from(n) {
        Ok(n) if n < ty.width => (a & ty.mask()) >> n,
        _ => 0,
    }
}

/// `a` shifted right by `n`, arithmetic (the sign bit is copied in).
///
/// The effective count is `m = min(n, N - 1)`, computed on the `u64` before any
/// narrowing, so every `n >= N - 1` gives the all-sign-bits result and `N = 1`
/// gives `a` itself.
///
/// ```text
///   sar(1001, 1): mask 1111, fill = 1111 & !(1111 >> 1) = 1000, (1001 >> 1) | 1000 = 1100
///   sar(1001, 9): m = 3,                                          0001 | 1110 = 1111
///   sar(0110, 5): m = 3, top bit clear, fill = 0:                 0000
/// ```
pub fn sar(ty: BitsTy, a: u32, n: u64) -> u32 {
    let mask = ty.mask();
    let a = a & mask;
    let m = n.min(u64::from(ty.width - 1)); // <= 15: the narrowing cannot fail
    let m = u32::try_from(m).unwrap_or(ty.width - 1);
    let negative = (a >> (ty.width - 1)) & 1 == 1;
    let fill = if negative { mask & !(mask >> m) } else { 0 };
    (a >> m) | fill
}

/// `extract<hi,lo>(a)`: bits `hi` down to `lo`, `floor(a / 2^lo) mod 2^(hi-lo+1)`.
///
/// Precondition (checked by [`BitsTy::extract`]): `lo <= hi < N`.  Total anyway: a
/// reversed or oversized pair gives `0` or a masked value, never a panic.
///
/// The field width `hi - lo + 1` is computed in `u64`: in `u32` it would wrap to `0`
/// (and panic in a debug build) at `hi = u32::MAX, lo = 0`, the one pair whose width
/// is `2^32`.  A width that does not fit a `u32` is "at least 32 bits", and
/// [`mask`] already maps every such width to all ones.
///
/// ```text
///   extract(a, u32::MAX, 0)    == a            (width 2^32: keep everything)
///   extract(a, 2, 5)           == 0            (hi < lo)
///   extract(a, 9, u32::MAX)    == 0            (lo >= 32: nothing left)
/// ```
pub fn extract(a: u32, hi: u32, lo: u32) -> u32 {
    if hi < lo || lo >= u32::BITS {
        return 0;
    }
    let field = u64::from(hi) - u64::from(lo) + 1; // 1 ..= 2^32, no overflow in u64
    (a >> lo) & mask(u32::try_from(field).unwrap_or(u32::MAX))
}

/// `concat(a, b)`: `a * 2^B + b`.  `a` is the **high** part; `low` is the type of `b`.
pub fn concat(a: u32, b: u32, low: BitsTy) -> u32 {
    (a << low.width) | (b & low.mask())
}

/// `zext<M>(a)`: the same integer in a wider type.
pub fn zext(a: u32) -> u32 {
    a
}

/// `sext<M>(a)`: the two's-complement reading of `a` (a `from`-bit value) re-encoded
/// in `to` bits, `sgn(a) mod 2^M`.  `from.width <= to.width` (checked by
/// [`BitsTy::extend_to`]).
///
/// ```text
///   sext<8>(1001): top bit set, 1001 | (11111111 & !1111) = 11111001 = 249
///   sext<4>(bits<1>(1)) = 1111 = 15        sext<4>(bits<1>(0)) = 0
/// ```
pub fn sext(a: u32, from: BitsTy, to: BitsTy) -> u32 {
    let a = a & from.mask();
    if (a >> (from.width - 1)) & 1 == 1 {
        a | (to.mask() & !from.mask())
    } else {
        a
    }
}

/// `bit(a, i)`: bit `i` (0 is least significant), `false` for `i >= N`.
pub fn bit(ty: BitsTy, a: u32, i: u64) -> bool {
    match u32::try_from(i) {
        Ok(i) if i < ty.width => (a >> i) & 1 == 1,
        _ => false,
    }
}

/// Unsigned `a < b`.
pub fn ult(a: u32, b: u32) -> bool {
    a < b
}

/// Unsigned `a <= b`.
pub fn ule(a: u32, b: u32) -> bool {
    a <= b
}

/// Unsigned `a > b`.
pub fn ugt(a: u32, b: u32) -> bool {
    a > b
}

/// Unsigned `a >= b`.
pub fn uge(a: u32, b: u32) -> bool {
    a >= b
}

/// `to_nat(a)`: the unsigned value.
pub fn to_nat(a: u32) -> u64 {
    u64::from(a)
}

/// `to_bits<N>(x)`: `x` modulo `2^N`, **Euclidean** (the result is never negative).
///
/// `x` is an `i128` so that every `Nat` (`u64`) and every fixed-width value (`i64`,
/// `u64`) is accepted.  `to_bits<4>(19) = 3`, `to_bits<4>(-1) = 15`,
/// `to_bits<4>(-17) = 15`.
pub fn to_bits(ty: BitsTy, x: i128) -> u32 {
    let modulus = 1i128 << ty.width;
    // `rem_euclid` is in `0..modulus`, and `modulus <= 2^16`: the narrowing is exact.
    u32::try_from(x.rem_euclid(modulus)).unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ty(n: u32) -> BitsTy {
        BitsTy::new(n).expect("width")
    }

    // ── The cap ─────────────────────────────────────────────────────────────

    #[test]
    fn the_cap_is_sixteen() {
        assert_eq!(MAX_BITS_WIDTH, 16);
        assert_eq!(MAX_BITS_INDEX, 15);
    }

    #[test]
    fn widths_one_to_the_cap_are_accepted_and_nothing_else() {
        for w in 1..=u64::from(MAX_BITS_WIDTH) {
            assert_eq!(checked_width(w), Some(w as u32));
            assert_eq!(BitsTy::from_written(w).map(BitsTy::width), Some(w as u32));
        }
        // The cap, at the four values the acceptance list names.
        assert!(BitsTy::new(16).is_some());
        for w in [0u64, 17, 32, 64] {
            assert_eq!(checked_width(w), None, "{w}");
            assert_eq!(BitsTy::from_written(w), None, "{w}");
        }
        assert_eq!(BitsTy::new(0), None);
        assert_eq!(BitsTy::new(17), None);
        assert_eq!(BitsTy::new(32), None);
        assert_eq!(BitsTy::new(64), None);
    }

    #[test]
    fn a_width_that_would_wrap_into_range_is_refused() {
        // Each of these is `k * 2^32 + w` for a valid width `w`: `as u32` would
        // hand back `w`, the range check on the `u64` refuses them all.
        for k in [1u64, 2, 255, u64::from(u32::MAX)] {
            for w in 1..=u64::from(MAX_BITS_WIDTH) {
                assert_eq!(checked_width((k << 32) + w), None, "{k} {w}");
            }
            for b in 0..=u64::from(MAX_BITS_INDEX) {
                assert_eq!(checked_bound((k << 32) + b), None, "{k} {b}");
            }
        }
        assert_eq!(checked_width(u64::MAX), None);
        assert_eq!(checked_bound(u64::MAX), None);
    }

    #[test]
    fn bounds_are_zero_to_fifteen() {
        for b in 0..=15u64 {
            assert_eq!(checked_bound(b), Some(b as u32));
        }
        assert_eq!(checked_bound(16), None);
    }

    #[test]
    fn mask_is_total() {
        assert_eq!(mask(1), 1);
        assert_eq!(mask(16), 0xffff);
        assert_eq!(mask(31), 0x7fff_ffff);
        assert_eq!(mask(32), u32::MAX);
        assert_eq!(mask(64), u32::MAX);
        assert_eq!(ty(4).mask(), 15);
    }

    #[test]
    fn literal_range_is_decided_on_the_u64() {
        let t = ty(4);
        assert!(t.contains(0) && t.contains(15));
        assert!(!t.contains(16));
        assert!(!t.contains(4294967296)); // would be 0 after `as u32`
        assert!(!t.contains(u64::MAX));
        assert!(ty(16).contains(65535) && !ty(16).contains(65536));
        assert!(!ty(16).contains(4294967297)); // would be 1 after `as u32`
    }

    #[test]
    fn static_argument_typing_relations() {
        let t = ty(4);
        assert_eq!(t.extract(3, 0), Some(ty(4)));
        assert_eq!(t.extract(2, 1), Some(ty(2)));
        assert_eq!(t.extract(0, 0), Some(ty(1)));
        assert_eq!(t.extract(3, 5), None); // hi < lo
        assert_eq!(t.extract(4, 0), None); // hi >= N
        assert_eq!(ty(9).concat(ty(7)), Some(ty(16)));
        assert_eq!(ty(9).concat(ty(8)), None); // 17 bits
        assert_eq!(t.extend_to(4), Some(t));
        assert_eq!(t.extend_to(16), Some(ty(16)));
        assert_eq!(t.extend_to(3), None); // narrowing
        assert_eq!(t.extend_to(17), None);
    }

    // ── The worked values of VER04w 5.1 ─────────────────────────────────────

    #[test]
    fn the_worked_values_of_the_table() {
        let t = ty(4);
        assert_eq!(add(t, 9, 8), 1);
        assert_eq!(sub(t, 3, 5), 14);
        assert_eq!(bit_and(t, 0b1100, 0b1010), 0b1000);
        assert_eq!(bit_or(t, 0b1100, 0b1010), 0b1110);
        assert_eq!(bit_xor(t, 0b1100, 0b1010), 0b0110);
        assert_eq!(bit_not(t, 0b0101), 0b1010);
        assert_eq!(shl(t, 0b1001, 1), 2);
        assert_eq!(shl(t, 0b1001, 4), 0);
        assert_eq!(shl(t, 0b1001, 70), 0);
        assert_eq!(shl(t, 0b1001, 4294967296), 0);
        assert_eq!(shr(t, 0b1001, 1), 4);
        assert_eq!(shr(t, 0b1001, 4), 0);
        assert_eq!(sar(t, 0b1001, 1), 0b1100);
        assert_eq!(sar(t, 0b1001, 9), 15);
        assert_eq!(sar(t, 0b0110, 5), 0);
        assert_eq!(sar(ty(1), 1, 5), 1);
        assert_eq!(sar(ty(1), 0, 5), 0);
        assert!(ult(3, 12));
        assert!(!ult(0b1001, 0b0011));
        assert_eq!(extract(0b1011, 2, 1), 1);
        assert_eq!(concat(2, 5, ty(3)), 21);
        assert_eq!(zext(9), 9);
        assert_eq!(sext(0b1001, t, ty(8)), 249);
        assert_eq!(sext(1, ty(1), t), 15);
        assert_eq!(sext(0, ty(1), t), 0);
        assert!(bit(t, 0b1001, 0));
        assert!(!bit(t, 0b1001, 1));
        assert!(bit(t, 0b1001, 3));
        assert!(!bit(t, 0b1001, 4));
        assert!(!bit(t, 0b1001, u64::MAX));
        assert_eq!(to_nat(9), 9);
        assert_eq!(to_bits(t, 19), 3);
        assert_eq!(to_bits(t, -1), 15);
        assert_eq!(to_bits(t, -17), 15);
        assert_eq!(to_bits(t, i128::from(u64::MAX)), 15);
        assert_eq!(to_bits(t, i128::from(i64::MIN)), 0);
    }

    #[test]
    fn the_three_comparisons_not_yet_used() {
        assert!(ule(3, 3) && ule(3, 4) && !ule(4, 3));
        assert!(ugt(4, 3) && !ugt(3, 3));
        assert!(uge(3, 3) && uge(4, 3) && !uge(3, 4));
    }

    #[test]
    fn functions_are_total_on_non_canonical_input() {
        // Not meaningful values, but never a panic or an overflow.
        let t = ty(4);
        let _ = (
            add(t, u32::MAX, u32::MAX),
            sub(t, 0, u32::MAX),
            shl(t, u32::MAX, 3),
            shr(t, u32::MAX, 3),
            sar(t, u32::MAX, 3),
            extract(u32::MAX, 99, 0),
            extract(u32::MAX, 3, 99),
            extract(u32::MAX, 2, 3),
            sext(u32::MAX, t, ty(16)),
            to_bits(t, i128::MIN),
            to_bits(t, i128::MAX),
        );
        assert_eq!(extract(0xffff, 31, 0), 0xffff);
    }

    // ── The `u128` reference (VER04w 13.1, the third witness) ───────────────
    //
    // Written from 5.1 alone: the integer semantics, with the signed reading `sgn`
    // taken in `i128`.  Nothing here calls the functions above.

    fn sgn(n: u32, v: u128) -> i128 {
        let v = v as i128;
        if v >> (n - 1) & 1 == 1 {
            v - (1i128 << n)
        } else {
            v
        }
    }

    fn ref_mod(n: u32, x: i128) -> u128 {
        x.rem_euclid(1i128 << n) as u128
    }

    fn counts(n: u32) -> Vec<u64> {
        let n = u64::from(n);
        let mut v: Vec<u64> = (0..=n + 2).collect();
        v.extend([2 * n, 15, 16, 17, 32, 4294967296, u64::MAX]);
        v.sort_unstable();
        v.dedup();
        v
    }

    #[test]
    fn two_operand_forms_match_the_reference_exhaustively() {
        for n in 1..=6u32 {
            let t = ty(n);
            let top = 1u128 << n;
            for a in 0..top {
                for b in 0..top {
                    let (ia, ib) = (a as i128, b as i128);
                    let (ua, ub) = (a as u32, b as u32);
                    let r = |x: u32| u128::from(x);
                    assert_eq!(r(add(t, ua, ub)), ref_mod(n, ia + ib), "add {n} {a} {b}");
                    assert_eq!(r(sub(t, ua, ub)), ref_mod(n, ia - ib), "sub {n} {a} {b}");
                    assert_eq!(r(bit_and(t, ua, ub)), a & b, "and {n} {a} {b}");
                    assert_eq!(r(bit_or(t, ua, ub)), a | b, "or {n} {a} {b}");
                    assert_eq!(r(bit_xor(t, ua, ub)), a ^ b, "xor {n} {a} {b}");
                    assert_eq!(ult(ua, ub), a < b);
                    assert_eq!(ule(ua, ub), a <= b);
                    assert_eq!(ugt(ua, ub), a > b);
                    assert_eq!(uge(ua, ub), a >= b);
                }
            }
        }
    }

    #[test]
    fn one_operand_forms_match_the_reference_exhaustively() {
        for n in 1..=6u32 {
            let t = ty(n);
            let top = 1u128 << n;
            for a in 0..top {
                let ua = a as u32;
                assert_eq!(u128::from(bit_not(t, ua)), top - 1 - a, "not {n} {a}");
                assert_eq!(to_nat(ua), a as u64);
                assert_eq!(u128::from(zext(ua)), a);
                for c in counts(n) {
                    // shl: (a * 2^c) mod 2^N, 0 once c >= N.
                    let want_shl = if c >= u64::from(n) { 0 } else { (a << c) % top };
                    assert_eq!(u128::from(shl(t, ua, c)), want_shl, "shl {n} {a} {c}");
                    // shr: floor(a / 2^c), 0 once c >= N.
                    let want_shr = if c >= u64::from(n) { 0 } else { a >> c };
                    assert_eq!(u128::from(shr(t, ua, c)), want_shr, "shr {n} {a} {c}");
                    // sar: floor(sgn(a) / 2^m) mod 2^N, m = min(c, N - 1).
                    let m = c.min(u64::from(n) - 1) as u32;
                    let want_sar = ref_mod(n, sgn(n, a).div_euclid(1i128 << m));
                    assert_eq!(u128::from(sar(t, ua, c)), want_sar, "sar {n} {a} {c}");
                    // bit: bit i of a, false from N up.
                    let want_bit = c < u64::from(n) && (a >> c) & 1 == 1;
                    assert_eq!(bit(t, ua, c), want_bit, "bit {n} {a} {c}");
                }
                // extract<hi,lo>: floor(a / 2^lo) mod 2^(hi-lo+1), for every pair.
                for hi in 0..n {
                    for lo in 0..=hi {
                        let want = (a >> lo) % (1u128 << (hi - lo + 1));
                        assert_eq!(
                            u128::from(extract(ua, hi, lo)),
                            want,
                            "extract {n} {a} {hi} {lo}"
                        );
                        assert_eq!(t.extract(hi, lo).map(BitsTy::width), Some(hi - lo + 1));
                    }
                }
                // sext<M>: sgn(a) mod 2^M, for every target M in N..=MAX.
                for m in n..=MAX_BITS_WIDTH {
                    let target = t.extend_to(m).expect("target");
                    assert_eq!(
                        u128::from(sext(ua, t, target)),
                        ref_mod(m, sgn(n, a)),
                        "sext {n} {a} {m}"
                    );
                }
                // to_bits: x mod 2^N for the value itself and its negation.
                assert_eq!(u128::from(to_bits(t, a as i128)), a);
                assert_eq!(
                    u128::from(to_bits(t, -(a as i128))),
                    ref_mod(n, -(a as i128))
                );
            }
        }
    }

    #[test]
    fn concat_matches_the_reference_for_every_split() {
        for hi_w in 1..=6u32 {
            for lo_w in 1..=6u32 {
                let (th, tl) = (ty(hi_w), ty(lo_w));
                let both = th.concat(tl).expect("<= 12 bits");
                assert_eq!(both.width(), hi_w + lo_w);
                for a in 0..(1u128 << hi_w) {
                    for b in 0..(1u128 << lo_w) {
                        let want = a * (1u128 << lo_w) + b;
                        assert_eq!(
                            u128::from(concat(a as u32, b as u32, tl)),
                            want,
                            "concat {hi_w} {lo_w} {a} {b}"
                        );
                    }
                }
            }
        }
        // The widest legal result: 8 + 8.
        assert_eq!(concat(0xab, 0xcd, ty(8)), 0xabcd);
    }

    #[test]
    fn width_sixteen_edges() {
        let t = ty(16);
        assert_eq!(add(t, 0xffff, 1), 0);
        assert_eq!(sub(t, 0, 1), 0xffff);
        assert_eq!(shl(t, 0x8001, 1), 2);
        assert_eq!(shl(t, 1, 15), 0x8000);
        assert_eq!(shl(t, 1, 16), 0);
        assert_eq!(shr(t, 0x8000, 15), 1);
        assert_eq!(sar(t, 0x8000, 15), 0xffff);
        assert_eq!(sar(t, 0x8000, 99), 0xffff);
        assert_eq!(sar(t, 0x7fff, 99), 0);
        assert_eq!(sext(0x8000, t, t), 0x8000);
        assert_eq!(bit_not(t, 0), 0xffff);
        assert_eq!(extract(0xffff, 15, 0), 0xffff);
        assert!(bit(t, 0x8000, 15) && !bit(t, 0x8000, 16));
    }

    // ── Overflow edges: every public function at the ends of its argument types ──

    #[test]
    fn extract_is_total_at_the_ends_of_u32() {
        // hi - lo + 1 == 2^32: wraps to 0 in u32 (a debug-build panic), all ones here.
        assert_eq!(extract(0xabcd, u32::MAX, 0), 0xabcd);
        // hi < lo.
        assert_eq!(extract(0xabcd, 3, 4), 0);
        assert_eq!(extract(0xabcd, 0, u32::MAX), 0);
        // lo = u32::MAX with hi = u32::MAX: `lo >= 32`, nothing is left.
        assert_eq!(extract(0xabcd, u32::MAX, u32::MAX), 0);
        assert_eq!(extract(u32::MAX, u32::MAX, 32), 0);
        // The widest field that still starts inside the word.
        assert_eq!(extract(u32::MAX, u32::MAX, 1), u32::MAX >> 1);
        assert_eq!(extract(u32::MAX, 31, 31), 1);
    }

    #[test]
    fn type_level_bounds_do_not_overflow() {
        let t = ty(16);
        assert_eq!(t.extract(u32::MAX, 0), None);
        assert_eq!(t.extract(u32::MAX, u32::MAX), None);
        assert_eq!(t.extract(0, u32::MAX), None);
        assert_eq!(t.extract(15, 0).map(BitsTy::width), Some(16));
        assert_eq!(t.concat(t), None); // 16 + 16 > cap, and no u32 overflow
        assert_eq!(t.extend_to(u32::MAX), None);
        assert_eq!(t.extend_to(0), None);
        assert_eq!(t.extend_to(16).map(BitsTy::width), Some(16));
        assert_eq!(ty(1).extend_to(u32::MAX), None);
        assert!(!t.contains(u64::MAX));
        assert!(t.contains(0xffff) && !t.contains(0x1_0000));
        assert_eq!(checked_width(u64::MAX), None);
        assert_eq!(checked_bound(u64::MAX), None);
        assert_eq!(checked_bound(u64::from(u32::MAX)), None);
        assert_eq!(BitsTy::new(0), None);
        assert_eq!(BitsTy::new(u32::MAX), None);
    }

    #[test]
    fn mask_never_shifts_by_the_host_width() {
        assert_eq!(mask(0), 0);
        assert_eq!(mask(31), 0x7fff_ffff);
        assert_eq!(mask(32), u32::MAX);
        assert_eq!(mask(33), u32::MAX);
        assert_eq!(mask(u32::MAX), u32::MAX);
    }

    #[test]
    fn value_functions_survive_non_canonical_and_extreme_arguments() {
        let t = ty(16);
        // Non-canonical operands (above 2^N) and u32::MAX: masked, no overflow panic.
        assert_eq!(add(t, u32::MAX, u32::MAX), 0xfffe);
        assert_eq!(sub(t, 0, u32::MAX), 1);
        assert_eq!(bit_and(t, u32::MAX, u32::MAX), 0xffff);
        assert_eq!(bit_or(t, u32::MAX, 0), 0xffff);
        assert_eq!(bit_xor(t, u32::MAX, 0), 0xffff);
        assert_eq!(bit_not(t, u32::MAX), 0);
        // Shift counts and bit indices at and beyond the u32 and u64 ranges.
        for n in [15, 16, 31, 32, 33, u64::from(u32::MAX), 1 << 32, u64::MAX] {
            let out_of_range = n >= 16;
            assert_eq!(shr(t, u32::MAX, n) == 0, out_of_range, "shr {n}");
            assert_eq!(shl(t, u32::MAX, n) == 0, out_of_range, "shl {n}");
            if n >= 15 {
                assert_eq!(sar(t, 0x8000, n), 0xffff, "sar {n}");
            }
            assert_eq!(sar(t, 0x7fff, n) >> 15, 0, "sar {n}");
            assert_eq!(bit(t, u32::MAX, n), !out_of_range, "bit {n}");
        }
        assert_eq!(sar(ty(1), 1, u64::MAX), 1);
        assert_eq!(sar(ty(1), 0, u64::MAX), 0);
        assert_eq!(sar(ty(1), u32::MAX, 0), 1);
        // concat at the widest legal split, with a non-canonical low half.
        assert_eq!(concat(0xff, u32::MAX, ty(8)), 0xffff);
        assert_eq!(concat(0xffff, 0xffff, ty(16)), 0xffff_ffff);
        // sext / zext at the cap and from one bit.
        assert_eq!(sext(u32::MAX, ty(1), t), 0xffff);
        assert_eq!(sext(u32::MAX, t, t), 0xffff);
        assert_eq!(zext(u32::MAX), u32::MAX);
        // Order and to_nat accept the whole u32 range.
        assert!(ult(0, u32::MAX) && ule(u32::MAX, u32::MAX));
        assert!(ugt(u32::MAX, 0) && uge(u32::MAX, u32::MAX));
        assert_eq!(to_nat(u32::MAX), u64::from(u32::MAX));
        // to_bits takes the whole i128 range (rem_euclid, never an overflowing negate).
        assert_eq!(to_bits(t, i128::MIN), 0);
        assert_eq!(to_bits(t, i128::MAX), 0xffff);
        assert_eq!(to_bits(ty(1), -1), 1);
        assert_eq!(to_bits(t, -1), 0xffff);
        assert_eq!(to_bits(t, 1 << 64), 0);
    }
}
