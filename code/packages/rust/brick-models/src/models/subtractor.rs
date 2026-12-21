//! # The reference model of `subtractor`
//!
//! A subtractor computes `a - b - bin` for two `w`-bit numbers and a borrow-in bit: `diff` is the
//! `w`-bit result and `bout` says that the subtraction had to borrow.
//!
//! ```text
//!        diff  =  (a - b - bin) mod 2^w          bout  =  1 exactly when a < b + bin
//!
//!   w = 4    a = 5, b = 3, bin = 1   ->   5 - 3 - 1 = 1,  bout = 0
//!   w = 4    a = 3, b = 3, bin = 1   ->   3 - 3 - 1 = -1 = 15 (mod 16),  bout = 1
//! ```
//!
//! ## Two spellings, on purpose
//!
//! The netlist inverts `b` and `bin` and feeds an adder (two's complement).  This file states the
//! result as a subtraction and the borrow as a comparison.  Be clear about how far that goes: the
//! `BvDomain` `sub` and `ult` are themselves encoded with the same add-invert recipe, so at the CNF
//! level the model and the netlist are not unrelated circuits.  What is independent is the **source**
//! (nothing here names or restates the builder's chain of full adders) and the **native
//! enumeration**, which compares the netlist with plain integer arithmetic on every input:
//!
//! * [`SubtractorModel`] (the `BvDomain` form) subtracts directly, and finds the borrow with an
//!   unsigned comparison of `a` against `b + bin` taken in `w + 1` bits (so the sum cannot wrap).
//! * [`native`] (the plain-integer form) is `wrapping_sub` twice and one integer comparison.
//!
//! ## The deliberately wrong models
//!
//! [`Fault`]: the borrow-in is ignored, or the borrow-out is inverted.
//!
//! Ports, in order.  Inputs: `a[w]`, `b[w]`, `bin`.  Outputs: `diff[w]`, `bout`.

use hw_proof::{BvDomain, NativeIo, NativeOut, Spec, SpecIo, SpecOut};

/// This model file and every other model file it imports, as `(name, text)`.  This file imports
/// no other model file.
pub const FILES: &[(&str, &str)] = &[("subtractor.rs", include_str!("subtractor.rs"))];

/// The narrowest subtractor.
pub const MIN_WIDTH: usize = 1;

/// The widest subtractor.
pub const MAX_WIDTH: usize = 32;

/// How a deliberately wrong model differs from the right one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fault {
    /// The right model.
    None,
    /// The borrow-in is ignored (treated as zero).
    BorrowInIgnored,
    /// The borrow-out is inverted.
    BorrowOutInverted,
}

/// The `BvDomain` model of a `w`-bit subtractor.
#[derive(Clone, Copy, Debug)]
pub struct SubtractorModel {
    /// The width of `a`, `b` and `diff`, from [`MIN_WIDTH`] to [`MAX_WIDTH`].
    pub w: usize,
    /// [`Fault::None`] for the real model.
    pub fault: Fault,
}

impl SubtractorModel {
    /// The right model at width `w`.
    pub fn new(w: usize) -> SubtractorModel {
        SubtractorModel {
            w,
            fault: Fault::None,
        }
    }

    /// A deliberately wrong model at width `w`.
    pub fn wrong(w: usize, fault: Fault) -> SubtractorModel {
        SubtractorModel { w, fault }
    }
}

impl Spec for SubtractorModel {
    fn eval<D: BvDomain>(&self, d: &mut D, io: &SpecIo<D::V>) -> SpecOut<D::V> {
        let w = self.w;
        let a = io.inputs[0].clone();
        let b = io.inputs[1].clone();
        // The borrow-in, as a w-bit number (0 or 1).
        let zero_w = d.constant(w, 0);
        let bin_w = if self.fault == Fault::BorrowInIgnored {
            zero_w
        } else if w == 1 {
            io.inputs[2].clone()
        } else {
            let hi = d.constant(w - 1, 0);
            d.concat(&hi, &io.inputs[2])
        };
        let ab = d.sub(&a, &b);
        let diff = d.sub(&ab, &bin_w);
        // The borrow: a < b + bin, compared in w + 1 bits so b + bin cannot wrap.
        let zero1 = d.constant(1, 0);
        let a1 = d.concat(&zero1, &a);
        let b1 = d.concat(&zero1, &b);
        let bin1 = d.concat(&zero1, &bin_w);
        let need = d.add(&b1, &bin1);
        let lt = d.ult(&a1, &need);
        let bout = if self.fault == Fault::BorrowOutInverted {
            d.not(&lt)
        } else {
            lt
        };
        SpecOut {
            outputs: vec![diff, bout],
            next: None,
        }
    }
}

/// The plain-integer model: `(diff, bout)` of `a - b - bin` at width `w`.
pub fn native(w: usize) -> impl Fn(&NativeIo) -> NativeOut {
    let mask = (1u64 << w) - 1;
    move |io: &NativeIo| {
        let a = io.inputs[0] & mask;
        let b = io.inputs[1] & mask;
        let bin = io.inputs[2] & 1;
        NativeOut {
            outputs: vec![
                a.wrapping_sub(b).wrapping_sub(bin) & mask,
                u64::from(a < b + bin),
            ],
            next: 0,
        }
    }
}
