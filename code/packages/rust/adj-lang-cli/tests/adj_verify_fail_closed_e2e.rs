//! `adj-verify` fails closed (ADJ-REASON-MATH §E.5.1).
//!
//! Each test is one probe that used to report `"verified":true` with exit 0
//! although nothing, or only part of the program, had been re-checked.

#[path = "common/scratch.rs"]
mod scratch;
use scratch::scratch;

use std::process::Command;

/// Write `src` to a scratch directory, run `adj-verify` on it, and return
/// `(exit code, stdout)`.
fn verify(tag: &str, src: &str) -> (i32, String) {
    let dir = scratch(tag);
    let program = dir.join("case.adj");
    std::fs::write(&program, src).unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_adj-verify"))
        .arg(&program)
        .output()
        .expect("run adj-verify");
    (
        out.status.code().expect("adj-verify exited"),
        String::from_utf8(out.stdout).unwrap(),
    )
}

fn assert_rejected(code: i32, out: &str, reason: &str) {
    assert_eq!(code, 1, "{out}");
    assert!(out.starts_with("{\"verified\":false,"), "{out}");
    assert!(out.contains("\"fully_verified\":false"), "{out}");
    assert!(out.contains(&format!("\"reason\":\"{reason}\"")), "{out}");
}

#[test]
fn an_empty_program_verifies_nothing() {
    let (code, out) = verify("fc_empty", "");
    assert_rejected(code, &out, "nothing_checked");
}

#[test]
fn a_typo_query_verifies_nothing() {
    let (code, out) = verify("fc_typo", "prior 0.2 for influenza\n? flu\n");
    assert_rejected(code, &out, "nothing_checked");
}

#[test]
fn constraints_are_listed_as_unchecked() {
    // Unsatisfiable, and `adj-verify` never calls the solver.
    let (code, out) = verify(
        "fc_constraints",
        "symbol x : scalar\nconstrain x > 3\nconstrain x < 1\ncheck\n",
    );
    assert_rejected(code, &out, "unchecked_constructs");
    assert!(out.contains("\"unchecked\":[\"constraints\"]"), "{out}");
}

#[test]
fn constraints_beside_checked_steps_still_fail() {
    let (code, out) = verify(
        "fc_constraints_mixed",
        "prior 0.2 for flu\n? flu\nsymbol x : scalar\nconstrain x > 3\ncheck\n",
    );
    assert_rejected(code, &out, "unchecked_constructs");
}

#[test]
fn a_state_machine_is_listed_as_unchecked() {
    let (code, out) = verify(
        "fc_statemachine",
        "statemachine spin {\n    initial a\n    state a { transition on true to b }\n    \
         state b { transition on true to a }\n    exit when done yield ok\n    budget 8 steps\n    \
         source \"loop (worked example)\"\n    trust inferred\n}\nprior 0.2 for flu\n? flu\n",
    );
    assert_rejected(code, &out, "unchecked_constructs");
    assert!(
        out.contains("\"unchecked\":[\"state_machine:spin\"]"),
        "{out}"
    );
}

#[test]
fn computed_table_lookups_are_listed_as_unchecked() {
    let table = "table calibration {\n    columns input, output\n    row (0, 0)\n    \
                 row (10, 100)\n    source \"A worked calibration table.\"\n    \
                 locator \"https://example.test/calibration\"\n    trust consensus\n}\n\
                 ? calibration($i, $o)\n";
    for mode in ["range", "interpolated", "nearest"] {
        let (code, out) = verify(
            &format!("fc_lookup_{mode}"),
            &format!("{table}? lookup calibration input = 5 mode {mode} give output\n"),
        );
        assert_rejected(code, &out, "unchecked_constructs");
        assert!(
            out.contains(&format!("\"unchecked\":[\"lookup:{mode}:calibration\"]")),
            "{out}"
        );
    }
}

const PRECEDENCE: &str = "functional timing(decision)\n\
    relate stable_routine_pending(yes)\n\
    rule { head: timing(await_culture) when: stable_routine_pending(yes) priority: mandatory }\n\
    rule { head: timing(treat_now) when: stable_routine_pending(yes) priority: default }\n";

#[test]
fn a_defeated_derivation_is_labelled() {
    let (code, out) = verify("fc_defeat_binding", &format!("{PRECEDENCE}? timing($D)\n"));
    assert_eq!(
        code, 0,
        "a defeated derivation is still a sound step: {out}"
    );
    assert!(out.contains("\"defeated_answers\":1"), "{out}");
    assert!(
        out.contains("\"answer\":\"timing(treat_now)\",\"status\":\"defeated\""),
        "{out}"
    );
}

#[test]
fn a_ground_query_for_a_defeated_answer_is_labelled() {
    // Asking only for the loser must not hide that a rival defeats it.
    let (code, out) = verify(
        "fc_defeat_ground",
        &format!("{PRECEDENCE}? timing(treat_now)\n"),
    );
    assert_eq!(code, 0, "{out}");
    assert!(out.contains("\"defeated_answers\":1"), "{out}");
    assert!(
        out.contains("\"answer\":\"timing(treat_now)\",\"status\":\"defeated\""),
        "{out}"
    );
    // The winner was not asked for, so it is not reported as an answer.
    assert!(
        !out.contains("\"answer\":\"timing(await_culture)\""),
        "{out}"
    );
}

#[test]
fn a_missing_quote_pin_is_visible_but_does_not_fail() {
    let (code, out) = verify("fc_no_pin", "observe wet\n? wet\n");
    assert_eq!(code, 0, "{out}");
    assert!(
        out.starts_with("{\"verified\":true,\"fully_verified\":false,"),
        "{out}"
    );
    assert!(out.contains("\"reason\":null"), "{out}");
    assert!(out.contains("\"unchecked\":[]"), "{out}");
    assert!(!out.contains("\"quotes_unverified\":0,"), "{out}");
    assert!(out.contains("\"quotes_unverified\":"), "{out}");
}

#[test]
fn a_typo_query_beside_checked_work_still_fails() {
    for (tag, src) in [
        ("fc_typo_lr", "prior 0.2 for flu\n? flu\n? typo\n"),
        ("fc_typo_let", "let x = 1 + 1\n? typo\n"),
    ] {
        let (code, out) = verify(tag, src);
        assert_rejected(code, &out, "unproven_query");
        assert!(out.contains("\"unproven_queries\":[\"typo\"]"), "{out}");
    }
}

#[test]
fn a_withheld_formula_is_listed_as_unchecked() {
    let (code, out) = verify(
        "fc_withheld",
        "formulabook m {\n formula ratio(a, b) = a / b\n   requires nonzero(b)\n   \
         source \"x\" trust authoritative\n}\nobserve n(9)\nobserve d(0)\n\
         ? ratio(n, d)\nprior 0.2 for flu\n? flu\n",
    );
    assert_rejected(code, &out, "unchecked_constructs");
    assert!(out.contains("\"formula_abstention:ratio\""), "{out}");
}

#[test]
fn a_conflict_group_too_large_to_resolve_is_unchecked() {
    let mut src = String::from("functional p(d)\n");
    for i in 0..300 {
        src.push_str(&format!("relate p(a{i})\n"));
    }
    src.push_str("? p(a0)\n");
    let (code, out) = verify("fc_large_group", &src);
    assert_rejected(code, &out, "unchecked_constructs");
    assert!(out.contains("\"precedence:p(a0)\""), "{out}");
}

/// Precedence over many contexted rules used to rebuild the context order for
/// every comparison, which took tens of seconds at this size.
#[test]
fn a_large_contexted_conflict_group_still_resolves() {
    let mut src = String::from("functional p(d)\nrelate go(yes)\n");
    for i in 0..200 {
        src.push_str(&format!(
            "rule {{ head: p(a{i}) when: go(yes) priority: default context: c{i} }}\n"
        ));
    }
    for i in 0..3000 {
        src.push_str(&format!("relate filler(f{i})\n"));
    }
    src.push_str("? p(a0)\n");
    let (code, out) = verify("fc_contexts", &src);
    assert_eq!(code, 0, "{out}");
    assert!(out.contains("\"conflicting_answers\":1"), "{out}");
}

/// `1` and `1.0` print alike but are different conflict groups. A precedence
/// cache keyed on the printed form reused the first group's answer for the
/// second and dropped its defeat.
#[test]
fn groups_that_print_alike_do_not_share_a_precedence_result() {
    let (code, out) = verify(
        "fc_print_alike",
        "functional p(g, d)\nrelate go(yes)\n\
         rule { head: p(1, a) when: go(yes) priority: default }\n\
         rule { head: p(1.0, b) when: go(yes) priority: default }\n\
         rule { head: p(1.0, c) when: go(yes) priority: specific }\n\
         ? p(1, a)\n? p(1.0, b)\n",
    );
    assert_eq!(code, 0, "{out}");
    assert!(out.contains("\"defeated_answers\":1"), "{out}");
}
