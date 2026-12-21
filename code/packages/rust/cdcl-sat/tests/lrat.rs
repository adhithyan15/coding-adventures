//! # LRAT certificates from the solver, checked by `lrat-check` (VER11 section 8)
//!
//! The solver records, for every lemma, the clauses its conflict analysis used.
//! Nothing here trusts those hints: `lrat-check` verifies each one, and the
//! tests below are about what that verification says.
//!
//! 1. **Positive corpus.** Every UNSAT formula of the VER09 corpus (random,
//!    pigeonhole, harder 3-CNF) is solved with both certificates on; both
//!    `drat-check` and `lrat-check` must accept, and recording LRAT must not
//!    change the DRAT proof (it must not change the search).
//! 2. **Numbering.** Clause ids follow the DIMACS file even when clauses are
//!    tautologies, satisfied, shortened by units, or the formula dies while
//!    it is being loaded.
//! 3. **Sabotage.** A corrupted hint, a corrupted clause, a dropped empty
//!    clause, a missing hint, an unknown hint, a bad deletion: `lrat-check`
//!    must reject. Where a lemma's *literals* were damaged and the checker
//!    still accepts, every lemma must be implied by the formula (decided by
//!    brute force, which shares nothing with either checker). Hint-only damage
//!    has no such oracle (the lemmas are untouched), so it is only counted.
//!    The soundness of the kernel itself is tested in `lrat-check`'s own
//!    `tests/kernel.rs`.
//! 4. **Fakes.** A satisfiable formula with a real solver proof for a
//!    different formula is rejected.

mod common;

use cdcl_sat::{write_dimacs, ClauseId, Cnf, Lit, LratProof, LratStep, SolveResult, Solver, Var};
use common::{brute_force_sat, pigeonhole, random_cnf, Rng};
use lrat_check::Rejection;

/// Solve with both certificates; `Some((dimacs, drat, lrat))` if UNSAT.
fn certify(cnf: &Cnf) -> Option<(String, String, LratProof)> {
    let mut s = Solver::from_cnf_with_certificates(cnf);
    match s.solve() {
        SolveResult::Unsat => {
            let drat = s.proof().expect("DRAT on").to_drat_text();
            let lrat = s.lrat_proof().expect("LRAT on").clone();
            assert!(lrat.derives_empty_clause());
            Some((write_dimacs(cnf), drat, lrat))
        }
        _ => None,
    }
}

fn unsat_corpus() -> Vec<Cnf> {
    let mut rng = Rng(0x9E37_79B9_7F4A_7C15);
    let mut out = Vec::new();
    while out.len() < 600 {
        let vars = 3 + rng.below(10);
        let clauses = (vars as f64 * (4.0 + 3.0 * (rng.below(100) as f64 / 100.0))) as usize;
        let cnf = random_cnf(&mut rng, vars, clauses);
        if !brute_force_sat(&cnf, &[]) {
            out.push(cnf);
        }
    }
    out.extend((1..=6).map(pigeonhole));
    out
}

fn hard_unsat_corpus() -> Vec<Cnf> {
    let mut rng = Rng(0x0005_EED5_0000_0003);
    let mut out = Vec::new();
    while out.len() < 40 {
        let vars = 30 + rng.below(21);
        let mut cnf = Cnf::new(vars);
        for _ in 0..5 * vars {
            let c: Vec<Lit> = (0..3).map(|_| rng.lit(vars)).collect();
            cnf.add_clause(&c);
        }
        if Solver::from_cnf(&cnf).solve() == SolveResult::Unsat {
            out.push(cnf);
        }
    }
    out
}

// ---------------------------------------------------------------------------
// 1. Positive corpus
// ---------------------------------------------------------------------------

#[test]
fn every_unsat_answer_has_two_accepted_certificates() {
    let (mut lemmas, mut hints) = (0, 0);
    for (i, cnf) in unsat_corpus()
        .into_iter()
        .chain(hard_unsat_corpus())
        .enumerate()
    {
        let (dimacs, drat, lrat) = certify(&cnf).unwrap_or_else(|| panic!("formula {i} is UNSAT"));
        drat_check::check(&dimacs, &drat)
            .unwrap_or_else(|e| panic!("formula {i}: drat-check: {e}"));
        let ok = lrat_check::check(&dimacs, lrat.to_lrat_text())
            .unwrap_or_else(|e| panic!("formula {i}: lrat-check: {e}\n{}", lrat.to_lrat_text()));
        lemmas += ok.lemmas;
        hints += ok.hints;

        // The proof ends at the empty clause: the producer writes nothing after
        // it (lrat-check rejects any step that follows), and writes it once.
        let empties = lrat
            .steps
            .iter()
            .filter(|s| matches!(s, LratStep::Add { lits, .. } if lits.is_empty()))
            .count();
        assert_eq!(empties, 1, "formula {i}: {empties} empty clauses");
        assert!(
            matches!(lrat.steps.last(), Some(LratStep::Add { lits, .. }) if lits.is_empty()),
            "formula {i}: a step follows the empty clause"
        );
        assert_eq!(ok.empty_clause_line, lrat.to_lrat_text().lines().count());

        // Recording LRAT does not change what the solver does.
        let mut plain = Solver::from_cnf_with_proof(&cnf);
        assert_eq!(plain.solve(), SolveResult::Unsat);
        assert_eq!(
            plain.proof().unwrap().to_drat_text(),
            drat,
            "formula {i}: LRAT changed the search"
        );
    }
    assert!(
        lemmas > 5000 && hints > lemmas,
        "the corpus should make the solver learn: {lemmas} {hints}"
    );
}

#[test]
fn the_largest_pigeonhole_certificates() {
    let cnf = pigeonhole(7);
    let (dimacs, drat, lrat) = certify(&cnf).expect("PHP(8,7) is UNSAT");
    drat_check::check(&dimacs, &drat).expect("drat-check");
    let ok = lrat_check::check(&dimacs, lrat.to_lrat_text()).expect("lrat-check");
    assert!(
        ok.deletions > 0,
        "PHP(8,7) reduces the database: the deletion lines are exercised"
    );
}

#[test]
fn level_zero_unit_chains_get_their_own_lemmas() {
    // x1; x1 -> x2; x2 -> x3; ... ; x6 -> x7; -x7 : refuted by propagation alone.
    let mut cnf = Cnf::new(7);
    let x = |i: usize| Var::from_index(i);
    cnf.add_clause(&[x(0).positive()]);
    for i in 0..6 {
        cnf.add_clause(&[x(i).negative(), x(i + 1).positive()]);
    }
    cnf.add_clause(&[x(6).negative()]);
    let (dimacs, _, lrat) = certify(&cnf).unwrap();
    lrat_check::check(&dimacs, lrat.to_lrat_text()).unwrap();
    // A chain that is only reached after the clauses are learned from a deeper search.
    let mut cnf = pigeonhole(4);
    for i in 0..3 {
        cnf.add_clause(&[
            Var::from_index(i * 5).positive(),
            Var::from_index(i * 5 + 1).positive(),
        ]);
    }
    let (dimacs, drat, lrat) = certify(&cnf).unwrap();
    drat_check::check(&dimacs, &drat).unwrap();
    lrat_check::check(&dimacs, lrat.to_lrat_text()).unwrap();
}

// ---------------------------------------------------------------------------
// 2. Numbering follows the DIMACS file
// ---------------------------------------------------------------------------

fn lit(d: i64) -> Lit {
    Lit::from_dimacs(d).unwrap()
}

fn solver_with(clauses: &[&[i64]]) -> Solver {
    let mut s = Solver::new();
    assert!(s.enable_lrat());
    for c in clauses {
        let lits: Vec<Lit> = c.iter().map(|&d| lit(d)).collect();
        s.add_clause(&lits);
    }
    s
}

fn dimacs_of(vars: usize, clauses: &[&[i64]]) -> String {
    let mut out = format!("p cnf {vars} {}\n", clauses.len());
    for c in clauses {
        for l in *c {
            out.push_str(&format!("{l} "));
        }
        out.push_str("0\n");
    }
    out
}

#[test]
fn tautologies_satisfied_and_shortened_clauses_keep_the_numbering() {
    let clauses: &[&[i64]] = &[
        &[1, -1, 2], // 1: tautology, dropped by the solver
        &[3],        // 2: a unit
        &[3, 4],     // 3: satisfied by the unit, dropped
        &[-3, 1, 2], // 4: shortened to (1 2) by the unit
        &[1, -2],    // 5
        &[-1, 2],    // 6
        &[-1, -2],   // 7
        &[2, 2, 1],  // 8: a repeated literal
    ];
    let mut s = solver_with(clauses);
    assert_eq!(s.solve(), SolveResult::Unsat);
    assert_eq!(s.lrat_proof().unwrap().num_original, 8);
    let text = s.lrat_proof().unwrap().to_lrat_text();
    let ok =
        lrat_check::check(dimacs_of(4, clauses), &text).unwrap_or_else(|e| panic!("{e}\n{text}"));
    assert!(ok.lemmas >= 2);
}

#[test]
fn the_formula_can_die_while_it_is_loaded() {
    // contradicting units
    let clauses: &[&[i64]] = &[&[1], &[-1], &[2, 3]];
    let mut s = solver_with(clauses);
    assert_eq!(s.solve(), SolveResult::Unsat);
    let text = s.lrat_proof().unwrap().to_lrat_text();
    lrat_check::check(dimacs_of(3, clauses), &text).unwrap_or_else(|e| panic!("{e}\n{text}"));

    // a unit that propagates into a conflict while it is added
    let clauses: &[&[i64]] = &[&[-1, 2], &[-2, 3], &[-3, -1], &[1]];
    let mut s = solver_with(clauses);
    assert_eq!(s.solve(), SolveResult::Unsat);
    let text = s.lrat_proof().unwrap().to_lrat_text();
    lrat_check::check(dimacs_of(3, clauses), &text).unwrap_or_else(|e| panic!("{e}\n{text}"));

    // an empty clause in the formula itself, then more clauses after the solver knows
    let clauses: &[&[i64]] = &[&[1, 2], &[], &[1], &[-1]];
    let mut s = solver_with(clauses);
    assert_eq!(s.solve(), SolveResult::Unsat);
    let text = s.lrat_proof().unwrap().to_lrat_text();
    assert_eq!(s.lrat_proof().unwrap().num_original, 4);
    lrat_check::check(dimacs_of(2, clauses), &text).unwrap_or_else(|e| panic!("{e}\n{text}"));

    // a clause whose literals are all false at level 0
    let clauses: &[&[i64]] = &[&[1], &[2], &[-1, -2]];
    let mut s = solver_with(clauses);
    assert_eq!(s.solve(), SolveResult::Unsat);
    let text = s.lrat_proof().unwrap().to_lrat_text();
    lrat_check::check(dimacs_of(2, clauses), &text).unwrap_or_else(|e| panic!("{e}\n{text}"));
}

#[test]
fn lrat_switches() {
    let mut s = Solver::new();
    assert!(s.lrat_proof().is_none());
    assert!(s.enable_lrat());
    assert!(s.enable_lrat(), "idempotent before any clause");
    s.reserve_vars(2); // variables created before and after both work
    s.new_var();
    s.add_clause(&[lit(1), lit(2)]);
    assert!(!s.enable_lrat() || s.lrat_proof().is_some());
    let mut late = Solver::new();
    late.add_clause(&[lit(1)]);
    assert!(!late.enable_lrat(), "too late: a clause was added");
    assert!(late.lrat_proof().is_none());
    // enabled after variables exist: the tables are sized for them
    let mut s = Solver::new();
    s.reserve_vars(3);
    assert!(s.enable_lrat());
    s.add_clause(&[lit(1)]);
    s.add_clause(&[lit(-1), lit(2)]);
    s.add_clause(&[lit(-2)]);
    assert_eq!(s.solve(), SolveResult::Unsat);
    lrat_check::check(
        "p cnf 3 3\n1 0\n-1 2 0\n-2 0\n",
        s.lrat_proof().unwrap().to_lrat_text(),
    )
    .unwrap();
}

#[test]
fn assumption_runs_do_not_claim_a_refutation() {
    let mut s = Solver::new();
    s.enable_lrat();
    s.add_clause(&[lit(-1), lit(2)]);
    assert_eq!(
        s.solve_with_assumptions(&[lit(1), lit(-2)]),
        SolveResult::Unsat
    );
    assert!(!s.lrat_proof().unwrap().derives_empty_clause());
    assert!(matches!(
        lrat_check::check(
            "p cnf 2 1\n-1 2 0\n",
            s.lrat_proof().unwrap().to_lrat_text()
        ),
        Err(Rejection::NoEmptyClause)
    ));
}

// ---------------------------------------------------------------------------
// 3. Sabotage
// ---------------------------------------------------------------------------

fn ints(c: &[Lit]) -> Vec<i64> {
    c.iter().map(|l| l.to_dimacs()).collect()
}

/// Is `lemma` implied by `formula`? Brute force over all assignments.
fn implied(num_vars: usize, formula: &[Vec<i64>], lemma: &[i64]) -> bool {
    !(0u64..1 << num_vars).any(|bits| {
        let t = |l: i64| (bits >> (l.unsigned_abs() - 1) & 1 == 1) == (l > 0);
        formula.iter().all(|c| c.iter().any(|&l| t(l))) && lemma.iter().all(|&l| !t(l))
    })
}

fn with_steps(base: &LratProof, steps: Vec<LratStep>) -> LratProof {
    let mut p = LratProof::new(base.num_original);
    for s in steps {
        match s {
            LratStep::Add { lits, hints } => {
                p.add(lits, hints);
            }
            LratStep::Delete(ids) => {
                for id in ids {
                    p.delete(id);
                }
            }
        }
    }
    p
}

#[test]
fn sabotaged_lrat_is_rejected() {
    let mut rng = Rng(0x5AB0_7A6E);
    // [corrupted hint, corrupted clause, missing hint, unknown hint, no empty clause, bad deletion, dropped deletion target]
    let mut rejected = [0usize; 6];
    let mut accepted_but_sound = 0;
    let corpus: Vec<Cnf> = unsat_corpus().into_iter().step_by(2).collect();
    for (i, cnf) in corpus.iter().enumerate() {
        let (dimacs, _, lrat) = certify(cnf).expect("UNSAT");
        let formula: Vec<Vec<i64>> = cnf.clauses.iter().map(|c| ints(c)).collect();
        let n = lrat.num_original;
        let adds: Vec<usize> = (0..lrat.steps.len())
            .filter(|&k| matches!(&lrat.steps[k], LratStep::Add { hints, .. } if !hints.is_empty()))
            .collect();
        let reject = |p: &LratProof| lrat_check::check(&dimacs, p.to_lrat_text()).err();

        // a. a hint replaced by another clause's id (any earlier clause)
        for _ in 0..4 {
            let k = adds[rng.below(adds.len())];
            let LratStep::Add { lits, hints } = &lrat.steps[k] else {
                unreachable!()
            };
            let mut steps = lrat.steps.clone();
            let h = rng.below(hints.len());
            // lemma ordinal of step k: the number of Adds before it
            let ordinal = lrat.steps[..k]
                .iter()
                .filter(|s| matches!(s, LratStep::Add { .. }))
                .count() as u64;
            let pick = rng.below((n + ordinal) as usize) as u64;
            let id = if pick < n {
                ClauseId::Original(pick + 1)
            } else {
                ClauseId::Lemma(pick - n)
            };
            if id == hints[h] {
                continue;
            }
            let mut new_hints = hints.clone();
            new_hints[h] = id;
            steps[k] = LratStep::Add {
                lits: lits.clone(),
                hints: new_hints,
            };
            let bad = with_steps(&lrat, steps);
            match reject(&bad) {
                Some(_) => rejected[0] += 1,
                None => {
                    // The damage happened to be harmless (for example the new hint
                    // is another clause that propagates the same literal). No
                    // semantic check is possible here: only hints changed, so every
                    // lemma is still the solver's own, which is implied by
                    // construction. All this case measures is how much damage is
                    // caught; soundness of the *kernel* is pinned down in
                    // `lrat-check/tests/kernel.rs`, not here.
                    accepted_but_sound += 1;
                }
            }
        }

        // b. a literal of a lemma flipped
        for _ in 0..4 {
            let k = adds[rng.below(adds.len())];
            let LratStep::Add { lits, hints } = &lrat.steps[k] else {
                unreachable!()
            };
            if lits.is_empty() {
                continue;
            }
            let mut flipped = lits.clone();
            let p = rng.below(flipped.len());
            flipped[p] = !flipped[p];
            let mut steps = lrat.steps.clone();
            steps[k] = LratStep::Add {
                lits: flipped,
                hints: hints.clone(),
            };
            let bad = with_steps(&lrat, steps);
            match reject(&bad) {
                Some(_) => rejected[1] += 1,
                None => {
                    // Here the lemma's literals changed, so the oracle is meaningful:
                    // whatever the checker accepts must really be implied.
                    for s in &bad.steps {
                        if let LratStep::Add { lits, .. } = s {
                            assert!(
                                implied(cnf.num_vars, &formula, &ints(lits)),
                                "formula {i}: unsound lemma accepted"
                            );
                        }
                    }
                    accepted_but_sound += 1;
                }
            }
        }

        // c. the last hint of a lemma removed: the propagation no longer reaches its conflict
        let k = adds[rng.below(adds.len())];
        let LratStep::Add { lits, hints } = &lrat.steps[k] else {
            unreachable!()
        };
        let mut steps = lrat.steps.clone();
        steps[k] = LratStep::Add {
            lits: lits.clone(),
            hints: hints[..hints.len() - 1].to_vec(),
        };
        assert!(
            reject(&with_steps(&lrat, steps)).is_some(),
            "formula {i}: a missing last hint was accepted"
        );
        rejected[2] += 1;

        // d. a hint to a clause that does not exist
        let mut steps = lrat.steps.clone();
        let mut bad_hints = hints.clone();
        bad_hints.insert(0, ClauseId::Lemma(1_000_000));
        steps[k] = LratStep::Add {
            lits: lits.clone(),
            hints: bad_hints,
        };
        assert!(
            matches!(
                reject(&with_steps(&lrat, steps)),
                Some(Rejection::UnknownHint { .. })
            ),
            "formula {i}"
        );
        rejected[3] += 1;

        // e. the empty clause dropped
        let mut steps = lrat.steps.clone();
        assert!(matches!(steps.pop(), Some(LratStep::Add { lits, .. }) if lits.is_empty()));
        assert_eq!(
            reject(&with_steps(&lrat, steps)),
            Some(Rejection::NoEmptyClause),
            "formula {i}"
        );
        rejected[4] += 1;

        // f. a deletion of a clause that was never there
        let mut steps = vec![LratStep::Delete(vec![ClauseId::Lemma(999_999)])];
        steps.extend(lrat.steps.iter().cloned());
        assert!(
            matches!(
                reject(&with_steps(&lrat, steps)),
                Some(Rejection::DeleteUnknown { .. })
            ),
            "formula {i}"
        );
        rejected[5] += 1;
    }
    eprintln!(
        "sabotaged LRAT rejected, by kind: {rejected:?}; harmless damage: {accepted_but_sound}"
    );
    assert!(rejected.iter().all(|&n| n >= 100), "{rejected:?}");
    // The checker is not just rejecting everything: most hint damage is caught, but some is harmless.
    assert!(
        accepted_but_sound * 10 < rejected[0] + rejected[1],
        "{accepted_but_sound}"
    );
}

// ---------------------------------------------------------------------------
// 4. Fakes against satisfiable formulas
// ---------------------------------------------------------------------------

#[test]
fn a_real_proof_does_not_certify_a_satisfiable_weakening() {
    let mut checked = 0;
    for cnf in unsat_corpus().iter().filter(|c| c.num_vars <= 12) {
        let (_, _, lrat) = certify(cnf).expect("UNSAT");
        let mut weak = cnf.clone();
        while !brute_force_sat(&weak, &[]) {
            weak.clauses.pop();
        }
        assert!(lrat_check::check(write_dimacs(&weak), lrat.to_lrat_text()).is_err());
        // The same proof, renumbered to the weakened formula's clause count, is a fake that
        // lines up its ids. It must fail too.
        let mut renumbered = lrat.clone();
        renumbered.num_original = weak.clauses.len() as u64;
        assert!(lrat_check::check(write_dimacs(&weak), renumbered.to_lrat_text()).is_err());
        checked += 1;
    }
    assert!(checked > 500);
}
