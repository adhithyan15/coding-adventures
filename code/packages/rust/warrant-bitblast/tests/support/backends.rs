//! The test-only backends of VER04w 13.3.
//!
//! * [`WiringOnly`] implements ONLY the twelve primitives, so every derived operator
//!   runs its default body.  That is exactly what a `BvDomain` adapter (#20811) will
//!   do, so the differential runs on it as well as on the overriding backend (13.3
//!   item 6) and the hostile test checks that no source text reaches a panic through
//!   it (13.4 "Panics").
//! * [`Sabotaged`] implements EVERY `Backend` method, primitive and provided,
//!   forwarding each to the inner backend, and mutates exactly one method per
//!   instance (13.3 item 1).  Forwarding the provided methods explicitly is what
//!   keeps the wrapped backend's overrides in play.

use bit_blaster::aig::Aig;
use bit_blaster::bv::BitVec;
use warrant_bitblast::{AigBackend, Backend, BlastError};

/// A backend that wraps an [`AigBackend`] and so can give its graph back.
pub trait Wrapped: Backend<V = BitVec> {
    fn aig_mut(&mut self) -> &mut Aig;
    fn into_aig(self) -> Aig;
}

impl Wrapped for AigBackend {
    fn aig_mut(&mut self) -> &mut Aig {
        AigBackend::aig_mut(self)
    }
    fn into_aig(self) -> Aig {
        AigBackend::into_aig(self)
    }
}

// ---------------------------------------------------------------- WiringOnly ----

/// Only the primitives; every provided method is the trait's default body.
pub struct WiringOnly(pub AigBackend);

impl WiringOnly {
    pub fn new(max_ands: u64) -> WiringOnly {
        WiringOnly(AigBackend::new(max_ands))
    }
}

impl Backend for WiringOnly {
    type V = BitVec;
    fn width(&self, a: &BitVec) -> u32 {
        self.0.width(a)
    }
    fn constant(&mut self, width: u32, value: u32) -> BitVec {
        self.0.constant(width, value)
    }
    fn not(&mut self, a: &BitVec) -> BitVec {
        self.0.not(a)
    }
    fn and(&mut self, a: &BitVec, b: &BitVec) -> BitVec {
        self.0.and(a, b)
    }
    fn or(&mut self, a: &BitVec, b: &BitVec) -> BitVec {
        self.0.or(a, b)
    }
    fn xor(&mut self, a: &BitVec, b: &BitVec) -> BitVec {
        self.0.xor(a, b)
    }
    fn add(&mut self, a: &BitVec, b: &BitVec) -> BitVec {
        self.0.add(a, b)
    }
    fn sub(&mut self, a: &BitVec, b: &BitVec) -> BitVec {
        self.0.sub(a, b)
    }
    fn eq(&mut self, a: &BitVec, b: &BitVec) -> BitVec {
        self.0.eq(a, b)
    }
    fn ult(&mut self, a: &BitVec, b: &BitVec) -> BitVec {
        self.0.ult(a, b)
    }
    fn mux(&mut self, c: &BitVec, t: &BitVec, e: &BitVec) -> BitVec {
        self.0.mux(c, t, e)
    }
    fn slice(&mut self, a: &BitVec, hi: u32, lo: u32) -> BitVec {
        self.0.slice(a, hi, lo)
    }
    fn concat(&mut self, hi: &BitVec, lo: &BitVec) -> BitVec {
        self.0.concat(hi, lo)
    }
    // The AND-gate budget is the inner backend's, and is not a "provided operator".
    fn check_budget(&self) -> Result<(), BlastError> {
        self.0.check_budget()
    }
}

impl Wrapped for WiringOnly {
    fn aig_mut(&mut self) -> &mut Aig {
        self.0.aig_mut()
    }
    fn into_aig(self) -> Aig {
        self.0.into_aig()
    }
}

// ----------------------------------------------------------------- Sabotaged ----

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
pub struct Sabotaged<B: Wrapped> {
    pub inner: B,
    pub mutant: Option<Mutant>,
}

impl<B: Wrapped> Sabotaged<B> {
    pub fn new(inner: B, mutant: Option<Mutant>) -> Self {
        Sabotaged { inner, mutant }
    }

    fn is(&self, m: Mutant) -> bool {
        self.mutant == Some(m)
    }
}

impl<B: Wrapped> Backend for Sabotaged<B> {
    type V = BitVec;

    fn width(&self, a: &BitVec) -> u32 {
        self.inner.width(a)
    }

    fn constant(&mut self, width: u32, value: u32) -> BitVec {
        let value = if self.is(Mutant::ConstantLowBitFlipped) && width >= 1 {
            (value ^ 1) & (u32::MAX >> (32 - width))
        } else {
            value
        };
        self.inner.constant(width, value)
    }

    fn not(&mut self, a: &BitVec) -> BitVec {
        self.inner.not(a)
    }

    fn and(&mut self, a: &BitVec, b: &BitVec) -> BitVec {
        if self.is(Mutant::AndIsOr) {
            return self.inner.or(a, b);
        }
        self.inner.and(a, b)
    }

    fn or(&mut self, a: &BitVec, b: &BitVec) -> BitVec {
        self.inner.or(a, b)
    }

    fn xor(&mut self, a: &BitVec, b: &BitVec) -> BitVec {
        self.inner.xor(a, b)
    }

    fn add(&mut self, a: &BitVec, b: &BitVec) -> BitVec {
        let sum = self.inner.add(a, b);
        if !self.is(Mutant::AddDropsTopCarry) {
            return sum;
        }
        // Replace the top bit by `a_top ^ b_top`: the carry into it is dropped.
        let n = self.inner.width(a);
        let (ta, tb) = (self.inner.slice(a, n - 1, n - 1), self.inner.slice(b, n - 1, n - 1));
        let top = self.inner.xor(&ta, &tb);
        if n == 1 {
            return top;
        }
        let low = self.inner.slice(&sum, n - 2, 0);
        self.inner.concat(&top, &low)
    }

    fn sub(&mut self, a: &BitVec, b: &BitVec) -> BitVec {
        if self.is(Mutant::SubIsAdd) {
            return self.inner.add(a, b);
        }
        self.inner.sub(a, b)
    }

    fn eq(&mut self, a: &BitVec, b: &BitVec) -> BitVec {
        self.inner.eq(a, b)
    }

    fn ult(&mut self, a: &BitVec, b: &BitVec) -> BitVec {
        if self.is(Mutant::UltIsUle) {
            // a <= b is not (b < a)
            let gt = self.inner.ult(b, a);
            return self.inner.not(&gt);
        }
        self.inner.ult(a, b)
    }

    fn mux(&mut self, c: &BitVec, t: &BitVec, e: &BitVec) -> BitVec {
        if self.is(Mutant::MuxSwapsArms) {
            return self.inner.mux(c, e, t);
        }
        self.inner.mux(c, t, e)
    }

    fn slice(&mut self, a: &BitVec, hi: u32, lo: u32) -> BitVec {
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

    fn concat(&mut self, hi: &BitVec, lo: &BitVec) -> BitVec {
        if self.is(Mutant::ConcatSwapsHalves) {
            return self.inner.concat(lo, hi);
        }
        self.inner.concat(hi, lo)
    }

    fn ne(&mut self, a: &BitVec, b: &BitVec) -> Result<BitVec, BlastError> {
        self.inner.ne(a, b)
    }

    fn ule(&mut self, a: &BitVec, b: &BitVec) -> Result<BitVec, BlastError> {
        self.inner.ule(a, b)
    }

    fn ugt(&mut self, a: &BitVec, b: &BitVec) -> Result<BitVec, BlastError> {
        self.inner.ugt(a, b)
    }

    fn uge(&mut self, a: &BitVec, b: &BitVec) -> Result<BitVec, BlastError> {
        self.inner.uge(a, b)
    }

    fn implies(&mut self, a: &BitVec, b: &BitVec) -> Result<BitVec, BlastError> {
        self.inner.implies(a, b)
    }

    fn extract(&mut self, a: &BitVec, hi: u32, lo: u32) -> Result<BitVec, BlastError> {
        self.inner.extract(a, hi, lo)
    }

    fn zext(&mut self, a: &BitVec, to: u32) -> Result<BitVec, BlastError> {
        if self.is(Mutant::ZextIsSext) {
            return self.inner.sext(a, to);
        }
        self.inner.zext(a, to)
    }

    fn sext(&mut self, a: &BitVec, to: u32) -> Result<BitVec, BlastError> {
        self.inner.sext(a, to)
    }

    fn shl_const(&mut self, a: &BitVec, n: u32) -> Result<BitVec, BlastError> {
        let n = self.wrap(a, n);
        let n = if self.is(Mutant::ShlOffByOne) { n.saturating_add(1) } else { n };
        self.inner.shl_const(a, n)
    }

    fn shr_const(&mut self, a: &BitVec, n: u32) -> Result<BitVec, BlastError> {
        let n = self.wrap(a, n);
        let n = if self.is(Mutant::ShrOffByOne) { n.saturating_add(1) } else { n };
        self.inner.shr_const(a, n)
    }

    fn sar_const(&mut self, a: &BitVec, n: u32) -> Result<BitVec, BlastError> {
        let n = self.wrap(a, n);
        let n = if self.is(Mutant::SarOffByOne) { n.saturating_add(1) } else { n };
        self.inner.sar_const(a, n)
    }

    fn bit(&mut self, a: &BitVec, i: u32) -> Result<BitVec, BlastError> {
        self.inner.bit(a, i)
    }

    fn check_budget(&self) -> Result<(), BlastError> {
        self.inner.check_budget()
    }
}

impl<B: Wrapped> Sabotaged<B> {
    /// The `ShiftCountWraps` mutation: a count is reduced modulo the width.
    fn wrap(&self, a: &BitVec, n: u32) -> u32 {
        if self.is(Mutant::ShiftCountWraps) {
            let w = self.inner.width(a);
            if w > 0 {
                return n % w;
            }
        }
        n
    }
}

impl<B: Wrapped> Wrapped for Sabotaged<B> {
    fn aig_mut(&mut self) -> &mut Aig {
        self.inner.aig_mut()
    }
    fn into_aig(self) -> Aig {
        self.inner.into_aig()
    }
}

// ------------------------------------------------------- SabotagedPrimitives ----

/// [`Sabotaged`] seen through the primitives only: it forwards (and mutates) the twelve
/// primitives and takes every default body for the rest.  So a mutant of `slice`,
/// `concat`, `add` and the others is visible in `extract`, `zext`, `sext`, the shifts
/// and `bit` as well, which is exactly how a `BvDomain` adapter would see it.  (In
/// [`Sabotaged`] the provided methods are forwarded to the inner backend's overrides,
/// which bypass its primitives, so a primitive mutant is visible only where the
/// lowering calls that primitive directly.)
pub struct SabotagedPrimitives<B: Wrapped>(pub Sabotaged<B>);

impl<B: Wrapped> SabotagedPrimitives<B> {
    pub fn new(inner: B, mutant: Option<Mutant>) -> Self {
        SabotagedPrimitives(Sabotaged::new(inner, mutant))
    }
}

impl<B: Wrapped> Backend for SabotagedPrimitives<B> {
    type V = BitVec;
    fn width(&self, a: &BitVec) -> u32 {
        self.0.width(a)
    }
    fn constant(&mut self, width: u32, value: u32) -> BitVec {
        self.0.constant(width, value)
    }
    fn not(&mut self, a: &BitVec) -> BitVec {
        self.0.not(a)
    }
    fn and(&mut self, a: &BitVec, b: &BitVec) -> BitVec {
        self.0.and(a, b)
    }
    fn or(&mut self, a: &BitVec, b: &BitVec) -> BitVec {
        self.0.or(a, b)
    }
    fn xor(&mut self, a: &BitVec, b: &BitVec) -> BitVec {
        self.0.xor(a, b)
    }
    fn add(&mut self, a: &BitVec, b: &BitVec) -> BitVec {
        self.0.add(a, b)
    }
    fn sub(&mut self, a: &BitVec, b: &BitVec) -> BitVec {
        self.0.sub(a, b)
    }
    fn eq(&mut self, a: &BitVec, b: &BitVec) -> BitVec {
        self.0.eq(a, b)
    }
    fn ult(&mut self, a: &BitVec, b: &BitVec) -> BitVec {
        self.0.ult(a, b)
    }
    fn mux(&mut self, c: &BitVec, t: &BitVec, e: &BitVec) -> BitVec {
        self.0.mux(c, t, e)
    }
    fn slice(&mut self, a: &BitVec, hi: u32, lo: u32) -> BitVec {
        self.0.slice(a, hi, lo)
    }
    fn concat(&mut self, hi: &BitVec, lo: &BitVec) -> BitVec {
        self.0.concat(hi, lo)
    }
    fn check_budget(&self) -> Result<(), BlastError> {
        self.0.check_budget()
    }
}

impl<B: Wrapped> Wrapped for SabotagedPrimitives<B> {
    fn aig_mut(&mut self) -> &mut Aig {
        self.0.aig_mut()
    }
    fn into_aig(self) -> Aig {
        self.0.into_aig()
    }
}
