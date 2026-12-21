//! # The reference model of `equal`
//!
//! An equality comparator takes two `w`-bit numbers and raises one bit, `eq`, exactly when they
//! are the same number.
//!
//! ```text
//!   w = 4    a = 1010, b = 1010   ->   eq = 1
//!   w = 4    a = 1010, b = 1000   ->   eq = 0      (they differ in one bit)
//! ```
//!
//! ## Two spellings, on purpose
//!
//! The netlist asks each bit pair "do you agree?" (an `xnor`) and ANDs the answers.  This file
//! asks about the whole number at once:
//!
//! * [`EqualModel`] (the `BvDomain` form) subtracts and asks whether the difference is zero:
//!   `a == b` exactly when `a - b == 0`.
//! * [`native`] (the plain-integer form) is the integer `==`.
//!
//! ## The deliberately wrong models
//!
//! [`Fault`]: the answer is inverted, or the top bit of the numbers is ignored.
//!
//! Ports, in order.  Inputs: `a[w]`, `b[w]`.  Output: `eq`.

use hw_proof::{BvDomain, NativeIo, NativeOut, Spec, SpecIo, SpecOut};

/// This model file and every other model file it imports, as `(name, text)`.  This file imports
/// no other model file.
pub const FILES: &[(&str, &str)] = &[("equal.rs", include_str!("equal.rs"))];

/// The narrowest comparator.
pub const MIN_WIDTH: usize = 1;

/// The widest comparator.
pub const MAX_WIDTH: usize = 32;

/// How a deliberately wrong model differs from the right one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fault {
    /// The right model.
    None,
    /// The answer is inverted.
    Inverted,
    /// The top bit of both numbers is ignored.
    TopBitIgnored,
}

/// The `BvDomain` model of a `w`-bit equality comparator.
#[derive(Clone, Copy, Debug)]
pub struct EqualModel {
    /// The width of `a` and `b`, from [`MIN_WIDTH`] to [`MAX_WIDTH`].
    pub w: usize,
    /// [`Fault::None`] for the real model.
    pub fault: Fault,
}

impl EqualModel {
    /// The right model at width `w`.
    pub fn new(w: usize) -> EqualModel {
        EqualModel {
            w,
            fault: Fault::None,
        }
    }

    /// A deliberately wrong model at width `w`.
    pub fn wrong(w: usize, fault: Fault) -> EqualModel {
        EqualModel { w, fault }
    }
}

impl Spec for EqualModel {
    fn eval<D: BvDomain>(&self, d: &mut D, io: &SpecIo<D::V>) -> SpecOut<D::V> {
        let w = self.w;
        let (a, b) = if self.fault == Fault::TopBitIgnored && w > 1 {
            (
                d.slice(&io.inputs[0], w - 2, 0),
                d.slice(&io.inputs[1], w - 2, 0),
            )
        } else {
            (io.inputs[0].clone(), io.inputs[1].clone())
        };
        let width = d.width(&a);
        let diff = d.sub(&a, &b);
        let zero = d.constant(width, 0);
        let same = d.eq(&diff, &zero);
        let eq = match self.fault {
            Fault::Inverted => d.not(&same),
            // a width-1 comparator with its only bit ignored compares nothing: always equal
            Fault::TopBitIgnored if w == 1 => d.constant(1, 1),
            _ => same,
        };
        SpecOut {
            outputs: vec![eq],
            next: None,
        }
    }
}

/// The plain-integer model: `eq` of `a == b` at width `w`.
pub fn native(w: usize) -> impl Fn(&NativeIo) -> NativeOut {
    let mask = (1u64 << w) - 1;
    move |io: &NativeIo| NativeOut {
        outputs: vec![u64::from(io.inputs[0] & mask == io.inputs[1] & mask)],
        next: 0,
    }
}
