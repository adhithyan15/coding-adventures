//! # The kernel: checking hinted RUP, step by step
//!
//! This file is the whole trusted checking argument. Read it top to bottom.
//!
//! ## What a hint buys
//!
//! A clause `C = (l1 v ... v lk)` is **RUP** (reverse unit propagation) with
//! respect to a clause set `F` if making every `li` false and propagating unit
//! clauses in `F` ends in a conflict. A DRAT checker has to *find* that
//! propagation: it keeps watch lists and searches. In LRAT the producer has
//! already found it and writes it down. The **hints** are the ids of the
//! clauses the propagation used, in the order it used them:
//!
//! ```text
//!   assume   l1 = false, ..., lk = false
//!   hint 1:  a clause with exactly one unassigned literal, none true  -> assign it
//!   hint 2:  likewise                                                  -> assign it
//!   ...
//!   last:    a clause whose literals are all false                     -> conflict
//! ```
//!
//! Checking that is one pass over the hint clauses: for each, look at its
//! literals once. No watch lists, no search, no choice. The cost of a step is
//! the total length of its hint clauses, so the whole proof is checked in time
//! linear in the size of the hints it carries. That is why the checker can be
//! so much smaller than a DRAT checker, and it is the point of writing this
//! second one.
//!
//! The argument that a passing step is sound: every clause the checker assigns
//! a literal from is in `F`; so every assigned literal is implied by `F` plus
//! the assumption "`C` is false". Reaching a falsified clause of `F` shows
//! `F` and "`C` is false" cannot both hold, so `F` implies `C`. Adding `C`
//! keeps the clause set equivalent to `F`.
//!
//! ## Strictness
//!
//! Each hint must be **unit** or **falsified**. A hint that is already
//! satisfied, or has two or more unassigned literals, is rejected, as is a
//! hint that names a clause that does not exist (never added, or deleted).
//! The last hint must be the falsified one. Hints after a conflict are
//! rejected too: a producer that wrote them was confused, and a checker
//! should say so.
//!
//! ## Deletion and the end
//!
//! Deleting clauses can only make `F` smaller, so it cannot make a satisfiable
//! formula look unsatisfiable. Deletion matters for speed and for strictness
//! (a hint to a deleted clause is an error). The proof is complete only when
//! it adds the **empty clause**: then `F` implies the empty clause, so the
//! formula has no model. The empty clause **ends** the proof: any step after
//! it, a deletion included, is rejected.
//!
//! ## What can go wrong, and the cost
//!
//! `work` counts literal visits. A hostile proof can repeat one long hint
//! clause many times; the budget cuts that off with `ResourceLimit`, which
//! only ever rejects.

use std::collections::HashMap;

use crate::parse::Step;
use crate::Rejection;

/// What a successful run measured.
pub(crate) struct Counts {
    pub lemmas: usize,
    pub deletions: usize,
    pub hints: usize,
    pub empty_clause_line: usize,
    pub work: u64,
}

/// The assignment: one slot per variable, `0` unassigned, `1` true, `-1`
/// false. Only the variables on the trail are ever non-zero between steps'
/// bookkeeping, so undoing is as cheap as doing.
struct Assignment {
    value: Vec<i8>,
    trail: Vec<i32>,
}

impl Assignment {
    fn new(num_vars: usize) -> Self {
        Assignment {
            value: vec![0; num_vars + 1],
            trail: Vec::new(),
        }
    }

    /// `1` if `lit` is true, `-1` if false, `0` if unassigned.
    fn of(&self, lit: i32) -> i8 {
        let v = self.value[lit.unsigned_abs() as usize];
        if lit < 0 {
            -v
        } else {
            v
        }
    }

    /// Make `lit` true. The caller has checked it is unassigned.
    fn set_true(&mut self, lit: i32) {
        self.value[lit.unsigned_abs() as usize] = if lit < 0 { -1 } else { 1 };
        self.trail.push(lit);
    }

    /// Forget everything: the next step starts from nothing.
    fn clear(&mut self) {
        for lit in self.trail.drain(..) {
            self.value[lit.unsigned_abs() as usize] = 0;
        }
    }
}

/// How a hint clause looks under the current assignment.
enum Look {
    /// Some literal is true: the clause says nothing new.
    Satisfied,
    /// Every literal is false.
    Falsified,
    /// Exactly one distinct literal is unassigned and none is true.
    Unit(i32),
    /// Two or more distinct unassigned literals and none true.
    Open,
}

fn look(a: &Assignment, clause: &[i32], work: &mut u64) -> Look {
    *work += clause.len() as u64 + 1;
    let mut unit: Option<i32> = None;
    let mut open = false;
    for &l in clause {
        match a.of(l) {
            1 => return Look::Satisfied,
            0 if unit == Some(l) => {} // the same literal written twice
            0 if unit.is_none() => unit = Some(l),
            0 => open = true,
            _ => {}
        }
    }
    match (unit, open) {
        (_, true) => Look::Open,
        (Some(l), false) => Look::Unit(l),
        (None, false) => Look::Falsified,
    }
}

/// Check the whole proof. `formula` clauses have ids `1..=formula.len()`.
pub(crate) fn run(
    num_vars: usize,
    formula: Vec<Vec<i32>>,
    steps: &[Step],
    max_work: u64,
) -> Result<Counts, Rejection> {
    let originals = formula.len() as u64;
    let mut db: HashMap<u64, Vec<i32>> = HashMap::with_capacity(formula.len());
    for (i, c) in formula.into_iter().enumerate() {
        db.insert(i as u64 + 1, c);
    }
    let mut a = Assignment::new(num_vars);
    let mut work = 0u64;
    let mut last_id = originals; // the id of the newest clause ever added
    let mut counts = Counts {
        lemmas: 0,
        deletions: 0,
        hints: 0,
        empty_clause_line: 0,
        work: 0,
    };

    for step in steps {
        // The empty clause ends the proof: nothing may follow it, not even a
        // deletion (VER11 section 8.3). A proof with a tail is a proof its
        // producer did not fully understand.
        if counts.empty_clause_line != 0 {
            let line = match step {
                Step::Delete { line, .. } | Step::Add { line, .. } => *line,
            };
            return Err(Rejection::StepAfterEmptyClause {
                line,
                empty_clause_line: counts.empty_clause_line,
            });
        }
        match step {
            Step::Delete { id, ids, line } => {
                // The leading id repeats the newest clause id. Pinning it
                // down keeps the line format unambiguous (VER11 section 8.1).
                if *id != last_id {
                    return Err(Rejection::BadDeleteId {
                        line: *line,
                        found: *id,
                        expected: last_id,
                    });
                }
                for &gone in ids {
                    if db.remove(&gone).is_none() {
                        return Err(Rejection::DeleteUnknown {
                            line: *line,
                            id: gone,
                        });
                    }
                    counts.deletions += 1;
                }
            }
            Step::Add {
                id,
                lits,
                hints,
                line,
            } => {
                let line = *line;
                if *id <= last_id {
                    return Err(Rejection::IdNotIncreasing {
                        line,
                        id: *id,
                        after: last_id,
                    });
                }
                // 1. Assume the new clause false.
                for &l in lits {
                    match a.of(l) {
                        1 => {
                            a.clear();
                            return Err(Rejection::Tautology { line });
                        }
                        0 => a.set_true(-l),
                        _ => {} // a repeated literal
                    }
                }
                work += lits.len() as u64 + 1;
                // 2. Walk the hints.
                let mut conflict = false;
                for (n, h) in hints.iter().enumerate() {
                    if work > max_work {
                        return Err(Rejection::ResourceLimit { line });
                    }
                    let Some(clause) = db.get(h) else {
                        return Err(Rejection::UnknownHint { line, id: *h });
                    };
                    match look(&a, clause, &mut work) {
                        Look::Unit(l) => a.set_true(l),
                        Look::Falsified if n + 1 == hints.len() => conflict = true,
                        Look::Falsified => {
                            return Err(Rejection::HintsAfterConflict { line, id: *h })
                        }
                        Look::Satisfied | Look::Open => {
                            return Err(Rejection::HintNotUnit { line, id: *h });
                        }
                    }
                }
                if work > max_work {
                    return Err(Rejection::ResourceLimit { line });
                }
                if !conflict {
                    return Err(Rejection::NoConflict { line });
                }
                a.clear();
                // 3. The clause is implied: add it (without repeats).
                counts.lemmas += 1;
                counts.hints += hints.len();
                last_id = *id;
                if lits.is_empty() {
                    counts.empty_clause_line = line;
                    counts.work = work;
                    continue; // the next iteration rejects any further step
                }
                let mut stored = lits.clone();
                stored.sort_unstable();
                stored.dedup();
                db.insert(*id, stored);
            }
        }
    }
    if counts.empty_clause_line != 0 {
        Ok(counts)
    } else {
        Err(Rejection::NoEmptyClause)
    }
}
