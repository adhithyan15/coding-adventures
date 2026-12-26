//! # The reference models of `clock-enable-div`
//!
//! A baud-rate generator: one pulse, one clock wide, every `div` clocks.  A slower block uses the
//! pulse as its clock **enable** (it stays on the same clock).
//!
//! ```text
//!   clock :  0  1  2  3  4  5  6  7  8
//!   tick  :  0  0  1  0  0  1  0  0  1        (div = 3, from reset)
//!   count :  0  1  2  0  1  2  0  1  2
//! ```
//!
//! `div` is an input and may change at any clock: the pulse is given as soon as
//! `count + 1 >= div`, so lowering `div` below the count pulses at once and nothing is stuck.
//! `div = 0` means "never".  `div = 1` pulses every clock.
//!
//! ## Three views
//!
//! | name | form | style |
//! |---|---|---|
//! | [`DivModel`] | `Spec` over `BvDomain` | widened addition and unsigned compare |
//! | [`native`] | plain `u64` | `if` chain |
//! | [`DivOracle`] | an object remembering *when* the period began | timestamps, not a count |
//!
//! [`closed_tick`] is the closed form for a held `div`: no state at all.
//!
//! Ports, in order.  Inputs: `clk`, `rst`, `div`.  Outputs: `tick`.  State: the count.

use hw_proof::{BvDomain, NativeIo, NativeOut, Pred, Spec, SpecIo, SpecOut};

/// This model file and every other model file it imports, as `(name, text)`.
pub const FILES: &[(&str, &str)] = &[("clock_enable_div.rs", include_str!("clock_enable_div.rs"))];

/// The widest divisor.
pub const MAX_DIV_W: u64 = 16;

/// The parameters of a `clock-enable-div`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Params {
    /// Bits of the divisor and of the count.
    pub div_w: u64,
}

impl Params {
    /// Whether the parameters are in range, or why not.
    pub fn check(&self) -> Result<(), String> {
        if !(1..=MAX_DIV_W).contains(&self.div_w) {
            return Err(format!("div_w is 1 to {MAX_DIV_W}"));
        }
        Ok(())
    }

    fn assert_valid(&self) {
        assert!(
            self.check().is_ok(),
            "clock-enable-div: parameters out of range"
        );
    }

    /// State bits: the count.
    pub fn state_bits(&self) -> usize {
        self.assert_valid();
        self.div_w as usize
    }

    /// The `div_w` low bits set.  `div_w` is at most 16 once checked.
    fn max(&self) -> u64 {
        self.assert_valid();
        1u64.checked_shl(self.div_w as u32)
            .map_or(u64::MAX, |v| v - 1)
    }
}

/// How one wrong model differs from the right one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fault {
    /// The right model.
    None,
    /// The period is one clock too long.
    PeriodOneTooLong,
    /// The pulse is two clocks wide.
    PulseTwoWide,
    /// `div = 0` pulses every clock instead of never.
    ZeroTicks,
    /// The count is not sent back to 0 after a pulse.
    ReloadMissing,
    /// Reset leaves the count at 1.
    ResetNotZero,
}

/// The `BvDomain` model.
#[derive(Clone, Copy, Debug)]
pub struct DivModel {
    /// The parameters.
    pub p: Params,
    /// [`Fault::None`] for the real model.
    pub fault: Fault,
}

impl DivModel {
    /// The right model.
    pub fn new(p: Params) -> DivModel {
        DivModel::wrong(p, Fault::None)
    }

    /// A deliberately wrong model.
    pub fn wrong(p: Params, fault: Fault) -> DivModel {
        p.assert_valid();
        DivModel { p, fault }
    }
}

impl Spec for DivModel {
    fn eval<D: BvDomain>(&self, d: &mut D, io: &SpecIo<D::V>) -> SpecOut<D::V> {
        self.p.assert_valid();
        let w = self.p.div_w as usize;
        let rst = io.inputs[1].clone();
        let div = io.inputs[2].clone();
        let zero = d.constant(w, 0);
        let reset_value = d.constant(w, u128::from(self.fault == Fault::ResetNotZero));
        let count = d.mux(&rst, &reset_value, &io.state);

        // One bit wider, so that `count + 1` and `count + 2` never wrap.
        let pad = d.constant(1, 0);
        let wide_count = d.concat(&pad, &count);
        let wide_div = d.concat(&pad, &div);
        let one = d.constant(w + 1, 1);
        let inc = d.add(&wide_count, &one);
        // The long period wraps only once the count itself has reached `div`.
        let compared = match self.fault {
            Fault::PeriodOneTooLong => wide_count.clone(),
            _ => inc.clone(),
        };
        let short = d.ult(&compared, &wide_div);
        let wrap = d.not(&short);
        let is_zero = d.eq(&div, &zero);
        let nonzero = d.not(&is_zero);
        let mut tick = d.and(&wrap, &nonzero);
        match self.fault {
            Fault::PulseTwoWide => {
                // also high one clock before the wrap
                let inc2 = d.add(&inc, &one);
                let short2 = d.ult(&inc2, &wide_div);
                let near = d.not(&short2);
                tick = d.and(&near, &nonzero);
            }
            Fault::ZeroTicks => tick = wrap.clone(),
            _ => {}
        }
        let low = d.slice(&inc, w - 1, 0);
        let restarted = if self.fault == Fault::ReloadMissing {
            low
        } else {
            d.mux(&wrap, &zero, &low)
        };
        let next = d.mux(&rst, &reset_value, &restarted);
        SpecOut {
            outputs: vec![tick],
            next: Some(next),
        }
    }
}

/// `Rst(i) = rst`: input port 1.
#[derive(Clone, Copy, Debug)]
pub struct DivRst;

impl Pred for DivRst {
    fn eval<D: BvDomain>(&self, _d: &mut D, io: &SpecIo<D::V>) -> D::V {
        io.inputs[1].clone()
    }
}

/// The invariant `count != all ones`: the count only rises while `count + 1 < div`, and no
/// `div` is above all ones.  It is a predicate over state bits only and holds for **any**
/// sequence of `div` values.
#[derive(Clone, Copy, Debug)]
pub struct DivInRange {
    /// The parameters.
    pub p: Params,
}

impl Pred for DivInRange {
    fn eval<D: BvDomain>(&self, d: &mut D, io: &SpecIo<D::V>) -> D::V {
        let w = self.p.state_bits();
        let max = d.constant(w, u128::from(self.p.max()));
        let at_max = d.eq(&io.state, &max);
        d.not(&at_max)
    }
}

/// The plain-integer form (`inputs = [clk, rst, div]`, `state` = the count).
pub fn native(p: Params) -> impl Fn(&NativeIo) -> NativeOut {
    let max = p.max();
    move |io: &NativeIo| {
        let at = |i: usize| io.inputs.get(i).copied().unwrap_or(0);
        let rst = at(1) & 1 == 1;
        let div = at(2) & max;
        let count = if rst { 0 } else { io.state & max };
        let wrap = count + 1 >= div;
        NativeOut {
            outputs: vec![u64::from(wrap && div != 0)],
            next: if rst || wrap { 0 } else { count + 1 },
        }
    }
}

/// The behavioural oracle: it remembers the clock number at which the running period began.
#[derive(Clone, Copy, Debug)]
pub struct DivOracle {
    p: Params,
    now: u64,
    began: u64,
}

impl DivOracle {
    /// A freshly reset divider.  Refuses (panics) bad parameters.
    pub fn new(p: Params) -> DivOracle {
        p.assert_valid();
        DivOracle {
            p,
            now: 0,
            began: 0,
        }
    }

    /// The `tick` pin during the current clock.
    pub fn tick(&self, rst: bool, div: u64) -> bool {
        let div = div & self.p.max();
        let elapsed = if rst { 0 } else { self.now - self.began };
        div != 0 && elapsed + 1 >= div
    }

    /// The rising edge.
    pub fn clock(&mut self, rst: bool, div: u64) {
        let div = div & self.p.max();
        let pulse = self.tick(rst, div);
        self.now += 1;
        if rst || pulse || div == 0 {
            self.began = self.now;
        }
    }
}

/// Whether clock `t` (counting from reset) pulses when `div` is held: every `div`-th clock.
pub fn closed_tick(div: u64, t: u64) -> bool {
    div != 0 && t % div == div - 1
}

/// Part 2 of the ING05 2.10 pattern for one width: hold every `div` in turn and run the
/// plain-integer machine **alone** from reset for three periods, comparing each clock with
/// [`closed_tick`].  Returns the number of runs and of clocks, or the first disagreement.
/// Refuses (panics) bad parameters; the cost grows with `4^div_w`.
pub fn check_held_divisors(p: Params) -> Result<(u64, u64), String> {
    let spec = native(p);
    let (mut runs, mut clocks) = (0u64, 0u64);
    for div in 0..=p.max() {
        let mut state = 0;
        for t in 0..3 * div + 3 {
            let out = spec(&NativeIo {
                inputs: vec![0, 0, div],
                state,
            });
            if out.outputs != [u64::from(closed_tick(div, t))] {
                return Err(format!("{p:?} div={div} clock {t}"));
            }
            state = out.next;
            clocks += 1;
        }
        runs += 1;
    }
    Ok((runs, clocks))
}
