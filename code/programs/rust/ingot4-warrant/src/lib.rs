//! # ingot4-warrant: the Ingot-4 ISA as a Warrant machine, held against the Rust model
//!
//! `warrant/ingot4-isa.warrant` writes the instruction set as a Warrant `machine` (VER04y).
//! `ingot4-isa` is the Rust model the whole-CPU refinement of VER18 is stated against. This
//! program asks a SAT solver for a state and ROM bytes on which the two disagree, and accepts
//! "there is none" only with a DRAT certificate that `drat-check` accepts (and an LRAT one
//! that `lrat-check` accepts): the rung **checked**, over the whole domain.
//!
//! ```text
//!   .warrant text --parse, check--> machine --wiring + warrant-bitblast--> AIG outputs --+
//!                                                                                      XOR --> CNF
//!   ingot4_isa::Isa::step --hw_proof::Symbolic-------------------------> AIG outputs ---+
//!        state (120 bits), byte0, byte1 (16), test (1): one shared set of 137 AIG inputs
//! ```
//!
//! ## What is compared: the footprint of one instruction
//!
//! All 24 state fields after the step, `consumed`, `clocks`, `done_1` and the clock-2 ROM
//! address. A field an instruction does not mention must come out unchanged on both sides, so
//! the frame is compared too, not only what an instruction writes.
//!
//! ## One row per instruction class
//!
//! | class | premise |
//! |---|---|
//! | the 21 mnemonics | not halted and `byte0` is one of that mnemonic's bytes |
//! | `UNDEFINED` | not halted and `byte0` is undefined |
//! | `HALTED` | halted |
//! | `ALL` | none: the claim itself. The other rows only say where a disagreement would sit |
//!
//! ## Honest limits
//!
//! `checked` means: given the Warrant-to-AIG lowering, the wiring reader of [`wiring`], the
//! Rust-model-to-AIG encoding, Tseitin and the certificate checkers are right, no input makes
//! the two differ. It says **nothing about the netlist** (the whole-CPU refinement still names
//! the Rust model), nothing about PF46, and `init`/`inv` are only tested.
//!
//! The trust base also holds third-party code. The direct dependencies are all in this
//! repository, but `warrant-grammar` uses `grammar-tools`, which uses `regex` and
//! `serde_json`, so the parser and checker of the document link the crates of
//! [`THIRD_PARTY_LINKED`]. Removing them is #22231.

#![forbid(unsafe_code)]

pub mod cli;
pub mod doc;
pub mod miter;
pub mod receipt;
pub mod replay;
pub mod wiring;

/// Third-party crates compiled into this program, all through
/// `warrant-grammar -> grammar-tools` (`regex`, `serde_json`), pending #22231.
pub const THIRD_PARTY_LINKED: [&str; 9] = [
    "aho-corasick",
    "itoa",
    "memchr",
    "regex",
    "regex-automata",
    "regex-syntax",
    "serde_core",
    "serde_json",
    "zmij",
];

/// Named in `Cargo.lock` as optional parts of those crates, and not compiled.
pub const THIRD_PARTY_LOCKED_ONLY: [&str; 6] = [
    "proc-macro2",
    "quote",
    "serde",
    "serde_derive",
    "syn",
    "unicode-ident",
];

/// Why a run produced no result. Every one is fail closed: there is no "probably".
#[derive(Debug)]
pub enum Error {
    /// The document did not admit, parse, check or match what the reader accepts.
    Document(String),
    /// Lowering or the Rust encoding failed.
    Encode(String),
    /// The solver or a certificate checker gave no accepted verdict.
    Solve(String),
    /// A claim that must hold has a counterexample, or a control that must fail did not.
    Refuted(String),
    /// Reading or writing the receipt.
    Io(String),
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let (kind, why) = match self {
            Error::Document(w) => ("document", w),
            Error::Encode(w) => ("encoding", w),
            Error::Solve(w) => ("solve", w),
            Error::Refuted(w) => ("refuted", w),
            Error::Io(w) => ("io", w),
        };
        write!(f, "{kind}: {why}")
    }
}

impl std::error::Error for Error {}
