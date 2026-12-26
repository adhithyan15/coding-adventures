//! Hostile input: truncated lines, huge numbers, duplicate ids, hints to
//! deleted clauses, missing terminators, non-UTF-8 bytes, and inputs built to
//! be slow or large. The rule for every test here: no panic, a `Rejection`
//! (or an `Accepted` that is correct), and bounded time and memory.

use lrat_check::{check, check_with_limits, Limits, Rejection};
use std::time::{Duration, Instant};

const F: &str = "p cnf 2 4\n1 2 0\n1 -2 0\n-1 2 0\n-1 -2 0\n";

#[test]
fn non_utf8_bytes_are_syntax_errors_not_panics() {
    for proof in [
        &b"5 \xff 0 0\n"[..],
        b"\xc3\x28\n",
        b"\xff\xff\xff\xff",
        b"5 1 0 1 2 0\n6 0 5 3 4 0\n\x80\n",
        b"c \xff\n5 1 0 1 2 0\n",
    ] {
        let r = check(F, proof);
        // the last one is only a comment with a bad byte: it is a comment, and the proof is then incomplete
        assert!(r.is_err(), "{proof:?}");
    }
    for formula in [
        &b"p cnf 1 1\n\xff 0\n"[..],
        b"\xff",
        b"p cnf \xff 1\n",
        b"p\xffcnf 1 1\n1 0\n",
    ] {
        assert!(
            matches!(check(formula, "").unwrap_err(), Rejection::Formula { .. }),
            "{formula:?}"
        );
    }
}

#[test]
fn huge_numbers_are_refused_without_overflow() {
    for proof in [
        "99999999999999999999999999 0 0\n",
        "5 99999999999999999999999999 0 0\n",
        "5 1 0 99999999999999999999999999 0\n",
        "5 1 0 18446744073709551616 0\n",
        "5 -9223372036854775808 0 0\n",
        "5 d 99999999999999999999999999 0\n",
    ] {
        assert!(check(F, proof).is_err(), "{proof}");
    }
    // the largest representable id is fine as a clause id, and then unknown as a hint
    assert_eq!(
        check(F, "18446744073709551615 0 1 0\n").unwrap_err(),
        Rejection::HintNotUnit { line: 1, id: 1 }
    );
    assert_eq!(
        check(F, "5 1 0 18446744073709551615 0\n").unwrap_err(),
        Rejection::UnknownHint {
            line: 1,
            id: u64::MAX
        }
    );
    // a huge declared variable or clause count must not allocate
    assert!(check("p cnf 99999999999999999999 1\n1 0\n", "").is_err());
    assert!(check("p cnf 4611686018427387904 1\n1 0\n", "").is_err());
    assert!(check("p cnf 1 18446744073709551615\n1 0\n", "").is_err());
}

#[test]
fn a_huge_variable_in_the_proof_does_not_allocate_a_table() {
    let t = Instant::now();
    assert!(matches!(
        check(F, "5 1073741824 0 0\n").unwrap_err(),
        Rejection::VarOverLimit { .. }
    ));
    assert!(matches!(
        check(F, "5 -2000000 0 0\n").unwrap_err(),
        Rejection::VarOverLimit { .. }
    ));
    // at the limit it is allowed and costs about a megabyte
    assert!(matches!(
        check(F, "5 1048576 0 0\n").unwrap_err(),
        Rejection::NoConflict { .. }
    ));
    assert!(t.elapsed() < Duration::from_secs(5));
}

#[test]
fn truncated_at_every_byte_never_panics() {
    let proof = "c a comment\n5 1 0 1 2 0\n5 d 1 0\n6 0 5 3 4 0\n";
    let mut accepted = 0;
    for cut in 0..=proof.len() {
        if check(F, &proof.as_bytes()[..cut]).is_ok() {
            accepted += 1;
        }
    }
    // only the whole proof, or the whole proof plus nothing, is a proof
    assert!(accepted >= 1);
    for cut in 0..proof.len() - 1 {
        assert!(
            check(F, &proof.as_bytes()[..cut]).is_err(),
            "prefix {cut} was accepted"
        );
    }
    // the formula cut anywhere: never a panic
    for cut in 0..F.len() {
        let _ = check(&F.as_bytes()[..cut], proof);
    }
}

#[test]
fn every_single_byte_corruption_is_handled() {
    let good = "5 1 0 1 2 0\n6 0 5 3 4 0\n";
    let mut accepted = 0;
    for i in 0..good.len() {
        for b in [b'0', b'9', b'-', b' ', b'\n', b'd', b'x', 0xff, 0] {
            let mut p = good.as_bytes().to_vec();
            p[i] = b;
            if let Ok(a) = check(F, &p) {
                // whatever is accepted must still derive the empty clause
                assert!(a.lemmas >= 1);
                accepted += 1;
            }
        }
    }
    // some corruptions are harmless (a space turned into a newline); most are not
    assert!(accepted < good.len() * 9 / 2);
}

#[test]
fn duplicate_and_reused_ids() {
    assert!(matches!(
        check(F, "5 1 0 1 2 0\n5 1 0 1 2 0\n").unwrap_err(),
        Rejection::IdNotIncreasing { .. }
    ));
    assert!(matches!(
        check(F, "6 1 0 1 2 0\n5 0 1 0\n").unwrap_err(),
        Rejection::IdNotIncreasing { .. }
    ));
    // reusing the id of an original clause
    assert!(matches!(
        check(F, "2 1 0 1 2 0\n").unwrap_err(),
        Rejection::IdNotIncreasing { .. }
    ));
    // reusing the id of a deleted clause
    assert!(matches!(
        check(F, "5 1 0 1 2 0\n5 d 5 0\n5 0 1 0\n").unwrap_err(),
        Rejection::IdNotIncreasing { .. }
    ));
}

#[test]
fn hints_to_deleted_clauses() {
    assert_eq!(
        check(F, "5 1 0 1 2 0\n5 d 5 0\n6 0 5 3 4 0\n").unwrap_err(),
        Rejection::UnknownHint { line: 3, id: 5 }
    );
    assert_eq!(
        check(F, "4 d 1 0\n5 1 0 1 2 0\n").unwrap_err(),
        Rejection::UnknownHint { line: 2, id: 1 }
    );
}

#[test]
fn missing_terminators() {
    for proof in [
        "5 1 0 1 2",
        "5 1 0 1 2 0\n6 0 5 3 4",
        "5 1 0 1 2 0\n6 0",
        "5 1 0 1 2 0\n6",
        "5 1 0 1 2 0\n6 d 1",
        "5 1 1 2 0\n",
    ] {
        assert!(check(F, proof).is_err(), "{proof:?}");
    }
    // a lemma written with its hints but the literal terminator missing is read as hints-as-literals
    // and then fails to terminate or to conflict; either way it is rejected.
    assert!(check(F, "5 1 1 2 0 0\n").is_err());
}

#[test]
fn a_long_line_of_tokens_is_linear() {
    // 200k hints on one line: parsed in one pass, rejected at the first unknown id.
    let mut proof = String::from("5 1 0 ");
    for _ in 0..200_000 {
        proof.push_str("1 ");
    }
    proof.push_str("0\n");
    let t = Instant::now();
    assert!(matches!(
        check(F, proof.as_bytes()).unwrap_err(),
        Rejection::HintNotUnit { .. }
    ));
    assert!(t.elapsed() < Duration::from_secs(5));
}

#[test]
fn work_is_bounded_when_one_big_clause_is_hinted_over_and_over() {
    // Clause 1 has 50 000 literals; clause 2 is the unit (-x1). The lemma
    // (x2 v ... v xn) is valid: assuming x2..xn false, clause 2 makes x1 false and
    // clause 1 is then falsified. Each such lemma costs about n work, and 41 of
    // them cost about 2 million: more than the small budget below allows.
    let n = 50_000usize;
    let mut f = format!("p cnf {n} 2\n");
    for v in 1..=n {
        f.push_str(&format!("{v} "));
    }
    f.push_str("0\n-1 0\n");
    let mut lemma = String::from("3 ");
    for v in 2..=n {
        lemma.push_str(&format!("{v} "));
    }
    lemma.push_str("0 2 1 0\n");
    let mut proof = lemma.clone();
    let mut id = 4;
    for _ in 0..40 {
        proof.push_str(&lemma.replacen("3 ", &format!("{id} "), 1));
        id += 1;
    }
    proof.push_str(&format!("{id} 0 2 0\n")); // not a conflict by itself: ends the proof wrongly
    let small = Limits {
        max_work: 1_000_000,
        ..Limits::default()
    };
    let t = Instant::now();
    assert!(matches!(
        check_with_limits(&f, &proof, small).unwrap_err(),
        Rejection::ResourceLimit { .. }
    ));
    assert!(t.elapsed() < Duration::from_secs(10));
    // without the budget the same proof is rejected at its last line, and quickly
    assert_eq!(
        check(&f, &proof).unwrap_err(),
        Rejection::NoConflict { line: 42 }
    );
}

#[test]
fn many_clauses_and_many_variables_in_the_formula() {
    let nv = 100_000usize;
    let mut f = format!("p cnf {nv} {nv}\n");
    for v in 1..=nv {
        f.push_str(&format!("{v} 0\n"));
    }
    // the formula is satisfiable; no proof of any kind may be accepted
    for proof in ["", "100001 0 1 0\n", "100001 0 1 2 0\n"] {
        assert!(check(&f, proof).is_err(), "{proof:?}");
    }
}

#[test]
fn comments_and_blank_lines_are_ignored_between_steps_and_refused_inside_one() {
    // Blank lines are ignored anywhere (even inside a step); a comment line
    // only between steps. Inside a step it is a syntax error, as in the
    // formula reader.
    let proof = "\n\n  c hello\n5 1 0\n\n1 2 0\n\nc between\n6 0 5 3 4 0\n  \nc end\n";
    assert!(check(F, proof).is_ok());
    assert!(matches!(
        check(F, "5 1 0\nc mid-step comment\n1 2 0\n6 0 5 3 4 0\n").unwrap_err(),
        Rejection::Syntax { line: 2, .. }
    ));
    // but `c` inside a line is a bad token
    assert!(matches!(
        check(F, "5 1 0 c 1 2 0\n").unwrap_err(),
        Rejection::Syntax { .. }
    ));
}

#[test]
fn crlf_and_tabs_are_white_space() {
    let proof = "5\t1\t0\t1\t2\t0\r\n6 0 5 3 4 0\r\n";
    assert!(check(F.replace('\n', "\r\n"), proof).is_ok());
}
