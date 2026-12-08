//! # ingot4-isa
//!
//! **One definition of what an Ingot-4 instruction does**, executable and bit-blastable.
//! This is the specification side of the whole-CPU refinement proof (VER18 sections 5.6 and
//! 12.4): for every state satisfying the invariant, and any ROM contents, one or two clocks
//! of the netlist equal one [`Isa::step`] under an abstraction function.
//!
//! ```text
//!                       +---------------------------------------+
//!   state  ------------>|                                       |----> next_state
//!   byte0  (ROM[pc])  ->|   Isa::step<D: BvDomain>              |----> consumed (0, 1 or 2)
//!   byte1  (ROM[pc+1])->|   written ONCE                        |
//!   test   (TEST pin) ->|                                       |
//!                       +---------------------------------------+
//!                          |                              |
//!                 D = Concrete                       D = Symbolic
//!             64 states per call,                AIG for the miter,
//!             lock-stepped against the           AND count reported
//!             two 4004 oracles
//! ```
//!
//! The contract is `code/specs/ISA-ingot4-step-model.md`; PF46 section numbers are cited
//! inline at each rule in [`step`]. The README has the diagrams and truth tables.
//!
//! ## Module map
//!
//! | module | what it holds |
//! |---|---|
//! | [`step`] | [`Isa`] and the one definition of the semantics |
//! | [`state`] | [`State`], generic over the value type; the 25 fields and their widths |
//! | [`opcodes`] | an independent opcode table (length, mnemonic) |
//! | [`concrete`] | scalar <-> bit-sliced conversion; run the model on many cases |
//! | [`symbolic`] | build the AIG of one step; report its size; simulate it |
//! | [`oracle`] | [`IsaOracle`], the model as a `cpu_lockstep::Oracle` and `GateMutable` |
//! | [`defect`] | [`Defect`], sixteen deliberately broken rules for the test of the test |
//!
//! ## Width
//!
//! `W` (the PC and stack-slot width) is a **runtime parameter** in `8..=12`: 8 is the Tiny
//! Tapeout profile, 12 the architectural one. `BvDomain` widths are runtime values anyway, so
//! a const generic would only force every caller to be generic.
//!
//! ## The gap, as a catalogue id
//!
//! The model is Rust, not a Warrant machine. VER18 section 12 already names the gap
//! **`gate.isa-model.rust-not-warrant`** (discharged when the Warrant machine of #21020 is
//! bound to the netlist digest) and the evidence this crate supplies,
//! **`gate.isa-model.matches-oracles`** (lock-step against `intel4004-simulator` and
//! `intel4004-gatelevel`, exhaustive per instruction footprint, sampled elsewhere). The
//! catalogue is not edited here; the owner signs ids.
//!
//! ## Honest status
//!
//! Agreement with the oracles is by **lock-step testing**, not proof. The oracles do not vote
//! on `TEST = 1`, undefined opcodes, `HLT` followed by more bytes, `PC` wrap at `W = 8` or
//! `sp = 3`; those rules are "as built" (taken from the netlist) and are checked against the
//! netlist, not against an independent oracle.

#![forbid(unsafe_code)]

/// The sealed capability witness generated from `required_capabilities.json`
/// (no capabilities: the library is pure). Needed by the effect certificate.
pub mod capabilities;
pub mod concrete;
pub mod defect;
pub mod error;
pub mod opcodes;
pub mod oracle;
pub mod state;
pub mod step;
pub mod symbolic;

pub use defect::Defect;
pub use error::IsaError;
pub use oracle::IsaOracle;
pub use state::{State, MAX_WIDTH, MIN_WIDTH};
pub use step::{Isa, Step};
