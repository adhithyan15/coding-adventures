//! # The reference model of `mux-tree`
//!
//! An `n`-way, `w`-bit multiplexer has `n` data inputs `d0 .. d{n-1}` of `w` bits and a select
//! number `sel` of `log2(n)` bits.  Its output `y` is the data input the select number names:
//!
//! ```text
//!   n = 4, w = 2:    sel = 0b10 (= 2)   ->   y = d2
//! ```
//!
//! ## Which sizes are registered
//!
//! `n` is a power of two from 2 to [`MAX_INPUTS`], so that **every** select value names a data
//! input and the specification has no "don't care" case.  (The builder also accepts other `n`
//! and, for those, a larger select picks a leftover input; a claim about that region would be
//! about builder behaviour with no stated meaning, so it is not made.)
//!
//! ## Two spellings, on purpose
//!
//! The netlist is a binary tree of two-way muxes steered by one select bit per level.  This file
//! has no tree:
//!
//! * [`MuxModel`] (the `BvDomain` form) is a chain of "is the select number `i`?" tests, the
//!   last data input being the default.
//! * [`native`] (the plain-integer form) indexes the list of inputs with the select number.
//!
//! ## The deliberately wrong models
//!
//! [`Fault`]: the select number is read backwards (input `n - 1 - sel`), or the first input is
//! always chosen.
//!
//! Ports, in order.  Inputs: `d0 .. d{n-1}` (`w` bits each), `sel` (`log2 n` bits).  Output:
//! `y[w]`.

use hw_proof::{BvDomain, NativeIo, NativeOut, Spec, SpecIo, SpecOut};

/// This model file and every other model file it imports, as `(name, text)`.  This file imports
/// no other model file.
pub const FILES: &[(&str, &str)] = &[("mux_tree.rs", include_str!("mux_tree.rs"))];

/// The fewest data inputs.
pub const MIN_INPUTS: usize = 2;

/// The most data inputs.
pub const MAX_INPUTS: usize = 16;

/// The narrowest data word.
pub const MIN_WIDTH: usize = 1;

/// The widest data word.
pub const MAX_WIDTH: usize = 16;

/// How a deliberately wrong model differs from the right one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fault {
    /// The right model.
    None,
    /// The select number is read backwards.
    SelectReversed,
    /// The first input is always chosen.
    FirstAlways,
}

/// The `BvDomain` model of an `n`-way, `w`-bit multiplexer.
#[derive(Clone, Copy, Debug)]
pub struct MuxModel {
    /// The number of data inputs: a power of two, [`MIN_INPUTS`] to [`MAX_INPUTS`].
    pub n: usize,
    /// The width of each data input, [`MIN_WIDTH`] to [`MAX_WIDTH`].
    pub w: usize,
    /// [`Fault::None`] for the real model.
    pub fault: Fault,
}

impl MuxModel {
    /// The right model.
    pub fn new(n: usize, w: usize) -> MuxModel {
        MuxModel {
            n,
            w,
            fault: Fault::None,
        }
    }

    /// A deliberately wrong model.
    pub fn wrong(n: usize, w: usize, fault: Fault) -> MuxModel {
        MuxModel { n, w, fault }
    }
}

/// The number of select bits of an `n`-way multiplexer (`n` a power of two).
pub fn select_bits(n: usize) -> usize {
    n.trailing_zeros() as usize
}

impl Spec for MuxModel {
    fn eval<D: BvDomain>(&self, d: &mut D, io: &SpecIo<D::V>) -> SpecOut<D::V> {
        let n = self.n;
        let sel = io.inputs[n].clone();
        let k = d.width(&sel);
        // Start from the last input as the default and wrap one "is the select i?" test per
        // earlier input around it, so the test for input 0 is the outermost.  (Read backwards,
        // the test for input i is "is the select n - 1 - i?"; the default is then reached only
        // by select 0, which names input n - 1 there, so the chain stays complete.)
        let mut y = io.inputs[n - 1].clone();
        if self.fault == Fault::FirstAlways {
            y = io.inputs[0].clone();
        } else {
            for i in (0..n - 1).rev() {
                let named = if self.fault == Fault::SelectReversed {
                    n - 1 - i
                } else {
                    i
                };
                let c = d.constant(k, named as u128);
                let hit = d.eq(&sel, &c);
                y = d.mux(&hit, &io.inputs[i], &y);
            }
        }
        SpecOut {
            outputs: vec![y],
            next: None,
        }
    }
}

/// The plain-integer model: `y = d[sel]` for an `n`-way, `w`-bit multiplexer.
pub fn native(n: usize, w: usize) -> impl Fn(&NativeIo) -> NativeOut {
    let mask = (1u64 << w) - 1;
    move |io: &NativeIo| {
        let sel = (io.inputs[n] as usize).min(n - 1);
        NativeOut {
            outputs: vec![io.inputs[sel] & mask],
            next: 0,
        }
    }
}
