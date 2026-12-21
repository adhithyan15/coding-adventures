//! # The reference model of `decrementer`
//!
//! A decrementer subtracts a single bit `bin` (0 or 1) from a `w`-bit number `a`: `diff` is the
//! `w`-bit result and `bout` says that the subtraction had to borrow (wrapped below zero).
//!
//! ```text
//!        diff  =  (a - bin) mod 2^w          bout  =  1 exactly when a < bin
//!
//!   w = 4    a = 1000, bin = 1   ->   0111, bout = 0
//!   w = 4    a = 0000, bin = 1   ->   1111, bout = 1     (wrapped)
//! ```
//!
//! ## Two spellings, on purpose
//!
//! The netlist ripples a borrow upward through the zeros of `a`.  This file has no borrow chain:
//!
//! * [`DecrementerModel`] (the `BvDomain` form) subtracts the borrow-in as one `w`-bit number and
//!   reads the borrow-out off an unsigned comparison, `a < bin`.
//! * [`native`] (the plain-integer form) is `wrapping_sub` and one integer comparison.
//!
//! ## The deliberately wrong models
//!
//! [`Fault`]: the borrow-in is ignored (it always subtracts one), or the borrow-out is always zero.
//!
//! Ports, in order.  Inputs: `a[w]`, `bin`.  Outputs: `diff[w]`, `bout`.

use hw_proof::{BvDomain, NativeIo, NativeOut, Spec, SpecIo, SpecOut};

/// This model file and every other model file it imports, as `(name, text)`.  This file imports
/// no other model file.
pub const FILES: &[(&str, &str)] = &[("decrementer.rs", include_str!("decrementer.rs"))];

/// The narrowest decrementer.
pub const MIN_WIDTH: usize = 1;

/// The widest decrementer.
pub const MAX_WIDTH: usize = 32;

/// How a deliberately wrong model differs from the right one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fault {
    /// The right model.
    None,
    /// The borrow-in is ignored: the model always subtracts one.
    BorrowInIgnored,
    /// The borrow-out is always zero.
    BorrowOutDropped,
}

/// The `BvDomain` model of a `w`-bit decrementer.
#[derive(Clone, Copy, Debug)]
pub struct DecrementerModel {
    /// The width of `a` and `diff`, from [`MIN_WIDTH`] to [`MAX_WIDTH`].
    pub w: usize,
    /// [`Fault::None`] for the real model.
    pub fault: Fault,
}

impl DecrementerModel {
    /// The right model at width `w`.
    pub fn new(w: usize) -> DecrementerModel {
        DecrementerModel {
            w,
            fault: Fault::None,
        }
    }

    /// A deliberately wrong model at width `w`.
    pub fn wrong(w: usize, fault: Fault) -> DecrementerModel {
        DecrementerModel { w, fault }
    }
}

impl Spec for DecrementerModel {
    fn eval<D: BvDomain>(&self, d: &mut D, io: &SpecIo<D::V>) -> SpecOut<D::V> {
        let w = self.w;
        let a = io.inputs[0].clone();
        let bin = if self.fault == Fault::BorrowInIgnored {
            d.constant(w, 1)
        } else if w == 1 {
            io.inputs[1].clone()
        } else {
            let hi = d.constant(w - 1, 0);
            d.concat(&hi, &io.inputs[1])
        };
        let diff = d.sub(&a, &bin);
        let bout = if self.fault == Fault::BorrowOutDropped {
            d.constant(1, 0)
        } else {
            d.ult(&a, &bin)
        };
        SpecOut {
            outputs: vec![diff, bout],
            next: None,
        }
    }
}

/// The plain-integer model: `(diff, bout)` of `a - bin` at width `w`.
pub fn native(w: usize) -> impl Fn(&NativeIo) -> NativeOut {
    let mask = (1u64 << w) - 1;
    move |io: &NativeIo| {
        let a = io.inputs[0] & mask;
        let bin = io.inputs[1] & 1;
        NativeOut {
            outputs: vec![a.wrapping_sub(bin) & mask, u64::from(a < bin)],
            next: 0,
        }
    }
}
