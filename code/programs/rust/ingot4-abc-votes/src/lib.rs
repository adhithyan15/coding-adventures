//! # `ingot4-abc-votes`: an outside tool re-decides the Ingot-4 SAT obligations
//!
//! `ingot4-proofs` asks one SAT solver, written in this repository, to refute the miter of every
//! block claim, and one DRAT checker, also ours, to accept the refutation. Both sit behind the
//! same encoder (`bit_blaster::tseitin`). This program asks a **different** tool, ABC (the
//! `yosys-abc` of the Yosys distribution), the same question about the AIG *before* the
//! encoder, so a mistake that makes the CNF say something other than the AIG says would show as
//! a disagreement (VER18 6.8). The words are "agree" and "disagree". The vote is external
//! evidence: it raises no row's rung.
//!
//! ```text
//!   LOCAL, needs yosys-abc                          CI, needs nothing external
//!   ----------------------                          ---------------------------
//!   ingot4-abc-votes gen --out DIR                  ingot4-abc-votes check
//!        DIR/<row>.aig, DIR/plan.txt                    regenerates every .aig in memory,
//!   sh votes.sh DIR                                     hashes it, re-solves it with the
//!        yosys-abc: iprove, dsat on every file          in-repository solver, and compares
//!   ingot4-abc-votes record --work DIR                  with receipts/abc-votes.txt BYTE
//!        receipts/abc-votes.txt                         FOR BYTE
//! ```
//!
//! ## What is voted on
//!
//! Every SAT obligation of `ingot4-proofs/receipts/blocks.txt` (28: the `comb-equiv` and
//! `step-equiv` miters, the reset claims, the stack-pointer invariant's base and step rows and
//! the pure mod-3 stack claims under it). Each is a combinational question about the cut AIG
//! (state bits are inputs), so ABC's combinational engines decide it and no sequential engine
//! (`pdr`, `dprove`) is needed. The three `refine` receipts (whole CPU) are not exported here:
//! their obligation is built from several graphs and `hw_proof::obligation_aigs` refuses them.
//!
//! The AIG file has one output, the AND of the edges the CNF asserts; the obligation holds when
//! that output is constant 0. ABC is asked twice, with two different engines:
//!
//! ```text
//!   read_aiger F; strash; iprove      "Networks are equivalent" (output = 0) / "NOT EQUIVALENT"
//!   read_aiger F; strash; dsat        "The problem is UNSATISFIABLE" / "SATISFIABLE"
//! ```
//!
//! Each obligation has a **control**: the first single-gate sabotage (`hw_proof::mutants`) whose
//! obligation our solver finds satisfiable. It is exported the same way and ABC must say
//! satisfiable too. A vote that cannot say no is not a vote.

#![forbid(unsafe_code)]

pub mod aiger;
pub mod cli;

pub mod plan;
pub mod receipt;

/// An error carried to `main`: a message and a non-zero exit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Failed(pub String);

impl std::fmt::Display for Failed {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for Failed {}

impl From<String> for Failed {
    fn from(s: String) -> Failed {
        Failed(s)
    }
}
