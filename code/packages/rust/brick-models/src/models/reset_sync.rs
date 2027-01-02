//! # The reference models of `reset-sync`
//!
//! A reset may be pressed at any moment, but it must be **let go** in step with the clock,
//! otherwise some flip-flops of a chip leave reset one edge earlier than others.  A reset
//! synchroniser does both halves: assert at once, release after `stages` clock edges.
//!
//! ```text
//!   clock     :  0    1    2    3    4    5
//!   rst_in    :  1    0    0    0    0    0
//!   rst_out   :  1    1    1    1    0    0        (stages = 3)
//! ```
//!
//! ## Three views
//!
//! | name | form | style |
//! |---|---|---|
//! | [`ResetModel`] | `Spec` over `BvDomain` | a shift register that fills with ones |
//! | [`native`] | plain `u64` | the chain as one integer, shifted left |
//! | [`released`] | closed form over a recorded history | no state at all |
//!
//! The last one is the **third oracle** of ING05 2.7: no historical simulator models a reset
//! synchroniser, so a second behavioural method stands beside the machine.
//!
//! Ports, in order.  Inputs: `clk`, `rst_in`.  Outputs: `rst_out`.  State: stage `k` in bit `k`
//! (the order the flops are made).  A stage holds 1 once the release has reached it, and
//! `rst_out` is the last stage inverted.
//!
//! ## What a clock-step model can and cannot say
//!
//! The model works in whole clocks.  "Assert at once" means: in the very clock `rst_in` is high,
//! `rst_out` is high.  A pulse between two edges, and what a real flop does when the release
//! arrives next to an edge (**metastability**), are not in it.  The latter is assumed away by
//! `gate.sequential.ideal-dff` and `gate.cdc.async-input-synchronised` (proposed), never claimed.
//! The model has no notion of **recovery and removal times** either:
//! `gate.reset.recovery-removal-met` (proposed).

use hw_proof::{BvDomain, NativeIo, NativeOut, Pred, Spec, SpecIo, SpecOut};

/// This model file and every other model file it imports, as `(name, text)`.
pub const FILES: &[(&str, &str)] = &[("reset_sync.rs", include_str!("reset_sync.rs"))];

/// The fewest stages: one would hand a single, possibly unsettled, sample straight to logic.
pub const MIN_STAGES: u64 = 2;

/// The most stages.
pub const MAX_STAGES: u64 = 8;

/// The parameters of a `reset-sync`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Params {
    /// Flip-flops in the chain.
    pub stages: u64,
}

impl Params {
    /// Whether the parameters are in range, or why not.
    pub fn check(&self) -> Result<(), String> {
        if !(MIN_STAGES..=MAX_STAGES).contains(&self.stages) {
            return Err(format!("stages is {MIN_STAGES} to {MAX_STAGES}"));
        }
        Ok(())
    }

    /// State bits: one per stage.
    pub fn state_bits(&self) -> usize {
        self.stages as usize
    }

    /// Every stage released.  **Refuses** (panics, in release too) parameters that fail
    /// [`Params::check`]: a shift by 64 or more would wrap and give a wrong mask.
    fn mask(&self) -> u64 {
        assert!(
            self.check().is_ok(),
            "Params::mask: parameters out of range"
        );
        (1u64 << self.stages) - 1
    }
}

/// How one wrong model differs from the right one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fault {
    /// The right model.
    None,
    /// The release is not registered: `rst_out` is `rst_in`.
    ReleaseAsync,
    /// One stage missing: the output is taken one flop early.
    StageShort,
    /// `rst_in` is read active low.
    PolarityInverted,
    /// The assert waits for a clock edge: the output shows only the flops.
    AssertSync,
    /// `rst_in` is ignored.
    ResetMissing,
}

/// The `BvDomain` model.
#[derive(Clone, Copy, Debug)]
pub struct ResetModel {
    /// The parameters.
    pub p: Params,
    /// [`Fault::None`] for the real model.
    pub fault: Fault,
}

impl ResetModel {
    /// The right model.
    pub fn new(p: Params) -> ResetModel {
        ResetModel::wrong(p, Fault::None)
    }

    /// A deliberately wrong model.
    pub fn wrong(p: Params, fault: Fault) -> ResetModel {
        assert!(p.check().is_ok(), "ResetModel: parameters out of range");
        ResetModel { p, fault }
    }
}

impl Spec for ResetModel {
    fn eval<D: BvDomain>(&self, d: &mut D, io: &SpecIo<D::V>) -> SpecOut<D::V> {
        assert!(
            self.p.check().is_ok(),
            "ResetModel: parameters out of range"
        );
        let n = self.p.state_bits();
        // `asserted` is the reset as this (possibly wrong) model reads it.
        let asserted = match self.fault {
            Fault::PolarityInverted => d.not(&io.inputs[1]),
            Fault::ResetMissing => d.constant(1, 0),
            _ => io.inputs[1].clone(),
        };
        let empty = d.constant(n, 0);
        // An asserted reset clears every stage during the clock it is high.
        let now = d.mux(&asserted, &empty, &io.state);
        // At the edge the chain moves one place and a 1 enters stage one ...
        let one = d.constant(1, 1);
        let long = d.concat(&now, &one);
        let shifted = d.slice(&long, n - 1, 0);
        // ... unless the reset is still holding every stage clear.
        let next = d.mux(&asserted, &empty, &shifted);
        let released = match self.fault {
            Fault::StageShort => d.slice(&now, n - 2, n - 2),
            Fault::AssertSync => d.slice(&io.state, n - 1, n - 1),
            _ => d.slice(&now, n - 1, n - 1),
        };
        let q = match self.fault {
            Fault::ReleaseAsync => io.inputs[1].clone(),
            _ => d.not(&released),
        };
        SpecOut {
            outputs: vec![q],
            next: Some(next),
        }
    }
}

/// `Rst(i) = rst_in`: input port 1.
#[derive(Clone, Copy, Debug)]
pub struct ResetRst;

impl Pred for ResetRst {
    fn eval<D: BvDomain>(&self, _d: &mut D, io: &SpecIo<D::V>) -> D::V {
        io.inputs[1].clone()
    }
}

/// The plain-integer form (`inputs = [clk, rst_in]`, `state` = one bit per stage).
pub fn native(p: Params) -> impl Fn(&NativeIo) -> NativeOut {
    let mask = p.mask();
    move |io: &NativeIo| {
        let rst = io.inputs.get(1).copied().unwrap_or(0) & 1;
        let (now, next) = if rst == 1 {
            (0, 0)
        } else {
            let s = io.state & mask;
            (s, (s * 2 + 1) & mask)
        };
        NativeOut {
            outputs: vec![1 - (now >> (p.stages - 1))],
            next,
        }
    }
}

/// The closed form: whether `rst_out` is high during clock `t`, given `rst_in` in every clock
/// from 0 on, for flops that started at 0.  It is high when `rst_in` was high now or in one of
/// the `stages` clocks before, and during the first `stages` clocks of all (nothing has walked
/// down the chain yet).  `None` if `t` is not in the history.  Refuses (panics)
/// parameters out of range.
pub fn released(history: &[bool], p: Params, t: usize) -> Option<bool> {
    assert!(p.check().is_ok(), "released: parameters out of range");
    if t >= history.len() {
        return None;
    }
    let from = t.saturating_sub(p.stages as usize);
    Some(t < p.stages as usize || history[from..=t].contains(&true))
}
