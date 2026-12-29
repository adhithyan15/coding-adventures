//! A hypothesis nothing supports is `indeterminate`, never `determinate`
//! (ADJ14, "The decision"), as seen through the built `adj-lang-cli`.

#[path = "common/scratch.rs"]
mod scratch;
use scratch::scratch;

use std::process::Command;

fn run(tag: &str, src: &str) -> String {
    let dir = scratch(tag);
    let program = dir.join("case.adj");
    std::fs::write(&program, src).unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_adj-lang-cli"))
        .arg(&program)
        .output()
        .expect("run adj-lang-cli");
    assert!(out.status.success(), "a decision is not a CLI failure");
    String::from_utf8(out.stdout).unwrap()
}

#[test]
fn a_misspelled_query_is_indeterminate() {
    let out = run("no_support_typo", "prior 0.2 for influenza\n? flu\n");
    assert!(
        out.contains("\"decision\":{\"type\":\"indeterminate\",\"leader\":\"flu\",\"posterior\":0.5,\"reason\":\"no_support\"}"),
        "{out}"
    );
}

#[test]
fn several_unsupported_queries_are_indeterminate_not_a_kickback() {
    let out = run("no_support_two", "? flu\n? cold\n");
    assert!(out.contains("\"reason\":\"no_support\""), "{out}");
    assert!(!out.contains("\"type\":\"kickback\""), "{out}");
}
