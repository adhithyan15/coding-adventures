//! # `Backend`: what the lowering needs from a circuit builder (VER04w 8.2)
//!
//! The lowering ([`crate::lower`]) never touches an and-inverter graph.  It talks to
//! a [`Backend`], a small trait whose required methods are **exactly** the twelve
//! operations of `hw-proof`'s `BvDomain` (plus the query `width`).  Everything else
//! the Warrant operator table asks for is a *provided* method whose default body is
//! pure wiring of those twelve.
//!
//! ```text
//!   required (12 + width)      constant  not  and  or  xor  add  sub  eq  ult
//!                              mux  slice  concat                    + width
//!
//!   provided (default body)    ne  ule  ugt  uge  implies
//!                              extract  zext  sext
//!                              shl_const  shr_const  sar_const  bit
//!                              check_budget
//! ```
//!
//! That split is the whole reason the hardware profile's operator set is what it is
//! (section 6): everything in it is *wiring* of the twelve, so a backend written for
//! a domain that has no `zext`, no shift and no `bit` still runs every Warrant model.
//! #20811 adds `impl<D: BvDomain> Backend for DomainBackend<D>` in a crate that
//! already depends on `hw-proof`; this crate never does.
//!
//! ## Booleans are 1-bit values
//!
//! `Bool` is a one-bit vector.  `eq`, `ult` and `mux` take and return one-bit values
//! for their truth results, as `BvDomain` does.
//!
//! ## The edges of the provided methods
//!
//! Every default handles its edges explicitly and builds no width-0 value and no
//! `slice` with `hi < lo`:
//!
//! ```text
//!   method               edge            result
//!   shl_const shr_const  n == 0          a
//!   shl_const shr_const  n >= N          constant(N, 0)
//!   sar_const            n >= N          behaves as n = N - 1 (all sign bits)
//!   zext sext            to == N         a
//!   zext sext            to <  N         Err (a returned error, never a panic)
//!   extract              hi < lo or hi >= N   Err
//! ```
//!
//! A broken precondition of a *provided* method is a returned [`BlastError`]: it is
//! never a `debug_assert!` (gone in release) and never wrapping arithmetic.  The
//! primitives keep `BvDomain`'s infallible signatures and document theirs instead:
//! `slice` needs `lo <= hi < width`, and `constant` needs `1 <= width <= 16` and
//! `value < 2^width`.  The lowering validates every width, bound and count first, so
//! source text cannot reach either.
//!
//! ## Worked example: `sext` by wiring
//!
//! `sext<8>` of the 4-bit value `1001` is `sign_extend(4)`: copy the top bit four
//! times above the operand.
//!
//! ```text
//!   a            = 1 0 0 1            N = 4, to = 8
//!   sign         = slice(a, 3, 3)     = 1
//!   high         = sign . sign . sign . sign       (concat, three times)
//!   result       = concat(high, a)    = 1111 1001  (249)
//! ```

use crate::error::BlastError;
use coding_adventures_warrant_grammar::bits::MAX_BITS_WIDTH;

/// What a lowering needs from a circuit builder.  See the module documentation.
pub trait Backend {
    /// A bit-vector value in this backend.  Booleans are 1-bit values.
    type V: Clone;

    // ---- primitives (required): BvDomain's twelve operations plus `width` ----

    /// The width of `a`, in bits.
    fn width(&self, a: &Self::V) -> u32;

    /// The constant `value` of `width` bits.  Precondition: `1 <= width <= 16` and
    /// `value < 2^width` (`u32` is the evaluator's value type).
    fn constant(&mut self, width: u32, value: u32) -> Self::V;

    /// Bitwise NOT.
    fn not(&mut self, a: &Self::V) -> Self::V;

    /// Bitwise AND of two values of one width.
    fn and(&mut self, a: &Self::V, b: &Self::V) -> Self::V;

    /// Bitwise OR of two values of one width.
    fn or(&mut self, a: &Self::V, b: &Self::V) -> Self::V;

    /// Bitwise XOR of two values of one width.
    fn xor(&mut self, a: &Self::V, b: &Self::V) -> Self::V;

    /// Addition modulo `2^N` of two values of one width.
    fn add(&mut self, a: &Self::V, b: &Self::V) -> Self::V;

    /// Subtraction modulo `2^N` of two values of one width.
    fn sub(&mut self, a: &Self::V, b: &Self::V) -> Self::V;

    /// `a == b`, a 1-bit value.
    fn eq(&mut self, a: &Self::V, b: &Self::V) -> Self::V;

    /// Unsigned `a < b`, a 1-bit value.
    fn ult(&mut self, a: &Self::V, b: &Self::V) -> Self::V;

    /// `if c then t else e`: `c` is 1 bit, `t` and `e` have one width.
    fn mux(&mut self, c: &Self::V, t: &Self::V, e: &Self::V) -> Self::V;

    /// Bits `lo..=hi` of `a`, a value of width `hi - lo + 1`.  Precondition:
    /// `lo <= hi < width(a)`.
    fn slice(&mut self, a: &Self::V, hi: u32, lo: u32) -> Self::V;

    /// `hi` above `lo`: the result's bit 0 is `lo`'s bit 0.
    fn concat(&mut self, hi: &Self::V, lo: &Self::V) -> Self::V;

    // ---- provided (default = wiring of the primitives) ----

    /// `a != b`: `not(eq(a, b))`.
    fn ne(&mut self, a: &Self::V, b: &Self::V) -> Result<Self::V, BlastError> {
        let e = self.eq(a, b);
        Ok(self.not(&e))
    }

    /// Unsigned `a <= b`: `not(ult(b, a))`.
    fn ule(&mut self, a: &Self::V, b: &Self::V) -> Result<Self::V, BlastError> {
        let lt = self.ult(b, a);
        Ok(self.not(&lt))
    }

    /// Unsigned `a > b`: `ult(b, a)`.
    fn ugt(&mut self, a: &Self::V, b: &Self::V) -> Result<Self::V, BlastError> {
        Ok(self.ult(b, a))
    }

    /// Unsigned `a >= b`: `not(ult(a, b))`.
    fn uge(&mut self, a: &Self::V, b: &Self::V) -> Result<Self::V, BlastError> {
        let lt = self.ult(a, b);
        Ok(self.not(&lt))
    }

    /// `a => b` on 1-bit values: `or(not(a), b)`.
    fn implies(&mut self, a: &Self::V, b: &Self::V) -> Result<Self::V, BlastError> {
        let na = self.not(a);
        Ok(self.or(&na, b))
    }

    /// `extract<hi,lo>(a)`: a `slice`, with its precondition checked.
    fn extract(&mut self, a: &Self::V, hi: u32, lo: u32) -> Result<Self::V, BlastError> {
        let n = checked_width(self, a)?;
        if lo > hi || hi >= n {
            return Err(BlastError::precondition(format!(
                "extract<{hi},{lo}> needs lo <= hi < {n}"
            )));
        }
        Ok(self.slice(a, hi, lo))
    }

    /// `zext<M>(a)`, `to` being the **target** width `M` (VER04w 5.2, trap 2):
    /// `concat(constant(to - N, 0), a)`.  `to == N` is `a`; `to < N` is an error.
    fn zext(&mut self, a: &Self::V, to: u32) -> Result<Self::V, BlastError> {
        let n = checked_width(self, a)?;
        checked_target("zext", n, to)?;
        if to == n {
            return Ok(a.clone());
        }
        let zeros = self.constant(to - n, 0);
        Ok(self.concat(&zeros, a))
    }

    /// `sext<M>(a)`, `to` being the **target** width: `concat` of `to - N` copies of
    /// the top bit above `a`.  `to == N` is `a`; `to < N` is an error.
    fn sext(&mut self, a: &Self::V, to: u32) -> Result<Self::V, BlastError> {
        let n = checked_width(self, a)?;
        checked_target("sext", n, to)?;
        if to == n {
            return Ok(a.clone());
        }
        let sign = self.slice(a, n - 1, n - 1);
        let high = repeat(self, &sign, to - n);
        Ok(self.concat(&high, a))
    }

    /// `shl(a, n)` for a constant count: `(a * 2^n) mod 2^N`.  `n == 0` is `a`,
    /// `n >= N` is zero.  The lowering clamps a `u64` count to `N` before this call.
    fn shl_const(&mut self, a: &Self::V, n: u32) -> Result<Self::V, BlastError> {
        let w = checked_width(self, a)?;
        if n == 0 {
            return Ok(a.clone());
        }
        if n >= w {
            return Ok(self.constant(w, 0));
        }
        // keep the low `w - n` bits, push them up, fill the bottom with zeros
        let kept = self.slice(a, w - 1 - n, 0);
        let zeros = self.constant(n, 0);
        Ok(self.concat(&kept, &zeros))
    }

    /// `shr(a, n)` for a constant count (logical): `floor(a / 2^n)`.  `n == 0` is
    /// `a`, `n >= N` is zero.
    fn shr_const(&mut self, a: &Self::V, n: u32) -> Result<Self::V, BlastError> {
        let w = checked_width(self, a)?;
        if n == 0 {
            return Ok(a.clone());
        }
        if n >= w {
            return Ok(self.constant(w, 0));
        }
        let kept = self.slice(a, w - 1, n);
        let zeros = self.constant(n, 0);
        Ok(self.concat(&zeros, &kept))
    }

    /// `sar(a, n)` for a constant count (arithmetic): the count is clamped to
    /// `N - 1`, so `n >= N` gives all sign bits and `N = 1` gives `a`.
    fn sar_const(&mut self, a: &Self::V, n: u32) -> Result<Self::V, BlastError> {
        let w = checked_width(self, a)?;
        let m = n.min(w - 1);
        if m == 0 {
            return Ok(a.clone());
        }
        let sign = self.slice(a, w - 1, w - 1);
        let high = repeat(self, &sign, m);
        let kept = self.slice(a, w - 1, m);
        Ok(self.concat(&high, &kept))
    }

    /// `bit(a, i)`: bit `i` as a 1-bit value; `constant(1, 0)` (false) for `i >= N`.
    fn bit(&mut self, a: &Self::V, i: u32) -> Result<Self::V, BlastError> {
        let w = checked_width(self, a)?;
        if i >= w {
            return Ok(self.constant(1, 0));
        }
        Ok(self.slice(a, i, i))
    }

    /// Called by the lowering after every node it lowers: a backend with a work
    /// budget (the AND-gate budget of the `bit-blaster` backend) returns its `W0813`
    /// here.  The default has no budget.  The work between two calls is one
    /// operator on at most 16 bits (an aggregate `==` or `if` is asked before every
    /// leaf), so the overshoot past a budget is bounded.
    fn check_budget(&self) -> Result<(), BlastError> {
        Ok(())
    }
}

/// The width of `a`, which must be in `1..=MAX_BITS_WIDTH`.
fn checked_width<B: Backend + ?Sized>(b: &B, a: &B::V) -> Result<u32, BlastError> {
    let n = b.width(a);
    if (1..=MAX_BITS_WIDTH).contains(&n) {
        Ok(n)
    } else {
        Err(BlastError::precondition(format!(
            "operand width {n} is outside 1..={MAX_BITS_WIDTH}"
        )))
    }
}

/// A `zext` or `sext` target: `N <= to <= MAX_BITS_WIDTH`.
fn checked_target(op: &str, n: u32, to: u32) -> Result<(), BlastError> {
    if to < n || to > MAX_BITS_WIDTH {
        Err(BlastError::precondition(format!(
            "{op} to {to} bits from {n} needs {n} <= to <= {MAX_BITS_WIDTH}"
        )))
    } else {
        Ok(())
    }
}

/// `count` copies of the 1-bit value `bit`, side by side (`count >= 1`).
fn repeat<B: Backend + ?Sized>(b: &mut B, bit: &B::V, count: u32) -> B::V {
    let mut acc = bit.clone();
    for _ in 1..count {
        acc = b.concat(&acc, bit);
    }
    acc
}
