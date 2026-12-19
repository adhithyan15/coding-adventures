//! # ingotg1-isa
//!
//! **One definition of what an Ingot-G1 lane does in one clock**, executable and
//! bit-blastable. Ingot-G1 is the tiny beam-racing GPU of `code/specs/GPU00-ingot-g1.md`: four
//! lanes of four 8-bit registers, fed the *same* instruction byte every clock, a one-bit mask
//! per lane instead of branches, and a colour register shifted out as the VGA beam passes.
//! This crate is slice G1-03 of that spec: the specification side of every later proof and
//! lock-step.
//!
//! ```text
//!                  +---------------------------------------------+
//!   lane state --->|                                             |---> lane state'
//!   done      ---->|   lane_step<D: BvDomain>                    |
//!   byte, t   ---->|   written ONCE  (spec 2.3 and 2.4)          |
//!   X Y F LANE --->|                                             |
//!                  +---------------------------------------------+
//!                     |                                   |
//!            D = Concrete                         D = Symbolic (any BvDomain)
//!        64 cases per call                        an AIG, for the proofs of later slices
//! ```
//!
//! ## An example: S6, the split with a divergent boundary
//!
//! ```
//! use ingotg1_isa::assembler::assemble;
//! use ingotg1_isa::interp::run_group;
//! use ingotg1_isa::state::ArrayScalar;
//! use ingotg1_isa::validate::validate;
//!
//! let shader = assemble("RDS r0,X ; LDI r1,5 ; SWP r1 ; LDI r2,1 ; OR r1,r2 ; LDI r2,3 ; \
//!                        SWP r2 ; LDI r3,3 ; CMPLT r0,r1 ; OUT r2 ; MNOT ; OUT r3 ; END")?;
//! assert_eq!(shader.hex(), "D0 95 C7 A1 46 A3 CB B3 71 E2 E5 E3 FF");
//! validate(&shader)?;
//! // Group 20 covers x = 80..83: lane 0 is red (48), lanes 1..3 are blue (3).
//! let after = run_group(&shader, ArrayScalar::default(), 20, 0, 0);
//! assert_eq!(after.colours(), [48, 3, 3, 3]);
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```
//!
//! ## Module map
//!
//! | module | what it holds |
//! |---|---|
//! | [`mod@opcodes`] | the section 2.2 encoding as data: `Instr`, `decode`, `encode` |
//! | [`mod@state`] | lane and array state generic over the value type, plus scalar twins |
//! | [`mod@step`] | `lane_step`, `done_step`, `array_step`: the one definition, over `BvDomain` |
//! | [`mod@concrete`] | pack scalar cases 64 at a time, run a group on the concrete domain |
//! | [`mod@image`] | `ShaderImage`: at most 16 bytes, and the ROM image rotation |
//! | [`mod@assembler`] | the assembler and disassembler |
//! | [`mod@validate`] | the define-before-use validator of section 2.5 |
//! | [`mod@reference`] | the golden shaders S1..S6, T1, T2 and their closed-form colours |
//! | [`mod@interp`] | a plain `u8` interpreter in a different style, as a second opinion |
//!
//! ## Honest status
//!
//! Everything here is **checked by tests**: every instruction row of section 2.3 is tested over
//! all 65,536 `(a, b)` pairs at 8 bits, and the model, the plain interpreter and the closed
//! forms agree on every golden and on a seeded random sweep. No claim stronger than
//! "checked" or "exhaustive over the stated inputs" is made.

#![forbid(unsafe_code)]

pub mod assembler;
/// The sealed capability witness generated from `required_capabilities.json`
/// (no capabilities: the library is pure). Needed by the effect certificate.
pub mod capabilities;
pub mod concrete;
pub mod error;
pub mod image;
pub mod interp;
pub mod opcodes;
pub mod reference;
pub mod state;
pub mod step;
pub mod validate;

pub use error::{AsmError, ImageError, IsaError};
pub use image::ShaderImage;
pub use opcodes::{decode, encode, Instr};
pub use state::{ArrayInputs, ArrayScalar, ArrayState, Clock, LaneInputs, LaneScalar, LaneState};
pub use step::{array_step, done_step, lane_step};
pub use validate::{validate, Violation};
