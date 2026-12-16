//! # brick-proofs: the proofs program of the Ingot brick kit (ING05 slice K3)
//!
//! `hw-proof` knows no brick, `brick-kit` knows no netlist, `brick-models` knows no builder.  This
//! program is where they meet: it is the **only** crate that builds a brick's netlist *and* holds
//! its model, hands both to the engine, files the result as one receipt per brick, and asks the
//! question that matters: is this brick *validated*?
//!
//! ```text
//!   hnl-bricks-comb  --module-as-top-->  FlatNetlist ----+
//!                                                         +--> hw_proof (miter, DRAT, enumeration, controls)
//!   brick-models  ----- Spec + native form --------------+          |
//!                                                                     v
//!   src/bricks/<brick>.rs  (BrickProof)  ----------------->  receipts/<brick>.txt   (gen writes, check regenerates)
//!                                                             brick-versions.lock   (module digests, bump rule)
//!                                                             contracts/<brick>.md  (assumes, guarantees, provenance)
//!                                                                     |
//!                                              conform  <-------------+   one named reason per failed row
//!                                              conform --chip <lock>      the chip's side of a citation
//! ```
//!
//! ## Commands
//!
//! ```text
//! brick-proofs gen                                  run every brick, write receipts/ and brick-versions.lock
//! brick-proofs check                                regenerate in memory, compare byte for byte
//! brick-proofs conform [--brick <name>] [--versions-base <file> | --versions-base-git <ref>]
//! brick-proofs conform --chip <bricks.lock>         the chip side
//! brick-proofs index [--check]                      rewrite (or check) the generated indexes
//! ```
//!
//! ## As a library
//!
//! A chip's proofs program depends on this crate (and on `brick-models`, so the build graph re-runs
//! its check when a brick or its model changes, ING05 2.5): it calls [`chip::conform_chip`] with
//! its own lock and a closure over its own netlist.
//!
//! Nothing here says more than `checked`, `exhaustive` or `tested`.

#![forbid(unsafe_code)]

pub mod bricks;
pub mod chip;
pub mod cli;
pub mod conform;
pub mod git;
pub mod independence;
pub mod index;
pub mod io;
pub mod kit;
