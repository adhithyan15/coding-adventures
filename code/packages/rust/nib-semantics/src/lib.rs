//! # nib-semantics
//!
//! An independent **reference interpreter for Nib**, implementing the normative
//! semantics of `code/specs/NIB00-nib-language.md` (sections N1 to N16 and the
//! refusal catalogue E01 to E28) directly.
//!
//! Every Nib backend (native, LLVM, WASM, JVM, CLR, BEAM, the VM, the JIT, and
//! later the 4004 and Ingot-4) is checked against this crate, so it is
//! deliberately independent of the compiler: it uses no `nib-lexer`,
//! `nib-parser`, `nib-type-checker`, `nib-ir-compiler`, IIR or `vm-core`, and
//! has no dependencies at all.  It has its own lexer and parser (see
//! `parser.rs` for why).
//!
//! ## The two entry points
//!
//! ```
//! use nib_semantics::{check, run, Outcome, DEFAULT_FUEL};
//!
//! let src = "static total: u8 = 0;
//!            fn main() -> u8 { for i: u8 in 0..9 { total = total + i; } return total; }";
//! let program = check(src).expect("a valid Nib program");
//! match run(&program, DEFAULT_FUEL) {
//!     Outcome::Finished { r, statics } => {
//!         assert_eq!(r.n, 36);                 // N8: exclusive end, 0+1+...+8
//!         assert_eq!(statics["total"].n, 36);  // N11: S, the final statics
//!     }
//!     Outcome::OutOfFuel => unreachable!(),
//! }
//!
//! // A refusal carries a stable id from the catalogue.
//! let refusal = check("fn main() -> u8 { return 300; }").unwrap_err();
//! assert_eq!(refusal.id_str(), "nib.E01-literal-range");
//! ```
//!
//! * [`check`] lexes, parses and type-checks source text.  It either returns a
//!   [`TypedProgram`] or a [`Refusal`] whose id is the catalogue id.  It never
//!   panics, whatever the bytes (use [`check_bytes`] for arbitrary bytes).
//! * [`run`] interprets a typed program and returns the observable `(r, S)` of
//!   N11, or [`Outcome::OutOfFuel`] (the "not finished" verdict of N16).
//!
//! ## Limits (E27)
//!
//! See the `limits` module for the documented values.  A program past a limit
//! is refused with `nib.E27-limit`; it never panics or overflows the stack.
//!
//! ## N17: conversion built-ins and mixed precedence (implemented)
//!
//! Both owner decisions of NIB00 N17 (accepted 2026-12-14, spec 0.3.0) are
//! implemented here:
//!
//! * **14a**: four total conversion built-ins `lo(u8) -> u4`, `hi(u8) -> u4`,
//!   `widen(u4) -> u8` and `digit(bcd) -> u4`.  They are plain identifiers to
//!   the lexer and parser; the checker resolves them (arity E07, argument type
//!   E08, name clashes E11/E12/E09) and the interpreter evaluates them.
//! * **14b**: mixing the additive (`+ - +% +?`), shift (`<< >>`) and bitwise
//!   (`& | ^`) levels without parentheses is `nib.E28-mixed-precedence`.
//!
//! The production frontend (`nib-type-checker` / `nib-iir-compiler`) does not
//! implement either yet; the spec's status table tracks that as S22.

#![forbid(unsafe_code)]

mod ast;
mod check;
mod interp;
mod lexer;
pub mod limits;
mod parser;
mod refusal;

pub use ast::Ty;
pub use check::TypedProgram;
pub use interp::{
    call, run, run_default, run_with_ports, CallOutcome, Outcome, PortEvent, Value, DEFAULT_FUEL,
    MAX_PORT_EVENTS,
};
pub use refusal::{Refusal, RefusalId};

use limits::MAX_SOURCE_BYTES;

/// Check Nib source text.
///
/// Order of work: source size (E27), lexing (E26, all lexical errors, which
/// beat E25), the closed E25 scan on the token stream, parsing (E26, E27),
/// the E28 mixed-precedence scan over the expression tree, and finally the
/// semantic checks (E01 to E24).
pub fn check(source: &str) -> Result<TypedProgram, Refusal> {
    if source.len() > MAX_SOURCE_BYTES {
        return Err(Refusal::no_pos(
            RefusalId::E27Limit,
            format!("source larger than {MAX_SOURCE_BYTES} bytes"),
        ));
    }
    let toks = lexer::lex(source)?;
    if let Some(r) = parser::scan_not_in_v1(source, &toks) {
        return Err(r);
    }
    let prog = parser::parse(source, &toks)?;
    drop(toks);
    check::check_program(prog)
}

/// Check arbitrary bytes.  Source must be valid UTF-8 (N15); anything else is
/// `nib.E26-syntax`.
pub fn check_bytes(source: &[u8]) -> Result<TypedProgram, Refusal> {
    // Size first: never scan an over-large input just to find out it is bad.
    if source.len() > MAX_SOURCE_BYTES {
        return Err(Refusal::no_pos(
            RefusalId::E27Limit,
            format!("source larger than {MAX_SOURCE_BYTES} bytes"),
        ));
    }
    match std::str::from_utf8(source) {
        Ok(s) => check(s),
        Err(e) => Err(Refusal::new(
            RefusalId::E26Syntax,
            "source is not valid UTF-8",
            e.valid_up_to(),
        )),
    }
}
