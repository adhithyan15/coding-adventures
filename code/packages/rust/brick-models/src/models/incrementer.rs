//! # The reference model of `incrementer`
//!
//! An incrementer adds a single bit `cin` (0 or 1) to a `w`-bit number `a`: `sum` is the
//! `w`-bit result and `cout` says that it wrapped.
//!
//! ```text
//!        cout:sum  =  a + cin               (cout is bit w of the integer sum)
//!
//!   w = 4    a = 0111, cin = 1   ->   1000, cout = 0
//!   w = 4    a = 1111, cin = 1   ->   0000, cout = 1     (wrapped)
//! ```
//!
//! ## Two spellings, on purpose
//!
//! The netlist is a chain of half adders in which the carry runs on while the bits below are
//! ones.  This file has no carry chain:
//!
//! * [`IncrementerModel`] (the `BvDomain` form) widens `a` to `w + 1` bits and **subtracts a
//!   negated carry-in**: `a - (0 - cin)`, the way the worked `ripple-adder` model does.  Written as
//!   a plain `a + cin` the encoder folds the model into the half-adder chain's own structure and
//!   the miter collapses to a constant (`collapsed constant-fold`), which is no independent
//!   evidence (VER18 6.6); the subtraction form keeps the two circuits apart.  Bit `w` of the
//!   total is `cout`.
//! * [`native`] (the plain-integer form) is one `u64` addition.
//!
//! ## The deliberately wrong models
//!
//! [`Fault`]: the carry-in is ignored (it always adds one), or the carry-out is always zero.
//!
//! Ports, in order.  Inputs: `a[w]`, `cin`.  Outputs: `sum[w]`, `cout`.

use hw_proof::{BvDomain, NativeIo, NativeOut, Spec, SpecIo, SpecOut};

/// This model file and every other model file it imports, as `(name, text)`.  This file imports
/// no other model file.
pub const FILES: &[(&str, &str)] = &[("incrementer.rs", include_str!("incrementer.rs"))];

/// The narrowest incrementer.
pub const MIN_WIDTH: usize = 1;

/// The widest incrementer: the native form keeps the sum in a `u64`, and the model works in
/// `w + 1` bits of a 128-bit value.
pub const MAX_WIDTH: usize = 32;

/// How a deliberately wrong model differs from the right one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fault {
    /// The right model.
    None,
    /// The carry-in is ignored: the model always adds one.
    CarryInIgnored,
    /// The carry-out is always zero.
    CarryOutDropped,
}

/// The `BvDomain` model of a `w`-bit incrementer.
#[derive(Clone, Copy, Debug)]
pub struct IncrementerModel {
    /// The width of `a` and `sum`, from [`MIN_WIDTH`] to [`MAX_WIDTH`].
    pub w: usize,
    /// [`Fault::None`] for the real model.
    pub fault: Fault,
}

impl IncrementerModel {
    /// The right model at width `w`.
    pub fn new(w: usize) -> IncrementerModel {
        IncrementerModel {
            w,
            fault: Fault::None,
        }
    }

    /// A deliberately wrong model at width `w`.
    pub fn wrong(w: usize, fault: Fault) -> IncrementerModel {
        IncrementerModel { w, fault }
    }
}

impl Spec for IncrementerModel {
    fn eval<D: BvDomain>(&self, d: &mut D, io: &SpecIo<D::V>) -> SpecOut<D::V> {
        let w = self.w;
        let zero1 = d.constant(1, 0);
        let a = d.concat(&zero1, &io.inputs[0]);
        let zero_w = d.constant(w, 0);
        let cin = if self.fault == Fault::CarryInIgnored {
            d.constant(w + 1, 1)
        } else {
            d.concat(&zero_w, &io.inputs[1])
        };
        // a + cin written as a - (0 - cin): no half adder in sight, and no collapse.
        let zero = d.constant(w + 1, 0);
        let neg_cin = d.sub(&zero, &cin);
        let total = d.sub(&a, &neg_cin);
        let sum = d.slice(&total, w - 1, 0);
        let cout = if self.fault == Fault::CarryOutDropped {
            d.constant(1, 0)
        } else {
            d.bit(&total, w)
        };
        SpecOut {
            outputs: vec![sum, cout],
            next: None,
        }
    }
}

/// The plain-integer model: `(sum, cout)` of `a + cin` at width `w`.
pub fn native(w: usize) -> impl Fn(&NativeIo) -> NativeOut {
    let mask = (1u64 << w) - 1;
    move |io: &NativeIo| {
        let total = (io.inputs[0] & mask) + (io.inputs[1] & 1);
        NativeOut {
            outputs: vec![total & mask, (total >> w) & 1],
            next: 0,
        }
    }
}
