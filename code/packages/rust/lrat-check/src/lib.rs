//! # `lrat-check` — a second, separately written checker for SAT proofs
//!
//! **VER11 part 3** (section 8 of `code/specs/VER11-drat-proofs.md`). When a
//! hardware-proof row says "this miter is UNSAT", the evidence is a
//! certificate from the solver. [`drat-check`](../drat_check) accepts a DRAT
//! certificate; this crate accepts an **LRAT** certificate for the same
//! formula. If both accept, a false UNSAT would need the solver to be wrong
//! *and* two separately written checkers to be wrong in the same way.
//!
//! The kernel and the readers are written independently of `drat-check`. One
//! input is still common to both: in `hw-proof` both checkers are handed the
//! same formula text, produced by `cdcl_sat::write_dimacs`, an untrusted
//! serializer. A wrong serializer is a limit this pair cannot see.
//!
//! That is a smaller risk, not no risk: the open assumption
//! `tcb.drat.checker-correct` stays open until an external checker also
//! agrees. Evidence rung: this crate raises the confidence in a certificate,
//! it does not change what the certificate is evidence of.
//!
//! ## What is different from `drat-check`
//!
//! | | `drat-check` | `lrat-check` |
//! |---|---|---|
//! | certificate | DRAT: clauses only | LRAT: clauses **plus hints** |
//! | finds the propagation | itself, with watch lists | reads it from the hints |
//! | cost of a step | search | the length of its hint clauses |
//! | extension | RAT | none (RUP only; RAT hints are refused) |
//! | code shared | none | none |
//! | DIMACS reader | its own | its own, single-pass, stricter (no `%`, comments only between clauses) |
//!
//! It depends on nothing, not on `drat-check`, not on the solver, not on any
//! crate. Its DIMACS reader and LRAT reader are its own (`parse.rs`), and its
//! kernel is `check.rs`. A proof ends at the empty clause: any step after it
//! is rejected.
//!
//! ## The certificate
//!
//! ```text
//!   formula                      proof (LRAT text)
//!   p cnf 2 4                    5 1 0 1 2 0     clause 5 = (x1); hints 1, 2
//!   1 2 0      clause 1          6 0 5 3 4 0     the empty clause; hints 5, 3, 4
//!   1 -2 0     clause 2          6 d 1 2 0       delete clauses 1 and 2
//!   -1 2 0     clause 3
//!   -1 -2 0    clause 4
//! ```
//!
//! ## Usage
//!
//! ```
//! let formula = "p cnf 2 4\n1 2 0\n1 -2 0\n-1 2 0\n-1 -2 0\n";
//! let proof = "5 1 0 1 2 0\n6 0 5 3 4 0\n";
//! let ok = lrat_check::check(formula, proof).unwrap();
//! assert_eq!(ok.lemmas, 2);
//!
//! // Cut the hints short and the step is not a proof of anything.
//! let err = lrat_check::check(formula, "5 1 0 1 0\n6 0 5 3 4 0\n").unwrap_err();
//! assert!(err.to_string().contains("conflict"));
//! ```
//!
//! ## Hostile input
//!
//! Both inputs are untrusted bytes. The checker never panics on them and
//! spends bounded memory and time: see [`Limits`].
//!
//! ```text
//!   formula + LRAT ──► lrat-check ──► Accepted / Rejection
//! ```

#![warn(missing_docs)]
#![warn(rust_2018_idioms)]
#![forbid(unsafe_code)]

mod check;
mod parse;

use std::fmt;

/// The most variables any limit may allow: 2^30, so a literal fits an `i32`.
pub const MAX_VAR_LIMIT: usize = 1 << 30;

/// Default cap on variable indices: 2^20, the same as `drat-check`. The
/// assignment table costs one byte per variable, so hostile input can make the
/// checker allocate about a megabyte before it checks anything.
pub const DEFAULT_MAX_VARS: usize = 1 << 20;

/// Default cap on the clauses of the formula, and separately on the clauses
/// the proof adds: 2^24.
pub const DEFAULT_MAX_CLAUSES: usize = 1 << 24;

/// Default work budget, in literal visits: 2^32, the same as `drat-check`.
pub const DEFAULT_MAX_WORK: u64 = 1 << 32;

/// Bounds on what a check may cost. Running into any of them only rejects.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limits {
    /// Highest variable index accepted (capped at [`MAX_VAR_LIMIT`]).
    pub max_vars: usize,
    /// Most clauses in the formula, and most clauses the proof may add.
    pub max_clauses: usize,
    /// Most work, in literal visits, before the check gives up and rejects.
    pub max_work: u64,
}

impl Default for Limits {
    fn default() -> Self {
        Limits {
            max_vars: DEFAULT_MAX_VARS,
            max_clauses: DEFAULT_MAX_CLAUSES,
            max_work: DEFAULT_MAX_WORK,
        }
    }
}

/// A proof that passed: the checker accepted a refutation of the formula as
/// read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Accepted {
    /// Clauses checked and added, the empty clause included.
    pub lemmas: usize,
    /// Clauses deleted before the empty clause (none may follow it).
    pub deletions: usize,
    /// Hint clauses visited, over all checked lemmas.
    pub hints: usize,
    /// Proof line of the empty clause.
    pub empty_clause_line: usize,
    /// Work spent, in literal visits (compare [`Limits::max_work`]).
    pub work: u64,
}

/// Why a proof was not accepted. Line numbers are 1-based.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Rejection {
    /// The formula is not strict DIMACS CNF.
    Formula {
        /// Line of the problem.
        line: usize,
        /// What is wrong.
        message: String,
    },
    /// The proof is not LRAT text.
    Syntax {
        /// Line of the problem.
        line: usize,
        /// What is wrong.
        message: String,
    },
    /// The proof ends inside a step (a missing `0`).
    Truncated {
        /// The last line.
        line: usize,
    },
    /// A proof literal names a variable above the limit.
    VarOverLimit {
        /// Line of the literal.
        line: usize,
        /// The literal as written (truncated for display).
        literal: String,
        /// The limit.
        limit: usize,
    },
    /// A negative hint: the RAT extension, which this checker does not do.
    RatHint {
        /// Line of the hint.
        line: usize,
    },
    /// A clause id is not above every earlier id (and the formula's count).
    IdNotIncreasing {
        /// Line of the step.
        line: usize,
        /// The id written.
        id: u64,
        /// The newest id so far.
        after: u64,
    },
    /// A hint names a clause that was never added or was deleted.
    UnknownHint {
        /// Line of the step.
        line: usize,
        /// The hint.
        id: u64,
    },
    /// A hint is neither unit nor falsified under the propagation so far.
    HintNotUnit {
        /// Line of the step.
        line: usize,
        /// The hint.
        id: u64,
    },
    /// A hint is falsified but more hints follow it.
    HintsAfterConflict {
        /// Line of the step.
        line: usize,
        /// The falsified hint.
        id: u64,
    },
    /// The hints ran out without a falsified clause.
    NoConflict {
        /// Line of the step.
        line: usize,
    },
    /// An added clause contains a literal and its negation.
    Tautology {
        /// Line of the step.
        line: usize,
    },
    /// A deletion line does not start with the newest clause id.
    BadDeleteId {
        /// Line of the step.
        line: usize,
        /// The id written.
        found: u64,
        /// The newest id so far.
        expected: u64,
    },
    /// A deletion names a clause that is not present.
    DeleteUnknown {
        /// Line of the step.
        line: usize,
        /// The id.
        id: u64,
    },
    /// The proof never adds the empty clause.
    NoEmptyClause,
    /// A step follows the empty clause. A proof ends at the empty clause.
    StepAfterEmptyClause {
        /// Line of the first step after it.
        line: usize,
        /// Line of the empty clause.
        empty_clause_line: usize,
    },
    /// The work budget ran out. The proof may be valid; it was not shown to
    /// be within the budget.
    ResourceLimit {
        /// Line of the step being checked.
        line: usize,
    },
}

impl fmt::Display for Rejection {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Rejection::Formula { line, message } => write!(f, "formula line {line}: {message}"),
            Rejection::Syntax { line, message } => write!(f, "proof line {line}: {message}"),
            Rejection::Truncated { line } => {
                write!(f, "proof line {line}: proof ends inside a step (truncated)")
            }
            Rejection::VarOverLimit {
                line,
                literal,
                limit,
            } => {
                write!(
                    f,
                    "proof line {line}: literal {literal} exceeds the variable limit {limit}"
                )
            }
            Rejection::RatHint { line } => {
                write!(
                    f,
                    "proof line {line}: negative hint (RAT) is not supported; only RUP hints are"
                )
            }
            Rejection::IdNotIncreasing { line, id, after } => {
                write!(
                    f,
                    "proof line {line}: clause id {id} is not above the newest id {after}"
                )
            }
            Rejection::UnknownHint { line, id } => {
                write!(f, "proof line {line}: hint {id} names a clause that is not present (never added, or deleted)")
            }
            Rejection::HintNotUnit { line, id } => {
                write!(
                    f,
                    "proof line {line}: hint {id} is neither unit nor falsified"
                )
            }
            Rejection::HintsAfterConflict { line, id } => {
                write!(
                    f,
                    "proof line {line}: hint {id} is already a conflict but more hints follow"
                )
            }
            Rejection::NoConflict { line } => {
                write!(
                    f,
                    "proof line {line}: the hints end without reaching a conflict"
                )
            }
            Rejection::Tautology { line } => {
                write!(f, "proof line {line}: added clause is a tautology")
            }
            Rejection::BadDeleteId {
                line,
                found,
                expected,
            } => {
                write!(f, "proof line {line}: deletion starts with id {found}, expected the newest id {expected}")
            }
            Rejection::DeleteUnknown { line, id } => {
                write!(
                    f,
                    "proof line {line}: deletion of clause {id}, which is not present"
                )
            }
            Rejection::NoEmptyClause => write!(f, "the proof never derives the empty clause"),
            Rejection::StepAfterEmptyClause {
                line,
                empty_clause_line,
            } => write!(
                f,
                "proof line {line}: a step follows the empty clause (line {empty_clause_line}); a proof ends there"
            ),
            Rejection::ResourceLimit { line } => {
                write!(
                    f,
                    "proof line {line}: work budget exhausted while checking this step"
                )
            }
        }
    }
}

impl std::error::Error for Rejection {}

/// Check an LRAT `proof` against a DIMACS `formula`, with the default
/// [`Limits`]. Both may be `&str`, `&[u8]`, `String` or `Vec<u8>`.
pub fn check(formula: impl AsRef<[u8]>, proof: impl AsRef<[u8]>) -> Result<Accepted, Rejection> {
    check_with_limits(formula, proof, Limits::default())
}

/// Check within `limits`: variable indices above `limits.max_vars` (itself
/// capped at [`MAX_VAR_LIMIT`]) and clause counts above `limits.max_clauses`
/// are rejected, and so is a proof whose check needs more than
/// `limits.max_work`.
pub fn check_with_limits(
    formula: impl AsRef<[u8]>,
    proof: impl AsRef<[u8]>,
    limits: Limits,
) -> Result<Accepted, Rejection> {
    let limits = Limits {
        max_vars: limits.max_vars.min(MAX_VAR_LIMIT),
        ..limits
    };
    let f = parse::parse_formula(formula.as_ref(), &limits)?;
    let steps = parse::parse_proof(proof.as_ref(), &limits)?;
    // Size the assignment for every variable either input mentions.
    let proof_vars = steps
        .iter()
        .filter_map(|s| match s {
            parse::Step::Add { lits, .. } => lits.iter().map(|l| l.unsigned_abs() as usize).max(),
            parse::Step::Delete { .. } => None,
        })
        .max()
        .unwrap_or(0);
    let num_vars = f.num_vars.max(proof_vars);
    let c = check::run(num_vars, f.clauses, &steps, limits.max_work)?;
    Ok(Accepted {
        lemmas: c.lemmas,
        deletions: c.deletions,
        hints: c.hints,
        empty_clause_line: c.empty_clause_line,
        work: c.work,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const XOR_UNSAT: &str = "p cnf 2 4\n1 2 0\n1 -2 0\n-1 2 0\n-1 -2 0\n";
    const GOOD: &str = "c proof\n5 1 0 1 2 0\n5 d 1 0\n6 0 5 3 4 0\n";

    #[test]
    fn accepts_and_reports() {
        let ok = check(XOR_UNSAT, GOOD).unwrap();
        assert_eq!(
            ok,
            Accepted {
                lemmas: 2,
                deletions: 1,
                hints: 5,
                empty_clause_line: 4,
                work: ok.work
            }
        );
        assert!(ok.work > 0);
        let tight = Limits {
            max_work: ok.work - 1,
            ..Limits::default()
        };
        assert_eq!(
            check_with_limits(XOR_UNSAT, GOOD, tight),
            Err(Rejection::ResourceLimit { line: 4 })
        );
        // bytes and owned strings are inputs too
        let owned: Vec<u8> = GOOD.into();
        assert!(check(XOR_UNSAT.as_bytes(), owned).is_ok());
    }

    #[test]
    fn proof_variables_beyond_the_formula_and_the_limit() {
        // x5 is not in the formula: the table is grown for it. The lemma
        // (x5) is not RUP, but the empty-hint check on it fails cleanly.
        assert_eq!(
            check(XOR_UNSAT, "5 5 0 0\n"),
            Err(Rejection::NoConflict { line: 1 })
        );
        assert!(matches!(
            check_with_limits(
                XOR_UNSAT,
                "5 5 0 0\n",
                Limits {
                    max_vars: 4,
                    ..Limits::default()
                }
            ),
            Err(Rejection::VarOverLimit { .. })
        ));
        // the limit itself is capped so literals fit an i32
        let huge = Limits {
            max_vars: usize::MAX,
            ..Limits::default()
        };
        assert!(check_with_limits(XOR_UNSAT, "5 1 0 1 2 0\n6 0 5 3 4 0\n", huge).is_ok());
    }

    #[test]
    fn rejections_display() {
        let all = [
            Rejection::Formula {
                line: 1,
                message: "m".into(),
            },
            Rejection::Syntax {
                line: 2,
                message: "m".into(),
            },
            Rejection::Truncated { line: 3 },
            Rejection::VarOverLimit {
                line: 4,
                literal: "9".into(),
                limit: 5,
            },
            Rejection::RatHint { line: 5 },
            Rejection::IdNotIncreasing {
                line: 6,
                id: 3,
                after: 4,
            },
            Rejection::UnknownHint { line: 7, id: 8 },
            Rejection::HintNotUnit { line: 8, id: 9 },
            Rejection::HintsAfterConflict { line: 9, id: 1 },
            Rejection::NoConflict { line: 10 },
            Rejection::Tautology { line: 11 },
            Rejection::BadDeleteId {
                line: 12,
                found: 2,
                expected: 3,
            },
            Rejection::DeleteUnknown { line: 13, id: 4 },
            Rejection::NoEmptyClause,
            Rejection::ResourceLimit { line: 14 },
            Rejection::StepAfterEmptyClause {
                line: 15,
                empty_clause_line: 14,
            },
        ];
        let shown: Vec<String> = all.iter().map(|r| r.to_string()).collect();
        for (r, s) in all.iter().zip(&shown) {
            assert!(!s.is_empty(), "{r:?}");
        }
        assert!(shown[4].contains("RAT"));
        assert!(shown[2].contains("truncated"));
        assert!(shown[13].contains("empty clause"));
        assert!(shown[14].contains("budget"));
        assert!(shown[6].contains("line 7"));
        assert!(shown[15].contains("follows the empty clause"));
    }
}
