//! # ingot4-golden
//!
//! The Ingot-4 golden-program corpus (PF46 section 10.3, ING00 section 4.4).
//!
//! ```text
//!   code/specs/data/ingot4/golden/
//!       G1.nib ... G7.nib, G5e.nib     inputs: Nib sources, copied from PF46
//!       U1.asm                         input: hand-assembled carry cases
//!       <name>.hex                     generated: Intel HEX from the compiler
//!       <name>.expect.json             generated: final state and step count
//! ```
//!
//! Two operations, both thin wrappers over the pure pipeline in [`pipeline`]:
//!
//! * **gen** compiles every input, runs the three CPU models in lock step (the
//!   behavioural simulator, the gate-level model and the Ingot-4 netlist, the netlist
//!   at W=8 and W=12), and writes `<name>.hex` and `<name>.expect.json`.  It refuses
//!   to write anything if the models disagree at any instruction or a final state
//!   differs from the recorded PF46 section 10.3 expectation.  (The expectation files
//!   record nothing netlist-specific: the three models agree, so they hold one state.)
//! * **check** recompiles and fails if any committed file differs byte for byte
//!   (the compiler drifted, or someone hand-edited a fixture), then repeats the
//!   three-way lock-step run and the final-state assertions.  It never writes.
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
