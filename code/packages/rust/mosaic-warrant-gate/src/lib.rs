//! # mosaic-warrant-gate: does a component's contract describe the component?
//!
//! UI95 gives every Mosaic component a Warrant file, its *contract*. A
//! contract is only worth something if it is about the component that is
//! actually there, so this crate is the gate that holds the two together
//! (UI95 brick W1):
//!
//! ```text
//!   Button.mil  Button.mll  Button.light.msl  Button.dark.msl
//!       \           |            |               /
//!        `---- names, taken from the repository's own parsers ----.
//!                                                                  |  two-way
//!   Button.warrant --- warrant-grammar --- rosters, stories ------'  check
//! ```
//!
//! The rule (UI95 section 4.1) is symmetric. A name in the contract that the
//! sources do not declare is an error, and a name the sources declare that
//! the contract does not cover is an error. No typo can pass in either
//! direction, because a misspelt name is simultaneously "unknown" and leaves
//! the right one "uncovered".
//!
//! ## What the crate may touch
//!
//! The library holds no host authority. It reads files only through the
//! [`SourceTree`] the caller hands it and learns what a package looked like
//! before a change only through [`BaseRevision`]. The command line tool in
//! `main.rs` is the one place that connects those to a disk and to `git`.
//!
//! ## Map of the modules
//!
//! | module | says |
//! |---|---|
//! | [`diag`] | the `MOS-C1xx` codes and "did you mean" |
//! | [`files`] | the two injected interfaces and their faults |
//! | [`sources`] | what a component's `.mil`/`.mll`/`.msl` declare |
//! | [`contract`] | what its `.warrant` declares, including the interim `--| [VER04aa]` lines |
//! | [`names`] | the two-way comparison, types and order |
//! | [`checklist`] | UI95 section 3: prelude, node shape, claims, stories, fixtures |
//! | [`gate`] | one component, one package (UI95 section 7.2), the pilots, reconciliation |

#![forbid(unsafe_code)]

pub mod checklist;
pub mod contract;
pub mod diag;
pub mod files;
pub mod gate;
pub mod names;
pub mod sources;

pub use diag::{Code, Diagnostic};
pub use files::{BaseError, BaseRevision, Entry, ReadError, SourceTree};
pub use gate::{check_component, check_package, check_pilots, reconcile, ComponentFiles, Report};
