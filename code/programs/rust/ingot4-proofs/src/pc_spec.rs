//! # The Ingot-4 program counter, one clock (a `step-equiv` specification)
//!
//! Sources: PF46 section 5 (`PC` is `W` bits, `W = 8` Tiny Tapeout profile and `W = 12`
//! architectural; reset sets `PC = 0`), PF46 section 6.4 (`pc.next = pc + en`, `W` bits,
//! wrapping; `JMS` pushes `pc.next`), PF46d section 4.2 (`PC enable`, `PC load`) and 4.3 (the
//! load value is chosen by the caller), PF46d section 7 and PF46 section 6.4 (`rst` is
//! asynchronous, active high, and dominates the clock). That a load beats counting is stated
//! in the header of `ingot4-netlist/src/pc.rs` only, so for that one rule this is not an
//! independent source. The netlist is a half-adder chain and a mux per bit; this file does
//! integer arithmetic.
//!
//! ```text
//!   q_eff = rst ? 0 : q                       what the logic sees (async reset, VER18 3.5)
//!   outputs   q    = q_eff
//!             next = q_eff + en  (mod 2^W)    the sequential next value, also an output
//!   next state    = rst ? 0 : load ? load_val : q_eff + en  (mod 2^W)
//! ```
//!
//! ## Flop order
//!
//! The state is "the flops in flop order", and HNLF sorts the flops of a flattened netlist by
//! **instance name, comparing bytes** (`hnl-flat-format.md` section 8). The bits of `pc_q` are
//! named by their decimal index, so from `W = 11` up the order is `0 1 10 11 2 3 ...`, not
//! `0 1 2 ...` (below 11 the two agree, which is why `W = 8` could not show it). [`flop_order`]
//! is that order, and both forms of the specification apply it; `tests/seq.rs` checks it
//! against the netlist's own symbol table.
//!
//! Ports, in order. Inputs: `load_val[W]`, `load`, `en`, `clk` (the clock: not a variable),
//! `rst`. Outputs: `q[W]`, `next[W]`. State: the `W` flops, bit 0 first.
//!
//! One generic specification serves both profile widths. It is compared with its native form
//! by enumeration at `W = 8` (19 AIG input bits); at `W = 12` the block has 27, above the
//! engine's `enum_bits` for this receipt, so that claim is the specification written once, with
//! no native form (see the README for the rung each row gets).

use hw_proof::{BvDomain, NativeIo, NativeOut, Spec, SpecIo, SpecOut};

/// `order[k]` is the PC bit held by flop `k`: the bit indices sorted as their decimal text.
pub fn flop_order(w: usize) -> Vec<usize> {
    let mut v: Vec<usize> = (0..w).collect();
    v.sort_by_key(|i| i.to_string());
    v
}

/// The widths this specification is written for (PF46 section 5: `W` is 8 or 12; the
/// range 1 to 16 is what the 64-bit native form and a sane test can hold).
pub const WIDTHS: std::ops::RangeInclusive<usize> = 1..=16;

/// Refuse a width outside [`WIDTHS`] (a zero-width value or a shift past 63 bits would panic or
/// wrap far from its cause).
fn check_width(w: usize) {
    assert!(WIDTHS.contains(&w), "pc width {w} is outside 1..=16");
}

/// The program counter specification at width `w`.
#[derive(Clone, Copy, Debug)]
pub struct PcSpec {
    /// The address width, 1 to 16 (checked by [`PcSpec::new`] and when the spec is evaluated).
    pub w: usize,
    /// Only a test sets this: when true the load/count priority is reversed (a wrong
    /// specification).
    pub count_beats_load: bool,
}

impl PcSpec {
    /// The correct specification at width `w`.
    ///
    /// # Panics
    /// If `w` is not in 1 to 16.
    pub fn new(w: usize) -> PcSpec {
        check_width(w);
        PcSpec {
            w,
            count_beats_load: false,
        }
    }
}

impl Spec for PcSpec {
    fn eval<D: BvDomain>(&self, d: &mut D, io: &SpecIo<D::V>) -> SpecOut<D::V> {
        check_width(self.w);
        let (load_val, load, en, rst) =
            (&io.inputs[0], &io.inputs[1], &io.inputs[2], &io.inputs[4]);
        let zero = d.constant(self.w, 0);
        // Flop k holds PC bit order[k]; reassemble the state as the PC value, bit 0 first.
        let order = flop_order(self.w);
        let pos = |bit: usize| order.iter().position(|&b| b == bit).unwrap_or(0);
        let mut state_pc = d.bit(&io.state, pos(0));
        for i in 1..self.w {
            let b = d.bit(&io.state, pos(i));
            state_pc = d.concat(&b, &state_pc);
        }
        let q = d.mux(rst, &zero, &state_pc);
        // Count by adding the constant 1 and choosing it with `en`: a different shape from the
        // netlist's half-adder chain whose carry-in is `en`, so the miter does not fold.
        let one = d.constant(self.w, 1);
        let plus1 = d.add(&q, &one);
        let inc = d.mux(en, &plus1, &q);
        // Both forms are built and the knob indexes between them (no branch on a field).
        // The wrong one is wrong on purpose: counting when enabled, loading only otherwise.
        let load_wins = d.mux(load, load_val, &inc);
        let count_wins = d.mux(en, &inc, load_val);
        let chosen = [load_wins, count_wins][usize::from(self.count_beats_load)].clone();
        let next_pc = d.mux(rst, &zero, &chosen);
        // ... and put the next value back in flop order.
        let mut next = d.bit(&next_pc, order[0]);
        for &bit in &order[1..] {
            let b = d.bit(&next_pc, bit);
            next = d.concat(&b, &next);
        }
        SpecOut {
            outputs: vec![q, inc],
            next: Some(next),
        }
    }
}

/// The native-integer form at width `w`.
///
/// # Panics
/// If `w` is not in 1 to 16.
pub fn pc_native(w: usize) -> impl Fn(&NativeIo) -> NativeOut {
    check_width(w);
    let mask = (1u64 << w) - 1;
    let order = flop_order(w);
    move |io| {
        // State bit k is PC bit order[k].
        let state = order
            .iter()
            .enumerate()
            .fold(0u64, |acc, (k, &bit)| acc | (((io.state >> k) & 1) << bit));
        let (load_val, load, en, rst) = (
            io.inputs[0] & mask,
            io.inputs[1] & 1,
            io.inputs[2] & 1,
            io.inputs[4] & 1,
        );
        let q = if rst == 1 { 0 } else { state };
        let inc = (q + en) & mask;
        let next = if rst == 1 {
            0
        } else if load == 1 {
            load_val
        } else {
            inc
        };
        let next_state = order
            .iter()
            .enumerate()
            .fold(0u64, |acc, (k, &bit)| acc | (((next >> bit) & 1) << k));
        NativeOut {
            outputs: vec![q, inc],
            next: next_state,
        }
    }
}
