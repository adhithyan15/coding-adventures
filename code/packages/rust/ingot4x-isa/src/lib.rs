//! # ingot4x-isa
//!
//! **One definition of what an Ingot-4X instruction does**, executable and bit-blastable.
//! Ingot-4X runs all 46 instructions of the 4004 instruction set (plus the repository's `HLT`
//! convention). This crate is the *specification side* of the later refinement check
//! (ING04 section 10.2): the netlist, once built, is compared with the function below.
//!
//! ```text
//!                          +-------------------------------------------+
//!   state  --------------->|                                           |----> state'
//!   byte0   ROM[pc]      ->|   Isa::step<D: BvDomain>                  |----> io (the cbus4 request)
//!   byte1   ROM[pc+1]    ->|   written ONCE                            |----> consumed, clocks,
//!   fin_byte ROM[FIN]    ->|                                           |      done_1, tag
//!   rdata   (cbus4)      ->|                                           |
//!   test    (TEST pin)   ->|                                           |
//!   core_en              ->|                                           |
//!                          +-------------------------------------------+
//!                             |                                   |
//!                     D = Concrete                          D = Symbolic
//!              64 states per call; lock-stepped and         an AIG; its cones are
//!              fuzzed against the two 4004 oracles          checked for unread inputs
//! ```
//!
//! The contract is `code/specs/ISA-ingot4x-step-model.md`; its section numbers are cited at
//! the rules. RAM, ports and the `SRC` address latch are **outside** the core: the module
//! [`mod@env`] holds a small *lock-step environment* for them so that core plus environment can be
//! compared with the oracles. It is not a reference model.
//!
//! ## An example: the worked program of spec section 4.4
//!
//! ```
//! use ingot4x_isa::env::{system_step, System};
//! use ingot4x_isa::{Isa, TEST_PIN_NOT_ASSERTED};
//!
//! //  FIM P0,0x25 ; LDM 2 ; DCL ; SRC P0 ; LDM 9 ; WRM ; CLB ; RDM
//! let rom = [0x20, 0x25, 0xD2, 0xFD, 0x21, 0xD9, 0xE0, 0xF0, 0xE9];
//! let isa = Isa::new(12)?;
//! let mut machine = System::reset();
//! for _ in 0..8 {
//!     system_step(&isa, &mut machine, &rom, TEST_PIN_NOT_ASSERTED, true, None)?;
//! }
//! assert_eq!(machine.env.ram[2][2][5], 9); // bank 2, register 2, character 5
//! assert_eq!(machine.core.arch.acc, 9); // read back by RDM
//! # Ok::<(), ingot4x_isa::IsaError>(())
//! ```
//!
//! ## Module map
//!
//! | module | what it holds |
//! |---|---|
//! | [`step`] | [`Isa`], the one definition of the semantics, [`Step`], [`Io`], [`Tag`] |
//! | [`state`] | [`State`], generic over the value type; the 25 fields and their widths |
//! | [`opcodes`] | an independent table of all 256 first bytes |
//! | [`concrete`] | scalar <-> bit-sliced conversion; run the model on many cases |
//! | [`symbolic`] | build the AIG of one step; report its size, cones and simulate it |
//! | [`mod@env`] | the lock-step RAM and port environment and `system_step` |
//! | [`oracle`] | [`IsaOracle`], the system model as a `cpu_lockstep::Oracle` |
//! | [`defect`] | [`Defect`], 16 deliberately broken rules (the test of the test) |
//!
//! ## Honest status
//!
//! What this crate establishes is **tested** (VER31): agreement with the two 4004 oracles by
//! lock-step and by a state-randomised fuzz. It establishes nothing about a netlist. The
//! oracles cannot vote on `TEST` asserted, `core_en = 0`, the undefined bytes, `dcl[2]`,
//! `src[7:6]`, the `cbus4` outputs or `sp = 3`; those rules rest on the spec and unit checks.

#![forbid(unsafe_code)]

/// The sealed capability witness generated from `required_capabilities.json`
/// (no capabilities: the library is pure). Needed by the effect certificate.
pub mod capabilities;
pub mod concrete;
pub mod defect;
pub mod env;
pub mod error;
pub mod opcodes;
pub mod oracle;
pub mod state;
pub mod step;
pub mod symbolic;

/// The README's examples are compiled and run as doctests.
#[cfg(doctest)]
#[doc = include_str!("../README.md")]
pub struct ReadmeDoctests;

pub use defect::Defect;
pub use error::IsaError;
pub use oracle::{IsaOracle, PcModulo4096, TEST_PIN_NOT_ASSERTED};
pub use state::{State, MAX_WIDTH, MIN_WIDTH};
pub use step::{Io, Isa, Step, Tag};
