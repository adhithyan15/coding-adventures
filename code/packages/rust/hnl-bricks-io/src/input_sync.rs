//! `input-sync`: the two-flop synchroniser every asynchronous pin goes through.
//!
//! A pin is driven by the outside world, which does not know when our clock ticks.  If it
//! changes right at the edge, a flip-flop that samples it can go **metastable**: stuck between 0
//! and 1 for a while.  The standard cure is to sample twice: the first flop may wobble, and it has
//! a whole clock to settle before the second one looks.
//!
//! ```text
//!   pin_in[w] ──► D Q ──► D Q ──► q[w]
//!                  ▲       ▲
//!   clk ───────────┴───────┘     (rst clears both, so a fresh chip reads 0)
//! ```
//!
//! ## Timing: the input is seen two clocks late
//!
//! ```text
//!   clk     _|‾|_|‾|_|‾|_|‾|_
//!   pin_in  ___|‾‾‾‾‾‾‾‾‾‾‾‾‾
//!   flop 1  _______|‾‾‾‾‾‾‾‾‾
//!   q       ___________|‾‾‾‾‾
//! ```
//!
//! ## What is claimed, and what is assumed (ING05 4.1, M11)
//!
//! Our gate semantics is **two-valued with ideal flip-flops** (assumption
//! `gate.sequential.ideal-dff`), and the pin is *treated as already synchronous after the two
//! stages* (assumption `gate.cdc.async-input-synchronised`).  Nothing here says anything about
//! how long a real flop stays metastable.  What is claimed is the **structure**: two flops per
//! bit and no combinational path from the pin to any logic or output (checked on the netlist by
//! the proofs program), plus the step and reset behaviour.
//!
//! `rst` is an as-built addition to the `clk pin_in -> q` interface of ING05 4.1: every
//! sequential claim of the kit needs a reset row, and a synchroniser whose flops start at an
//! arbitrary value would make the first two reads of a chip undefined.
//!
//! Ports.  Inputs, in order: `clk`, `rst`, `pin_in[w]`.  Outputs: `q[w]`.

use crate::{check_width_in_range, PORT_MAX_WIDTH};
use hnl_builder::{BuildError, Bus, NetlistBuilder, Sig};

/// The parameters of one `input-sync`.  Two stages is not a parameter: it is the brick.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct InputSyncCfg {
    /// Pins synchronised, 1 to [`PORT_MAX_WIDTH`].
    pub width: usize,
}

impl InputSyncCfg {
    /// Whether the width is in range.
    pub fn is_valid(&self) -> bool {
        (1..=PORT_MAX_WIDTH).contains(&self.width)
    }
}

fn module_name(cfg: &InputSyncCfg) -> String {
    format!("input_sync_w{}", cfg.width)
}

/// Build `input-sync` inline into `b` and return `q`, the value of `pin_in` two clocks ago.
///
/// ```text
///   rst │ next (s1, s2)        q
///   ────┼───────────────────────
///    1  │ (0, 0) at once       0
///    0  │ (pin_in, s1)         s2
/// ```
pub fn input_sync(
    b: &mut NetlistBuilder,
    cfg: &InputSyncCfg,
    pin_in: &Bus,
    clk: Sig,
    rst: Sig,
) -> Option<Bus> {
    if !check_width_in_range(b, "input_sync", cfg.width) {
        return None;
    }
    if pin_in.len() != cfg.width {
        b.fail(BuildError::BadParameter(format!(
            "input_sync: pin_in is {} bits, the port is {}",
            pin_in.len(),
            cfg.width
        )));
        return None;
    }
    let s1 = b.wires("s1", cfg.width);
    b.dff_r_bus_into(pin_in, clk, rst, &s1);
    let s2 = b.wires("s2", cfg.width);
    b.dff_r_bus_into(&s1, clk, rst, &s2);
    Some(s2)
}

/// Defines the module for `cfg` (once) and returns its name.
pub fn input_sync_module(b: &mut NetlistBuilder, cfg: &InputSyncCfg) -> String {
    let name = module_name(cfg);
    b.define_once(&name, |b| {
        if check_width_in_range(b, "input_sync", cfg.width) {
            let cfg = *cfg;
            b.define_module(&name, move |m| {
                let clk = m.input_bit("clk");
                let rst = m.input_bit("rst");
                let pin = m.input("pin_in", cfg.width);
                if let Some(q) = input_sync(m, &cfg, &pin, clk, rst) {
                    m.output_bus("q", &q);
                }
            });
        }
    });
    name
}

/// Instance form of [`input_sync`].
pub fn input_sync_inst(
    b: &mut NetlistBuilder,
    inst: &str,
    cfg: &InputSyncCfg,
    pin_in: &Bus,
    clk: Sig,
    rst: Sig,
) -> Option<Bus> {
    let m = input_sync_module(b, cfg);
    if !b.is_ok() {
        return None;
    }
    let (clk, rst) = (vec![clk], vec![rst]);
    let o = b.instance(
        inst,
        &m,
        &[("clk", &clk), ("rst", &rst), ("pin_in", pin_in)],
    );
    Some(b.out_bus(&o, "q"))
}
