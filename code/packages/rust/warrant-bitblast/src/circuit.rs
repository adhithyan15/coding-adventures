//! # The `bit-blaster` backend (VER04w 8.2)
//!
//! [`AigBackend`] implements [`Backend`] on `bit-blaster`'s and-inverter graph.  Its
//! primitives are the calls of the last column of the operator table (5.1), and it
//! **overrides the provided methods** with the same column, so the circuit the
//! lowering builds uses `bv::ule`, `bv::shl_const`, `bv::sext` and friends, not the
//! generic wiring of the trait defaults.  Both are tested (13.3 item 6: the
//! `WiringOnly` control runs every default body).
//!
//! ```text
//!   Backend method         bit-blaster call
//!   constant(w, v)         BitVec::constant(w, v)
//!   not and or xor         bv::not  bv::and  bv::or  bv::xor
//!   add  sub               bv::add  bv::sub
//!   eq   ult               bv::eq   bv::ult          (an Edge, wrapped as 1 bit)
//!   mux                    bv::ite
//!   slice  concat          bv::extract  bv::concat
//!   ne                     the complement of bv::eq
//!   ule ugt uge            bv::ule  bv::ugt  bv::uge
//!   shl_const shr_const    bv::shl_const  bv::lshr_const
//!   sar_const              bv::ashr_const
//!   extract                bv::extract
//!   zext sext              bv::zext(a, to - N)  bv::sext(a, to - N)
//!   bit                    a.bits[i], or Edge::FALSE for i >= N
//! ```
//!
//! `zext` and `sext` take the **extra** width in `bit-blaster` (and in SMT-LIB) and
//! the **target** width in Warrant: `to - N` is computed in exactly one place per
//! method here (5.2, trap 2).
//!
//! ## What can panic in `bit-blaster`, and why none of it is reachable
//!
//! `bv::*` asserts equal widths and `bv::extract` asserts `lo <= hi < width`.  The
//! lowering checks every width itself before it calls a backend (see `lower.rs`), so
//! no source text reaches an assertion; the primitives document their preconditions
//! for a direct caller.  The *provided* methods re-check theirs and return an error.
//!
//! ## The AND-gate budget
//!
//! `max_ands` is counted on `Aig::and_calls`, the *work* of building the circuit (a
//! call that simplifies away or hits the structural hash still counts), not on the
//! node count.  [`Backend::check_budget`] is where the lowering asks.

use bit_blaster::aig::{Aig, Edge};
use bit_blaster::bv::{self, BitVec};
use coding_adventures_warrant_grammar::bits::MAX_BITS_WIDTH;

use crate::backend::Backend;
use crate::error::{BlastError, BudgetKind};

/// A [`Backend`] that builds an and-inverter graph with `bit-blaster`.
#[derive(Debug, Clone)]
pub struct AigBackend {
    aig: Aig,
    max_ands: u64,
}

impl AigBackend {
    /// An empty graph with the given AND-gate (work) budget.
    pub fn new(max_ands: u64) -> Self {
        Self { aig: Aig::new(), max_ands }
    }

    /// A backend that continues an existing graph (the test controls build a mutant
    /// and the primary circuit into one graph to compare their output edges).
    pub fn with_aig(aig: Aig, max_ands: u64) -> Self {
        Self { aig, max_ands }
    }

    /// `width` fresh input bits, least significant first.
    pub fn input(&mut self, width: u32) -> BitVec {
        BitVec::input(&mut self.aig, width as usize)
    }

    /// The graph built so far.
    pub fn aig(&self) -> &Aig {
        &self.aig
    }

    /// The graph, mutably (the test controls build miters in it).
    pub fn aig_mut(&mut self) -> &mut Aig {
        &mut self.aig
    }

    /// Give up the backend and keep the graph.
    pub fn into_aig(self) -> Aig {
        self.aig
    }
}

/// A one-bit vector holding an `Edge` (the result of a comparison).
fn one(e: Edge) -> BitVec {
    BitVec { bits: vec![e] }
}

/// The 1-bit control of a `mux`.  A malformed (empty) control is the constant false,
/// never a panic; the lowering only ever passes a 1-bit value.
fn control(c: &BitVec) -> Edge {
    c.bits.first().copied().unwrap_or(Edge::FALSE)
}

impl Backend for AigBackend {
    type V = BitVec;

    fn width(&self, a: &BitVec) -> u32 {
        // A width above `u32::MAX` is impossible for a graph that fits in memory,
        // but the conversion is explicit so no `as` can truncate.
        u32::try_from(a.width()).unwrap_or(u32::MAX)
    }

    fn constant(&mut self, width: u32, value: u32) -> BitVec {
        BitVec::constant(width as usize, u128::from(value))
    }

    fn not(&mut self, a: &BitVec) -> BitVec {
        bv::not(a)
    }

    fn and(&mut self, a: &BitVec, b: &BitVec) -> BitVec {
        bv::and(&mut self.aig, a, b)
    }

    fn or(&mut self, a: &BitVec, b: &BitVec) -> BitVec {
        bv::or(&mut self.aig, a, b)
    }

    fn xor(&mut self, a: &BitVec, b: &BitVec) -> BitVec {
        bv::xor(&mut self.aig, a, b)
    }

    fn add(&mut self, a: &BitVec, b: &BitVec) -> BitVec {
        bv::add(&mut self.aig, a, b)
    }

    fn sub(&mut self, a: &BitVec, b: &BitVec) -> BitVec {
        bv::sub(&mut self.aig, a, b)
    }

    fn eq(&mut self, a: &BitVec, b: &BitVec) -> BitVec {
        one(bv::eq(&mut self.aig, a, b))
    }

    fn ult(&mut self, a: &BitVec, b: &BitVec) -> BitVec {
        one(bv::ult(&mut self.aig, a, b))
    }

    fn mux(&mut self, c: &BitVec, t: &BitVec, e: &BitVec) -> BitVec {
        bv::ite(&mut self.aig, control(c), t, e)
    }

    fn slice(&mut self, a: &BitVec, hi: u32, lo: u32) -> BitVec {
        bv::extract(a, hi as usize, lo as usize)
    }

    fn concat(&mut self, hi: &BitVec, lo: &BitVec) -> BitVec {
        bv::concat(hi, lo)
    }

    // ---- overrides: exactly the calls of the last column of VER04w 5.1 ----

    fn ne(&mut self, a: &BitVec, b: &BitVec) -> Result<BitVec, BlastError> {
        Ok(one(!bv::eq(&mut self.aig, a, b)))
    }

    fn ule(&mut self, a: &BitVec, b: &BitVec) -> Result<BitVec, BlastError> {
        Ok(one(bv::ule(&mut self.aig, a, b)))
    }

    fn ugt(&mut self, a: &BitVec, b: &BitVec) -> Result<BitVec, BlastError> {
        Ok(one(bv::ugt(&mut self.aig, a, b)))
    }

    fn uge(&mut self, a: &BitVec, b: &BitVec) -> Result<BitVec, BlastError> {
        Ok(one(bv::uge(&mut self.aig, a, b)))
    }

    fn extract(&mut self, a: &BitVec, hi: u32, lo: u32) -> Result<BitVec, BlastError> {
        let n = self.width(a);
        if lo > hi || hi >= n || n > MAX_BITS_WIDTH {
            return Err(BlastError::precondition(format!(
                "extract<{hi},{lo}> needs lo <= hi < {n} <= {MAX_BITS_WIDTH}"
            )));
        }
        Ok(bv::extract(a, hi as usize, lo as usize))
    }

    fn zext(&mut self, a: &BitVec, to: u32) -> Result<BitVec, BlastError> {
        let extra = extra_width("zext", self.width(a), to)?;
        Ok(bv::zext(a, extra as usize))
    }

    fn sext(&mut self, a: &BitVec, to: u32) -> Result<BitVec, BlastError> {
        let extra = extra_width("sext", self.width(a), to)?;
        // `bv::sext` reads the top bit, which a zero-width vector does not have.
        if a.width() == 0 {
            return Err(BlastError::precondition("sext of a zero-width value"));
        }
        Ok(bv::sext(a, extra as usize))
    }

    fn shl_const(&mut self, a: &BitVec, n: u32) -> Result<BitVec, BlastError> {
        Ok(bv::shl_const(a, n as usize))
    }

    fn shr_const(&mut self, a: &BitVec, n: u32) -> Result<BitVec, BlastError> {
        Ok(bv::lshr_const(a, n as usize))
    }

    fn sar_const(&mut self, a: &BitVec, n: u32) -> Result<BitVec, BlastError> {
        if a.width() == 0 {
            return Err(BlastError::precondition("sar of a zero-width value"));
        }
        Ok(bv::ashr_const(a, n as usize))
    }

    fn bit(&mut self, a: &BitVec, i: u32) -> Result<BitVec, BlastError> {
        Ok(one(a.bits.get(i as usize).copied().unwrap_or(Edge::FALSE)))
    }

    fn check_budget(&self) -> Result<(), BlastError> {
        if self.aig.and_calls() > self.max_ands {
            Err(BlastError::budget("", BudgetKind::AndGates, self.max_ands, (0, 0)))
        } else {
            Ok(())
        }
    }
}

/// `to - N`, the extra width `bit-blaster` wants, from the **target** width Warrant
/// writes: the one place the two conventions meet (VER04w 5.2, trap 2).
fn extra_width(op: &str, n: u32, to: u32) -> Result<u32, BlastError> {
    if n == 0 || n > MAX_BITS_WIDTH || to < n || to > MAX_BITS_WIDTH {
        return Err(BlastError::precondition(format!(
            "{op} to {to} bits from {n} needs 1 <= {n} <= {to} <= {MAX_BITS_WIDTH}"
        )));
    }
    Ok(to - n)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The integer a bit-vector holds on one assignment of the graph's inputs.
    fn value(b: &AigBackend, v: &BitVec, inputs: &[bool]) -> u64 {
        v.bits
            .iter()
            .enumerate()
            .map(|(i, &e)| u64::from(b.aig().eval(e, inputs)) << i)
            .sum()
    }

    #[test]
    fn constants_and_logic() {
        let mut b = AigBackend::new(1 << 16);
        let a = b.constant(4, 0b1100);
        let c = b.constant(4, 0b1010);
        assert_eq!(b.width(&a), 4);
        let (and, or, xor) = (b.and(&a, &c), b.or(&a, &c), b.xor(&a, &c));
        assert_eq!(value(&b, &and, &[]), 0b1000);
        assert_eq!(value(&b, &or, &[]), 0b1110);
        assert_eq!(value(&b, &xor, &[]), 0b0110);
        let five = b.constant(4, 0b0101);
        let n = b.not(&five);
        assert_eq!(value(&b, &n, &[]), 0b1010);
        let (s, d) = (b.add(&a, &c), b.sub(&c, &a));
        assert_eq!(value(&b, &s, &[]), (12 + 10) % 16);
        assert_eq!(value(&b, &d, &[]), 14); // 10 - 12 mod 16
    }

    #[test]
    fn comparisons_mux_slice_concat() {
        let mut b = AigBackend::new(1 << 16);
        let (three, twelve) = (b.constant(4, 3), b.constant(4, 12));
        for (v, expect) in [
            (b.eq(&three, &three), 1),
            (b.eq(&three, &twelve), 0),
            (b.ult(&three, &twelve), 1),
            (b.ult(&twelve, &three), 0),
        ] {
            assert_eq!(value(&b, &v, &[]), expect);
        }
        let sel = b.constant(1, 1);
        let m = b.mux(&sel, &three, &twelve);
        assert_eq!(value(&b, &m, &[]), 3);
        let sel = b.constant(1, 0);
        let m = b.mux(&sel, &three, &twelve);
        assert_eq!(value(&b, &m, &[]), 12);
        // an empty control is false, not a panic
        let m = b.mux(&BitVec { bits: vec![] }, &three, &twelve);
        assert_eq!(value(&b, &m, &[]), 12);
        let eleven = b.constant(4, 0b1011);
        let s = b.slice(&eleven, 2, 1);
        assert_eq!(value(&b, &s, &[]), 0b01);
        let (two, five) = (b.constant(2, 2), b.constant(3, 5));
        let c = b.concat(&two, &five);
        assert_eq!((b.width(&c), value(&b, &c, &[])), (5, 21));
    }

    #[test]
    fn overrides_agree_with_the_table() {
        let mut b = AigBackend::new(1 << 16);
        let a = b.constant(4, 0b1001); // 9
        let t = b.constant(4, 3);
        let results: Vec<(&str, BitVec, u64)> = vec![
            ("ne", b.ne(&a, &t).unwrap(), 1),
            ("ne same", b.ne(&a, &a).unwrap(), 0),
            ("ule", b.ule(&a, &t).unwrap(), 0),
            ("ugt", b.ugt(&a, &t).unwrap(), 1),
            ("uge", b.uge(&t, &a).unwrap(), 0),
            ("extract", b.extract(&a, 2, 1).unwrap(), 0b00),
            ("zext", b.zext(&a, 8).unwrap(), 9),
            ("sext", b.sext(&a, 8).unwrap(), 249),
            ("shl", b.shl_const(&a, 1).unwrap(), 2),
            ("shl big", b.shl_const(&a, 4).unwrap(), 0),
            ("shr", b.shr_const(&a, 1).unwrap(), 4),
            ("sar", b.sar_const(&a, 1).unwrap(), 12),
            ("sar big", b.sar_const(&a, 9).unwrap(), 15),
            ("bit", b.bit(&a, 3).unwrap(), 1),
            ("bit big", b.bit(&a, 4).unwrap(), 0),
        ];
        for (name, v, expect) in results {
            assert_eq!(value(&b, &v, &[]), expect, "{name}");
        }
    }

    #[test]
    fn preconditions_of_the_overrides_are_errors_not_panics() {
        let mut b = AigBackend::new(1 << 16);
        let a = b.constant(4, 9);
        assert!(b.extract(&a, 1, 2).is_err());
        assert!(b.extract(&a, 4, 0).is_err());
        assert!(b.zext(&a, 3).is_err());
        assert!(b.sext(&a, 3).is_err());
        assert!(b.zext(&a, 17).is_err());
        let empty = BitVec { bits: vec![] };
        assert!(b.sext(&empty, 4).is_err());
        assert!(b.sar_const(&empty, 1).is_err());
        assert!(b.zext(&empty, 4).is_err());
        // an equal target is the identity
        assert_eq!(b.zext(&a, 4).unwrap(), a);
    }

    #[test]
    fn and_budget_is_counted_on_work() {
        let mut b = AigBackend::new(4);
        assert!(b.check_budget().is_ok());
        let x = b.input(8);
        let y = b.input(8);
        let _ = b.add(&x, &y);
        let e = b.check_budget().unwrap_err();
        assert_eq!(e.budget_detail(), Some("AND gates"));
        assert!(b.aig().num_inputs() == 16 && b.into_aig().num_ands() > 0);
    }

    #[test]
    fn aig_mut_reaches_the_graph() {
        let mut b = AigBackend::new(10);
        let e = b.aig_mut().input();
        assert_eq!(b.aig().num_inputs(), 1);
        assert!(!e.is_constant());
    }
}
