//! # The reference models of `input-sync`
//!
//! A synchroniser is a delay line of length two: what the pin was two clocks ago.  A reset
//! anywhere in the last two clocks, or now, gives 0.
//!
//! ```text
//!   t        :  0    1    2    3    4
//!   pin_in   :  A    B    C    D    E
//!   q        :  0    0    A    B    C       (rst only in clock 0, say)
//! ```
//!
//! ## Three views
//!
//! | name | form | style |
//! |---|---|---|
//! | [`SyncModel`] | `Spec` over `BvDomain` | a shift register: `next = (state : pin) truncated` |
//! | [`native`] | plain `u64` | the two stages as two integers |
//! | [`delayed`] | closed form over a recorded history | no state at all |
//!
//! The last one is the **third oracle** of ING05 2.7: no historical simulator models a
//! synchroniser, so a second behavioural method (here: index arithmetic over the input
//! history) stands beside the machine.
//!
//! Ports, in order.  Inputs: `clk`, `rst`, `pin_in[w]`.  Outputs: `q[w]`.  State: stage one in
//! the low `w` bits, stage two in the high `w` bits (the order the flops are made).
//!
//! What this does **not** say (M11): nothing about metastability.  The semantics is two-valued
//! with ideal flip-flops (`gate.sequential.ideal-dff`), and the pin is treated as synchronous
//! after two stages (`gate.cdc.async-input-synchronised`).

use hw_proof::{BvDomain, NativeIo, NativeOut, Pred, Spec, SpecIo, SpecOut};

/// This model file and every other model file it imports, as `(name, text)`.
pub const FILES: &[(&str, &str)] = &[("input_sync.rs", include_str!("input_sync.rs"))];

/// The widest port.
pub const MAX_WIDTH: u64 = 16;

/// The parameters of an `input-sync`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Params {
    /// Pins.
    pub width: u64,
}

impl Params {
    /// Whether the parameters are in range, or why not.
    pub fn check(&self) -> Result<(), String> {
        if !(1..=MAX_WIDTH).contains(&self.width) {
            return Err(format!("width is 1 to {MAX_WIDTH}"));
        }
        Ok(())
    }

    /// State bits: two flops per pin.
    pub fn state_bits(&self) -> usize {
        2 * self.width as usize
    }

    /// The `width` low bits set.  **Refuses** (panics, in release too) parameters that fail
    /// [`Params::check`]: a shift by 64 or more would wrap and give a wrong mask.
    fn mask(&self) -> u64 {
        assert!(
            self.check().is_ok(),
            "Params::mask: parameters out of range"
        );
        (1u64 << self.width) - 1
    }
}

/// How one wrong model differs from the right one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fault {
    /// The right model.
    None,
    /// `rst` is ignored.
    ResetMissing,
    /// Only one stage: the pin is seen one clock late.
    OneStage,
    /// The pin is wired straight to the output, with no flop at all.
    PinDirect,
}

/// The `BvDomain` model.
#[derive(Clone, Copy, Debug)]
pub struct SyncModel {
    /// The parameters.
    pub p: Params,
    /// [`Fault::None`] for the real model.
    pub fault: Fault,
}

impl SyncModel {
    /// The right model.
    pub fn new(p: Params) -> SyncModel {
        SyncModel::wrong(p, Fault::None)
    }

    /// A deliberately wrong model.
    pub fn wrong(p: Params, fault: Fault) -> SyncModel {
        assert!(p.check().is_ok(), "SyncModel: parameters out of range");
        SyncModel { p, fault }
    }
}

impl Spec for SyncModel {
    fn eval<D: BvDomain>(&self, d: &mut D, io: &SpecIo<D::V>) -> SpecOut<D::V> {
        let w = self.p.width as usize;
        let rst = &io.inputs[1];
        let pin = &io.inputs[2];
        let zero_line = d.constant(2 * w, 0);
        let state = if self.fault == Fault::ResetMissing {
            io.state.clone()
        } else {
            d.mux(rst, &zero_line, &io.state)
        };
        // The delay line shifts by one port width: the pin goes in at the bottom.
        let long = d.concat(&state, pin);
        let shifted = d.slice(&long, 2 * w - 1, 0);
        let next = if self.fault == Fault::ResetMissing {
            shifted
        } else {
            d.mux(rst, &zero_line, &shifted)
        };
        let q = match self.fault {
            Fault::OneStage => d.slice(&state, w - 1, 0),
            Fault::PinDirect => {
                let zero = d.constant(w, 0);
                d.mux(rst, &zero, pin)
            }
            _ => d.slice(&state, 2 * w - 1, w),
        };
        SpecOut {
            outputs: vec![q],
            next: Some(next),
        }
    }
}

/// `Rst(i) = rst`: input port 1.
#[derive(Clone, Copy, Debug)]
pub struct SyncRst;

impl Pred for SyncRst {
    fn eval<D: BvDomain>(&self, _d: &mut D, io: &SpecIo<D::V>) -> D::V {
        io.inputs[1].clone()
    }
}

/// The plain-integer form (`inputs = [clk, rst, pin_in]`, `state = stage1 | stage2 << w`).
pub fn native(p: Params) -> impl Fn(&NativeIo) -> NativeOut {
    assert!(p.check().is_ok(), "native: parameters out of range");
    let mask = p.mask();
    let w = p.width;
    move |io: &NativeIo| {
        let at = |i: usize| io.inputs.get(i).copied().unwrap_or(0);
        let (rst, pin) = (at(1) & 1, at(2) & mask);
        let stage1 = io.state & mask;
        let stage2 = (io.state >> w) & mask;
        let (q, next) = if rst == 1 {
            (0, 0)
        } else {
            (stage2, pin | (stage1 << w))
        };
        NativeOut {
            outputs: vec![q],
            next,
        }
    }
}

/// The closed form: what `q` shows during clock `t`, given every `(rst, pin_in)` from clock 0 on,
/// for a machine whose flops started at 0.  `history` holds one pair per clock, up to and
/// including `t`.  `None` if `t` is not in the history.
pub fn delayed(history: &[(bool, u64)], t: usize) -> Option<u64> {
    if t >= history.len() {
        return None;
    }
    let quiet = history[t.saturating_sub(2)..=t].iter().all(|(r, _)| !r);
    Some(if t >= 2 && quiet { history[t - 2].1 } else { 0 })
}
