//! # ingot4-oracles
//!
//! The Ingot-4 netlist as a [`cpu_lockstep::Oracle`], so the three CPU models
//! (behavioural simulator, gate-level model, HNL netlist) can run in lock step.
//!
//! ```text
//!   intel4004-simulator ----\
//!   intel4004-gatelevel -----+--> cpu-lockstep::run_lockstep --> Verdict
//!   NetlistOracle (W=8/12) --/            |
//!        |                                 +--> first divergence + last 5 rows
//!        +-- GateMutable: one-cell faults, swept by cpu_lockstep::mutation_sweep
//! ```
//!
//! | module | what it holds |
//! |---|---|
//! | [`netlist_oracle`] | [`NetlistOracle`]: the adapter, the boundary rule, the stack renumbering, [`Undefined`] |
//! | [`mutants`] | the single-cell [`Fault`](mutants::Fault) plan and how a fault edits a cell |
//! | [`opcodes`] | the 21-opcode table (mnemonic and length), independent of the simulators |
//!
//! ## Why it lives in its own crate
//!
//! `cpu-lockstep` is the harness and must stay dependency-free: if it knew
//! `hardware-vm` every consumer of a 4004-only run would build an HNL simulator.
//! `ingot4-netlist` is the chip; making it depend on a test harness would invert
//! the layering.  This crate is the one place that depends on both, and
//! `ingot4-golden` (the program that runs the corpus) depends on it.
//!
//! ## Never panics
//!
//! Every function returns a typed error for bad input (an out-of-range width, a
//! too-long program, a mutation index past the plan); no loop is unbounded.

#![forbid(unsafe_code)]

/// The sealed capability witness generated from `required_capabilities.json`
/// (no capabilities: the library is pure).  Needed by the effect certificate.
pub mod capabilities;
pub mod mutants;
pub mod netlist_oracle;
pub mod opcodes;
pub mod stimulus;

pub use mutants::{Fault, Mutation};
pub use netlist_oracle::{NetlistOracle, Undefined, MAX_UNDEFINED};
