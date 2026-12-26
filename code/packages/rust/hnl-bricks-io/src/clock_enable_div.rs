//! `clock-enable-div`: one pulse, one clock wide, every `div` clocks (a baud-rate generator).
//!
//! A slower block does not get a slower clock.  It keeps the one clock and uses this pulse as an
//! **enable**: "do your step only when `tick` is 1".
//!
//! ```text
//!              ┌────────────────────────────────────┐
//!              ▼                                    │
//!   [ count, DFF_R ] ──► +1 ──► inc ──► inc < div ? ┴─ yes: inc    no: 0
//!                                            │
//!                                            └──► tick = NOT (inc < div) AND (div != 0)
//! ```
//!
//! ## `div = 3`, from reset
//!
//! ```text
//!   clock :  0  1  2  3  4  5  6  7  8
//!   count :  0  1  2  0  1  2  0  1  2
//!   tick  :  0  0  1  0  0  1  0  0  1
//! ```
//!
//! | `div` | behaviour |
//! |-------|-----------|
//! | 0     | never pulses (the count stays 0) |
//! | 1     | pulses every clock, also while `rst` is high |
//! | n     | one clock in every n; the first is clock n - 1 after reset |
//!
//! `div` may change at any clock.  The test is `count + 1 < div`, not equality, so lowering `div`
//! below the running count pulses at once: no state is stuck.  The count never reaches all ones,
//! because it only rises while `count + 1 < div` and no `div` is larger than all ones.
//!
//! Ports.  Inputs, in order: `clk`, `rst`, `div[div_w]`.  Outputs: `tick`.

use crate::refuse_foreign_modules;
use hnl_bricks_comb::incrementer;
use hnl_builder::{BuildError, Bus, NetlistBuilder, Sig};

/// The widest divisor.
pub const CLOCK_DIV_MAX_W: usize = 16;

/// The parameters of one `clock-enable-div`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ClockEnableDivCfg {
    /// Bits of the divisor, 1 to [`CLOCK_DIV_MAX_W`].
    pub div_w: usize,
}

impl ClockEnableDivCfg {
    /// Whether the width is in range.
    pub fn is_valid(&self) -> bool {
        (1..=CLOCK_DIV_MAX_W).contains(&self.div_w)
    }
}

fn module_name(cfg: &ClockEnableDivCfg) -> String {
    format!("clock_enable_div_w{}", cfg.div_w)
}

/// Record a typed error on `b` when `cfg` is out of range.  Returns whether the builder may go on.
fn check(b: &mut NetlistBuilder, cfg: &ClockEnableDivCfg) -> bool {
    if cfg.is_valid() {
        true
    } else {
        b.fail(BuildError::BadParameter(format!(
            "clock_enable_div: div_w must be 1 to {CLOCK_DIV_MAX_W}"
        )));
        false
    }
}

/// Unsigned `a < d` for equal widths, as a chain from the low bit up.
///
/// ```text
///   less(i) = (NOT a_i AND d_i)  OR  (a_i == d_i AND less(i-1))      less(-1) = 0
/// ```
///
/// The higher bit decides unless the two bits are equal.  A subtractor would give the same answer
/// and also a difference that nobody reads.
fn less_than(b: &mut NetlistBuilder, a: &Bus, d: &Bus) -> Sig {
    let mut less: Option<Sig> = None;
    for (&ai, &di) in a.iter().zip(d) {
        let na = b.not(ai);
        let below = b.and(na, di);
        less = Some(match less {
            None => below,
            Some(rest) => {
                let same = b.xnor(ai, di);
                let lower = b.and(same, rest);
                b.or(below, lower)
            }
        });
    }
    match less {
        Some(s) => s,
        None => b.konst(false),
    }
}

/// Build `clock-enable-div` inline into `b` and return `tick`.  `None`, with the reason recorded
/// on `b`, if the width is out of range or `div` is not `div_w` bits.
pub fn clock_enable_div(
    b: &mut NetlistBuilder,
    cfg: &ClockEnableDivCfg,
    div: &Bus,
    clk: Sig,
    rst: Sig,
) -> Option<Sig> {
    if !check(b, cfg) {
        return None;
    }
    if div.len() != cfg.div_w {
        b.fail(BuildError::BadParameter(format!(
            "clock_enable_div: div is {} bits, the divider is {}",
            div.len(),
            cfg.div_w
        )));
        return None;
    }
    // A flat netlist ranks flip-flops by name, so the bit number is zero-padded: `count_10` would
    // otherwise sort before `count_2` and state bit k would not be bit k of the count.
    let count: Bus = (0..cfg.div_w)
        .map(|i| b.wire(&format!("count{i:02}")))
        .collect();
    let one = b.konst(true);
    let (inc, carry) = incrementer(b, &count, one);
    let below = less_than(b, &inc, div);
    let no_carry = b.not(carry);
    let short = b.and(no_carry, below);
    let wrap = b.not(short);
    let nonzero = b.or_n(div);
    let tick = b.and(wrap, nonzero);
    let zero = b.konst_bus(0, cfg.div_w);
    let next = b.mux_bus(&inc, &zero, wrap);
    b.dff_r_bus_into(&next, clk, rst, &count);
    Some(tick)
}

/// Define this brick's module for `cfg`.
fn define(b: &mut NetlistBuilder, cfg: ClockEnableDivCfg) {
    b.define_module(&module_name(&cfg), move |m| {
        let clk = m.input_bit("clk");
        let rst = m.input_bit("rst");
        let div = m.input("div", cfg.div_w);
        if let Some(tick) = clock_enable_div(m, &cfg, &div, clk, rst) {
            m.output_sig("tick", tick);
        }
    });
}

/// Defines the module for `cfg` (once) and returns its name.  A module already under that name is
/// reused only if it is this brick's circuit; anything else records [`BuildError::ModuleExists`].
pub fn clock_enable_div_module(b: &mut NetlistBuilder, cfg: &ClockEnableDivCfg) -> String {
    let name = module_name(cfg);
    if check(b, cfg) {
        if !b.has_module(&name) {
            define(b, *cfg);
        } else {
            refuse_foreign_modules(b, |r| define(r, *cfg));
        }
    }
    name
}

/// Instance form of [`clock_enable_div`].
pub fn clock_enable_div_inst(
    b: &mut NetlistBuilder,
    inst: &str,
    cfg: &ClockEnableDivCfg,
    div: &Bus,
    clk: Sig,
    rst: Sig,
) -> Option<Sig> {
    let m = clock_enable_div_module(b, cfg);
    if !b.is_ok() {
        return None;
    }
    let (clk, rst) = (vec![clk], vec![rst]);
    let o = b.instance(inst, &m, &[("clk", &clk), ("rst", &rst), ("div", div)]);
    b.out_bus(&o, "tick").first().copied()
}
