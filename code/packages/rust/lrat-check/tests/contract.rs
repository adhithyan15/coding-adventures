//! One test per rule of VER11 section 8: what is accepted, and exactly why
//! each kind of broken proof is not. The formula is the four-clause XOR
//! contradiction, small enough to check by hand:
//!
//! ```text
//!   1: ( x1  v  x2)    2: ( x1  v -x2)    3: (-x1  v  x2)    4: (-x1  v -x2)
//! ```

use lrat_check::{check, check_with_limits, Limits, Rejection};

const F: &str = "p cnf 2 4\n1 2 0\n1 -2 0\n-1 2 0\n-1 -2 0\n";
// 5 = (x1): assume x1 false; clause 1 forces x2; clause 2 is then falsified.
// 6 = (): clause 5 forces x1; clause 3 forces x2; clause 4 is falsified.
const GOOD: &str = "5 1 0 1 2 0\n6 0 5 3 4 0\n";

fn err(proof: &str) -> Rejection {
    check(F, proof).unwrap_err()
}

#[test]
fn the_good_proof_is_accepted() {
    let ok = check(F, GOOD).unwrap();
    assert_eq!(
        (ok.lemmas, ok.deletions, ok.hints, ok.empty_clause_line),
        (2, 0, 5, 2)
    );
}

#[test]
fn deletions_are_allowed_and_enforced() {
    assert!(check(F, "5 1 0 1 2 0\n5 d 1 2 0\n6 0 5 3 4 0\n").is_ok());
    // a hint to a deleted clause
    assert_eq!(
        err("5 1 0 1 2 0\n5 d 3 0\n6 0 5 3 4 0\n"),
        Rejection::UnknownHint { line: 3, id: 3 }
    );
    // deleting twice
    assert_eq!(
        err("5 1 0 1 2 0\n5 d 1 0\n5 d 1 0\n6 0 5 3 4 0\n"),
        Rejection::DeleteUnknown { line: 3, id: 1 }
    );
    assert_eq!(
        err("5 1 0 1 2 0\n5 d 1 1 0\n6 0 5 3 4 0\n"),
        Rejection::DeleteUnknown { line: 2, id: 1 }
    );
    // deleting a clause that never existed
    assert_eq!(
        err("5 1 0 1 2 0\n5 d 99 0\n6 0 5 3 4 0\n"),
        Rejection::DeleteUnknown { line: 2, id: 99 }
    );
    // the leading id is the newest clause id
    assert_eq!(
        err("5 1 0 1 2 0\n4 d 1 0\n6 0 5 3 4 0\n"),
        Rejection::BadDeleteId {
            line: 2,
            found: 4,
            expected: 5
        }
    );
    assert_eq!(
        err("1 d 1 0\n"),
        Rejection::BadDeleteId {
            line: 1,
            found: 1,
            expected: 4
        }
    );
    // deleting nothing is harmless
    assert!(check(F, "4 d 0\n5 1 0 1 2 0\n6 0 5 3 4 0\n").is_ok());
}

#[test]
fn ids_must_increase_and_clear_the_formula() {
    assert_eq!(
        err("4 1 0 1 2 0\n"),
        Rejection::IdNotIncreasing {
            line: 1,
            id: 4,
            after: 4
        }
    );
    assert_eq!(
        err("1 1 0 1 2 0\n"),
        Rejection::IdNotIncreasing {
            line: 1,
            id: 1,
            after: 4
        }
    );
    assert_eq!(
        err("5 1 0 1 2 0\n5 0 5 3 4 0\n"),
        Rejection::IdNotIncreasing {
            line: 2,
            id: 5,
            after: 5
        }
    );
    assert_eq!(
        err("5 1 0 1 2 0\n4 0 5 3 4 0\n"),
        Rejection::IdNotIncreasing {
            line: 2,
            id: 4,
            after: 5
        }
    );
    // gaps are fine
    assert!(check(F, "50 1 0 1 2 0\n900 0 50 3 4 0\n").is_ok());
}

#[test]
fn every_hint_must_be_unit_or_falsified() {
    // hint 3 = (-x1 v x2) is satisfied once x1 is false
    assert_eq!(
        err("5 1 0 3 1 2 0\n"),
        Rejection::HintNotUnit { line: 1, id: 3 }
    );
    // hint 4 = (-x1 v -x2) is satisfied as well
    assert_eq!(
        err("5 1 0 4 0\n"),
        Rejection::HintNotUnit { line: 1, id: 4 }
    );
    // under the empty assumption, clause 1 has two unassigned literals
    assert_eq!(err("5 0 1 0\n"), Rejection::HintNotUnit { line: 1, id: 1 });
}

#[test]
fn the_last_hint_must_be_the_only_conflict() {
    assert_eq!(err("5 1 0 1 0\n"), Rejection::NoConflict { line: 1 });
    assert_eq!(err("5 1 0 0\n"), Rejection::NoConflict { line: 1 });
    // hint 2 is already falsified, hint 1 follows it
    assert_eq!(
        err("5 1 0 1 2 1 0\n"),
        Rejection::HintsAfterConflict { line: 1, id: 2 }
    );
}

#[test]
fn hints_must_name_real_clauses() {
    assert_eq!(
        err("5 1 0 1 7 0\n"),
        Rejection::UnknownHint { line: 1, id: 7 }
    );
    // a clause is not available before it is added
    assert_eq!(
        err("5 1 0 6 0\n6 0 5 3 4 0\n"),
        Rejection::UnknownHint { line: 1, id: 6 }
    );
    // not even to itself
    assert_eq!(
        err("5 1 0 5 0\n"),
        Rejection::UnknownHint { line: 1, id: 5 }
    );
}

#[test]
fn the_proof_must_end_in_the_empty_clause() {
    assert_eq!(err(""), Rejection::NoEmptyClause);
    assert_eq!(err("c nothing but a comment\n"), Rejection::NoEmptyClause);
    assert_eq!(err("5 1 0 1 2 0\n"), Rejection::NoEmptyClause);
    assert_eq!(err("5 1 0 1 2 0\n5 d 1 0\n"), Rejection::NoEmptyClause);
}

#[test]
fn nothing_may_follow_the_empty_clause() {
    // a clean proof, then one more step of each kind
    for tail in [
        "7 1 0 1 2 0\n", // another lemma
        "6 d 1 0\n",     // a deletion, even a harmless one
        "7 d 0\n",       // an empty deletion
        "6 0 5 3 4 0\n", // the empty clause twice
    ] {
        let proof = format!("{GOOD}{tail}");
        assert_eq!(
            check(F, &proof),
            Err(Rejection::StepAfterEmptyClause {
                line: 3,
                empty_clause_line: 2
            }),
            "{tail:?}"
        );
    }
    assert!(err(&format!("{GOOD}{GOOD}"))
        .to_string()
        .contains("follows the empty clause"));
    // a trailing comment or blank line is not a step
    assert!(check(F, format!("{GOOD}c done\n\n")).is_ok());
}

#[test]
fn a_formula_with_an_empty_clause_still_needs_the_empty_lemma() {
    let f = "p cnf 1 1\n0\n";
    assert_eq!(check(f, "").unwrap_err(), Rejection::NoEmptyClause);
    assert!(check(f, "2 0 1 0\n").is_ok());
}

#[test]
fn tautologies_and_repeats_in_lemmas() {
    assert_eq!(err("5 1 -1 0 1 2 0\n"), Rejection::Tautology { line: 1 });
    // a repeated literal is the same literal
    assert!(check(F, "5 1 1 0 1 2 0\n6 0 5 3 4 0\n").is_ok());
    // a repeated literal in a hint clause is the same literal
    let f = "p cnf 2 4\n1 1 2 0\n1 -2 -2 0\n-1 2 0\n-1 -2 0\n";
    assert!(check(f, "5 1 0 1 2 0\n6 0 5 3 4 0\n").is_ok());
}

#[test]
fn a_tautological_hint_clause_is_never_unit() {
    // (x1 v -x1 v x2) under x1 unassigned has two distinct unassigned literals
    let f = "p cnf 2 3\n1 -1 2 0\n-2 0\n2 0\n";
    assert_eq!(
        check(f, "4 0 1 0\n").unwrap_err(),
        Rejection::HintNotUnit { line: 1, id: 1 }
    );
    // the real conflict is the pair of units 2 and 3
    assert!(check(f, "4 0 2 3 0\n").is_ok());
}

#[test]
fn rat_hints_are_refused_with_their_own_error() {
    assert_eq!(err("5 1 0 -1 0\n"), Rejection::RatHint { line: 1 });
    assert!(err("5 1 0 1 2 -3 0\n").to_string().contains("RAT"));
}

#[test]
fn malformed_proofs() {
    assert!(matches!(err("5 1 0 1 2\n"), Rejection::Truncated { .. }));
    assert!(matches!(err("5 1"), Rejection::Truncated { .. }));
    assert!(matches!(err("5 d 1"), Rejection::Truncated { .. }));
    assert!(matches!(err("5"), Rejection::Truncated { .. }));
    assert!(matches!(err("5 1 x 0 0\n"), Rejection::Syntax { .. }));
    assert!(matches!(err("d 1 0\n"), Rejection::Syntax { .. }));
    assert!(matches!(err("0 1 0 0\n"), Rejection::Syntax { .. }));
    // trailing garbage after a good proof still rejects: the whole proof is read first
    assert!(matches!(
        err("5 1 0 1 2 0\n6 0 5 3 4 0\n7 ??\n"),
        Rejection::Syntax { .. }
    ));
    assert!(matches!(
        err("5 1 0 1 2 0\n6 0 5 3 4 0\n7 0"),
        Rejection::Truncated { .. }
    ));
}

#[test]
fn malformed_formulas() {
    for bad in [
        "",
        "p cnf 1 1\n1\n",
        "p cnf 1 2\n1 0\n",
        "1 0\n",
        "p cnf 1 1\n2 0\n",
        "p cnf 1 1\n1 0\np cnf 1 1\n",
    ] {
        assert!(
            matches!(check(bad, GOOD).unwrap_err(), Rejection::Formula { .. }),
            "{bad:?}"
        );
    }
    // the SATLIB `%` trailer is not accepted: a stricter reader than most
    assert!(matches!(
        check("p cnf 2 4\n1 2 0\n1 -2 0\n-1 2 0\n-1 -2 0\n%\n0\n", GOOD),
        Err(Rejection::Formula { .. })
    ));
}

#[test]
fn limits_only_reject() {
    let tiny = Limits {
        max_work: 3,
        ..Limits::default()
    };
    assert!(matches!(
        check_with_limits(F, GOOD, tiny),
        Err(Rejection::ResourceLimit { .. })
    ));
    let few = Limits {
        max_clauses: 3,
        ..Limits::default()
    };
    assert!(matches!(
        check_with_limits(F, GOOD, few),
        Err(Rejection::Formula { .. })
    ));
    let one = Limits {
        max_clauses: 1,
        ..Limits::default()
    };
    let f1 = "p cnf 1 2\n1 0\n-1 0\n";
    assert!(matches!(
        check_with_limits(f1, "3 0 1 2 0\n", one),
        Err(Rejection::Formula { .. })
    ));
    let lim2 = Limits {
        max_clauses: 2,
        ..Limits::default()
    };
    assert!(check_with_limits(f1, "3 0 1 2 0\n", lim2).is_ok());
    assert!(matches!(
        check_with_limits(f1, "3 1 0 0\n4 0 0\n5 0 0\n", lim2),
        Err(Rejection::Syntax { .. })
    ));
}
