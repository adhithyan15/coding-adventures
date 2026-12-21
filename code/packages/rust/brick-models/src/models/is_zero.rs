//! # The reference model of `is-zero`
//!
//! A zero detector takes a `w`-bit number and raises one bit, `z`, exactly when every bit of it
//! is 0.
//!
//! ```text
//!   w = 4    a = 0000   ->   z = 1
//!   w = 4    a = 0100   ->   z = 0      (one raised bit is enough)
//! ```
//!
//! ## Two spellings, on purpose
//!
//! The netlist is a NOR of all the bits.  This file reasons about the number, not its bits:
//!
//! * [`IsZeroModel`] (the `BvDomain` form) says `a` is zero exactly when `a < 1`, an unsigned
//!   comparison.
//! * [`native`] (the plain-integer form) is the integer `== 0`.
//!
//! ## The deliberately wrong models
//!
//! [`Fault`]: the answer is inverted, or the top bit of the number is ignored.
//!
//! Ports, in order.  Input: `a[w]`.  Output: `z`.

use hw_proof::{BvDomain, NativeIo, NativeOut, Spec, SpecIo, SpecOut};

/// This model file and every other model file it imports, as `(name, text)`.  This file imports
/// no other model file.
pub const FILES: &[(&str, &str)] = &[("is_zero.rs", include_str!("is_zero.rs"))];

/// The narrowest detector.
pub const MIN_WIDTH: usize = 1;

/// The widest detector.
pub const MAX_WIDTH: usize = 32;

/// How a deliberately wrong model differs from the right one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fault {
    /// The right model.
    None,
    /// The answer is inverted.
    Inverted,
    /// The top bit of the number is ignored.
    TopBitIgnored,
}

/// The `BvDomain` model of a `w`-bit zero detector.
#[derive(Clone, Copy, Debug)]
pub struct IsZeroModel {
    /// The width of `a`, from [`MIN_WIDTH`] to [`MAX_WIDTH`].
    pub w: usize,
    /// [`Fault::None`] for the real model.
    pub fault: Fault,
}

impl IsZeroModel {
    /// The right model at width `w`.
    pub fn new(w: usize) -> IsZeroModel {
        IsZeroModel {
            w,
            fault: Fault::None,
        }
    }

    /// A deliberately wrong model at width `w`.
    pub fn wrong(w: usize, fault: Fault) -> IsZeroModel {
        IsZeroModel { w, fault }
    }
}

impl Spec for IsZeroModel {
    fn eval<D: BvDomain>(&self, d: &mut D, io: &SpecIo<D::V>) -> SpecOut<D::V> {
        let w = self.w;
        let z = if self.fault == Fault::TopBitIgnored && w == 1 {
            // the only bit is ignored: nothing is looked at, so the answer is always "zero"
            d.constant(1, 1)
        } else {
            let a = if self.fault == Fault::TopBitIgnored {
                d.slice(&io.inputs[0], w - 2, 0)
            } else {
                io.inputs[0].clone()
            };
            let width = d.width(&a);
            let one = d.constant(width, 1);
            let lt = d.ult(&a, &one);
            if self.fault == Fault::Inverted {
                d.not(&lt)
            } else {
                lt
            }
        };
        SpecOut {
            outputs: vec![z],
            next: None,
        }
    }
}

/// The plain-integer model: `z` of `a == 0` at width `w`.
pub fn native(w: usize) -> impl Fn(&NativeIo) -> NativeOut {
    let mask = (1u64 << w) - 1;
    move |io: &NativeIo| NativeOut {
        outputs: vec![u64::from(io.inputs[0] & mask == 0)],
        next: 0,
    }
}
