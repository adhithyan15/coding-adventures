//! # One clock of one decoded lane, against `lane_step` (obligation P3)
//!
//! The specification of the lane is **`ingotg1_isa::lane_step`**: GPU00 section 2.3 and 2.4
//! written once over `BvDomain` (slice G1-03), "the specification side of every later proof".
//! This file wraps it around the state and ports of one lane (the harness `ig1_pipe` of
//! [`crate::blocks`] has them; the receipt rows use the four cuts of the real chip, which keep
//! the same 54 state flops and take `t`, `x`, `y`, `f` from the chip's own wiring):
//!
//! ```text
//!   state    done  ir[7:0]  | r0 r1 r2 r3  moff  c[5:0]  d[5:0]                  54 flops
//!   inputs   rom_data[8] t[4] x[8] y[8] f[8] lane_id[8] clk rst                  46 AIG bits
//!
//!   q_eff        = rst ? 0 : state                        (asynchronous reset, VER18 3.5)
//!   lane'        = lane_step(lane(q_eff), done(q_eff), { byte: ir(q_eff), t, x, y, f, lane_id })
//!   done'        = done_step(done(q_eff), t, ir(q_eff))   done_eff OR (byte == END)
//!   ir'          = rom_data                                the byte is captured, executed next
//!   next state   = rst ? 0 : { done', ir', lane' }
//!   outputs      moff c d ir done                         (the flops, read as q_eff)
//! ```
//!
//! The byte the lane executes is the **state** `ir`, not the input `rom_data`: the chip
//! registers the instruction byte (GPU00 section 3.3), so the claim is also that the capture
//! register works. `lane_id` is a free input port, as the proofs of section 7.3 need it, and
//! `x y f` are free: that they are what `ig1_lead` makes them is P6b.
//!
//! `t` is the 4-bit slot number of the model; the two strobes the lane reads are derived from
//! it (`start = (t == 0)`, `dload = (t == 15)`), the same two cells `ig1_lead` uses.
//!
//! ## No native form
//!
//! The lane cut has 91 AIG bits (37 input, 54 state), far above `enum_bits`, so the claim has the
//! `/miter` row only and no enumeration, exactly like the return stack of `ingot4-proofs`. The
//! second, independently written statement of the same behaviour is [`crate::mask_spec`] (P4),
//! which states the mask rules in the shape of section 2.4 and uses `lane_step` only for the
//! unpredicated datapath; both are checked against the same netlist.

use crate::blocks::PipeLayout;
use hw_proof::{BvDomain, Spec, SpecIo, SpecOut};
use ingotg1_isa::state::{LaneInputs, LaneState};
use ingotg1_isa::step::{done_step, lane_step};

/// The input ports of the harness, by index (the order of `PipeIo::declare`).
pub mod port {
    /// `rom_data[8]`.
    pub const ROM: usize = 0;
    /// `t[4]`.
    pub const T: usize = 1;
    /// `x[8]`.
    pub const X: usize = 2;
    /// `y[8]`.
    pub const Y: usize = 3;
    /// `f[8]`.
    pub const F: usize = 4;
    /// `lane_id[8]`.
    pub const LANE_ID: usize = 5;
    /// The clock (not a variable).
    pub const CLK: usize = 6;
    /// `rst`.
    pub const RST: usize = 7;
}

/// Bits `positions[0]`, `positions[1]`, ... of `v` as one value, bit 0 first.
pub fn gather<D: BvDomain>(d: &mut D, v: &D::V, positions: &[usize]) -> D::V {
    let mut out = d.bit(v, positions[0]);
    for &p in &positions[1..] {
        let b = d.bit(v, p);
        out = d.concat(&b, &out);
    }
    out
}

/// The fields of the harness state, read out of a state vector.
#[derive(Clone, Debug)]
pub struct Fields<V> {
    /// `done`.
    pub done: V,
    /// `ir`.
    pub ir: V,
    /// The lane.
    pub lane: LaneState<V>,
}

impl PipeLayout {
    /// Read every field out of `q` (the harness state, flop order).
    pub fn read<D: BvDomain>(&self, d: &mut D, q: &D::V) -> Fields<D::V> {
        let reg = |d: &mut D, r: usize| gather(d, q, &self.r[r]);
        Fields {
            done: d.bit(q, self.done),
            ir: gather(d, q, &self.ir),
            lane: LaneState {
                r: [reg(d, 0), reg(d, 1), reg(d, 2), reg(d, 3)],
                moff: d.bit(q, self.moff),
                c: gather(d, q, &self.c),
                d: gather(d, q, &self.d),
            },
        }
    }

    /// Put the fields back into flop order as one `n`-bit value.
    pub fn write<D: BvDomain>(&self, d: &mut D, n: usize, f: &Fields<D::V>) -> D::V {
        let mut slots: Vec<Option<D::V>> = vec![None; n];
        let mut put = |d: &mut D, idx: &[usize], v: &D::V| {
            for (j, &k) in idx.iter().enumerate() {
                slots[k] = Some(d.bit(v, j));
            }
        };
        put(d, &[self.done], &f.done);
        put(d, &self.ir, &f.ir);
        put(d, &self.c, &f.lane.c);
        put(d, &[self.moff], &f.lane.moff);
        put(d, &self.d, &f.lane.d);
        for r in 0..4 {
            put(d, &self.r[r], &f.lane.r[r]);
        }
        // Every flop is in exactly one field (`PipeLayout::check`), so no slot is empty; an empty
        // one would read as 0 and the proof would fail rather than pass.
        let zero = d.constant(1, 0);
        let mut v = slots[0].clone().unwrap_or_else(|| zero.clone());
        for s in &slots[1..] {
            let b = s.clone().unwrap_or_else(|| zero.clone());
            v = d.concat(&b, &v);
        }
        v
    }
}

/// The output ports of the harness, in order, from the effective state.
pub fn outputs_of<V: Clone>(f: &Fields<V>) -> Vec<V> {
    vec![
        f.lane.moff.clone(),
        f.lane.c.clone(),
        f.lane.d.clone(),
        f.ir.clone(),
        f.done.clone(),
    ]
}

/// The P3 specification.
#[derive(Clone, Debug)]
pub struct LaneStepSpec {
    /// Where each state field sits in the harness's flop list.
    pub lay: PipeLayout,
    /// The number of flops of the harness.
    pub n: usize,
}

impl LaneStepSpec {
    /// The specification for a harness netlist with this layout.
    pub fn new(lay: PipeLayout, n: usize) -> LaneStepSpec {
        LaneStepSpec { lay, n }
    }
}

impl Spec for LaneStepSpec {
    fn eval<D: BvDomain>(&self, d: &mut D, io: &SpecIo<D::V>) -> SpecOut<D::V> {
        let rst = &io.inputs[port::RST];
        let zero_state = d.constant(self.n, 0);
        let q = d.mux(rst, &zero_state, &io.state);
        let cur = self.lay.read(d, &q);
        let inp = LaneInputs {
            byte: cur.ir.clone(),
            t: io.inputs[port::T].clone(),
            x: io.inputs[port::X].clone(),
            y: io.inputs[port::Y].clone(),
            f: io.inputs[port::F].clone(),
            lane: io.inputs[port::LANE_ID].clone(),
        };
        // An `Err` here is a shape bug in this file (a width), not a property of the chip: it
        // leaves the state unchanged, so the miter is then SAT and the run fails loudly.
        let lane_next =
            lane_step(d, &cur.lane, &cur.done, &inp).unwrap_or_else(|_| cur.lane.clone());
        let done_next =
            done_step(d, &cur.done, &inp.t, &cur.ir).unwrap_or_else(|_| cur.done.clone());
        let next_fields = Fields {
            done: done_next,
            ir: io.inputs[port::ROM].clone(),
            lane: lane_next,
        };
        let joined = self.lay.write(d, self.n, &next_fields);
        let next = d.mux(rst, &zero_state, &joined);
        SpecOut {
            outputs: outputs_of(&cur),
            next: Some(next),
        }
    }
}
