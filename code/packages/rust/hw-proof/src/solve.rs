//! # `solve`: one budgeted solve, a DRAT check under the default limits, and the judgement
//!
//! VER18 section 8.4 says this crate re-implements the small solve loop (as `vos-model-sat`
//! does) rather than depending on that program. The pieces, in the shape of its `solve.rs`:
//!
//! ```text
//!   Cnf --solve_cnf--> SolveOut { Unsat | Sat(model) | Unknown, conflicts, drat }
//!   (Cnf, SolveOut) --judge--> Judged::Holds(Evidence)   UNSAT, DRAT accepted, within budget
//!                              Judged::Model(model)      SAT and the model satisfies the CNF
//!                              Err(Failure)              everything else: no pass
//! ```
//!
//! [`judge`] is the **one place** the fail-closed table of VER18 section 6.5 is written:
//!
//! | solver said | checker said | result |
//! |---|---|---|
//! | UNSAT | accepted, `work <= max_check_work` | `Holds` |
//! | UNSAT | accepted, `work > max_check_work` | `HW05` no verdict |
//! | UNSAT | the default work limit ran out | `HW04` (VER18 6.5: a checker limit is not a checked proof) |
//! | UNSAT | rejected (not RUP/RAT, parse error, no empty clause, no proof at all) | `HW04` |
//! | Unknown (conflict budget) | not run | `HW05` |
//! | SAT, model satisfies the CNF | not run | `Model` (the caller replays it) |
//! | SAT, model violates the CNF | not run | internal error |
//!
//! It takes the [`SolveOut`] as a value, so a test can tamper with the proof text between
//! `solve_cnf` and `judge` and watch `HW04` come out. The checker always runs under
//! `drat_check::Limits::default()` and that limit is never raised: a proof the default limits
//! reject is an obligation that is too big, and the remedy is a better encoding.

use crate::error::{Code, Failure};
use crate::limits::Limits;
use cdcl_sat::{write_dimacs, Cnf, Lit, SolveResult, Solver};
use coding_adventures_sha256::Sha256Hasher;
use drat_check::{check_with_limits, Limits as CheckLimits, Rejection};

/// What the solver said.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Verdict {
    /// Unsatisfiable.
    Unsat,
    /// Satisfiable, with the solver's model (one value per variable).
    Sat(Vec<bool>),
    /// The conflict bound ended the solve: no verdict.
    Unknown,
}

/// The outcome of one solve.
#[derive(Clone, Debug)]
pub struct SolveOut {
    /// The verdict.
    pub verdict: Verdict,
    /// Conflicts used.
    pub conflicts: u64,
    /// The DRAT text of an UNSAT answer, when a proof was asked for.
    pub drat: Option<String>,
}

/// Solve `cnf`, stopping after `max_conflicts` conflicts, recording a DRAT proof iff `proof`.
///
/// An `Unknown` answer means "over the conflict budget", never "gave up early": the solver
/// counts the budget down per call.
pub fn solve_cnf(cnf: &Cnf, max_conflicts: u64, proof: bool) -> SolveOut {
    let mut s = if proof {
        Solver::from_cnf_with_proof(cnf)
    } else {
        Solver::from_cnf(cnf)
    };
    s.set_conflict_budget(Some(max_conflicts));
    let verdict = match s.solve() {
        SolveResult::Sat => Verdict::Sat(s.model().to_vec()),
        SolveResult::Unsat => Verdict::Unsat,
        SolveResult::Unknown => Verdict::Unknown,
    };
    let drat = if proof && verdict == Verdict::Unsat {
        s.proof().map(|p| p.to_drat_text())
    } else {
        None
    };
    SolveOut {
        verdict,
        conflicts: s.stats().conflicts,
        drat,
    }
}

/// The result of checking a proof under the default limits.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CheckResult {
    /// Accepted; `work` is `drat-check`'s literal-visit count.
    Accepted {
        /// Work spent.
        work: u64,
    },
    /// The default work limit ran out: the proof may be valid, but not within budget.
    OverLimit,
    /// Rejected, with the checker's reason.
    Rejected(String),
}

/// Check `drat` against `cnf` under `drat_check::Limits::default()`. Never raises a limit.
pub fn check_default(cnf: &Cnf, drat: &str) -> CheckResult {
    check_under(cnf, drat, CheckLimits::default())
}

/// The one call into the checker. Production passes `Limits::default()` (above); only a unit
/// test passes anything else, to reach the over-limit path without a 2^32-work proof.
pub(crate) fn check_under(cnf: &Cnf, drat: &str, limits: CheckLimits) -> CheckResult {
    let dimacs = write_dimacs(cnf);
    match check_with_limits(&dimacs, drat, limits) {
        Ok(a) => CheckResult::Accepted { work: a.work },
        Err(Rejection::ResourceLimit { .. }) => CheckResult::OverLimit,
        Err(e) => CheckResult::Rejected(e.to_string()),
    }
}

/// Whether `model` satisfies every clause of `cnf`, by a plain re-evaluation that trusts
/// neither the solver's flag nor `cdcl-sat`'s own evaluator. A variable the model does not
/// cover counts as false.
pub fn model_satisfies(cnf: &Cnf, model: &[bool]) -> bool {
    cnf.clauses.iter().all(|clause| {
        clause
            .iter()
            .any(|l| model.get(l.var().index()).copied().unwrap_or(false) != l.is_negated())
    })
}

/// The certificate id of VER18 6.3 (and VOS31 7.1):
/// `sha256( u64be(len(DIMACS)) || DIMACS || u64be(len(DRAT)) || DRAT )`, as hex. The length
/// prefixes make the pair unambiguous.
pub fn certificate_id(dimacs: &str, drat: &str) -> String {
    let mut h = Sha256Hasher::new();
    h.update(&(dimacs.len() as u64).to_be_bytes());
    h.update(dimacs.as_bytes());
    h.update(&(drat.len() as u64).to_be_bytes());
    h.update(drat.as_bytes());
    h.hex_digest()
}

/// Uncommitted evidence of an accepted proof (VER18 8.1: gated at `check`, never committed).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Evidence {
    /// Solver conflicts (at most the budget).
    pub conflicts: u64,
    /// `drat-check` work.
    pub check_work: u64,
    /// The certificate id.
    pub certificate: String,
}

/// What [`judge`] concluded when it did not fail.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Judged {
    /// UNSAT with an accepted DRAT, inside the budget.
    Holds(Evidence),
    /// SAT; the model satisfies the CNF. The caller must replay it.
    Model(Vec<bool>),
}

/// Apply the fail-closed table of the module documentation to a solver result.
pub fn judge(cnf: &Cnf, out: &SolveOut, limits: &Limits) -> Result<Judged, Failure> {
    match &out.verdict {
        Verdict::Unknown => Err(Failure::finding(
            Code::Hw05,
            format!(
                "no verdict: the conflict budget of {} was used up ({} conflicts)",
                limits.max_conflicts, out.conflicts
            ),
        )),
        Verdict::Sat(model) => {
            if model_satisfies(cnf, model) {
                Ok(Judged::Model(model.clone()))
            } else {
                Err(Failure::Internal(
                    "the solver reported SAT with a model that violates its own formula"
                        .to_string(),
                ))
            }
        }
        Verdict::Unsat => {
            let Some(drat) = &out.drat else {
                return Err(Failure::finding(
                    Code::Hw04,
                    "the solver reported UNSAT without a DRAT proof",
                ));
            };
            judge_checked(cnf, out, drat, limits, check_default(cnf, drat))
        }
    }
}

/// The checker's answer mapped through the table of VER18 6.5: accepted within `check_work`
/// is a pass; accepted but over the `check_work` budget is `HW05`; **rejected, or over the
/// checker's own limit, is `HW04`** (the obligation is not proved and the limit is never
/// raised).
pub(crate) fn judge_checked(
    cnf: &Cnf,
    out: &SolveOut,
    drat: &str,
    limits: &Limits,
    result: CheckResult,
) -> Result<Judged, Failure> {
    match result {
        CheckResult::Accepted { work } if work <= limits.max_check_work => {
            Ok(Judged::Holds(Evidence {
                conflicts: out.conflicts,
                check_work: work,
                certificate: certificate_id(&write_dimacs(cnf), drat),
            }))
        }
        CheckResult::Accepted { work } => Err(Failure::finding(
            Code::Hw05,
            format!(
                "no verdict: the proof was accepted but needed {work} units of checker work, above the budget {}",
                limits.max_check_work
            ),
        )),
        CheckResult::OverLimit => Err(Failure::finding(
            Code::Hw04,
            "the proof exceeded the checker's default limits, so it is not a checked proof; the obligation is too big for this encoding",
        )),
        CheckResult::Rejected(why) => Err(Failure::finding(
            Code::Hw04,
            format!("the DRAT proof was rejected under the default limits: {why}"),
        )),
    }
}

/// The index of a literal in a table of `2 * num_vars` slots: `2 * var + negated`.
fn slot(l: Lit) -> usize {
    2 * l.var().index() + usize::from(l.is_negated())
}

/// Does **unit propagation alone** refute `cnf`? (VER18 6.6, the `propagation-only` reason.)
///
/// A tiny deterministic routine, independent of the solver, so the committed `collapsed`
/// field depends on no solver: a clause with no literal left is a conflict; a clause with one
/// unassigned literal and no true one forces it; the loop runs to a fixed point. No decision
/// is ever made.
///
/// ```text
///   x          (unit)
///   -x v y     x is true, so -x is false: y is forced
///   -y         y is true, -y is false: the clause is empty: REFUTED
/// ```
pub fn propagation_refutes(cnf: &Cnf) -> bool {
    let nv = cnf.num_vars;
    // value[slot(l)]: 1 when `l` is true, -1 when false, 0 when unknown.
    let mut value = vec![0i8; 2 * nv];
    // watching[slot(l)]: the clauses containing NOT(l): the ones `l` becoming true can shorten.
    let mut watching: Vec<Vec<usize>> = vec![Vec::new(); 2 * nv];
    for (ci, clause) in cnf.clauses.iter().enumerate() {
        for &l in clause {
            watching[slot(!l)].push(ci);
        }
    }
    let mut queue: Vec<Lit> = Vec::new();
    // Look at one clause: `Err` is a conflict, a forced literal is queued.
    let examine = |ci: usize, value: &[i8], queue: &mut Vec<Lit>| -> Result<(), ()> {
        let mut free: Option<Lit> = None;
        let mut free_count = 0;
        for &l in &cnf.clauses[ci] {
            match value[slot(l)] {
                1 => return Ok(()),
                0 => {
                    free = Some(l);
                    free_count += 1;
                }
                _ => {}
            }
        }
        match (free_count, free) {
            (0, _) => Err(()),
            (1, Some(l)) => {
                queue.push(l);
                Ok(())
            }
            _ => Ok(()),
        }
    };
    for ci in 0..cnf.clauses.len() {
        if examine(ci, &value, &mut queue).is_err() {
            return true;
        }
    }
    while let Some(l) = queue.pop() {
        match value[slot(l)] {
            1 => continue,
            -1 => return true,
            _ => {}
        }
        value[slot(l)] = 1;
        value[slot(!l)] = -1;
        for &ci in &watching[slot(l)] {
            if examine(ci, &value, &mut queue).is_err() {
                return true;
            }
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lit(v: i64) -> Lit {
        Lit::from_dimacs(v).unwrap()
    }

    fn cnf(nv: usize, clauses: &[&[i64]]) -> Cnf {
        let mut c = Cnf::new(nv);
        for cl in clauses {
            let ls: Vec<Lit> = cl.iter().map(|&v| lit(v)).collect();
            c.add_clause(&ls);
        }
        c
    }

    /// Every sign pattern over two variables: unsatisfiable, and not by propagation alone.
    fn four() -> Cnf {
        cnf(2, &[&[1, 2], &[1, -2], &[-1, 2], &[-1, -2]])
    }

    #[test]
    fn a_checker_limit_is_hw04_and_the_check_work_budget_is_hw05() {
        let f = four();
        let l = Limits::ROUTE;
        let out = solve_cnf(&f, 1000, true);
        let drat = out.drat.clone().unwrap();
        let judged = |r| judge_checked(&f, &out, &drat, &l, r);
        // VER18 6.5: rejected, or over the checker's own limit -> HW04.
        assert_eq!(
            judged(CheckResult::OverLimit).unwrap_err().code(),
            Some(Code::Hw04)
        );
        assert_eq!(
            judged(CheckResult::Rejected("x".into()))
                .unwrap_err()
                .code(),
            Some(Code::Hw04)
        );
        // Accepted, but above the `check_work` budget -> HW05; at the budget it holds.
        let tight = Limits {
            max_check_work: 10,
            ..l
        };
        let e =
            judge_checked(&f, &out, &drat, &tight, CheckResult::Accepted { work: 11 }).unwrap_err();
        assert_eq!(e.code(), Some(Code::Hw05));
        assert!(matches!(
            judge_checked(&f, &out, &drat, &tight, CheckResult::Accepted { work: 10 }),
            Ok(Judged::Holds(_))
        ));
    }

    #[test]
    fn a_small_unsat_is_accepted_and_over_budget_work_is_no_verdict() {
        let f = four();
        let out = solve_cnf(&f, 1000, true);
        assert_eq!(out.verdict, Verdict::Unsat);
        let drat = out.drat.clone().unwrap();
        assert!(matches!(
            check_default(&f, &drat),
            CheckResult::Accepted { .. }
        ));
        let mut l = Limits::ROUTE;
        assert!(matches!(judge(&f, &out, &l), Ok(Judged::Holds(_))));
        // The proof is valid but costs more checker work than the budget allows.
        l.max_check_work = 0;
        let e = judge(&f, &out, &l).unwrap_err();
        assert_eq!(e.code(), Some(Code::Hw05));
    }

    #[test]
    fn a_work_limit_of_one_is_over_limit() {
        let f = four();
        let out = solve_cnf(&f, 1000, true);
        let drat = out.drat.unwrap();
        let tiny = CheckLimits {
            max_vars: 16,
            max_work: 1,
        };
        assert_eq!(check_under(&f, &drat, tiny), CheckResult::OverLimit);
    }

    #[test]
    fn a_wrong_proof_is_rejected_and_a_missing_proof_is_hw04() {
        let f = four();
        assert!(matches!(
            check_default(&f, "1 0\n"),
            CheckResult::Rejected(_)
        ));
        let mut out = solve_cnf(&f, 1000, true);
        out.drat = Some("1 0\n".to_string());
        assert_eq!(
            judge(&f, &out, &Limits::ROUTE).unwrap_err().code(),
            Some(Code::Hw04)
        );
        out.drat = None;
        assert_eq!(
            judge(&f, &out, &Limits::ROUTE).unwrap_err().code(),
            Some(Code::Hw04)
        );
    }

    #[test]
    fn unknown_and_a_lying_sat_are_handled() {
        let f = four();
        let unk = SolveOut {
            verdict: Verdict::Unknown,
            conflicts: 7,
            drat: None,
        };
        assert_eq!(
            judge(&f, &unk, &Limits::ROUTE).unwrap_err().code(),
            Some(Code::Hw05)
        );
        let lie = SolveOut {
            verdict: Verdict::Sat(vec![false, false, false]),
            conflicts: 0,
            drat: None,
        };
        assert!(matches!(
            judge(&f, &lie, &Limits::ROUTE),
            Err(Failure::Internal(_))
        ));
        let sat = cnf(2, &[&[1], &[-2]]);
        let out = solve_cnf(&sat, 10, false);
        let Verdict::Sat(m) = &out.verdict else {
            panic!("expected SAT")
        };
        assert!(model_satisfies(&sat, m));
        assert!(matches!(
            judge(&sat, &out, &Limits::ROUTE),
            Ok(Judged::Model(_))
        ));
        assert!(model_satisfies(&cnf(1, &[&[-1]]), &[]));
    }

    #[test]
    fn propagation_refutes_only_what_propagation_can() {
        assert!(!propagation_refutes(&four()));
        assert!(propagation_refutes(&cnf(1, &[&[1], &[-1]])));
        assert!(propagation_refutes(&cnf(2, &[&[1], &[-1, 2], &[-2]])));
        assert!(propagation_refutes(&cnf(1, &[&[]])));
        assert!(!propagation_refutes(&cnf(2, &[&[1, 2]])));
        assert!(!propagation_refutes(&cnf(0, &[])));
        // A unit queued twice is the second time a no-op.
        assert!(!propagation_refutes(&cnf(2, &[&[1], &[1, 2], &[1, -2]])));
        // A tautological unit chain whose forced literal was already forced the other way.
        assert!(propagation_refutes(&cnf(2, &[&[1], &[-1, 2], &[-1, -2]])));
    }

    #[test]
    fn the_certificate_id_depends_on_both_texts() {
        let a = certificate_id("p cnf 1 0\n", "");
        assert_ne!(a, certificate_id("p cnf 2 0\n", ""));
        assert_ne!(a, certificate_id("p cnf 1 0\n", "0\n"));
        assert_eq!(a, certificate_id("p cnf 1 0\n", ""));
    }
}
