//! # A [`Backend`] over any [`BvDomain`]
//!
//! `warrant-bitblast` lowers a Warrant model to calls on a [`Backend`]; `hw-proof`
//! specifications run on a [`BvDomain`]. The two traits were given the same shape on
//! purpose (VER04w 8.2), so the adapter is one line per operation:
//!
//! ```text
//!   Warrant model --lower--> Backend calls --DomainBackend--> BvDomain
//!                                                             |-- Symbolic: an AIG (to be checked)
//!                                                             '-- Concrete: 64 cases at once
//! ```
//!
//! The only differences are integer types (`u32` widths in the backend, `usize` in the
//! domain), and every conversion here is between numbers at most 16, so it is exact.

use hw_proof::BvDomain;
use warrant_bitblast::Backend;

/// Run a lowering inside the domain `D`.
pub struct DomainBackend<'d, D: BvDomain> {
    d: &'d mut D,
}

impl<'d, D: BvDomain> DomainBackend<'d, D> {
    /// Wrap a domain. The caller reads `d.fault()` when it is done.
    pub fn new(d: &'d mut D) -> Self {
        DomainBackend { d }
    }
}

impl<D: BvDomain> Backend for DomainBackend<'_, D> {
    type V = D::V;

    fn width(&self, a: &D::V) -> u32 {
        // A Warrant value has at most 16 bits; a wider one could only be a caller bug,
        // and saturating makes the lowering's width check refuse it.
        u32::try_from(self.d.width(a)).unwrap_or(u32::MAX)
    }
    fn constant(&mut self, width: u32, value: u32) -> D::V {
        self.d.constant(width as usize, u128::from(value))
    }
    fn not(&mut self, a: &D::V) -> D::V {
        self.d.not(a)
    }
    fn and(&mut self, a: &D::V, b: &D::V) -> D::V {
        self.d.and(a, b)
    }
    fn or(&mut self, a: &D::V, b: &D::V) -> D::V {
        self.d.or(a, b)
    }
    fn xor(&mut self, a: &D::V, b: &D::V) -> D::V {
        self.d.xor(a, b)
    }
    fn add(&mut self, a: &D::V, b: &D::V) -> D::V {
        self.d.add(a, b)
    }
    fn sub(&mut self, a: &D::V, b: &D::V) -> D::V {
        self.d.sub(a, b)
    }
    fn eq(&mut self, a: &D::V, b: &D::V) -> D::V {
        self.d.eq(a, b)
    }
    fn ult(&mut self, a: &D::V, b: &D::V) -> D::V {
        self.d.ult(a, b)
    }
    fn mux(&mut self, c: &D::V, t: &D::V, e: &D::V) -> D::V {
        self.d.mux(c, t, e)
    }
    fn slice(&mut self, a: &D::V, hi: u32, lo: u32) -> D::V {
        self.d.slice(a, hi as usize, lo as usize)
    }
    fn concat(&mut self, hi: &D::V, lo: &D::V) -> D::V {
        self.d.concat(hi, lo)
    }
}
