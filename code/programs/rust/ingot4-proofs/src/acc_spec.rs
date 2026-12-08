//! # The Ingot-4 accumulator and carry flag, one clock (a `step-equiv` specification)
//!
//! Sources: PF46 section 5 (`ACC` 4 bits, `CY` 1 bit, reset clears both), PF46 section 4.2
//! (an instruction that writes `ACC` or `CY` replaces it, every other instruction leaves it
//! alone) and PF46d section 4.2 (`acc_we` and `cy_we` gate the writes), PF46d section 7
//! (`rst` is asynchronous, active high). The netlist is a write-enable mux in front of a
//! flop per bit; this file states the rule on the whole 5-bit value.
//!
//! ```text
//!   q_eff  = rst ? 0 : {cy, acc}
//!   outputs  acc = q_eff[3:0]     cy = q_eff[4]
//!   next state = rst ? 0 : { cy_we ? cy_d : cy_eff,  acc_we ? d : acc_eff }
//! ```
//!
//! Ports, in order. Inputs: `d[4]`, `acc_we`, `cy_d`, `cy_we`, `clk` (not a variable), `rst`.
//! Outputs: `acc[4]`, `cy`. State: the five flops, `ACC` bit 0 first, then `CY`. The block has
//! 8 input bits and 5 state bits, 13 in all, so the claim has a native form and is enumerated.

use hw_proof::{BvDomain, NativeIo, NativeOut, Spec, SpecIo, SpecOut};

/// The accumulator + carry specification. `ignore_cy_we` exists only so a test can hand the
/// engine a wrong specification (carry written on every clock).
#[derive(Clone, Copy, Debug, Default)]
pub struct AccSpec {
    /// Wrong on purpose when true.
    pub ignore_cy_we: bool,
}

impl Spec for AccSpec {
    fn eval<D: BvDomain>(&self, d: &mut D, io: &SpecIo<D::V>) -> SpecOut<D::V> {
        let (data, acc_we, cy_d, cy_we, rst) = (
            &io.inputs[0],
            &io.inputs[1],
            &io.inputs[2],
            &io.inputs[3],
            &io.inputs[5],
        );
        let zero5 = d.constant(5, 0);
        let q = d.mux(rst, &zero5, &io.state);
        let acc = d.slice(&q, 3, 0);
        let cy = d.bit(&q, 4);
        // "Replace when enabled, else keep" as an XOR delta: x ^ (we & (x ^ new)). Same function
        // as the netlist's write-enable mux, a different shape, so the miter does not fold.
        let acc_delta = d.xor(&acc, data);
        let zero4 = d.constant(4, 0);
        let acc_gated = d.mux(acc_we, &acc_delta, &zero4);
        let acc_next = d.xor(&acc, &acc_gated);
        let cy_next = {
            let delta = d.xor(&cy, cy_d);
            let zero1 = d.constant(1, 0);
            let gated = d.mux(cy_we, &delta, &zero1);
            let kept = d.xor(&cy, &gated);
            // Wrong on purpose when the knob is set: written on every clock.
            [kept, cy_d.clone()][usize::from(self.ignore_cy_we)].clone()
        };
        let joined = d.concat(&cy_next, &acc_next);
        let next = d.mux(rst, &zero5, &joined);
        SpecOut {
            outputs: vec![acc, cy],
            next: Some(next),
        }
    }
}

/// The native-integer form.
pub fn acc_native(io: &NativeIo) -> NativeOut {
    let (data, acc_we, cy_d, cy_we, rst) = (
        io.inputs[0] & 15,
        io.inputs[1] & 1,
        io.inputs[2] & 1,
        io.inputs[3] & 1,
        io.inputs[5] & 1,
    );
    let q = if rst == 1 { 0 } else { io.state & 31 };
    let (acc, cy) = (q & 15, q >> 4);
    let acc_next = if acc_we == 1 { data } else { acc };
    let cy_next = if cy_we == 1 { cy_d } else { cy };
    NativeOut {
        outputs: vec![acc, cy],
        next: if rst == 1 {
            0
        } else {
            acc_next | (cy_next << 4)
        },
    }
}
