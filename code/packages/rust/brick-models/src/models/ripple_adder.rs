//! # The reference model of `ripple-adder`
//!
//! A `w`-bit adder takes two `w`-bit numbers `a` and `b` and a carry-in bit `cin`, and returns
//! the `w`-bit `sum` and a carry-out bit `cout`.  The whole specification is one line of school
//! arithmetic:
//!
//! ```text
//!        cout:sum  =  a + b + cin          (cout is bit w of the integer sum)
//!
//!   w = 2    a = 3, b = 2, cin = 1   ->   3 + 2 + 1 = 6 = 0b110   ->   cout = 1, sum = 0b10
//! ```
//!
//! ## Two spellings, on purpose
//!
//! The netlist under check is a chain of full adders: each bit is `xor`, `xor`, `and`, `and`,
//! `or`.  This file must not look like that, or a bug in one would be a bug in the other.
//!
//! * [`AdderModel`] (the `BvDomain` form, used by the SAT miter) does **no** per-bit carry work.
//!   It subtracts: `a + b` is `a - (0 - b)` in `w + 1` bits, and the carry-in is added after.
//!   A subtractor chain and an adder chain are different circuits that agree on every input.
//! * [`native`] (the plain-integer form, used by the enumeration) is the one-line `u64` sum.
//!
//! The enumeration compares the two spellings on **every** input (that is what lets the receipt
//! say `domain: full`), so a typo in either shows up as a disagreement before it shows up as a
//! wrong claim.
//!
//! ## The deliberately wrong models (model sabotage, ING05 2.7)
//!
//! [`Fault`] names two wrong variants of the model.  Run against the *unmutated* netlist they
//! must be **rejected** with a counterexample; if the engine accepted one, the model would be
//! vacuous (it would say nothing about the netlist).  `conform` runs both.
//!
//! Ports, in order.  Inputs: `a[w]`, `b[w]`, `cin`.  Outputs: `sum[w]`, `cout`.

use hw_proof::{BvDomain, NativeIo, NativeOut, Spec, SpecIo, SpecOut};

/// This model file and every other model file it imports, as `(name, text)`: what the receipt's
/// `spec` digest is taken over.  This file imports no other model file.
pub const FILES: &[(&str, &str)] = &[("ripple_adder.rs", include_str!("ripple_adder.rs"))];

/// The narrowest adder.
pub const MIN_WIDTH: usize = 1;

/// The widest adder: the sum needs `w + 1` bits and `hw-proof` values are at most 128 bits, and
/// the native form keeps the sum in a `u64`.
pub const MAX_WIDTH: usize = 32;

/// How a deliberately wrong model differs from the right one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fault {
    /// The right model.
    None,
    /// The carry-in is inverted (`cin = 0` adds one, `cin = 1` adds zero).
    CarryInInverted,
    /// The carry-out is always zero.
    CarryOutDropped,
}

/// The `BvDomain` model of a `w`-bit ripple adder (see the module documentation).
#[derive(Clone, Copy, Debug)]
pub struct AdderModel {
    /// The width of `a`, `b` and `sum`, from [`MIN_WIDTH`] to [`MAX_WIDTH`].
    pub w: usize,
    /// [`Fault::None`] for the real model.
    pub fault: Fault,
}

impl AdderModel {
    /// The right model at width `w`.
    pub fn new(w: usize) -> AdderModel {
        AdderModel {
            w,
            fault: Fault::None,
        }
    }

    /// A deliberately wrong model at width `w`.
    pub fn wrong(w: usize, fault: Fault) -> AdderModel {
        AdderModel { w, fault }
    }
}

impl Spec for AdderModel {
    fn eval<D: BvDomain>(&self, d: &mut D, io: &SpecIo<D::V>) -> SpecOut<D::V> {
        let w = self.w;
        // Everything is computed in w + 1 bits so that bit w *is* the carry-out.
        let zero1 = d.constant(1, 0);
        let a = d.concat(&zero1, &io.inputs[0]);
        let b = d.concat(&zero1, &io.inputs[1]);
        let zero_w = d.constant(w, 0);
        let cin = d.concat(&zero_w, &io.inputs[2]);
        let cin = if self.fault == Fault::CarryInInverted {
            let one = d.constant(w + 1, 1);
            d.xor(&cin, &one)
        } else {
            cin
        };
        // a + b written as a - (0 - b): no full adder in sight.
        let zero = d.constant(w + 1, 0);
        let neg_b = d.sub(&zero, &b);
        let ab = d.sub(&a, &neg_b);
        let total = d.add(&ab, &cin);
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

/// The plain-integer model: `(sum, cout)` of `a + b + cin` at width `w`, as a closure over the
/// native ports.  It never touches `BvDomain`.
pub fn native(w: usize) -> impl Fn(&NativeIo) -> NativeOut {
    let mask = (1u64 << w) - 1;
    move |io: &NativeIo| {
        let total = (io.inputs[0] & mask) + (io.inputs[1] & mask) + (io.inputs[2] & 1);
        NativeOut {
            outputs: vec![total & mask, (total >> w) & 1],
            next: 0,
        }
    }
}
