//! # warrant-machine: discharging a `refines` claim (VER04y slice 6b)
//!
//! A Warrant document (`profile machine`) can hold two machines and a claim that one refines
//! the other. This crate turns that claim into evidence rows with hw-proof's refine driver,
//! over a graph the bit-blaster built from the same model text the evaluator runs.
//!
//! ```text
//!   .warrant --parse, check--> machines --warrant-bitblast--> graph
//!            --hw-proof: unroll K clocks, SAT, DRAT, drat-check--> rows
//!            --every SAT model replayed through the evaluator--> W0818 .. W0821 or `checked`
//! ```
//!
//! The words: a row is `checked` when a certificate accepted by `drat-check` backs it, under
//! the assumptions of [`discharge::ASSUMPTIONS`]. It is a statement about two Warrant machines
//! and about no netlist.
//!
//! Start at [`discharge::discharge_document`] and [`receipt`].

pub mod cli;
mod confirm;
pub mod diag;
pub mod discharge;
pub mod domain;
pub mod limits;
pub mod load;
mod pred;
pub mod prepare;
pub mod receipt;
pub mod spec;
pub mod system;
pub mod value;
pub mod witness;

pub use diag::Diagnostic;
pub use discharge::{discharge_document, ClaimReport};
pub use limits::DischargeLimits;
