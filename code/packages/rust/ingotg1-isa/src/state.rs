//! # State, inputs, and their scalar twins
//!
//! The state of the array (spec sections 2.1 and 3.5), generic over the value type `V` so the
//! same shape serves the concrete domain (`Vec<u64>`, 64 patterns per call) and a symbolic one:
//!
//! ```text
//!   per lane k (4 lanes)                              shared
//!   r0..r3  4 x 8 bits   general registers            done   1 bit   set by END
//!   moff    1 bit        mask, stored INVERTED
//!   c       6 bits       colour register  RRGGBB
//!   d       6 bits       display copy of c, loaded at slot 15
//! ```
//!
//! The mask is stored inverted (`moff = NOT m`) so that the all-zero reset value means "every
//! lane active" (spec section 3.5). The scalar twins ([`LaneScalar`], [`ArrayScalar`]) hold the
//! same fields as plain integers; the plain interpreter works on them, and
//! [`crate::concrete`] converts to and from the bit-sliced form.

use crate::error::IsaError;
use crate::opcodes::{COLOUR_BITS, LANES, REGS, WIDTH};
use hw_proof::BvDomain;

/// One lane's state.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LaneState<V> {
    /// `r0..r3`, 8 bits each.
    pub r: [V; REGS],
    /// The inverted mask, 1 bit (`0` = lane active).
    pub moff: V,
    /// The colour register, 6 bits.
    pub c: V,
    /// The display copy, 6 bits.
    pub d: V,
}

/// The whole array: four lanes and the shared `done` flop.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ArrayState<V> {
    /// The four lanes.
    pub lanes: [LaneState<V>; LANES],
    /// `done`, 1 bit.
    pub done: V,
}

/// What one lane sees on one clock (spec section 2.1): the executed byte, the slot `t`, and the
/// read-only values `RDS` can fetch.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LaneInputs<V> {
    /// The instruction byte executed this clock, 8 bits.
    pub byte: V,
    /// The slot number `t = h[3:0]`, 4 bits.
    pub t: V,
    /// `X = 4*g + k` for this lane, 8 bits.
    pub x: V,
    /// `Y`, 8 bits.
    pub y: V,
    /// `F`, 8 bits.
    pub f: V,
    /// The lane number `k`, 8 bits.
    pub lane: V,
}

/// What the array sees on one clock: the shared inputs, with `g` instead of a per-lane `X`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ArrayInputs<V> {
    /// The instruction byte, 8 bits.
    pub byte: V,
    /// The slot number, 4 bits.
    pub t: V,
    /// The group number in the line `g = h[9:4]`, 6 bits (`X = 4*g + k`).
    pub g: V,
    /// `Y`, 8 bits.
    pub y: V,
    /// `F`, 8 bits.
    pub f: V,
}

pub(crate) fn expect_width<D: BvDomain>(
    d: &D,
    what: &'static str,
    v: &D::V,
    expected: usize,
) -> Result<(), IsaError> {
    let got = d.width(v);
    if got == expected {
        Ok(())
    } else {
        Err(IsaError::Shape {
            what,
            expected,
            got,
        })
    }
}

impl<V> LaneState<V> {
    /// Check every field's width.
    pub fn check<D: BvDomain<V = V>>(&self, d: &D) -> Result<(), IsaError> {
        for r in &self.r {
            expect_width(d, "register", r, WIDTH)?;
        }
        expect_width(d, "moff", &self.moff, 1)?;
        expect_width(d, "c", &self.c, COLOUR_BITS)?;
        expect_width(d, "d", &self.d, COLOUR_BITS)
    }
}

impl<V> LaneInputs<V> {
    /// Check every input's width.
    pub fn check<D: BvDomain<V = V>>(&self, d: &D) -> Result<(), IsaError> {
        expect_width(d, "byte", &self.byte, 8)?;
        expect_width(d, "t", &self.t, 4)?;
        expect_width(d, "x", &self.x, WIDTH)?;
        expect_width(d, "y", &self.y, WIDTH)?;
        expect_width(d, "f", &self.f, WIDTH)?;
        expect_width(d, "lane", &self.lane, WIDTH)
    }
}

/// One lane's state as plain integers.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct LaneScalar {
    /// `r0..r3`.
    pub r: [u8; REGS],
    /// The inverted mask: `true` = lane masked off.
    pub moff: bool,
    /// The colour register (6 bits).
    pub c: u8,
    /// The display copy (6 bits).
    pub d: u8,
}

/// The array's state as plain integers. `Default` is the reset state (everything 0, mask all
/// active, not done).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ArrayScalar {
    /// The four lanes.
    pub lanes: [LaneScalar; LANES],
    /// `done`.
    pub done: bool,
}

impl ArrayScalar {
    /// The four displayed colours `d`, lane 0 first.
    pub fn colours(&self) -> [u8; LANES] {
        [
            self.lanes[0].d,
            self.lanes[1].d,
            self.lanes[2].d,
            self.lanes[3].d,
        ]
    }
}

/// One clock's inputs as plain integers.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Clock {
    /// The instruction byte executed this clock.
    pub byte: u8,
    /// The slot, `0..=15`.
    pub t: u8,
    /// The group number, `0..=63`.
    pub g: u8,
    /// `Y`.
    pub y: u8,
    /// `F`.
    pub f: u8,
}
