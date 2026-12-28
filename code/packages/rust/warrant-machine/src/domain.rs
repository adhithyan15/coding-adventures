//! # `DomainBackend`: the blaster's backend over any `BvDomain`
//!
//! VER04w 8.2 shaped [`warrant_bitblast::Backend`] like hw-proof's [`BvDomain`] so that one
//! adapter, here, can lower a Warrant model into either of hw-proof's domains:
//!
//! ```text
//!   model text --lower_flat--> DomainBackend<Symbolic>  --> edges in the miter
//!                          \-> DomainBackend<Concrete>  --> lanes, to replay a SAT model
//! ```
//!
//! Only the primitive methods are forwarded. Every derived operator (`ne`, `ule`, `zext`,
//! the shifts, ...) runs the trait's default body, which the slice 5 tests run against the
//! evaluator too (VER04w 13.3 item 6).

use coding_adventures_warrant_grammar::checker::CheckedWarrantModule;
use coding_adventures_warrant_grammar::parser::WarrantFile;
use hw_proof::BvDomain;
use warrant_bitblast::{lower_flat, Backend, BlastError, LowerLimits};

/// A blaster backend that builds values of `D`.
pub struct DomainBackend<'d, D: BvDomain>(pub &'d mut D);

impl<D: BvDomain> Backend for DomainBackend<'_, D> {
    type V = D::V;

    fn width(&self, a: &D::V) -> u32 {
        // Widths are at most 16 (VER04w 3.3).
        self.0.width(a) as u32
    }
    fn constant(&mut self, width: u32, value: u32) -> D::V {
        self.0.constant(width as usize, u128::from(value))
    }
    fn not(&mut self, a: &D::V) -> D::V {
        self.0.not(a)
    }
    fn and(&mut self, a: &D::V, b: &D::V) -> D::V {
        self.0.and(a, b)
    }
    fn or(&mut self, a: &D::V, b: &D::V) -> D::V {
        self.0.or(a, b)
    }
    fn xor(&mut self, a: &D::V, b: &D::V) -> D::V {
        self.0.xor(a, b)
    }
    fn add(&mut self, a: &D::V, b: &D::V) -> D::V {
        self.0.add(a, b)
    }
    fn sub(&mut self, a: &D::V, b: &D::V) -> D::V {
        self.0.sub(a, b)
    }
    fn eq(&mut self, a: &D::V, b: &D::V) -> D::V {
        self.0.eq(a, b)
    }
    fn ult(&mut self, a: &D::V, b: &D::V) -> D::V {
        self.0.ult(a, b)
    }
    fn mux(&mut self, c: &D::V, t: &D::V, e: &D::V) -> D::V {
        self.0.mux(c, t, e)
    }
    fn slice(&mut self, a: &D::V, hi: u32, lo: u32) -> D::V {
        self.0.slice(a, hi as usize, lo as usize)
    }
    fn concat(&mut self, hi: &D::V, lo: &D::V) -> D::V {
        self.0.concat(hi, lo)
    }
}

/// Lower `model` on one value of `D` per input leaf, giving one value per result leaf.
pub fn lower_in<D: BvDomain>(
    d: &mut D,
    file: &WarrantFile<'_>,
    checked: &CheckedWarrantModule,
    model: &str,
    args: &[D::V],
    limits: LowerLimits,
) -> Result<Vec<D::V>, BlastError> {
    lower_flat(&mut DomainBackend(d), file, checked, model, args, limits)
}
