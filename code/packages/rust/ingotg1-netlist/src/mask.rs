//! # `ig1_mask`: the chip-local mask unit (slice G1-02)
//!
//! Ingot-G1 has no branches. Every lane runs the same instruction stream and a one-bit **mask**
//! decides whether a lane's write happens (spec section 2.4). This block is that decision, as
//! gates. It is deliberately tiny, and it is the part of the design that is new to the kit.
//!
//! ## The rule (spec 2.4, and `ingotg1-isa::step::lane_step`)
//!
//! ```text
//!   done_eff = done AND (t != 0)          END freezes the lanes until slot 0 comes round
//!   go       = NOT done_eff
//!   m_eff    = (t == 0) ? 1 : m           every group starts all-active; m = NOT moff
//!   live     = m_eff AND go
//!
//!   wr_en    = we  AND live               register write: predicated
//!   out_en   = out AND live               OUT (colour write): predicated
//!
//!   m_new    = MNOT ? NOT m_eff           else
//!              MSET ? 1                   else
//!              CMP  ? m_eff AND cond      else  m_eff
//!   moff'    = go ? NOT m_new : moff      a frozen lane keeps its mask
//!   done'    = done_eff OR end            slot 0 clears done, but an END *at* slot 0 sets it again
//! ```
//!
//! `start` is the one-bit strobe `t == 0` (the lead glue makes it, spec section 3.3); the ISA
//! model takes the 4-bit `t`, and the tests feed `t = 0` for `start = 1` and a non-zero `t`
//! otherwise. The mask is **stored inverted** (`moff`) so that the all-zero reset value means
//! "every lane active".
//!
//! ## The gates, and why each is there
//!
//! ```text
//!   shared (one copy per chip)                         per lane (one copy per lane)
//!   nstart   = NOT start                               m_eff    = NAND(nstart, moff)   = start OR NOT moff
//!   done_eff = AND(done, nstart)                       live     = AND(m_eff, go)
//!   go       = NOT done_eff                            wr_en    = AND(we,  live)
//!   done'    = OR(done_eff, end)                       out_en   = AND(out, live)
//!                                                      narrowed = AND(m_eff, cond)     CMP is AND, not replace
//!                                                      t1       = MUX(m_eff, narrowed, cmp)
//!                                                      t2n      = NOR(t1, mset)        = NOT(t1 OR mset)
//!                                                      moff_new = MUX(t2n, m_eff, mnot)  MNOT: moff' = m_eff
//!                                                      moff'    = MUX(moff, moff_new, go)
//! ```
//!
//! * `m_eff = NAND(nstart, moff)`: `NOT(NOT start AND moff) = start OR NOT moff`, the forcing
//!   at slot 0 and the un-inversion of the stored mask in one cell.
//! * `t2n` is `NOT m_new` for every case but `MNOT`: working in the *inverted* polarity
//!   (`NOR` instead of `OR`) saves the cell that would invert the result for storage.
//! * `MNOT` is the complement of `m_eff`, so `moff' = NOT(NOT m_eff) = m_eff`: the mux just
//!   selects `m_eff`. It must read **`m_eff`**, not the raw `m`: at slot 0 a lane that was
//!   masked off in the last group is forced back on, and `MNOT` at slot 0 must turn it off.
//! * The `go` mux on the mask is belt and braces: when `done_eff = 1` we are not at slot 0, so
//!   `m_eff = m` and `moff_new` equals `moff` anyway *if* the class lines are already gated by
//!   `go`, as the decoder's are. It is kept so that this block is correct on its own for
//!   every input combination, which is what the exhaustive check enumerates.
//!
//! ## Sabotage hooks
//!
//! [`MaskFault`] builds the same block with one deliberate mistake. The tests run the
//! exhaustive check on each and require it to fail; they are what shows the check has teeth.

use hnl_builder::{NetlistBuilder, Sig};

/// The ten one-bit inputs of [`mask`], in port order (the exhaustive check enumerates all
/// `2^10 = 1024` combinations of them).
pub const MASK_INPUTS: [&str; 10] = [
    "moff", "done", "start", "end", "we", "out", "cmp", "cond", "mset", "mnot",
];

/// One deliberate mistake, for the sabotage controls.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MaskFault {
    /// `CMP` replaces the mask (`m <- cond`) instead of ANDing into it (`m <- m_eff AND cond`).
    ReplaceNotAnd,
    /// `MNOT` complements the raw stored `m` instead of `m_eff` (wrong at slot 0).
    MnotReadsRawM,
    /// `done` is never cleared: `done_eff = done`, so one `END` freezes the chip forever.
    DoneNeverCleared,
    /// An `END` *at* slot 0 does not set `done` again (`done' = done_eff OR (end AND NOT start)`).
    SlotZeroEndIgnored,
    /// No forcing at slot 0: `m_eff = NOT moff` always.
    ForcingMissing,
    /// A predicated write ignores the mask: `live = go` (a masked-off lane still writes).
    WriteIgnoresMask,
    /// The mask update ignores the freeze: `moff' = moff_new` with no `go` mux. Observable
    /// only on the standalone unit: once the decoder gates the class lines with `go`, the
    /// `go` mux on the mask is redundant (see the module documentation), so a composition
    /// check cannot see this fault.
    MaskIgnoresFreeze,
    /// A predicated write ignores the freeze: `live = m_eff` (no `go`), so a frozen lane
    /// still writes registers and `c`. Unlike [`MaskFault::MaskIgnoresFreeze`] this one stays
    /// observable when the class lines are decoder-gated only if the decoder's gating is
    /// also broken; it is the rejectable control for the write-enable half of the freeze.
    WriteIgnoresFreeze,
}

impl MaskFault {
    /// Every fault, in a fixed order.
    pub const ALL: [MaskFault; 8] = [
        MaskFault::ReplaceNotAnd,
        MaskFault::MnotReadsRawM,
        MaskFault::DoneNeverCleared,
        MaskFault::SlotZeroEndIgnored,
        MaskFault::ForcingMissing,
        MaskFault::WriteIgnoresMask,
        MaskFault::MaskIgnoresFreeze,
        MaskFault::WriteIgnoresFreeze,
    ];
}

/// The shared half of the unit: the freeze, derived from `done` and `start`.
#[derive(Clone, Copy, Debug)]
pub struct DoneGate {
    /// `NOT start`.
    pub nstart: Sig,
    /// `done AND NOT start`: the freeze as the instruction sees it.
    pub done_eff: Sig,
    /// `NOT done_eff`: 1 when the clock may change state.
    pub go: Sig,
}

/// `done_eff` and `go` from the `done` flop and the slot-0 strobe. Three cells.
///
/// ```text
///   done start | done_eff go
///    0    x    |    0      1      running
///    1    0    |    1      0      frozen by an earlier END
///    1    1    |    0      1      slot 0 forgets the END: the instruction at slot 0 runs
/// ```
pub fn done_gate(
    b: &mut NetlistBuilder,
    done: Sig,
    start: Sig,
    fault: Option<MaskFault>,
) -> DoneGate {
    let nstart = b.not(start);
    let done_eff = if fault == Some(MaskFault::DoneNeverCleared) {
        b.buf(done)
    } else {
        b.and(done, nstart)
    };
    let go = b.not(done_eff);
    DoneGate {
        nstart,
        done_eff,
        go,
    }
}

/// The next value of `done`: `done_eff OR end`. One cell.
///
/// ```text
///   done_eff end | done'
///      0      0  |  0     keep running
///      0      1  |  1     END freezes the chip from the next clock
///      1      x  |  1     stays frozen until slot 0 clears it
/// ```
pub fn done_next(b: &mut NetlistBuilder, g: &DoneGate, end: Sig, fault: Option<MaskFault>) -> Sig {
    if fault == Some(MaskFault::SlotZeroEndIgnored) {
        let e = b.and(end, g.nstart);
        b.or(g.done_eff, e)
    } else {
        b.or(g.done_eff, end)
    }
}

/// The per-lane inputs of the mask unit (the class lines come from the decoder).
#[derive(Clone, Copy, Debug)]
pub struct MaskInputs {
    /// The lane's stored inverted mask (`1` = masked off).
    pub moff: Sig,
    /// A register-writing instruction is executing (predicated).
    pub we: Sig,
    /// `OUT` is executing (predicated).
    pub out: Sig,
    /// `CMPEQ` or `CMPLT` is executing.
    pub cmp: Sig,
    /// The compare result of the lane (`a == b` or `a < b`, already selected).
    pub cond: Sig,
    /// `MSET` is executing.
    pub mset: Sig,
    /// `MNOT` is executing.
    pub mnot: Sig,
}

/// The per-lane outputs.
#[derive(Clone, Copy, Debug)]
pub struct LaneMask {
    /// The next value of `moff`.
    pub moff_next: Sig,
    /// Write enable for a register write.
    pub wr_en: Sig,
    /// Write enable for the colour register `c` (`OUT`).
    pub out_en: Sig,
}

/// One lane's mask logic. Nine cells.
///
/// The class lines are mutually exclusive when they come from the decoder. For any other
/// combination the priority is `MNOT` over `MSET` over `CMP`, which is the order of the
/// model's `mux` chain (`ingotg1-isa::step`).
pub fn lane_mask(
    b: &mut NetlistBuilder,
    g: &DoneGate,
    i: &MaskInputs,
    fault: Option<MaskFault>,
) -> LaneMask {
    // m_eff = start OR NOT moff.
    let m_eff = if fault == Some(MaskFault::ForcingMissing) {
        b.not(i.moff)
    } else {
        b.nand(g.nstart, i.moff)
    };
    let live = if fault == Some(MaskFault::WriteIgnoresMask) {
        g.go
    } else if fault == Some(MaskFault::WriteIgnoresFreeze) {
        m_eff
    } else {
        b.and(m_eff, g.go)
    };
    let wr_en = b.and(i.we, live);
    let out_en = b.and(i.out, live);

    // The compare narrows the mask (AND); the sabotaged version replaces it.
    let narrowed = if fault == Some(MaskFault::ReplaceNotAnd) {
        i.cond
    } else {
        b.and(m_eff, i.cond)
    };
    let t1 = b.mux(m_eff, narrowed, i.cmp);
    let t2n = b.nor(t1, i.mset);
    // MNOT: moff' = m_eff (the complement of the complement). Raw-m sabotage: moff' = m.
    let mnot_value = if fault == Some(MaskFault::MnotReadsRawM) {
        b.not(i.moff)
    } else {
        m_eff
    };
    let moff_new = b.mux(t2n, mnot_value, i.mnot);
    let moff_next = if fault == Some(MaskFault::MaskIgnoresFreeze) {
        b.buf(moff_new)
    } else {
        b.mux(i.moff, moff_new, g.go)
    };
    LaneMask {
        moff_next,
        wr_en,
        out_en,
    }
}

/// The inputs of the whole unit ([`mask`]): one lane's lines plus the shared `done`, `start`
/// and `end`.
#[derive(Clone, Copy, Debug)]
pub struct MaskUnitInputs {
    /// The `done` flop.
    pub done: Sig,
    /// The slot-0 strobe `t == 0`.
    pub start: Sig,
    /// `END` is executing.
    pub end: Sig,
    /// The lane's lines.
    pub lane: MaskInputs,
}

/// The outputs of the whole unit.
#[derive(Clone, Copy, Debug)]
pub struct MaskOut {
    /// The lane's outputs.
    pub lane: LaneMask,
    /// `done AND NOT start`.
    pub done_eff: Sig,
    /// `NOT done_eff`.
    pub go: Sig,
    /// The next value of `done`.
    pub done_next: Sig,
}

/// The whole unit for one lane: the shared half ([`done_gate`], [`done_next`]) plus
/// [`lane_mask`]. Thirteen cells. A chip uses one shared half and four `lane_mask` copies.
pub fn mask(b: &mut NetlistBuilder, i: &MaskUnitInputs, fault: Option<MaskFault>) -> MaskOut {
    let g = done_gate(b, i.done, i.start, fault);
    let dn = done_next(b, &g, i.end, fault);
    let lane = lane_mask(b, &g, &i.lane, fault);
    MaskOut {
        lane,
        done_eff: g.done_eff,
        go: g.go,
        done_next: dn,
    }
}

/// The output ports of the `ig1_mask` module, in order.
pub const MASK_OUTPUTS: [&str; 6] = [
    "moff_next",
    "wr_en",
    "out_en",
    "done_eff",
    "go",
    "done_next",
];

/// Defines module `ig1_mask` (inputs [`MASK_INPUTS`], outputs [`MASK_OUTPUTS`]) and returns
/// its name.
pub fn mask_module(b: &mut NetlistBuilder) -> String {
    let name = "ig1_mask".to_string();
    b.define_once(&name, |b| {
        b.define_module(&name, |m| {
            let s: [Sig; 10] = std::array::from_fn(|k| m.input_bit(MASK_INPUTS[k]));
            let o = mask(m, &mask_inputs_from(&s), None);
            for (port, sig) in MASK_OUTPUTS.iter().zip(mask_outputs_to_vec(&o)) {
                m.output_sig(port, sig);
            }
        });
    });
    name
}

/// Build a [`MaskUnitInputs`] from signals in [`MASK_INPUTS`] order.
pub fn mask_inputs_from(s: &[Sig; 10]) -> MaskUnitInputs {
    let at = |k: usize| s[k];
    MaskUnitInputs {
        done: at(1),
        start: at(2),
        end: at(3),
        lane: MaskInputs {
            moff: at(0),
            we: at(4),
            out: at(5),
            cmp: at(6),
            cond: at(7),
            mset: at(8),
            mnot: at(9),
        },
    }
}

/// The outputs in [`MASK_OUTPUTS`] order.
pub fn mask_outputs_to_vec(o: &MaskOut) -> [Sig; 6] {
    [
        o.lane.moff_next,
        o.lane.wr_en,
        o.lane.out_en,
        o.done_eff,
        o.go,
        o.done_next,
    ]
}
