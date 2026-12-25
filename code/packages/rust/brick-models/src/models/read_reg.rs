//! # The reference models of `read-reg`
//!
//! The register of a synchronous read remembers the address (or the word) it was shown at the
//! last enabled edge.
//!
//! ```text
//!   rst │ en │ next q      shown on q during this clock
//!   ────┼────┼───────────────────────────────────────────
//!    1  │ x  │ 0           0   (the reset is asynchronous)
//!    0  │ 0  │ q           q
//!    0  │ 1  │ d           q   (d appears after the edge)
//! ```
//!
//! ## Three views, three styles
//!
//! | name | form | style | used for |
//! |---|---|---|---|
//! | [`ReadRegModel`] | `Spec` over `BvDomain` | exclusive-or toggling: `q ^ ((q ^ d) & en)` | the SAT miter and replay |
//! | [`native`] | plain `u64` | a `match` on the two controls | enumeration |
//! | [`ReadRegCell`] | a named object with a clock method | "the last word I was told to take" | co-simulation |
//!
//! Ports, in order.  Inputs: `clk` (reads 0), `rst`, `en`, `d[w]`.  Output: `q[w]`.  State: the
//! `w` flops.
//!
//! [`Fault`] names the wrong models.  ING05's "captures one clock late" needs one more flip-flop
//! than the netlist has, so it cannot be a model over the same state; it is a netlist mutant in
//! `brick-proofs/tests/test_rom.rs`, caught by co-simulation with [`ReadRegCell`].

use hw_proof::{BvDomain, NativeIo, NativeOut, Pred, Spec, SpecIo, SpecOut};

/// This model file and every other model file it imports, as `(name, text)`.
pub const FILES: &[(&str, &str)] = &[("read_reg.rs", include_str!("read_reg.rs"))];

/// The widest register.
pub const MAX_WIDTH: u64 = 16;

/// The parameters of a `read-reg`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Params {
    /// Bits of the register.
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

    /// State bits.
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
    /// Captures on every edge, whatever `en` says.
    EnableIgnored,
    /// `rst` is ignored.
    ResetMissing,
    /// `q` shows `d` while enabled: an asynchronous path where a registered one was promised.
    ReadThrough,
}

/// The `BvDomain` model.
#[derive(Clone, Copy, Debug)]
pub struct ReadRegModel {
    /// The parameters.
    pub p: Params,
    /// [`Fault::None`] for the real model.
    pub fault: Fault,
}

impl ReadRegModel {
    /// The right model.
    pub fn new(p: Params) -> ReadRegModel {
        ReadRegModel::wrong(p, Fault::None)
    }

    /// A deliberately wrong model.
    pub fn wrong(p: Params, fault: Fault) -> ReadRegModel {
        assert!(p.check().is_ok(), "ReadRegModel: parameters out of range");
        ReadRegModel { p, fault }
    }
}

impl Spec for ReadRegModel {
    fn eval<D: BvDomain>(&self, d: &mut D, io: &SpecIo<D::V>) -> SpecOut<D::V> {
        let w = self.p.width as usize;
        let zero = d.constant(w, 0);
        let ones = d.constant(w, u128::from(self.p.mask()));
        let rst = &io.inputs[1];
        let en = if self.fault == Fault::EnableIgnored {
            d.constant(1, 1)
        } else {
            io.inputs[2].clone()
        };
        let data = &io.inputs[3];
        // Toggle exactly the bits where the new word differs, when enabled.
        let take = d.mux(&en, &ones, &zero);
        let differs = d.xor(&io.state, data);
        let toggles = d.and(&differs, &take);
        let written = d.xor(&io.state, &toggles);
        let now = if self.fault == Fault::ReadThrough {
            d.mux(&en, data, &io.state)
        } else {
            io.state.clone()
        };
        let (shown, next) = if self.fault == Fault::ResetMissing {
            (now, written)
        } else {
            let alive = d.mux(rst, &zero, &ones);
            (d.and(&now, &alive), d.and(&written, &alive))
        };
        SpecOut {
            outputs: vec![shown],
            next: Some(next),
        }
    }
}

/// `Rst(i) = rst`: input port 1.
#[derive(Clone, Copy, Debug)]
pub struct ReadRegRst;

impl Pred for ReadRegRst {
    fn eval<D: BvDomain>(&self, _d: &mut D, io: &SpecIo<D::V>) -> D::V {
        io.inputs[1].clone()
    }
}

/// The plain-integer form (`inputs = [clk, rst, en, d]`, `state = q`).
pub fn native(p: Params) -> impl Fn(&NativeIo) -> NativeOut {
    assert!(p.check().is_ok(), "native: parameters out of range");
    let mask = p.mask();
    move |io: &NativeIo| {
        let at = |i: usize| io.inputs.get(i).copied().unwrap_or(0);
        let q = io.state & mask;
        let (shown, next) = match (at(1) & 1, at(2) & 1) {
            (1, _) => (0, 0),
            (_, 1) => (q, at(3) & mask),
            _ => (q, q),
        };
        NativeOut {
            outputs: vec![shown],
            next,
        }
    }
}

/// The co-simulation oracle: a register described in words, as an object that remembers.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ReadRegCell {
    held: u64,
}

impl ReadRegCell {
    /// A freshly reset register.
    pub fn new() -> ReadRegCell {
        ReadRegCell::default()
    }

    /// What `q` shows during a clock with this `rst`.
    pub fn output(&self, rst: bool) -> u64 {
        if rst {
            0
        } else {
            self.held
        }
    }

    /// The rising edge.  Refuses (panics) a `width` outside 1 to [`MAX_WIDTH`].
    pub fn clock(&mut self, rst: bool, en: bool, d: u64, width: u64) {
        assert!(
            (1..=MAX_WIDTH).contains(&width),
            "ReadRegCell::clock: width out of range"
        );
        if rst {
            self.held = 0;
        } else if en {
            self.held = d % (1u64 << width);
        }
    }
}
