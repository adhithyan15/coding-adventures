//! # The sabotaged backends of VER04w 13.3
//!
//! A check that has never failed may be a check that cannot fail.  [`Sabotaged`] wraps any
//! [`Backend`], implements **every** method (primitive and provided) by forwarding it, and
//! mutates exactly one of them per instance: each [`Mutant`] is a plausible wiring bug.
//! Lowering a model through it gives a circuit that is *wrong in one way*; a harness (or a
//! discharge, VER04y 7.4) must then notice.
//!
//! ```text
//!   Sabotaged { inner: AigBackend, mutant: Some(SubIsAdd) }
//!        a - b   ->  inner.add(a, b)        every other method  ->  inner.method
//! ```
//!
//! A sabotaged backend is only ever used to show that something fails: no result built on it
//! is evidence that a claim holds.

use crate::backend::Backend;
use crate::error::BlastError;

/// The mutants of 13.3 item 1.  Each is a plausible wiring bug.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mutant {
    /// `add` drops the carry into the top bit (the top bit is `a ^ b`).
    AddDropsTopCarry,
    /// `sub` becomes `add`.
    SubIsAdd,
    /// `ult` becomes `ule`.
    UltIsUle,
    /// `mux` swaps its arms.
    MuxSwapsArms,
    /// `slice` is off by one (shifted up one bit, or down at the top).
    SliceOffByOne,
    /// `concat` swaps its halves.
    ConcatSwapsHalves,
    /// `zext` becomes `sext`.
    ZextIsSext,
    /// `shl_const` is off by one.
    ShlOffByOne,
    /// `shr_const` is off by one.
    ShrOffByOne,
    /// `sar_const` is off by one.
    SarOffByOne,
    /// A constant has its low bit flipped.
    ConstantLowBitFlipped,
    /// `and` becomes `or`.
    AndIsOr,
    /// A shift count wraps modulo `N`: the count `N` becomes 0, so `shl(a, N)` is `a`
    /// (the trap of 5.2 item 1, in the form a backend can see).
    ShiftCountWraps,
}

impl Mutant {
    /// Every mutant, in the order a control search tries them.
    pub const ALL: [Mutant; 13] = [
        Mutant::AddDropsTopCarry,
        Mutant::SubIsAdd,
        Mutant::UltIsUle,
        Mutant::MuxSwapsArms,
        Mutant::SliceOffByOne,
        Mutant::ConcatSwapsHalves,
        Mutant::ZextIsSext,
        Mutant::ShlOffByOne,
        Mutant::ShrOffByOne,
        Mutant::SarOffByOne,
        Mutant::ConstantLowBitFlipped,
        Mutant::AndIsOr,
        Mutant::ShiftCountWraps,
    ];

    /// The mutant's name, as it appears in a control id.
    pub fn name(self) -> &'static str {
        match self {
            Mutant::AddDropsTopCarry => "add-drops-top-carry",
            Mutant::SubIsAdd => "sub-is-add",
            Mutant::UltIsUle => "ult-is-ule",
            Mutant::MuxSwapsArms => "mux-swaps-arms",
            Mutant::SliceOffByOne => "slice-off-by-one",
            Mutant::ConcatSwapsHalves => "concat-swaps-halves",
            Mutant::ZextIsSext => "zext-is-sext",
            Mutant::ShlOffByOne => "shl-off-by-one",
            Mutant::ShrOffByOne => "shr-off-by-one",
            Mutant::SarOffByOne => "sar-off-by-one",
            Mutant::ConstantLowBitFlipped => "constant-low-bit-flipped",
            Mutant::AndIsOr => "and-is-or",
            Mutant::ShiftCountWraps => "shift-count-wraps",
        }
    }
}

/// Forwards every method to `inner`, except the one `mutant` names (if any).
pub struct Sabotaged<B: Backend> {
    /// The backend being sabotaged.
    pub inner: B,
    /// The one method mutated, or `None` to forward everything unchanged.
    pub mutant: Option<Mutant>,
}

impl<B: Backend> Sabotaged<B> {
    /// `inner` with the one mutation `mutant`.
    pub fn new(inner: B, mutant: Option<Mutant>) -> Self {
        Sabotaged { inner, mutant }
    }

    fn is(&self, m: Mutant) -> bool {
        self.mutant == Some(m)
    }
}

impl<B: Backend> Backend for Sabotaged<B> {
    type V = B::V;

    fn width(&self, a: &B::V) -> u32 {
        self.inner.width(a)
    }

    fn constant(&mut self, width: u32, value: u32) -> B::V {
        let value = if self.is(Mutant::ConstantLowBitFlipped) && width >= 1 {
            (value ^ 1) & (u32::MAX >> (32 - width))
        } else {
            value
        };
        self.inner.constant(width, value)
    }

    fn not(&mut self, a: &B::V) -> B::V {
        self.inner.not(a)
    }

    fn and(&mut self, a: &B::V, b: &B::V) -> B::V {
        if self.is(Mutant::AndIsOr) {
            return self.inner.or(a, b);
        }
        self.inner.and(a, b)
    }

    fn or(&mut self, a: &B::V, b: &B::V) -> B::V {
        self.inner.or(a, b)
    }

    fn xor(&mut self, a: &B::V, b: &B::V) -> B::V {
        self.inner.xor(a, b)
    }

    fn add(&mut self, a: &B::V, b: &B::V) -> B::V {
        let sum = self.inner.add(a, b);
        if !self.is(Mutant::AddDropsTopCarry) {
            return sum;
        }
        // Replace the top bit by `a_top ^ b_top`: the carry into it is dropped.
        let n = self.inner.width(a);
        let (ta, tb) = (
            self.inner.slice(a, n - 1, n - 1),
            self.inner.slice(b, n - 1, n - 1),
        );
        let top = self.inner.xor(&ta, &tb);
        if n == 1 {
            return top;
        }
        let low = self.inner.slice(&sum, n - 2, 0);
        self.inner.concat(&top, &low)
    }

    fn sub(&mut self, a: &B::V, b: &B::V) -> B::V {
        if self.is(Mutant::SubIsAdd) {
            return self.inner.add(a, b);
        }
        self.inner.sub(a, b)
    }

    fn eq(&mut self, a: &B::V, b: &B::V) -> B::V {
        self.inner.eq(a, b)
    }

    fn ult(&mut self, a: &B::V, b: &B::V) -> B::V {
        if self.is(Mutant::UltIsUle) {
            // a <= b is not (b < a)
            let gt = self.inner.ult(b, a);
            return self.inner.not(&gt);
        }
        self.inner.ult(a, b)
    }

    fn mux(&mut self, c: &B::V, t: &B::V, e: &B::V) -> B::V {
        if self.is(Mutant::MuxSwapsArms) {
            return self.inner.mux(c, e, t);
        }
        self.inner.mux(c, t, e)
    }

    fn slice(&mut self, a: &B::V, hi: u32, lo: u32) -> B::V {
        if self.is(Mutant::SliceOffByOne) {
            let w = self.inner.width(a);
            if hi + 1 < w {
                return self.inner.slice(a, hi + 1, lo + 1);
            }
            if lo > 0 {
                return self.inner.slice(a, hi - 1, lo - 1);
            }
        }
        self.inner.slice(a, hi, lo)
    }

    fn concat(&mut self, hi: &B::V, lo: &B::V) -> B::V {
        if self.is(Mutant::ConcatSwapsHalves) {
            return self.inner.concat(lo, hi);
        }
        self.inner.concat(hi, lo)
    }

    fn ne(&mut self, a: &B::V, b: &B::V) -> Result<B::V, BlastError> {
        self.inner.ne(a, b)
    }

    fn ule(&mut self, a: &B::V, b: &B::V) -> Result<B::V, BlastError> {
        self.inner.ule(a, b)
    }

    fn ugt(&mut self, a: &B::V, b: &B::V) -> Result<B::V, BlastError> {
        self.inner.ugt(a, b)
    }

    fn uge(&mut self, a: &B::V, b: &B::V) -> Result<B::V, BlastError> {
        self.inner.uge(a, b)
    }

    fn implies(&mut self, a: &B::V, b: &B::V) -> Result<B::V, BlastError> {
        self.inner.implies(a, b)
    }

    fn extract(&mut self, a: &B::V, hi: u32, lo: u32) -> Result<B::V, BlastError> {
        self.inner.extract(a, hi, lo)
    }

    fn zext(&mut self, a: &B::V, to: u32) -> Result<B::V, BlastError> {
        if self.is(Mutant::ZextIsSext) {
            return self.inner.sext(a, to);
        }
        self.inner.zext(a, to)
    }

    fn sext(&mut self, a: &B::V, to: u32) -> Result<B::V, BlastError> {
        self.inner.sext(a, to)
    }

    fn shl_const(&mut self, a: &B::V, n: u32) -> Result<B::V, BlastError> {
        let n = self.wrap(a, n);
        let n = if self.is(Mutant::ShlOffByOne) {
            n.saturating_add(1)
        } else {
            n
        };
        self.inner.shl_const(a, n)
    }

    fn shr_const(&mut self, a: &B::V, n: u32) -> Result<B::V, BlastError> {
        let n = self.wrap(a, n);
        let n = if self.is(Mutant::ShrOffByOne) {
            n.saturating_add(1)
        } else {
            n
        };
        self.inner.shr_const(a, n)
    }

    fn sar_const(&mut self, a: &B::V, n: u32) -> Result<B::V, BlastError> {
        let n = self.wrap(a, n);
        let n = if self.is(Mutant::SarOffByOne) {
            n.saturating_add(1)
        } else {
            n
        };
        self.inner.sar_const(a, n)
    }

    fn bit(&mut self, a: &B::V, i: u32) -> Result<B::V, BlastError> {
        self.inner.bit(a, i)
    }

    fn check_budget(&self) -> Result<(), BlastError> {
        self.inner.check_budget()
    }
}

impl<B: Backend> Sabotaged<B> {
    /// The `ShiftCountWraps` mutation: a count is reduced modulo the width.
    fn wrap(&self, a: &B::V, n: u32) -> u32 {
        if self.is(Mutant::ShiftCountWraps) {
            let w = self.inner.width(a);
            if w > 0 {
                return n % w;
            }
        }
        n
    }
}
