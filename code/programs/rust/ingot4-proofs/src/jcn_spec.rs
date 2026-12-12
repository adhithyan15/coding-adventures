//! # The JCN condition, as PF46 section 4 states it
//!
//! `JCN C,A` jumps when a test selected by the condition nibble `C = C3 C2 C1 C0` is true:
//!
//! ```text
//!   test  = (C2 and ACC == 0) or (C1 and CY == 1) or (C0 and TEST pin)
//!   taken = test, inverted when C3 is 1
//! ```
//!
//! The netlist (`ingot4_netlist::jcn_taken`) inverts with an XOR; this specification inverts
//! with a multiplexer. [`jcn_native`] is the same rule on `bool`s.
//!
//! Ports, in order. Inputs: `cond[4]`, `acc_zero`, `cy`, `test`. Output: `taken`.

use hw_proof::{BvDomain, NativeIo, NativeOut, Spec, SpecIo, SpecOut};

/// The JCN condition specification.
#[derive(Clone, Copy, Debug, Default)]
pub struct JcnSpec;

impl Spec for JcnSpec {
    fn eval<D: BvDomain>(&self, d: &mut D, io: &SpecIo<D::V>) -> SpecOut<D::V> {
        let cond = &io.inputs[0];
        let (acc_zero, cy, pin) = (&io.inputs[1], &io.inputs[2], &io.inputs[3]);
        let (c0, c1) = (d.bit(cond, 0), d.bit(cond, 1));
        let (c2, c3) = (d.bit(cond, 2), d.bit(cond, 3));
        let by_acc = d.and(&c2, acc_zero);
        let by_cy = d.and(&c1, cy);
        let by_pin = d.and(&c0, pin);
        let some = d.or(&by_acc, &by_cy);
        let test = d.or(&some, &by_pin);
        let inverted = d.not(&test);
        let taken = d.mux(&c3, &inverted, &test);
        SpecOut {
            outputs: vec![taken],
            next: None,
        }
    }
}

/// `taken` for one `(cond, acc_zero, cy, test)`, as plain integers.
pub fn jcn_model(cond: u64, acc_zero: u64, cy: u64, pin: u64) -> u64 {
    let test = ((cond >> 2) & acc_zero & 1) | ((cond >> 1) & cy & 1) | (cond & pin & 1);
    if (cond >> 3) & 1 == 1 {
        1 - test
    } else {
        test
    }
}

/// The native-integer form of the JCN condition (VER18 7.5).
pub fn jcn_native(io: &NativeIo) -> NativeOut {
    NativeOut {
        outputs: vec![jcn_model(
            io.inputs[0] & 15,
            io.inputs[1] & 1,
            io.inputs[2] & 1,
            io.inputs[3] & 1,
        )],
        next: 0,
    }
}
