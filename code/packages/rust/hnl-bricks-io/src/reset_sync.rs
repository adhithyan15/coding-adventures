//! `reset-sync`: assert the reset at once, release it in step with the clock.
//!
//! A reset button does not know when the clock ticks.  Pressing it at any moment is harmless:
//! every flip-flop is forced into its reset state.  Letting go is the dangerous half: a release
//! next to a clock edge can reach some flip-flops before the edge and others after it, and the
//! machine starts torn in two.  So the release is passed through a short chain of flip-flops:
//!
//! ```text
//!   rst_in ─────┬─R──────────────┬─R──────────────┬─R
//!               ▼                ▼                ▼
//!      1 ──► [D DFF_R Q] ──► [D DFF_R Q] ──► [D DFF_R Q] ──► NOT ──► rst_out   (stages = 3)
//!   clk ───────────┴────────────────┴────────────────┘
//! ```
//!
//! While `rst_in` is high every flop is **cleared** (no clock needed), so `rst_out` is high.  When
//! it falls, a 1 walks down the chain, one flop per rising edge:
//!
//! ```text
//!   edge after release │ stage1 stage2 stage3   rst_out = NOT stage3
//!   ───────────────────┼─────────────────────────────────────────────
//!    (none yet)        │   0      0      0         1
//!    1                 │   1      0      0         1
//!    2                 │   1      1      0         1
//!    3                 │   1      1      1         0
//! ```
//!
//! The flops are the kit's usual `DFF_R` (reset to 0), so the chain remembers "released" and the
//! one inverter turns that into an active-high reset.
//!
//! The first flop may go metastable when the release lands on an edge; the later ones give it
//! time to settle.
//!
//! ## What is claimed, and what is assumed
//!
//! The gate semantics is two-valued with ideal flip-flops (`gate.sequential.ideal-dff`), and a
//! release that is not timed to the clock is treated as synchronous after the chain
//! (`gate.cdc.async-input-synchronised` (proposed)).  **Nothing here is a statement about
//! metastability.**  Nor about **recovery and removal times** of the reset pins: that they are met,
//! or that a miss does no harm, is `gate.reset.recovery-removal-met` (proposed).  What is checked is the structure (every flop is reset directly by `rst_in`; the release is only
//! seen through the registers) and the step and reset behaviour.
//!
//! ## Where it may sit
//!
//! `rst_out` comes out of a flip-flop, and the kit's cut model (VER18 3.5) lets only primary
//! inputs drive asynchronous pins.  So use this brick in a wrapper **around** the checked chip,
//! whose own reset is then a primary input.
//!
//! Ports.  Inputs, in order: `clk`, `rst_in` (active high).  Outputs: `rst_out` (active high).

use hnl_builder::{BuildError, NetlistBuilder, Sig};

/// The fewest stages: one would hand a single, possibly unsettled, sample straight to logic.
pub const RESET_SYNC_MIN_STAGES: usize = 2;

/// The most stages.
pub const RESET_SYNC_MAX_STAGES: usize = 8;

/// The parameters of one `reset-sync`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ResetSyncCfg {
    /// Flip-flops in the chain, [`RESET_SYNC_MIN_STAGES`] to [`RESET_SYNC_MAX_STAGES`].
    pub stages: usize,
}

impl ResetSyncCfg {
    /// Whether the number of stages is in range.
    pub fn is_valid(&self) -> bool {
        (RESET_SYNC_MIN_STAGES..=RESET_SYNC_MAX_STAGES).contains(&self.stages)
    }
}

fn module_name(cfg: &ResetSyncCfg) -> String {
    format!("reset_sync_s{}", cfg.stages)
}

/// Record a typed error on `b` when `cfg` is out of range.  Returns whether the builder may go on.
fn check(b: &mut NetlistBuilder, cfg: &ResetSyncCfg) -> bool {
    if cfg.is_valid() {
        true
    } else {
        b.fail(BuildError::BadParameter(format!(
            "reset_sync: stages must be {RESET_SYNC_MIN_STAGES} to {RESET_SYNC_MAX_STAGES}"
        )));
        false
    }
}

/// Build `reset-sync` inline into `b` and return `rst_out`.
///
/// ```text
///   rst_in │ next (s1, s2, ..)     rst_out
///   ───────┼─────────────────────────────────
///      1   │ (0, 0, ..) at once        1
///      0   │ (1, s1, ..)             NOT last stage
/// ```
pub fn reset_sync(
    b: &mut NetlistBuilder,
    cfg: &ResetSyncCfg,
    clk: Sig,
    rst_in: Sig,
) -> Option<Sig> {
    if !check(b, cfg) {
        return None;
    }
    let q = b.wires("s", cfg.stages);
    let mut d = b.konst(true);
    for &stage in &q {
        b.dff_r_into(d, clk, rst_in, stage);
        d = stage;
    }
    Some(b.not(d))
}

/// Define this brick's module for `cfg` under `name`.
fn define(b: &mut NetlistBuilder, name: &str, cfg: ResetSyncCfg) {
    b.define_module(name, move |m| {
        let clk = m.input_bit("clk");
        let rst_in = m.input_bit("rst_in");
        if let Some(q) = reset_sync(m, &cfg, clk, rst_in) {
            m.output_sig("rst_out", q);
        }
    });
}

/// Whether the module `name` of `b` is exactly the one [`define`] builds for `cfg`: the same
/// ports, nets and cells.  The reference is built afresh in an empty netlist.
fn is_this_brick(b: &NetlistBuilder, name: &str, cfg: ResetSyncCfg) -> bool {
    let mut reference = NetlistBuilder::new("reset_sync_reference");
    define(&mut reference, name, cfg);
    reference
        .finish()
        .is_ok_and(|nl| nl.modules.get(name) == b.module(name))
}

/// Defines the module for `cfg` (once) and returns its name.
///
/// A module already defined under that name is reused only if it is this brick's circuit.
/// Anything else records [`BuildError::ModuleExists`] on `b`: a reset that is silently some other
/// circuit is worse than no netlist.
pub fn reset_sync_module(b: &mut NetlistBuilder, cfg: &ResetSyncCfg) -> String {
    let name = module_name(cfg);
    if check(b, cfg) {
        if !b.has_module(&name) {
            define(b, &name, *cfg);
        } else if !is_this_brick(b, &name, *cfg) {
            b.fail(BuildError::ModuleExists(name.clone()));
        }
    }
    name
}

/// Instance form of [`reset_sync`].
pub fn reset_sync_inst(
    b: &mut NetlistBuilder,
    inst: &str,
    cfg: &ResetSyncCfg,
    clk: Sig,
    rst_in: Sig,
) -> Option<Sig> {
    let m = reset_sync_module(b, cfg);
    if !b.is_ok() {
        return None;
    }
    let (clk, rst_in) = (vec![clk], vec![rst_in]);
    let o = b.instance(inst, &m, &[("clk", &clk), ("rst_in", &rst_in)]);
    b.out_bus(&o, "rst_out").first().copied()
}
