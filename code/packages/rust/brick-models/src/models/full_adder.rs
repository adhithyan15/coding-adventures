//! # The reference model of `full-adder`
//!
//! A full adder adds three single bits, `a`, `b` and a carry-in `cin`, and returns a one-bit
//! `sum` and a one-bit carry-out `cout`.  It is one column of a hand addition:
//!
//! ```text
//!        cout:sum  =  a + b + cin           (a two-bit number, 0 to 3)
//!
//!   a b cin | cout sum          the schoolbook table, eight rows in all
//!   --------+----------
//!   0 0  0  |  0    0
//!   0 1  0  |  0    1
//!   1 1  0  |  1    0
//!   1 1  1  |  1    1
//! ```
//!
//! ## Two spellings, on purpose
//!
//! The netlist is five gates (`xor`, `xor`, `and`, `and`, `or`).  This file does not restate
//! them, though the independence is at source level and in the native enumeration: the domain's
//! `add` is itself a gate-level adder, so at the CNF level the model is a ripple of the same
//! kind.
//!
//! * [`FullAdderModel`] (the `BvDomain` form, used by the SAT miter) widens each bit to two bits
//!   and **adds the three numbers**; the two-bit total *is* `cout:sum`.  No gate is written here.
//! * [`native`] (the plain-integer form, used by the enumeration) counts the ones among the
//!   three inputs: an odd count gives `sum = 1`, a count of two or more gives `cout = 1`.
//!
//! The enumeration compares the two spellings on all eight inputs.
//!
//! ## The deliberately wrong models (model sabotage, ING05 2.7)
//!
//! [`Fault`] names two wrong variants; run against the unmutated netlist each must be
//! **rejected** with a counterexample, otherwise the model would be vacuous.
//!
//! Ports, in order.  Inputs: `a`, `b`, `cin` (one bit each).  Outputs: `sum`, `cout`.

use hw_proof::{BvDomain, NativeIo, NativeOut, Spec, SpecIo, SpecOut};

/// This model file and every other model file it imports, as `(name, text)`: what the receipt's
/// `spec` digest is taken over.  This file imports no other model file.
pub const FILES: &[(&str, &str)] = &[("full_adder.rs", include_str!("full_adder.rs"))];

/// How a deliberately wrong model differs from the right one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fault {
    /// The right model.
    None,
    /// The carry-in is inverted.
    CarryInInverted,
    /// The carry-out is always zero.
    CarryOutDropped,
}

/// The `BvDomain` model of a full adder (see the module documentation).
#[derive(Clone, Copy, Debug)]
pub struct FullAdderModel {
    /// [`Fault::None`] for the real model.
    pub fault: Fault,
}

impl FullAdderModel {
    /// The right model.
    pub fn new() -> FullAdderModel {
        FullAdderModel { fault: Fault::None }
    }

    /// A deliberately wrong model.
    pub fn wrong(fault: Fault) -> FullAdderModel {
        FullAdderModel { fault }
    }
}

impl Default for FullAdderModel {
    fn default() -> FullAdderModel {
        FullAdderModel::new()
    }
}

impl Spec for FullAdderModel {
    fn eval<D: BvDomain>(&self, d: &mut D, io: &SpecIo<D::V>) -> SpecOut<D::V> {
        // Each input bit is widened to two bits so the total cannot overflow.
        let zero = d.constant(1, 0);
        let a = d.concat(&zero, &io.inputs[0]);
        let b = d.concat(&zero, &io.inputs[1]);
        let cin = d.concat(&zero, &io.inputs[2]);
        let cin = if self.fault == Fault::CarryInInverted {
            let one = d.constant(2, 1);
            d.xor(&cin, &one)
        } else {
            cin
        };
        let ab = d.add(&a, &b);
        let total = d.add(&ab, &cin);
        let sum = d.bit(&total, 0);
        let cout = if self.fault == Fault::CarryOutDropped {
            d.constant(1, 0)
        } else {
            d.bit(&total, 1)
        };
        SpecOut {
            outputs: vec![sum, cout],
            next: None,
        }
    }
}

/// The plain-integer model: `(sum, cout)` by counting the ones among the three inputs.
pub fn native() -> impl Fn(&NativeIo) -> NativeOut {
    |io: &NativeIo| {
        let ones = (io.inputs[0] & 1) + (io.inputs[1] & 1) + (io.inputs[2] & 1);
        NativeOut {
            outputs: vec![ones & 1, u64::from(ones >= 2)],
            next: 0,
        }
    }
}
