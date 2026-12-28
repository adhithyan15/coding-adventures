//! The test-only backends of VER04w 13.3.
//!
//! * [`WiringOnly`] implements ONLY the twelve primitives, so every derived operator
//!   runs its default body.  That is exactly what a `BvDomain` adapter (#20811) will
//!   do, so the differential runs on it as well as on the overriding backend (13.3
//!   item 6) and the hostile test checks that no source text reaches a panic through
//!   it (13.4 "Panics").
//! * `Sabotaged` (from the library) implements EVERY `Backend` method, primitive and provided,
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

// The mutants themselves live in the library (`warrant_bitblast::sabotage`): VER04y 7.4
// runs them inside `discharge`, as well as here.
pub use warrant_bitblast::sabotage::{Mutant, Sabotaged};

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
