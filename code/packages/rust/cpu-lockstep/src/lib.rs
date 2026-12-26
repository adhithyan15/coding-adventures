//! # cpu-lockstep
//!
//! A *lock-step* harness runs several independent implementations of the same
//! CPU on the same program bytes, one instruction at a time, and stops at the
//! first instruction after which they disagree.  This is PF46 section 10.1:
//!
//! ```text
//!                  program bytes
//!        +-----------+-----------+-----------+
//!        v           v           v           v
//!    oracle 1     oracle 2     oracle 3    (any N >= 2)
//!        |           |           |
//!        +-- one normalised TraceRow per retired instruction --+
//!                              |
//!                           compare
//! ```
//!
//! Each oracle is anything that implements [`Oracle`]: the behavioural
//! `intel4004-simulator`, the gate-level `intel4004-gatelevel`, and (later,
//! issue #20797) a netlist adapter for the Ingot-4 chip.  This crate knows
//! nothing about any of them: the core talks only to the trait.
//!
//! ## Module map
//!
//! | module | what it holds |
//! |---|---|
//! | [`state`] | [`ArchState`], [`TraceRow`] and the PF46 trace normaliser [`normalise`] |
//! | [`ext`] | [`ExtState`]: RAM, status, ports, `DCL` bank and `SRC` latch, with per-field voting |
//! | [`oracle`] | the [`Oracle`] trait, [`Retired`], [`OracleError`] |
//! | [`runner`] | [`run_lockstep`], [`Verdict`], [`Divergence`], the 5-entry ring buffer |
//! | [`mutation`] | [`GateMutable`] and [`mutation_sweep`], the hook the netlist adapter implements |
//! | `adapters` | `SimulatorOracle` and `GateLevelOracle` (cargo features) |
//!
//! ## What an agreement does and does not say
//!
//! Extended state is compared only where two oracles vote on it, and a run in
//! which nothing was compared still agrees.  **A lock-step agreement says nothing
//! about an extended field unless [`Run::require_ext_compared`] passed for it.**
//!
//! ## Why the adapters are behind cargo features
//!
//! The harness core is a kit crate: pure, dependency-free, publishable on its
//! own.  The two adapters pull in the whole 4004 simulator stack (the gate-level
//! one drags in `logic-gates` and `arithmetic`).  Putting them behind the
//! `simulator` and `gatelevel` features keeps `default-features = false` builds
//! tiny, and means the future netlist adapter (which lives in the chip crate,
//! not here) never pays for oracles it does not use.  Features are additive:
//! `gatelevel` implies `simulator` because the gate-level crate re-exports the
//! simulator's error type.
//!
//! A third, non-default feature, `fault-injection`, exposes
//! `SimulatorOracle::simulator_mut` so that sabotage controls can corrupt a
//! machine between steps.  Only this crate's tests enable it.
//!
//! ## Bounds (hostile-input rule, VER00 section 7.4.1)
//!
//! Every operation that takes caller-chosen sizes is bounded and returns a
//! typed error past the bound: [`MAX_PROGRAM_BYTES`], [`MAX_STEP_BOUND`],
//! [`MAX_ORACLES`], and the divergence history depth [`HISTORY_DEPTH`].  There
//! is no unbounded loop anywhere in this crate.

#![forbid(unsafe_code)]

/// The sealed capability witness generated from `required_capabilities.json`
/// (no capabilities: the library is pure).  Needed by the effect certificate.
pub mod capabilities;
pub mod ext;
pub mod mutation;
pub mod oracle;
pub mod runner;
pub mod state;

#[cfg(feature = "simulator")]
pub mod adapters;

pub use ext::{ExtFieldSet, ExtState, SrcLatch, EXT_FIELD_COUNT, EXT_FIELD_NAMES};
pub use mutation::{mutation_sweep, GateMutable, MutationOutcome, MAX_MUTANTS, MAX_SWEEP_STEPS};
pub use oracle::{Oracle, OracleError, Retired};
pub use runner::{
    run_lockstep, Divergence, FieldDiff, LockstepError, OracleHistory, Run, Termination, Verdict,
    HISTORY_DEPTH, MAX_ORACLES, MAX_PROGRAM_BYTES, MAX_STEP_BOUND,
};
pub use state::{normalise, ArchState, TraceRow, FIELD_COUNT, REGISTER_COUNT, STACK_DEPTH};
