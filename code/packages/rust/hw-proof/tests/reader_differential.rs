//! A differential test of the two independently written DIMACS readers.
//!
//! `drat-check` and `lrat-check` each read the formula text themselves (VER11
//! section 8.3). Nothing but this test ever puts the two readers side by side.
//! It lives in `hw-proof` because that crate already depends on both, and a
//! kernel crate should not pick up a dev-dependency on its sibling.
//!
//! What "agree" means, observably (the readers are private to their crates):
//!
//! * **accept / reject of the text**: `check(text, "")` fails with a formula
//!   error exactly when the reader rejects the text; otherwise it fails later
//!   with "no empty clause".
//! * **same clauses**: for an UNSAT formula, a real solver certificate checks
//!   under *both* checkers. This catches a misread that *weakens* the formula
//!   (a dropped, split or renumbered clause, a lost literal): the certificate
//!   then cites a clause that is not what the solver used, and fails. It does
//!   **not** catch a misread that *strengthens* the formula (a clause read as
//!   tighter than written, such as a tautology read as a unit): a certificate
//!   for the tighter formula still checks. The tautology test at the end
//!   covers that one shape by hand; other strengthening misreads are not
//!   detected here.
//!
//! The new `lrat-check` reader is **stricter** than `drat-check`'s in a few
//! deliberate ways (a `%` trailer, a comment inside an unterminated clause,
//! form feed and vertical tab as white space, header placement). Where the
//! two differ, the test asserts the difference goes that way and no other.
//!
//! What this does not remove: both are fed text from `cdcl_sat::write_dimacs`,
//! an untrusted serializer. A wrong serializer is common-mode.

use cdcl_sat::{write_dimacs, Cnf, Lit, SolveResult, Solver};

fn drat_reads(text: &str) -> bool {
    !matches!(
        drat_check::check(text, ""),
        Err(drat_check::Rejection::Parse(_))
    )
}

fn lrat_reads(text: &str) -> bool {
    !matches!(
        lrat_check::check(text, ""),
        Err(lrat_check::Rejection::Formula { .. })
    )
}

#[derive(Debug, PartialEq)]
enum Relation {
    BothAccept,
    BothReject,
    /// `lrat-check` rejects what `drat-check` accepts.
    LratStricter,
    /// `lrat-check` accepts what `drat-check` rejects (never expected).
    LratLooser,
}

fn relation(text: &str) -> Relation {
    match (drat_reads(text), lrat_reads(text)) {
        (true, true) => Relation::BothAccept,
        (false, false) => Relation::BothReject,
        (true, false) => Relation::LratStricter,
        (false, true) => Relation::LratLooser,
    }
}

#[test]
fn hand_written_edge_cases() {
    use Relation::*;
    let cases: &[(&str, &str, Relation)] = &[
        ("plain", "p cnf 2 2\n1 2 0\n-1 0\n", BothAccept),
        ("no final newline", "p cnf 1 1\n1 0", BothAccept),
        ("empty formula", "p cnf 0 0\n", BothAccept),
        ("empty clause", "p cnf 0 1\n0\n", BothAccept),
        (
            "tautology and repeats",
            "p cnf 2 2\n1 -1 0\n2 2 2 0\n",
            BothAccept,
        ),
        ("clause over lines", "p cnf 3 1\n1 2\n3 0\n", BothAccept),
        ("two clauses one line", "p cnf 2 2\n1 0 2 0\n", BothAccept),
        ("crlf", "p cnf 1 1\r\n1 0\r\n", BothAccept),
        ("tabs and spaces", "p cnf 2 1\n\t1   \t-2 0\n", BothAccept),
        ("comments before", "c a\nc b\np cnf 1 1\n1 0\n", BothAccept),
        (
            "comment between clauses",
            "p cnf 2 2\n1 0\nc x\n2 0\n",
            BothAccept,
        ),
        ("comment at end", "p cnf 1 1\n1 0\nc bye\n", BothAccept),
        ("blank lines", "\n\np cnf 1 1\n\n1 0\n\n", BothAccept),
        ("no header", "1 0\n", BothReject),
        ("empty text", "", BothReject),
        ("too few clauses", "p cnf 1 2\n1 0\n", BothReject),
        ("too many clauses", "p cnf 1 1\n1 0\n1 0\n", BothReject),
        ("unterminated", "p cnf 1 1\n1\n", BothReject),
        ("literal out of range", "p cnf 1 1\n2 0\n", BothReject),
        ("negative out of range", "p cnf 1 1\n-2 0\n", BothReject),
        ("minus zero", "p cnf 1 1\n-0 1 0\n", BothReject),
        ("plus sign", "p cnf 1 1\n+1 0\n", BothReject),
        ("leading zero", "p cnf 1 1\n01 0\n", BothReject),
        ("junk token", "p cnf 1 1\nx 0\n", BothReject),
        (
            "huge number",
            "p cnf 1 1\n99999999999999999999999 0\n",
            BothReject,
        ),
        ("negative header", "p cnf -1 0\n", BothReject),
        ("wrong header word", "p dnf 1 0\n", BothReject),
        ("second header", "p cnf 1 1\np cnf 1 1\n1 0\n", BothReject),
        // the deliberate differences: lrat-check is the stricter reader
        ("percent trailer", "p cnf 1 1\n1 0\n%\n0\n", LratStricter),
        (
            "comment inside a clause",
            "p cnf 2 1\n1\nc oops\n2 0\n",
            LratStricter,
        ),
        ("form feed separates", "p cnf 2 1\n1\x0c2 0\n", LratStricter),
        (
            "vertical tab separates",
            "p cnf 2 1\n1\x0b2 0\n",
            LratStricter,
        ),
    ];
    let mut failures = Vec::new();
    for (name, text, expected) in cases {
        let got = relation(text);
        if got != *expected {
            failures.push(format!("{name}: expected {expected:?}, got {got:?}"));
        }
    }
    assert!(failures.is_empty(), "{failures:#?}");
}

#[test]
fn lrat_check_is_never_the_looser_reader_over_a_byte_mutation_corpus() {
    // Take small valid texts and damage them one byte at a time (delete, or
    // replace with a spread of separators, digits, signs and comment bytes).
    // Wherever the readers disagree, it must be `lrat-check` that refuses.
    let seeds = [
        "p cnf 3 2\n1 -2 0\n2 3 0\n",
        "c hi\np cnf 2 2\n1 0\n-1 2 0\n",
        "p cnf 2 1\n1\n2 0\n",
    ];
    let subs: &[u8] = b" \t\r\n\x0b\x0c%c-+0159pn\xff";
    let (mut cases, mut stricter) = (0, 0);
    for seed in seeds {
        let bytes = seed.as_bytes();
        for i in 0..bytes.len() {
            let mut variants: Vec<Vec<u8>> = Vec::new();
            let mut gone = bytes.to_vec();
            gone.remove(i);
            variants.push(gone);
            for &s in subs {
                let mut v = bytes.to_vec();
                v[i] = s;
                variants.push(v);
                let mut ins = bytes.to_vec();
                ins.insert(i, s);
                variants.push(ins);
            }
            for v in variants {
                // drat-check takes &str; a non-UTF-8 text is rejected by both
                // before it matters (lrat-check reads bytes and rejects it as
                // a non-integer token).
                let Ok(text) = String::from_utf8(v.clone()) else {
                    assert!(lrat_check::check(&v, "").is_err());
                    continue;
                };
                cases += 1;
                match relation(&text) {
                    Relation::LratLooser => {
                        panic!("lrat-check accepts what drat-check rejects: {text:?}")
                    }
                    Relation::LratStricter => stricter += 1,
                    _ => {}
                }
            }
        }
    }
    assert!(cases > 1000, "{cases}");
    assert!(stricter > 0, "the corpus never exercised a difference");
}

fn lit(d: i32) -> Lit {
    Lit::from_dimacs(i64::from(d)).expect("a nonzero literal")
}

fn cnf(num_vars: usize, clauses: &[&[i32]]) -> Cnf {
    let mut c = Cnf::new(num_vars);
    for cl in clauses {
        let ls: Vec<Lit> = cl.iter().map(|&d| lit(d)).collect();
        c.add_clause(&ls);
    }
    c
}

/// A small corpus of what `write_dimacs` emits: UNSAT formulas (so a real
/// certificate exists) and a few satisfiable ones and degenerate shapes.
fn corpus() -> Vec<Cnf> {
    let mut out = vec![
        cnf(2, &[&[1, 2], &[1, -2], &[-1, 2], &[-1, -2]]),
        cnf(1, &[&[1], &[-1]]),
        cnf(3, &[&[1, -1, 2], &[1, 2, 3], &[-1], &[-2], &[-3, 3]]),
        cnf(3, &[&[1, 1, 2], &[-1, -1], &[-2, -2, -2]]),
        cnf(2, &[&[], &[1]]),
        cnf(4, &[&[1, 2], &[-1, 2], &[1, -2], &[-1, -2], &[3, 4]]),
        cnf(5, &[&[1, 2, 3, 4, 5], &[-1], &[-2], &[-3], &[-4], &[-5]]),
        cnf(0, &[]),
        cnf(3, &[]),
    ];
    // pigeonhole 3 pigeons, 2 holes: variable p*2+h+1
    let mut php: Vec<Vec<i32>> = Vec::new();
    let var = |p: i32, h: i32| p * 2 + h + 1;
    for p in 0..3 {
        php.push((0..2).map(|h| var(p, h)).collect());
    }
    for h in 0..2 {
        for a in 0..3 {
            for b in a + 1..3 {
                php.push(vec![-var(a, h), -var(b, h)]);
            }
        }
    }
    let refs: Vec<&[i32]> = php.iter().map(|c| c.as_slice()).collect();
    out.push(cnf(6, &refs));
    out
}

/// Re-spell a DIMACS text without changing its meaning.
fn respell(text: &str, how: usize) -> String {
    match how {
        0 => text.to_string(),
        1 => text.replace('\n', "\r\n"),
        2 => format!("c produced by a test\nc second comment\n{text}"),
        3 => text.replace(' ', "\t"),
        4 => text.replace(" 0\n", "\n0\n"), // the terminator on its own line
        5 => text
            .replace('\n', "\nc between lines\n")
            .replacen("c between lines\n", "", 1),
        6 => format!("{text}c trailing\n\n\n"),
        _ => text.replace(' ', "   "),
    }
}

#[test]
fn both_readers_read_the_same_clauses_in_every_spelling() {
    let (mut unsat, mut texts) = (0, 0);
    for (n, f) in corpus().into_iter().enumerate() {
        let text = write_dimacs(&f);
        let mut s = Solver::from_cnf_with_certificates(&f);
        let sat = s.solve() != SolveResult::Unsat;
        let proofs = (!sat).then(|| {
            (
                s.proof().expect("DRAT").to_drat_text(),
                s.lrat_proof().expect("LRAT").to_lrat_text(),
            )
        });
        for how in 0..8 {
            let spelled = respell(&text, how);
            texts += 1;
            // Whole-text agreement first (never looser).
            assert_ne!(relation(&spelled), Relation::LratLooser, "{n}/{how}");
            if how == 0 {
                assert_eq!(relation(&spelled), Relation::BothAccept, "{n}: {spelled:?}");
            }
            // Then the same clauses: a real certificate must check in both
            // whenever both readers accept the spelling.
            if let (Some((drat, lrat)), Relation::BothAccept) = (&proofs, relation(&spelled)) {
                drat_check::check(&spelled, drat)
                    .unwrap_or_else(|e| panic!("{n}/{how}: drat-check: {e}\n{spelled:?}"));
                lrat_check::check(&spelled, lrat)
                    .unwrap_or_else(|e| panic!("{n}/{how}: lrat-check: {e}\n{spelled:?}"));
                unsat += 1;
            }
        }
    }
    assert!(
        unsat >= 50,
        "UNSAT spellings checked by both: {unsat} of {texts}"
    );
}

#[test]
fn a_formula_one_clause_off_is_rejected_by_both_checkers() {
    // The converse of "same clauses": drop a clause from the text (keeping the
    // header consistent) and a certificate for the original must not check in
    // either checker. A reader that quietly skipped a clause would pass.
    let f = cnf(2, &[&[1, 2], &[1, -2], &[-1, 2], &[-1, -2]]);
    let mut s = Solver::from_cnf_with_certificates(&f);
    assert_eq!(s.solve(), SolveResult::Unsat);
    let (drat, lrat) = (
        s.proof().unwrap().to_drat_text(),
        s.lrat_proof().unwrap().to_lrat_text(),
    );
    let weak = cnf(2, &[&[1, 2], &[1, -2], &[-1, 2]]); // satisfiable
    let text = write_dimacs(&weak);
    assert!(drat_check::check(&text, &drat).is_err());
    assert!(lrat_check::check(&text, &lrat).is_err());
}

#[test]
fn a_tautology_misread_would_make_a_bad_proof_check_but_neither_reader_does() {
    // F = (x1 or not x1) and (x2): satisfiable, so no honest proof ends in
    // the empty clause. Read correctly, clause 1 is a tautology and says
    // nothing. Misread with its negative sign lost, it would be the unit
    // (x1), and then "x1 is implied, by clause 1" would check. So this
    // lemma passes exactly when the tautology is misread.
    //
    // * `lrat-check`: assume not x1; clause 1 has x1 false and -x1 true, so
    //   it is satisfied and the hint is refused (`HintNotUnit`).
    // * `drat-check`: the same lemma without hints; propagation finds no
    //   conflict, so it is refused and is not a parse error.
    let text = "p cnf 2 2\n1 -1 0\n2 0\n";
    assert_eq!(
        lrat_check::check(text, "3 1 0 1 0\n"),
        Err(lrat_check::Rejection::HintNotUnit { line: 1, id: 1 })
    );
    let r = drat_check::check(text, "1 0\n");
    assert!(
        r.is_err() && !matches!(r, Err(drat_check::Rejection::Parse(_))),
        "{r:?}"
    );
}
