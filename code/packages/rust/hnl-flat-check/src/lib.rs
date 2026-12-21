//! # hnl-flat-check: is this flat netlist the flattening of that hierarchical source?
//!
//! The chain of custody of a hardware proof runs
//!
//! ```text
//!   hierarchical HNL (what the designer wrote)
//!        |   hnl_flat::from_netlist  (calls Netlist::flatten)      <- trusted: tcb.hnl.from-netlist-correct
//!        v
//!   flat HNLF  ->  hnl-aig  ->  miter  ->  CNF  ->  SAT + DRAT  ->  receipt
//! ```
//!
//! Everything right of the converter is checked by something else (the DRAT checker, the
//! controls).  The converter itself used to be taken on trust: if it dropped a cell, the proof
//! would be a proof about a different circuit.  This crate removes the trust **for the netlists
//! actually cited**, one netlist at a time.  It reads the hierarchical source again, on its own,
//! works out what the flattening must be, and compares: if the flat file is anything else, it
//! refuses and says which part differs.
//!
//! ```text
//!   hierarchical source ---- elab (own walk, no flatten) ---- expected (own numbering) ----+
//!                                                                                          v
//!   flat netlist (HNLF) ---------------------------------------------------------------> check
//!                                                                                          |
//!                                                                  Ok(Verified) | Err(Refusal)
//! ```
//!
//! ## What it is and is not
//!
//! * It **is** an independent, second implementation of the specification of the flat form
//!   (HNLF 5.1, HNL naming scheme).  It shares no code with `hnl-flat`'s converter or with
//!   `gate-netlist-format`'s `flatten`; `tests/independence.rs` fails if the names of either
//!   appear in this crate's sources.  It shares the two *data models*, and `CellKind` /
//!   `FlopKind`.
//! * It is **not** a proof.  Its strength is that of a differential test against a second
//!   reading of the same document: it catches a wrong implementation, not a wrong document, and
//!   a slip both readings share.  In the evidence ladder of VER31 (tested < bounded < exhaustive
//!   < checked) it is **tested**, for the netlists on which it runs, and it does not discharge
//!   the assumption `tcb.hnl.from-netlist-correct`; it narrows it from "the converter is right on
//!   every input" to "the converter's output is right on these netlists, and this checker agrees".
//! * It checks structure and bindings, not behaviour.  That the structure it confirms behaves like
//!   the source follows from the specification of the cells; the independent Yosys vote in
//!   `hnl-verilog-votes` (`yosys-flat-vote`) is a separate, external witness of behaviour.
//!
//! ## Where it lives, and why
//!
//! A new small crate rather than `hw-proof`: `hw-proof` must stay free of `gate-netlist-format`
//! (and so of `serde`) because every chip links it, and a flat-file consumer has no business
//! carrying the hierarchical data model.  The check needs both models, so it sits beside them as a
//! leaf that a chip client calls at its own boundary (`ingot4-proofs check-flatten`), which keeps
//! the engine small and lets every later chip add one call to inherit the check.

#![forbid(unsafe_code)]

pub mod capabilities;
mod compare;
mod elab;
mod expected;

pub use capabilities::PureCapabilities;
pub use compare::{check, check_bytes, Refusal, Verified};
pub use elab::{elaborate, Class, Elab, Leaf, SourceDefect, TopPort, Wire};

/// The size bounds of the elaboration (the specification's own), for callers and tests.
pub mod elab_limits {
    pub use crate::elab::{MAX_DEPTH, MAX_LEAVES, MAX_WIRES};
}
pub use expected::{number, Driver, Numbering};
