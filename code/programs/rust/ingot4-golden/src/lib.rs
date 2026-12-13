//! # ingot4-golden
//!
//! The Ingot-4 golden-program corpus (PF46 section 10.3, ING00 section 4.4).
//!
//! ```text
//!   code/specs/data/ingot4/golden/
//!       G1.nib ... G7.nib, G5e.nib     human-readable Nib sources (NOT read by this program)
//!       G1.hex ... G7.hex, G5e.hex     inputs: images produced by nib-compiler from the .nib
//!                                      (nib-compiler's own tests prove they still match)
//!       U1.asm                         input: hand-assembled carry cases
//!       U1.hex                         generated: Intel HEX from the assembler
//!       <name>.expect.json             generated: final state and step count
//! ```
//!
//! Since LANG106 this program has no dependency on the Route-A `nib-compiler`.
//!
//! Two operations, both thin wrappers over the pure pipeline in [`pipeline`]:
//!
//! * **gen** loads every input (decoding each Nib `.hex`, which must be canonical Intel HEX
//!   starting at origin 0; assembling `U1.asm`), runs the three CPU models in lock step (the
//!   behavioural simulator, the gate-level model and the Ingot-4 netlist at W=8 and W=12),
//!   and writes `<name>.expect.json` plus `U1.hex`.  It never writes a Nib `.hex`.  It refuses to
//!   write anything if the models disagree or a final state differs from the recorded PF46
//!   section 10.3 expectation.
//! * **check** re-derives the same files and fails if any committed generated file differs
//!   byte for byte (someone hand-edited a fixture), or a Nib `.hex` is damaged or not in
//!   canonical form, then repeats the three-way lock-step run and the final-state
//!   assertions.  It never writes.
//!
//! All file access goes through the [`store::Store`] trait, so the pipeline is
//! tested with an in-memory store and the real [`store::DirStore`] is only
//! the narrow capability this program declares in `required_capabilities.json`.

#![forbid(unsafe_code)]

pub mod corpus;
pub mod error;
pub mod pipeline;
pub mod store;

pub use corpus::{find, Golden, Kind, CORPUS};
pub use error::GoldenError;
pub use pipeline::{
    check, expect_json, generate, printable, run_all, CheckLine, NETLIST_WIDTHS, STEP_BOUND,
};
pub use store::{validate_file_name, DirStore, MemStore, Store, MAX_FILE_BYTES};
