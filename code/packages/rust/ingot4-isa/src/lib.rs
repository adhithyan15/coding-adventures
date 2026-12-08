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
//! ## An example: one `ADD`, then the same step as a circuit
//!
//! ```
//! use ingot4_isa::concrete::{step_scalar, Case};
//! use ingot4_isa::symbolic::{bit_blast, DEFAULT_MAX_ANDS};
//! use ingot4_isa::Isa;
//! use cpu_lockstep::ArchState;
//!
//! let isa = Isa::new(12)?; // the architectural 12-bit PC
//! let mut before = ArchState::default();
//! before.acc = 9;
//! before.regs[3] = 8;
//! before.carry = true;
//! // ADD R3 (0x83): 9 + 8 + carry 1 = 18 = 1 0010, so acc = 2 and the carry is set.
//! let case = Case { state: before, byte0: 0x83, byte1: 0, test: false };
//! let (after, consumed) = step_scalar(&isa, &case, None)?;
//! assert_eq!((after.acc, after.carry, after.pc, consumed), (2, true, 1, 1));
//!
//! // The very same function, built as an AIG for the miter:
//! let circuit = bit_blast(12, DEFAULT_MAX_ANDS, None)?;
//! assert!(circuit.ands() > 1000);
//! # Ok::<(), ingot4_isa::IsaError>(())
//! ```
//!
//! ## Module map
//!
//! | module | what it holds |
//! |---|---|
//! | [`step`] | [`Isa`] and the one definition of the semantics |
//! | [`state`] | [`State`], generic over the value type; the 24 fields and their widths |
//! | [`opcodes`] | an independent opcode table (length, mnemonic) |
//! | [`concrete`] | scalar <-> bit-sliced conversion; run the model on many cases |
//! | [`symbolic`] | build the AIG of one step; report its size; simulate it |
//! | [`oracle`] | [`IsaOracle`], the model as a `cpu_lockstep::Oracle` and `GateMutable` |
//! | [`defect`] | [`Defect`], 29 deliberately broken rules for the test of the test |
//!
//! ## Width
//!
//! `W` (the PC and stack-slot width) is a **runtime parameter** in `8..=12`: 8 is the Tiny
//! Tapeout profile, 12 the architectural one. `BvDomain` widths are runtime values anyway, so
//! a const generic would only force every caller to be generic.
//!
//! ## The gap, as proposed catalogue ids
//!
//! The model is Rust, not a Warrant machine. VER18 section 9.2 **proposes** the ids
//! **`gate.isa-model.rust-not-warrant`** (discharged when the Warrant machine of #21020 is
//! bound to the netlist digest) and **`gate.isa-model.matches-oracles`** (lock-step against
//! `intel4004-simulator` and `intel4004-gatelevel`, exhaustive per instruction footprint,
//! sampled elsewhere). They are *not yet in the catalogue*, which is not edited here; the
//! owner signs ids. The scope of `matches-oracles` is only what the oracles vote on: `TEST = 1`,
//! undefined bytes, the halted hold, wrap at `W < 12`, target truncation, the clock count and
//! the fetch addresses rest on PF46 plus the netlist check.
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
