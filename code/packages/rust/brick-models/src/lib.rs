//! # brick-models: the independent reference models of the Ingot brick kit
//!
//! Every brick of the kit (ING05) is checked against a **model written separately from its
//! builder** (ING00 G4, ING05 section 2.7).  Think of a gauge block: it is trusted because it
//! was calibrated against a standard that was *not* made on the same machine.  A builder and its
//! model written by the same hand, or one wrapping the other, would share their mistakes and the
//! calibration would prove nothing.  So this crate is arranged to make sharing impossible:
//!
//! ```text
//!   hnl-builder  <--  hnl-bricks-comb / -mem / ...        (build the netlist)
//!
//!   hw-proof  <--  brick-models (this crate)              (state what the netlist must do)
//!                          ^
//!                          |   the only crate that joins the two is `brick-proofs`
//!   brick-proofs  --------+-------------------------------> hw-proof::prove (miter, DRAT, enumeration)
//! ```
//!
//! * **No builder dependency.**  This crate's manifest names `hw-proof` and nothing else; the
//!   proofs program's `conform` parses the manifest and fails on an edge to `hnl-builder` or
//!   any `hnl-bricks-*` crate, and fails on an edge the other way.
//! * **No builder call in any model file.**  `conform` scans the text of each model file for a
//!   builder name outside comments.
//! * **One file per brick**, under `src/models/`.  The list of files is the generated
//!   `src/models/mod.rs` (`brick-proofs index` rewrites it from the directory), so adding a
//!   brick edits a new file plus one line that merges cleanly.
//! * **Every model file exports `FILES`**: its own text (and the text of every other model file
//!   it imports) as `(name, text)` pairs.  `brick-proofs` hashes exactly those files into the
//!   receipt's `spec` digest (`Claim::with_model_files`), so editing a model changes the claim
//!   and a test checks the list equals the files the model really imports.
//!
//! Each model has three layers, strongest last (ING05 2.7): a **native** form in plain integers
//! (for the exhaustive row), a **`BvDomain`** form (for the SAT miter, "written in the other
//! style"), and, where a historical simulator exists, an independent oracle.  The worked
//! brick, `ripple_adder`, has the first two.

#![forbid(unsafe_code)]

/// The sealed capability witness generated from `required_capabilities.json`
/// (no capabilities: the library is pure).  Needed by the effect certificate.
pub mod capabilities;
pub mod models;
