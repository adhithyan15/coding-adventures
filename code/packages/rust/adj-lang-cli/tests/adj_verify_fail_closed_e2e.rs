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
