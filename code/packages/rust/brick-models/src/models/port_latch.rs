//! # The reference models of `port-latch`
//!
//! An output port is a memory with one question: "what was written last?".  Reset answers 0.
//!
//! ```text
//!   rst │ we │ next q      shown on q (and rd) during this clock
//!   ────┼────┼──────────────────────────────────────────────────
//!    1  │ x  │ 0           0   (the reset is asynchronous)
//!    0  │ 0  │ q           q
//!    0  │ 1  │ d           q   (d appears after the edge)
//! ```
//!
//! ## Three views, three styles
//!
//! | name | form | style | used for |
//! |---|---|---|---|
//! | [`LatchModel`] | `Spec` over `BvDomain` | AND/OR gating with a replicated enable | the SAT miter and replay |
//! | [`native`] | plain `u64` | `if` chain | enumeration |
//! | [`LatchCell`] | a named object with a clock method | object with memory | the port-file oracle, replayed against the 4004 simulator |
//!
//! The netlist is a `MUX2` in front of a `DFF_R`; none of these mentions a mux of that shape.
//!
//! Ports, in order.  Inputs: `clk` (reads 0), `rst`, `we`, `d[w]`.  Outputs: `q[w]`, then `rd[w]`
//! when `readback`.  State: the `w` latch flops.
//!
//! [`Fault`] names the three deliberately wrong models (ING05 4.1 sabotage): the write enable
//! inverted, the reset forgotten, and the read port returning the input instead of the latch.

use hw_proof::{BvDomain, NativeIo, NativeOut, Pred, Spec, SpecIo, SpecOut};

/// This model file and every other model file it imports, as `(name, text)`.
pub const FILES: &[(&str, &str)] = &[("port_latch.rs", include_str!("port_latch.rs"))];

/// The widest port.
pub const MAX_WIDTH: u64 = 16;

/// The parameters of a `port-latch`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Params {
    /// Bits of the port.
    pub width: u64,
    /// Whether there is a read port `rd`.
    pub readback: bool,
}

impl Params {
    /// Whether the parameters are in range, or why not.
    pub fn check(&self) -> Result<(), String> {
        if !(1..=MAX_WIDTH).contains(&self.width) {
            return Err(format!("width is 1 to {MAX_WIDTH}"));
        }
        Ok(())
    }

    /// State bits: the latch.
    pub fn state_bits(&self) -> usize {
        self.width as usize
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
    /// The latch writes when `we` is 0 and holds when it is 1.
    WriteEnableInverted,
    /// `rst` is ignored.
    ResetMissing,
    /// The read port shows the input `d` instead of the latched value.
    ReadbackReturnsInput,
}

/// The `BvDomain` model.
#[derive(Clone, Copy, Debug)]
pub struct LatchModel {
    /// The parameters.
    pub p: Params,
    /// [`Fault::None`] for the real model.
    pub fault: Fault,
}

impl LatchModel {
    /// The right model.
    pub fn new(p: Params) -> LatchModel {
        LatchModel::wrong(p, Fault::None)
    }

    /// A deliberately wrong model.
    pub fn wrong(p: Params, fault: Fault) -> LatchModel {
        assert!(p.check().is_ok(), "LatchModel: parameters out of range");
        LatchModel { p, fault }
    }
}

impl Spec for LatchModel {
    fn eval<D: BvDomain>(&self, d: &mut D, io: &SpecIo<D::V>) -> SpecOut<D::V> {
        let w = self.p.width as usize;
        let zero = d.constant(w, 0);
        let ones = d.constant(w, u128::from(self.p.mask()));
        let rst = &io.inputs[1];
        let mut we = io.inputs[2].clone();
        if self.fault == Fault::WriteEnableInverted {
            we = d.not(&we);
        }
        let data = &io.inputs[3];
        // The enable, copied onto every bit: `take` selects the new data, `keep` the old.
        let take = d.mux(&we, &ones, &zero);
        let keep = d.not(&take);
        let new_bits = d.and(data, &take);
        let old_bits = d.and(&io.state, &keep);
        let written = d.or(&new_bits, &old_bits);
        let cleared = self.fault != Fault::ResetMissing;
        let (shown, next) = if cleared {
            let alive = d.mux(rst, &zero, &ones);
            (d.and(&io.state, &alive), d.and(&written, &alive))
        } else {
            (io.state.clone(), written)
        };
        let mut outputs = vec![shown.clone()];
        if self.p.readback {
            outputs.push(if self.fault == Fault::ReadbackReturnsInput {
                data.clone()
            } else {
                shown
            });
        }
        SpecOut {
            outputs,
            next: Some(next),
        }
    }
}

/// `Rst(i) = rst`: input port 1.
#[derive(Clone, Copy, Debug)]
pub struct LatchRst;

impl Pred for LatchRst {
    fn eval<D: BvDomain>(&self, _d: &mut D, io: &SpecIo<D::V>) -> D::V {
        io.inputs[1].clone()
    }
}

/// The plain-integer form (`inputs = [clk, rst, we, d]`, `state = q`).
pub fn native(p: Params) -> impl Fn(&NativeIo) -> NativeOut {
    assert!(p.check().is_ok(), "native: parameters out of range");
    let mask = p.mask();
    move |io: &NativeIo| {
        let at = |i: usize| io.inputs.get(i).copied().unwrap_or(0);
        let (rst, we, d) = (at(1) & 1, at(2) & 1, at(3) & mask);
        let q = io.state & mask;
        let (shown, next) = if rst == 1 {
            (0, 0)
        } else if we == 1 {
            (q, d)
        } else {
            (q, q)
        };
        let mut outputs = vec![shown];
        if p.readback {
            outputs.push(shown);
        }
        NativeOut { outputs, next }
    }
}

/// The port-file oracle: one latch as an object that remembers, the way a board's port register
/// is described in words.  It is not a function of the netlist's state vector.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct LatchCell {
    value: u64,
}

impl LatchCell {
    /// A freshly reset latch.
    pub fn new() -> LatchCell {
        LatchCell::default()
    }

    /// What the pins show during a clock with this `rst`.
    pub fn pins(&self, rst: bool) -> u64 {
        if rst {
            0
        } else {
            self.value
        }
    }

    /// The rising edge.  Refuses (panics) a `width` outside 1 to [`MAX_WIDTH`].
    pub fn clock(&mut self, rst: bool, we: bool, d: u64, width: u64) {
        assert!(
            (1..=MAX_WIDTH).contains(&width),
            "LatchCell::clock: width out of range"
        );
        if rst {
            self.value = 0;
        } else if we {
            self.value = d % (1u64 << width);
        }
    }
}
