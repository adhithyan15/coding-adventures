//! # The mask semantics M1 to M4, stated rule by rule (obligation P4)
//!
//! P3 ([`crate::pipe_spec`]) says the harness equals `lane_step`. This file says **the same
//! thing again, in the shape of GPU00 section 2.4** and of the P4 row of section 7.2, and it is
//! checked against the same netlist, so a netlist that satisfies both is correct whichever of
//! the two readings of the section one trusts:
//!
//! ```text
//!   t0       = (t == 0)                     slot 0 re-arms the mask
//!   done_eff = done AND NOT t0              END freezes the lanes until slot 0
//!   go       = NOT done_eff
//!   m        = NOT moff                     the stored mask is inverted
//!   m_eff    = t0 OR m                      every group starts all-active
//!   live     = go AND m_eff
//!
//!   M1  a predicated op with m_eff = 0 leaves r0..r3 and c unchanged
//!   M2  with m_eff = 1 the result equals the UNPREDICATED scalar result U
//!   M3  the mask update table:  MNOT: m' = NOT m_eff   MSET: m' = 1
//!                               CMPEQ / CMPLT: m' = m_eff AND cond     other: m' = m_eff
//!   M4  END sets done; done freezes every lane write; slot 0 clears done
//!
//!   r', c'   = live ? U : (r, c)                       (M1, M2, and the freeze of M4)
//!   moff'    = go ? NOT m' : moff                       (M3)
//!   done'    = done_eff OR (byte == END)                (M4)
//!   d'       = (t == 15) ? c' : d                       the display copy loads whatever done says
//! ```
//!
//! `U` is the unpredicated result of section 2.3: `lane_step` run with the mask forced on
//! (`moff = 0`) and the freeze forced off (`done = 0`), so that `U` is by construction what the
//! instruction would write if nothing blocked it. Only that datapath result comes from the ISA
//! crate. The predication, the freeze, the mask table, `done` and the display copy are written
//! here directly from the section, in a different shape than `lane_step` (which folds them into
//! one `live` and one `mux` chain), and the compare is re-derived from the byte
//! (`cond = byte[4] ? a < b : a == b` on the registers the byte names).
//!
//! The ports and state are those of the harness; see [`crate::pipe_spec`].

use crate::blocks::PipeLayout;
use crate::pipe_spec::{outputs_of, port, Fields};
use hw_proof::{BvDomain, Spec, SpecIo, SpecOut};
use ingotg1_isa::state::{LaneInputs, LaneState};
use ingotg1_isa::step::lane_step;

/// The P4 specification.
#[derive(Clone, Debug)]
pub struct MaskSpec {
    /// Where each state field sits in the harness's flop list.
    pub lay: PipeLayout,
    /// The number of flops of the harness.
    pub n: usize,
}

impl MaskSpec {
    /// The specification for a harness netlist with this layout.
    pub fn new(lay: PipeLayout, n: usize) -> MaskSpec {
        MaskSpec { lay, n }
    }
}

/// `byte == value` as one bit.
fn is_byte<D: BvDomain>(d: &mut D, byte: &D::V, value: u128) -> D::V {
    let v = d.constant(8, value);
    d.eq(byte, &v)
}

/// Register `sel` (2 bits) of the four, by a plain two-level select.
fn pick<D: BvDomain>(d: &mut D, regs: &[D::V; 4], sel: &D::V) -> D::V {
    let s0 = d.bit(sel, 0);
    let s1 = d.bit(sel, 1);
    let lo = d.mux(&s0, &regs[1], &regs[0]);
    let hi = d.mux(&s0, &regs[3], &regs[2]);
    d.mux(&s1, &hi, &lo)
}

impl Spec for MaskSpec {
    fn eval<D: BvDomain>(&self, d: &mut D, io: &SpecIo<D::V>) -> SpecOut<D::V> {
        let rst = &io.inputs[port::RST];
        let zero_state = d.constant(self.n, 0);
        let q = d.mux(rst, &zero_state, &io.state);
        let cur = self.lay.read(d, &q);
        let (t, rom) = (&io.inputs[port::T], &io.inputs[port::ROM]);
        let byte = &cur.ir;

        // ---- the shared view
        let zero4 = d.constant(4, 0);
        let t0 = d.eq(t, &zero4);
        let not_t0 = d.not(&t0);
        let done_eff = d.and(&cur.done, &not_t0);
        let go = d.not(&done_eff);
        let m = d.not(&cur.lane.moff);
        let m_eff = d.or(&t0, &m);
        let live = d.and(&go, &m_eff);

        // ---- U: what the instruction writes when nothing blocks it (mask on, not frozen)
        let zero1 = d.constant(1, 0);
        let unblocked = LaneState {
            moff: zero1.clone(),
            ..cur.lane.clone()
        };
        let inp = LaneInputs {
            byte: byte.clone(),
            t: t.clone(),
            x: io.inputs[port::X].clone(),
            y: io.inputs[port::Y].clone(),
            f: io.inputs[port::F].clone(),
            lane: io.inputs[port::LANE_ID].clone(),
        };
        let u = lane_step(d, &unblocked, &zero1, &inp).unwrap_or_else(|_| cur.lane.clone());

        // ---- M1, M2 and the freeze: registers and c change only when live
        let r_next: [D::V; 4] = std::array::from_fn(|i| d.mux(&live, &u.r[i], &cur.lane.r[i]));
        let c_next = d.mux(&live, &u.c, &cur.lane.c);

        // ---- M3: the mask table, from the byte alone
        let is_mset = is_byte(d, byte, 0xE4);
        let is_mnot = is_byte(d, byte, 0xE5);
        let cmp_mask = d.constant(8, 0xE0);
        let cmp_want = d.constant(8, 0x60);
        let masked = d.and(byte, &cmp_mask);
        let is_cmp = d.eq(&masked, &cmp_want); // bytes 0x60..=0x7F
        let rd = d.slice(byte, 3, 2);
        let rs = d.slice(byte, 1, 0);
        let a = pick(d, &cur.lane.r, &rd);
        let b = pick(d, &cur.lane.r, &rs);
        let is_eq = d.eq(&a, &b);
        let is_lt = d.ult(&a, &b);
        let kind_lt = d.bit(byte, 4);
        let cond = d.mux(&kind_lt, &is_lt, &is_eq);
        let narrowed = d.and(&m_eff, &cond);
        let one1 = d.constant(1, 1);
        let not_m_eff = d.not(&m_eff);
        let mut m_new = m_eff.clone();
        m_new = d.mux(&is_cmp, &narrowed, &m_new);
        m_new = d.mux(&is_mset, &one1, &m_new);
        m_new = d.mux(&is_mnot, &not_m_eff, &m_new);
        let not_m_new = d.not(&m_new);
        let moff_next = d.mux(&go, &not_m_new, &cur.lane.moff);

        // ---- M4: done, and the display copy
        let is_end = is_byte(d, byte, 0xFF);
        let done_next = d.or(&done_eff, &is_end);
        let fifteen = d.constant(4, 15);
        let t15 = d.eq(t, &fifteen);
        let d_next = d.mux(&t15, &c_next, &cur.lane.d);

        let next_fields = Fields {
            done: done_next,
            ir: rom.clone(),
            lane: LaneState {
                r: r_next,
                moff: moff_next,
                c: c_next,
                d: d_next,
            },
        };
        let joined = self.lay.write(d, self.n, &next_fields);
        let next = d.mux(rst, &zero_state, &joined);
        SpecOut {
            outputs: outputs_of(&cur),
            next: Some(next),
        }
    }
}
