//! # The reference model of `decoder`
//!
//! A decoder with enable turns a select number into one raised wire.  With `bits` select bits it
//! has `2^bits` outputs `y0 .. y{2^bits - 1}`; output `i` is 1 exactly when the enable `en` is 1
//! **and** the select number is `i`.
//!
//! ```text
//!   sel(2 bits) en |  y3 y2 y1 y0
//!   ---------------+--------------
//!        xx     0  |   0  0  0  0
//!        10     1  |   0  1  0  0       (select 2 raises y2)
//! ```
//!
//! ## Two spellings, on purpose
//!
//! The netlist ANDs, per output, the select bits (true or inverted) and the enable.  This file
//! compares numbers:
//!
//! * [`DecoderModel`] (the `BvDomain` form) builds output `i` as "the select number is below
//!   `i + 1` and not below `i`" (two unsigned comparisons against constants) ANDed with the
//!   enable, and joins the outputs into one bus.  An equality test against `i` is the same AND of
//!   literals as the netlist and the miter collapses to a constant (`collapsed constant-fold`),
//!   which is no independent evidence (VER18 6.6); the comparison form does not.
//! * [`native`] (the plain-integer form) is `en << sel`, a single shifted bit (or zero).
//!
//! ## The deliberately wrong models
//!
//! [`Fault`]: the enable is ignored, or the outputs are numbered backwards.
//!
//! Ports, in order.  Inputs: `sel[bits]`, `en`.  Output: `y[2^bits]`, bit `i` = "selected `i`".

use hw_proof::{BvDomain, NativeIo, NativeOut, Spec, SpecIo, SpecOut};

/// This model file and every other model file it imports, as `(name, text)`.  This file imports
/// no other model file.
pub const FILES: &[(&str, &str)] = &[("decoder.rs", include_str!("decoder.rs"))];

/// The fewest select bits.
pub const MIN_BITS: usize = 1;

/// The most select bits: the native form keeps the `2^bits` outputs in a `u64`.
pub const MAX_BITS: usize = 6;

/// How a deliberately wrong model differs from the right one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fault {
    /// The right model.
    None,
    /// The enable is ignored (treated as 1).
    EnableIgnored,
    /// Output `i` answers for select number `2^bits - 1 - i`.
    OutputsReversed,
}

/// The `BvDomain` model of a decoder with enable.
#[derive(Clone, Copy, Debug)]
pub struct DecoderModel {
    /// The number of select bits, [`MIN_BITS`] to [`MAX_BITS`].
    pub bits: usize,
    /// [`Fault::None`] for the real model.
    pub fault: Fault,
}

impl DecoderModel {
    /// The right model.
    pub fn new(bits: usize) -> DecoderModel {
        DecoderModel {
            bits,
            fault: Fault::None,
        }
    }

    /// A deliberately wrong model.
    pub fn wrong(bits: usize, fault: Fault) -> DecoderModel {
        DecoderModel { bits, fault }
    }
}

impl Spec for DecoderModel {
    fn eval<D: BvDomain>(&self, d: &mut D, io: &SpecIo<D::V>) -> SpecOut<D::V> {
        let bits = self.bits;
        let n = 1usize << bits;
        let sel = io.inputs[0].clone();
        let en = if self.fault == Fault::EnableIgnored {
            d.constant(1, 1)
        } else {
            io.inputs[1].clone()
        };
        let mut y: Option<D::V> = None;
        for i in 0..n {
            let named = if self.fault == Fault::OutputsReversed {
                n - 1 - i
            } else {
                i
            };
            // sel == named  <=>  sel < named + 1  and not  sel < named.  For the last output
            // `named + 1` is 2^bits, which a `bits`-wide constant cannot hold, and "sel < 2^bits"
            // is always true, so only the second test remains.
            let below = d.constant(bits, named as u128);
            let not_below = {
                let lt = d.ult(&sel, &below);
                d.not(&lt)
            };
            let hit = if named + 1 < n {
                let next = d.constant(bits, (named + 1) as u128);
                let lt_next = d.ult(&sel, &next);
                d.and(&lt_next, &not_below)
            } else {
                not_below
            };
            let out = d.and(&hit, &en);
            // output i goes above the outputs 0 .. i-1 already joined
            y = Some(match y {
                None => out,
                Some(lower) => d.concat(&out, &lower),
            });
        }
        SpecOut {
            outputs: y.into_iter().collect(),
            next: None,
        }
    }
}

/// The plain-integer model: `y = en << sel` at `bits` select bits.
pub fn native(bits: usize) -> impl Fn(&NativeIo) -> NativeOut {
    let mask = (1u64 << bits) - 1;
    move |io: &NativeIo| NativeOut {
        outputs: vec![(io.inputs[1] & 1) << (io.inputs[0] & mask)],
        next: 0,
    }
}
