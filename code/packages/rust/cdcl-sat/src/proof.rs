//! # DRAT proofs: the solver's certificate of UNSAT
//!
//! **VER11 §4.** The solver is not trusted (VER00 §7.5). When it answers
//! UNSAT it can also hand over a **DRAT proof**: every clause it learned, in
//! the order it learned them, every learned clause it threw away, and
//! finally the empty clause. The `drat-check` crate (the trusted kernel)
//! replays the proof against the original formula and accepts only if every
//! learned clause really follows from what came before.
//!
//! ```text
//!   formula                 proof (DRAT text)
//!   p cnf 2 4               1 0          ← learned (x1)
//!   1 2 0                   d 1 2 0      ← deleted (x1 ∨ x2), no longer needed
//!   1 -2 0                  0            ← the empty clause: UNSAT
//!   -1 2 0
//!   -1 -2 0
//! ```
//!
//! The proof is collected **in memory**: the solver stays pure computation,
//! with no capability to write files. Writing [`DratProof::to_drat_text`] to
//! disk is the caller's job.
//!
//! Original clauses are never logged. They are the formula, and the checker
//! reads them from the formula itself.
//!
//! ## LRAT (VER11 section 8)
//!
//! The same refutation can be recorded as an [`LratProof`]: every lemma comes
//! with **hints**, the ids of the clauses that make it RUP, in propagation
//! order. `lrat-check` then verifies each lemma by following the hints, with no
//! search. The hints come from the solver's conflict analysis and are as
//! untrusted as the rest of the proof.

use crate::lit::Lit;

/// One step of a DRAT proof.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProofStep {
    /// A lemma: a clause implied by the formula and the lemmas before it
    /// (checkable by reverse unit propagation). Empty means UNSAT.
    Add(Vec<Lit>),
    /// A clause removed from the solver's database.
    Delete(Vec<Lit>),
}

/// A DRAT proof, in the order the solver produced it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DratProof {
    /// The steps, oldest first.
    pub steps: Vec<ProofStep>,
}

impl DratProof {
    /// Whether the proof ends the way a refutation must: by adding the
    /// empty clause.
    pub fn derives_empty_clause(&self) -> bool {
        self.steps.iter().any(|s| matches!(s, ProofStep::Add(c) if c.is_empty()))
    }

    /// The proof in DRAT text format, one step per line: literals in DIMACS
    /// numbering ended by `0`, deletions prefixed with `d`.
    pub fn to_drat_text(&self) -> String {
        let mut out = String::new();
        for step in &self.steps {
            let lits = match step {
                ProofStep::Add(lits) => lits,
                ProofStep::Delete(lits) => {
                    out.push_str("d ");
                    lits
                }
            };
            for l in lits {
                out.push_str(&l.to_string());
                out.push(' ');
            }
            out.push_str("0\n");
        }
        out
    }
}

// ---------------------------------------------------------------------------
// LRAT: the same refutation with hints (VER11 section 8)
// ---------------------------------------------------------------------------

/// The identity of a clause in an LRAT proof, before the numbering is fixed.
///
/// LRAT numbers the formula's clauses `1..=N` and the proof's clauses from
/// `N + 1`. While the solver runs it does not yet know `N` (more clauses may
/// be added later), so a proof clause is named by its **ordinal** and the
/// final number is chosen when the proof is written out
/// ([`LratProof::to_lrat_text`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ClauseId {
    /// The `n`-th clause given to `add_clause` (1-based): LRAT id `n`.
    Original(u64),
    /// The `k`-th clause the proof adds (0-based): LRAT id `N + 1 + k`.
    Lemma(u64),
}

/// One step of an LRAT proof.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LratStep {
    /// A lemma, with the clauses whose unit propagation refutes it, in order.
    /// Its id is the ordinal of this step among the `Add` steps.
    Add {
        /// The clause.
        lits: Vec<Lit>,
        /// The antecedents (the "hints"), in propagation order; the last
        /// one is the clause that becomes all-false.
        hints: Vec<ClauseId>,
    },
    /// Clauses removed from the solver's database.
    Delete(Vec<ClauseId>),
}

/// An LRAT proof, in the order the solver produced it.
///
/// **Untrusted**, like the solver that writes it: `lrat-check` verifies every
/// hint. The proof is collected in memory (no file I/O), exactly like
/// [`DratProof`].
///
/// ```text
///   formula 1: (x1 x2)  2: (x1 -x2)  3: (-x1 x2)  4: (-x1 -x2)
///
///   Add  (x1)  hints [Original 1, Original 2]   ->  LRAT   5 1 0 1 2 0
///   Add  ()    hints [Lemma 0, Original 3, Original 4]  ->  6 0 5 3 4 0
/// ```
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LratProof {
    /// How many clauses were given to `add_clause`: the `N` of the numbering.
    pub num_original: u64,
    /// The steps, oldest first.
    pub steps: Vec<LratStep>,
    /// How many `Add` steps there are (the next lemma's ordinal).
    lemmas: u64,
}

impl LratProof {
    /// An empty proof for a formula of `num_original` clauses.
    pub fn new(num_original: u64) -> Self {
        LratProof {
            num_original,
            ..LratProof::default()
        }
    }

    /// Record a lemma and return its id.
    pub fn add(&mut self, lits: Vec<Lit>, hints: Vec<ClauseId>) -> ClauseId {
        let id = ClauseId::Lemma(self.lemmas);
        self.lemmas += 1;
        self.steps.push(LratStep::Add { lits, hints });
        id
    }

    /// Record a deletion. Consecutive deletions share one line.
    pub fn delete(&mut self, id: ClauseId) {
        match self.steps.last_mut() {
            Some(LratStep::Delete(ids)) => ids.push(id),
            _ => self.steps.push(LratStep::Delete(vec![id])),
        }
    }

    /// Whether the proof ends the way a refutation must: by adding the
    /// empty clause.
    pub fn derives_empty_clause(&self) -> bool {
        self.steps
            .iter()
            .any(|s| matches!(s, LratStep::Add { lits, .. } if lits.is_empty()))
    }

    /// The number a clause has in the written proof.
    fn number(&self, id: ClauseId) -> u64 {
        match id {
            ClauseId::Original(n) => n,
            ClauseId::Lemma(k) => self.num_original + 1 + k,
        }
    }

    /// The proof in LRAT text format, one step per line:
    /// `id lits 0 hints 0` to add, `last-id d ids 0` to delete, where
    /// `last-id` is the newest clause id so far (the formula's clause count
    /// before any lemma).
    pub fn to_lrat_text(&self) -> String {
        let mut out = String::new();
        let mut last = self.num_original;
        for step in &self.steps {
            match step {
                LratStep::Add { lits, hints } => {
                    last += 1;
                    out.push_str(&last.to_string());
                    for l in lits {
                        out.push(' ');
                        out.push_str(&l.to_string());
                    }
                    out.push_str(" 0");
                    for h in hints {
                        out.push(' ');
                        out.push_str(&self.number(*h).to_string());
                    }
                    out.push_str(" 0\n");
                }
                LratStep::Delete(ids) => {
                    out.push_str(&last.to_string());
                    out.push_str(" d");
                    for id in ids {
                        out.push(' ');
                        out.push_str(&self.number(*id).to_string());
                    }
                    out.push_str(" 0\n");
                }
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lit(d: i64) -> Lit {
        Lit::from_dimacs(d).unwrap()
    }

    #[test]
    fn text_matches_the_module_example() {
        let p = DratProof {
            steps: vec![
                ProofStep::Add(vec![lit(1)]),
                ProofStep::Delete(vec![lit(1), lit(2)]),
                ProofStep::Add(vec![]),
            ],
        };
        assert_eq!(p.to_drat_text(), "1 0\nd 1 2 0\n0\n");
        assert!(p.derives_empty_clause());
        assert!(!DratProof::default().derives_empty_clause());
        assert_eq!(DratProof::default().to_drat_text(), "");
    }

    #[test]
    fn lrat_text_numbers_lemmas_after_the_originals() {
        let mut p = LratProof::new(4);
        let a = p.add(
            vec![lit(1)],
            vec![ClauseId::Original(1), ClauseId::Original(2)],
        );
        assert_eq!(a, ClauseId::Lemma(0));
        p.delete(ClauseId::Original(1));
        p.delete(a);
        let b = p.add(
            vec![],
            vec![a, ClauseId::Original(3), ClauseId::Original(4)],
        );
        assert_eq!(b, ClauseId::Lemma(1));
        assert_eq!(p.to_lrat_text(), "5 1 0 1 2 0\n5 d 1 5 0\n6 0 5 3 4 0\n");
        assert!(p.derives_empty_clause());
        assert!(!LratProof::default().derives_empty_clause());
        assert_eq!(LratProof::default().to_lrat_text(), "");
        assert!(ClauseId::Original(9) < ClauseId::Lemma(0));
    }
}
