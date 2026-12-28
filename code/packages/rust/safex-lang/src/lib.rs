//! # safex-lang: the SafeX source front end
//!
//! SafeX is a readable pattern language (SAFEX20). This crate turns its
//! source into the pattern IR of [`safex_vm`] (SAFEX21), which checks it and
//! runs it without backtracking.
//!
//! ```text
//! source ─▶ front (shared grammar lexer and parser) ─▶ ast
//!        ─▶ check ─▶ lower ─▶ safex_vm::CheckedPattern
//!                  └▶ explain
//! ```
//!
//! ```
//! use safex_lang::{compile, Options, Parameters};
//!
//! let source = "pattern key_value:\n    whole text\n    capture key: letters\n    \"=\"\n    capture value: digits\n";
//! let pattern = compile(source, None, &Parameters::new(), &Options::default()).unwrap();
//! assert!(pattern.is_match("size=42").unwrap());
//! assert!(!pattern.is_match("size=42;").unwrap());
//! ```
//!
//! ## Layering
//!
//! This crate depends on the grammar toolchain and the VM, and
//! **nothing below depends on it**. `tests/layering.rs` checks that.
//!
//! ## No host I/O
//!
//! Source, parameters and input are strings the caller passes in. Modules
//! (SAFEX23) come from a [`ModuleLoader`] the caller injects; there is no
//! default one.
//!
//! Every safety property described here is `not-live` or modelled
//! (SAFEX21 §12): tested, not proved.

#![forbid(unsafe_code)]
#![warn(missing_docs)]
// Panics on untrusted input would be a denial of service (CWE-248).
#![cfg_attr(
    not(test),
    deny(clippy::unwrap_used, clippy::expect_used, clippy::panic)
)]

// The README's example is compiled and run as a doctest.
#[cfg(doctest)]
#[doc = include_str!("../README.md")]
struct ReadmeDoctests;

#[rustfmt::skip]
mod _grammar;
#[rustfmt::skip]
mod _tokens;
#[rustfmt::skip]
mod unicode_tables;

pub mod ast;
mod check;
mod compiler;
pub mod diag;
mod explain;
pub mod front;
pub mod lexsafe;
mod link;
pub mod loader;
mod lower;
#[cfg(feature = "observe")]
#[doc(hidden)]
pub mod observe;
// The implementation has an explicit module binding. Keep the existing
// public formatter path through a normal re-export, without stdout authority.
#[doc(hidden)]
pub mod formatting;
#[doc(inline)]
pub use formatting as print;
pub mod sets;
mod shape;
mod split;
mod work;

pub use check::DEFAULT_MAX_SAME_TEXT_LENGTH;
pub use compiler::{
    check_snippet, compile, compile_pattern, compile_with, lower_ir, CompiledPattern,
    ExplainLimits, OperationError, Options, Parameters,
};
pub use diag::{Code, Diagnostic, Diagnostics, Origin, Severity, Span};
pub use explain::{explain, explain_with};
pub use front::{parse, parse_bytes, SourceLimits, MAX_NESTING, MAX_TOKENS_CEILING};
pub use loader::{LoadError, Lock, MemoryLoader, ModuleId, ModuleLimits, ModuleLoader, Modules};
pub use lower::Unsupported;
pub use safex_vm;
