//! # `ingot8-isa`: the Ingot-8 ISA step model (slice I8-04a)
//!
//! One definition of what each of the **193 defined first bytes** of the 8008-compatible
//! Ingot-8 does to the architectural state, written as the model's **own `match`** (not by
//! reading the isa-table, and not by calling either oracle), and compared with both oracles,
//! `intel8008-simulator` and `intel8008-gatelevel`, in `tests/oracles.rs`.
//!
//! ```text
//!   state  +  ext (bytes the bus returned)   ->   step   ->   state'  +  fx (what the bus must do)
//! ```
//!
//! | Module | Content |
//! |---|---|
//! | [`state`] | [`state::State`]: 7 registers, 4 flags, the 8-word push-down stack (word 0 = PC), depth, `halted`, `fault` |
//! | [`opcodes`] | the 256-row isa-table, wrapped from the committed `isa-table.tsv` (never hand-copied) |
//! | [`mod@step`] | [`step::decode`] and [`step::step`]: the model's own `match`; the 63 undefined bytes fault |
//! | [`concrete`] | an environment (memory, ports) that runs the model, and a many-cases-per-call form |
//!
//! The contract is `code/specs/ISA-ingot8-step-model.md`; the chip is `code/specs/ING07-ingot-8.md`.
//!
//! ## What is checked, and at what rung
//!
//! The evidence words are those of VER18: `tested < bounded < exhaustive < checked`.
//! Equality with both oracles on all 193 defined bytes over randomised reachable states is
//! **tested**: it is a differential test over a large sample of states, not an enumeration of
//! all of them. The unit tests compare the model's decoder with the isa-table on all 256 bytes
//! (class, mnemonic, length, `M` access, bus cycles): that is **exhaustive over the 256 first
//! bytes**. Nothing here is claimed at `checked`: the symbolic form and the miter against the
//! netlist are later slices (I8-04b, I8-20).
//!
//! ## Where the model and the oracles differ, on purpose
//!
//! Recorded in `tests/oracles.rs`, each with its ING07 finding id:
//!
//! * the 63 undefined bytes: oracles return `UnknownOpcode`, the model faults (halts, `fault = 1`);
//! * F13: an instruction that crosses `0x3FFF`: the oracles refuse, the model wraps;
//! * the halted stutter and the cycle counts: no oracle models clocks.
//!
//! [`step::step`] is a pure function of its arguments; [`concrete::Machine`] is a plain mutable
//! value (memory and latches around the model). Neither does I/O, and there is no `unsafe`.

#![forbid(unsafe_code)]

/// The sealed capability witness generated from `required_capabilities.json` (no
/// capabilities: the library is pure). The effect certificate needs it.
pub mod capabilities;
pub mod concrete;
pub mod opcodes;
pub mod state;
pub mod step;

pub use concrete::{step_lanes, Case, Machine, MachineError, LANES};
pub use opcodes::{Class, OpInfo};
pub use state::{Flags, State, StateError};
pub use step::{decode, step, AluOp, Ext, Fx, Op, RotOp, Step};
