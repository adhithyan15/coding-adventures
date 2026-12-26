//! The kernel's contract, pinned down from outside.
//!
//! `check.rs` is the trusted part of this crate, so its tests live here, in
//! this crate, and do not lean on the solver's tests to cover it. Two kinds:
//!
//! 1. **Explicit contract cases.** The shapes a lazy or buggy `look` would get
//!    wrong: hint clauses longer than three literals with two unassigned
//!    literals (open, not unit), and a hint list that ends on a unit instead
//!    of a conflict (no conflict, whatever the lemma's length).
//! 2. **A guided differential fuzz.** Random small CNFs (clauses up to ten
//!    literals, repeated literals, tautologies), lemmas of up to seven
//!    literals, and hint chains found by an *independent evaluator written in
//!    this file*, so most steps really do pass. Then near-miss mutations of
//!    those chains (drop, swap, repeat, replace a hint; change the lemma).
//!    Two oracles run on every step:
//!    * the evaluator's own verdict must equal the checker's verdict;
//!    * a brute-force model enumeration (at most 9 variables): every accepted
//!      lemma must be true in every model of the formula, and an accepted
//!      empty clause means the formula has no model at all.

use lrat_check::{check, Rejection};
use std::collections::BTreeMap;

// ---------------------------------------------------------------- contract

fn dimacs(nv: usize, clauses: &[Vec<i32>]) -> String {
    let mut s = format!("p cnf {nv} {}\n", clauses.len());
    for c in clauses {
        for l in c {
            s.push_str(&format!("{l} "));
        }
        s.push_str("0\n");
    }
    s
}

#[test]
fn a_hint_list_ending_on_a_unit_is_no_conflict() {
    // The lemma has 1 to 8 literals; the one clause of the formula
    // becomes unit under the assumption, and the hints end there.
    for k in 1..=8i32 {
        let lemma: Vec<i32> = (1..=k).collect();
        let clause: Vec<i32> = (1..=k + 1).collect(); // one extra literal: x_{k+1}
        let f = dimacs(k as usize + 1, &[clause]);
        let lits: String = lemma.iter().map(|l| format!("{l} ")).collect();
        let proof = format!("2 {lits}0 1 0\n");
        assert_eq!(
            check(&f, &proof),
            Err(Rejection::NoConflict { line: 1 }),
            "k={k}"
        );
    }
    // After a unit, a further unit is still not a conflict.
    let f = "p cnf 4 2\n1 2 3 0\n-3 4 1 0\n";
    assert_eq!(
        check(f, "3 1 2 0 1 2 0\n"),
        Err(Rejection::NoConflict { line: 1 })
    );
}

#[test]
fn a_hint_clause_with_two_unassigned_literals_is_not_unit_at_any_length() {
    // A clause of `len` literals; `i` and `j` are its two unassigned
    // positions (fresh variables), every other position repeats a literal of
    // the lemma, which the assumption makes false. All pairs, lengths 3..=12
    // (a threshold in `look` that only bites past some length is caught by
    // going well beyond the lengths real producers write).
    for len in 3..=12usize {
        for i in 0..len {
            for j in i + 1..len {
                let mut clause = Vec::new();
                let mut lemma = Vec::new();
                let mut fresh = (len + 1) as i32;
                for p in 0..len {
                    if p == i || p == j {
                        clause.push(fresh);
                        fresh += 1;
                    } else {
                        let l = lemma.len() as i32 + 1;
                        lemma.push(l);
                        clause.push(l);
                    }
                }
                let f = dimacs(fresh as usize, &[clause.clone()]);
                let lits: String = lemma.iter().map(|l| format!("{l} ")).collect();
                let proof = format!("2 {lits}0 1 0\n");
                assert_eq!(
                    check(&f, &proof),
                    Err(Rejection::HintNotUnit { line: 1, id: 1 }),
                    "clause {clause:?} lemma {lemma:?}"
                );
            }
        }
    }
}

#[test]
fn a_tautological_hint_clause_is_open_not_unit_not_satisfied() {
    // (x1 -x1 x2) is a tautology, true in every *total* assignment, but the
    // checker works on a *partial* one. Under the assumption -x2 the
    // literals x1 and -x1 are both unassigned and distinct, and x2 is false:
    // two distinct unassigned literals and none true is `Open`, so the hint
    // is refused as not unit. (It is not `Satisfied` either: neither x1 nor
    // -x1 has a value.) Same verdict as for any other clause with two free
    // literals; nothing special is made of tautologies.
    let f = "p cnf 2 1\n1 -1 2 0\n";
    assert_eq!(
        check(f, "2 2 0 1 0\n"),
        Err(Rejection::HintNotUnit { line: 1, id: 1 })
    );
}

#[test]
fn a_repeated_unassigned_literal_in_a_long_clause_is_still_unit() {
    // (x1 x2 x3 x3 x3 x4) under -x1 -x2 -x4: x3 is the one unassigned
    // literal, written three times. Unit, so hint 1 is fine; then (-x3) is
    // falsified. The lemma (x1 x2 x4) is accepted (and the proof then still
    // lacks its empty clause).
    let f = "p cnf 4 2\n1 2 3 3 3 4 0\n-3 0\n";
    assert_eq!(check(f, "3 1 2 4 0 1 2 0\n"), Err(Rejection::NoEmptyClause));
}

#[test]
fn a_satisfied_hint_is_rejected_at_any_length() {
    // (x1 x2 x3 x4 x5), lemma (x1 x2 x3 x4 -x5)? The assumption makes x5 true:
    // the hint is satisfied, not unit.
    let f = "p cnf 5 1\n1 2 3 4 5 0\n";
    assert_eq!(
        check(f, "2 1 2 3 4 -5 0 1 0\n"),
        Err(Rejection::HintNotUnit { line: 1, id: 1 })
    );
}

// --------------------------------------------------------- guided fuzz

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn below(&mut self, n: u64) -> u64 {
        (self.next() >> 11) % n
    }
    fn lit(&mut self, nv: u64) -> i32 {
        let v = 1 + self.below(nv) as i32;
        if self.below(2) == 0 {
            v
        } else {
            -v
        }
    }
}

type Db = BTreeMap<u64, Vec<i32>>;

/// Value of a literal under a per-variable table (index = variable).
fn val(vals: &[i8], lit: i32) -> i8 {
    let v = vals[lit.unsigned_abs() as usize];
    if lit > 0 {
        v
    } else {
        -v
    }
}

#[derive(PartialEq)]
enum Status {
    Sat,
    Falsified,
    Unit(i32),
    Open,
}

/// The evaluator's own reading of a clause (by counting, not by scanning with
/// early exits, so it is built differently from the kernel's `look`).
fn status(vals: &[i8], clause: &[i32]) -> Status {
    let mut unassigned: Vec<i32> = clause
        .iter()
        .copied()
        .filter(|&l| val(vals, l) == 0)
        .collect();
    unassigned.sort_unstable();
    unassigned.dedup();
    if clause.iter().any(|&l| val(vals, l) == 1) {
        Status::Sat
    } else {
        match unassigned.len() {
            0 => Status::Falsified,
            1 => Status::Unit(unassigned[0]),
            _ => Status::Open,
        }
    }
}

/// Set the lemma's literals false. `None` if the lemma is a tautology.
fn assume_false(nv: usize, lemma: &[i32]) -> Option<Vec<i8>> {
    let mut vals = vec![0i8; nv + 1];
    for &l in lemma {
        match val(&vals, l) {
            1 => return None,
            0 => vals[l.unsigned_abs() as usize] = if l > 0 { -1 } else { 1 },
            _ => {}
        }
    }
    Some(vals)
}

/// The evaluator's verdict on a step: would a strict LRAT checker accept
/// `lemma` with `hints` against the clauses in `db`?
fn accepts(nv: usize, db: &Db, lemma: &[i32], hints: &[u64]) -> bool {
    let Some(mut vals) = assume_false(nv, lemma) else {
        return false;
    };
    for (n, h) in hints.iter().enumerate() {
        let Some(clause) = db.get(h) else {
            return false;
        };
        match status(&vals, clause) {
            Status::Unit(l) => vals[l.unsigned_abs() as usize] = if l > 0 { 1 } else { -1 },
            Status::Falsified => return n + 1 == hints.len(),
            Status::Sat | Status::Open => return false,
        }
    }
    false
}

/// A hint chain for `lemma`, found by propagation over the clauses in a
/// random order. `None` if propagation reaches no conflict.
fn find_chain(rng: &mut Rng, nv: usize, db: &Db, lemma: &[i32]) -> Option<Vec<u64>> {
    let mut vals = assume_false(nv, lemma)?;
    let mut order: Vec<u64> = db.keys().copied().collect();
    for i in (1..order.len()).rev() {
        order.swap(i, rng.below(i as u64 + 1) as usize);
    }
    let mut chain = Vec::new();
    loop {
        let mut progressed = false;
        for &id in &order {
            match status(&vals, &db[&id]) {
                Status::Falsified => {
                    chain.push(id);
                    return Some(chain);
                }
                Status::Unit(l) => {
                    vals[l.unsigned_abs() as usize] = if l > 0 { 1 } else { -1 };
                    chain.push(id);
                    progressed = true;
                    break;
                }
                Status::Sat | Status::Open => {}
            }
        }
        if !progressed {
            return None;
        }
    }
}

fn models(nv: usize, clauses: &[Vec<i32>]) -> Vec<u32> {
    (0..1u32 << nv)
        .filter(|m| {
            clauses.iter().all(|c| {
                c.iter()
                    .any(|&l| ((m >> (l.unsigned_abs() - 1)) & 1 == 1) == (l > 0))
            })
        })
        .collect()
}

fn holds(m: u32, clause: &[i32]) -> bool {
    clause
        .iter()
        .any(|&l| ((m >> (l.unsigned_abs() - 1)) & 1 == 1) == (l > 0))
}

fn step_line(id: u64, lemma: &[i32], hints: &[u64]) -> String {
    let mut s = format!("{id} ");
    for l in lemma {
        s.push_str(&format!("{l} "));
    }
    s.push_str("0 ");
    for h in hints {
        s.push_str(&format!("{h} "));
    }
    s.push_str("0\n");
    s
}

#[derive(Default)]
struct Tally {
    formulas: u32,
    unsat_formulas: u32,
    steps: u32,
    guided_accepted: u32,
    mutants: u32,
    mutants_accepted: u32,
    mutants_rejected: u32,
    long_lemma_accepted: u32,
    empty_accepted: u32,
}

/// Mutate a hint chain or a lemma into a near miss.
fn mutate(rng: &mut Rng, nv: usize, max_id: u64, lemma: &mut Vec<i32>, hints: &mut Vec<u64>) {
    match rng.below(10) {
        0 if !hints.is_empty() => {
            hints.pop();
        }
        1 if !hints.is_empty() => {
            let i = rng.below(hints.len() as u64) as usize;
            hints.remove(i);
        }
        2 if hints.len() >= 2 => {
            let i = rng.below(hints.len() as u64 - 1) as usize;
            hints.swap(i, i + 1);
        }
        3 if !hints.is_empty() => {
            let i = rng.below(hints.len() as u64) as usize;
            let h = hints[i];
            hints.insert(i, h);
        }
        4 => hints.push(1 + rng.below(max_id)),
        5 if !hints.is_empty() => {
            let i = rng.below(hints.len() as u64) as usize;
            hints[i] = 1 + rng.below(max_id + 1); // sometimes an id that does not exist yet
        }
        6 if !lemma.is_empty() => {
            let i = rng.below(lemma.len() as u64) as usize;
            lemma.remove(i);
        }
        7 if lemma.len() < 8 => lemma.push(rng.lit(nv as u64)),
        8 if !lemma.is_empty() => {
            let i = rng.below(lemma.len() as u64) as usize;
            lemma[i] = -lemma[i];
        }
        _ => hints.reverse(),
    }
}

fn run_fuzz(seed: u64, trials: u32) -> Tally {
    let mut rng = Rng(seed);
    let mut t = Tally::default();
    for _ in 0..trials {
        // ---- a random formula over at most 9 variables
        let nv = 3 + rng.below(7) as usize;
        let dense = rng.below(2) == 0;
        let nc = if dense {
            nv + rng.below(5 * nv as u64) as usize
        } else {
            2 + rng.below(3 * nv as u64) as usize
        };
        let max_len = if dense { 3 } else { 10 };
        let clauses: Vec<Vec<i32>> = (0..nc)
            .map(|_| {
                (0..1 + rng.below(max_len))
                    .map(|_| rng.lit(nv as u64))
                    .collect()
            })
            .collect();
        let ms = models(nv, &clauses);
        t.formulas += 1;
        if ms.is_empty() {
            t.unsat_formulas += 1;
        }
        let text = dimacs(nv, &clauses);
        let mut db: Db = clauses
            .iter()
            .enumerate()
            .map(|(i, c)| {
                let mut c = c.clone();
                c.sort_unstable();
                c.dedup();
                (i as u64 + 1, c)
            })
            .collect();
        let mut proof = String::new(); // the accepted prefix
        let mut lines = 0usize;
        let mut last_id = nc as u64;

        for _ in 0..4 + rng.below(8) {
            t.steps += 1;
            // ---- now and then, a deletion (always valid)
            if rng.below(6) == 0 && db.len() > 1 {
                let victim = *db.keys().nth(rng.below(db.len() as u64) as usize).unwrap();
                let step = format!("{last_id} d {victim} 0\n");
                let r = check(&text, format!("{proof}{step}"));
                assert_eq!(
                    r,
                    Err(Rejection::NoEmptyClause),
                    "delete {step:?}\n{text}{proof}"
                );
                proof.push_str(&step);
                lines += 1;
                db.remove(&victim);
                continue;
            }
            // ---- a lemma of 0..=7 literals, preferably one that is RUP
            let id = last_id + 1;
            let want_empty = rng.below(4) == 0;
            let mut lemma: Vec<i32> = if want_empty {
                vec![]
            } else {
                (0..1 + rng.below(7)).map(|_| rng.lit(nv as u64)).collect()
            };
            let mut hints = find_chain(&mut rng, nv, &db, &lemma).unwrap_or_else(|| {
                // not RUP: random hints, which must fail
                (0..rng.below(4)).map(|_| 1 + rng.below(last_id)).collect()
            });
            let guided = accepts(nv, &db, &lemma, &hints);
            // ---- one time in two, a near miss instead
            let mutated = rng.below(2) == 0;
            if mutated {
                for _ in 0..1 + rng.below(2) {
                    mutate(&mut rng, nv, last_id, &mut lemma, &mut hints);
                }
                t.mutants += 1;
            }
            let expected = accepts(nv, &db, &lemma, &hints);
            if !mutated && guided {
                assert!(expected);
            }

            let step = step_line(id, &lemma, &hints);
            let r = check(&text, format!("{proof}{step}"));
            let (accepted, why) = match &r {
                Ok(_) => (true, "accepted the empty clause".to_string()),
                Err(Rejection::NoEmptyClause) => (true, "accepted".to_string()),
                Err(e) => (false, e.to_string()),
            };
            let context = || format!("formula:\n{text}prefix:\n{proof}step: {step}checker: {why}");
            assert_eq!(accepted, expected, "verdict differs\n{}", context());
            if !accepted {
                assert!(
                    why.contains(&format!("proof line {}", lines + 1)),
                    "rejected at the wrong line\n{}",
                    context()
                );
                if mutated {
                    t.mutants_rejected += 1;
                }
                continue;
            }
            // ---- the semantic oracle: implied by the formula, every model
            for &m in &ms {
                assert!(
                    holds(m, &lemma),
                    "UNSOUND: lemma not implied\n{}",
                    context()
                );
            }
            if mutated {
                t.mutants_accepted += 1;
            } else {
                t.guided_accepted += 1;
            }
            if lemma.len() >= 2 {
                t.long_lemma_accepted += 1;
            }
            if lemma.is_empty() {
                assert!(
                    ms.is_empty(),
                    "UNSOUND: empty clause for a satisfiable formula\n{}",
                    context()
                );
                assert!(r.is_ok());
                t.empty_accepted += 1;
                break; // the proof ends at the empty clause
            }
            proof.push_str(&step);
            lines += 1;
            last_id = id;
            lemma.sort_unstable();
            lemma.dedup();
            db.insert(id, lemma);
        }
    }
    t
}

#[test]
fn guided_differential_fuzz_against_an_independent_evaluator_and_brute_force() {
    let t = run_fuzz(0x5eed_1a7a_c0de_f00d, 2500);
    // The fuzz is only worth anything if steps really pass and near misses
    // really fail. Guard the generator against quietly going vacuous.
    assert!(
        t.guided_accepted > 1000,
        "guided steps accepted: {}",
        t.guided_accepted
    );
    assert!(
        t.long_lemma_accepted > 400,
        "lemmas of 2+ literals accepted: {}",
        t.long_lemma_accepted
    );
    assert!(
        t.mutants_rejected > 1000,
        "near misses rejected: {}",
        t.mutants_rejected
    );
    assert!(
        t.mutants_accepted > 100,
        "near misses that still pass: {}",
        t.mutants_accepted
    );
    assert!(
        t.unsat_formulas > 100,
        "unsatisfiable formulas: {}",
        t.unsat_formulas
    );
    assert!(
        t.empty_accepted > 50,
        "accepted empty clauses: {}",
        t.empty_accepted
    );
}

#[test]
fn a_second_seed_for_good_measure() {
    let t = run_fuzz(0x0123_4567_89ab_cdef, 1500);
    assert!(t.guided_accepted > 500);
}
