//! # `warrant-bitblast`: a Warrant model over `Bits<N>`, as a circuit (VER04w and VER04y slice 5)
//!
//! A document that says `warrant NAME v1 profile hardware` can be **run** (the
//! evaluator of `warrant-grammar`) and, with this crate, **turned into a circuit**.
//! The two are two computations of one function, and this crate is built so that
//! they share no arithmetic: the evaluator is `u32` arithmetic in
//! `warrant-grammar/src/bits.rs`, the circuit is `bit-blaster`'s adders and
//! comparators.  That independence is what gives their agreement any meaning (8.3).
//!
//! ```text
//!   source text ──parse_hardware_document──► WarrantFile ──check_hardware──► CheckedWarrantModule
//!                                                │                                  │
//!                          Evaluator::new_hardware (runs it)        blast_model / lower (this crate)
//!                                                │                                  │
//!                                          EvalValue::Bits                  and-inverter graph
//!                                                └────────  must agree  ────────────┘
//!                                          tests/differential.rs: exhaustive or sampled
//! ```
//!
//! ## Layers
//!
//! | Module | What it is |
//! |---|---|
//! | [`backend`] | the [`Backend`] trait: `BvDomain`'s twelve operations are required, everything else is provided wiring |
//! | [`circuit`] | [`AigBackend`], the `bit-blaster` implementation, with the overrides of 5.1's last column |
//! | [`lower`] | [`lower()`]: one backend call per Warrant form, inlining, the node and depth budgets |
//! | [`blast`] | [`blast_model`]: inputs, ports, the input-bit budget, [`Blasted`] |
//! | `shape` | records and tuples: the flatten layout and its limits (VER04y 3.6) |
//! | [`error`] | [`BlastError`], `W0812` (not blastable) and `W0813` (budget) |
//!
//! ## The dependency rule
//!
//! This crate depends on `warrant-grammar` and `bit-blaster` and **never** on
//! `hw-proof`.  [`Backend`] has the shape of `hw-proof`'s `BvDomain` so that a later
//! crate, which does depend on `hw-proof`, can implement it for any domain and run a
//! Warrant machine in `Concrete` and `Symbolic` unchanged (15).
//!
//! ## What the differential does and does not show
//!
//! The status words (VER04w 17): a run over *every* input of a model (total input bits
//! at most 16) is **exhaustive**; a seeded or corner-case run above that is
//! **sampled**.  Nothing here is **checked** or **proved**: agreement on the inputs
//! tried does not show that either side matches the QF_BV meaning on inputs not tried.
//! The third witness (a `u128` closure written from the table of 5.1) and the mutants
//! narrow that gap; they do not close it.
//!
//! ## Example
//!
//! ```
//! use coding_adventures_warrant_grammar::checker::check_hardware;
//! use coding_adventures_warrant_grammar::layout::{capture_layout, LayoutLimits};
//! use coding_adventures_warrant_grammar::parser::{parse_hardware_document, ParserLimits};
//! use coding_adventures_warrant_grammar::source::{SourceDocument, SourceLimits};
//! use warrant_bitblast::{blast_model, BlastLimits};
//!
//! let src = "warrant adder v1 profile hardware\n  \
//!            model add3(a: Bits<3>, b: Bits<3>) -> Bits<3> = a + b\n";
//! let doc = SourceDocument::admit(src.as_bytes(), SourceLimits::default()).unwrap();
//! let layout = capture_layout(&doc, LayoutLimits::default()).unwrap();
//! let file = parse_hardware_document(&layout, &doc, ParserLimits::default()).unwrap();
//! let checked = check_hardware(&file).unwrap();
//!
//! let blasted = blast_model(&file, &checked, "add3", BlastLimits::default()).unwrap();
//! assert_eq!(blasted.evaluate(&[5, 6]), Some(vec![3])); // 11 mod 8
//! ```

#![warn(missing_docs)]
#![warn(rust_2018_idioms)]
#![forbid(unsafe_code)]

pub mod backend;
pub mod blast;
pub mod circuit;
pub mod error;
pub mod lower;
pub mod sabotage;
mod shape;

pub use backend::Backend;
pub use blast::{blast_model, BlastLimits, Blasted, Port};
pub use circuit::AigBackend;
pub use error::{BlastCode, BlastError, BlastErrorKind, BudgetKind};
pub use lower::{lower, lower_flat, LowerLimits};
