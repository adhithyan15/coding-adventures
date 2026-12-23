//! A ground query whose search gave up says so (ADJ-RULE-SUBSTRATE, "A search
//! that gave up").

#[path = "common/scratch.rs"]
mod scratch;
use scratch::scratch;

use std::process::Command;

fn run(tag: &str, src: &str) -> (i32, String) {
    let dir = scratch(tag);
    let program = dir.join("case.adj");
    std::fs::write(&program, src).unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_adj-lang-cli"))
        .arg(&program)
        .output()
        .expect("run adj-lang-cli");
    (
        out.status.code().expect("exited"),
        String::from_utf8(out.stdout).unwrap(),
    )
}

#[test]
fn a_self_recursive_ground_query_is_flagged() {
    let (code, out) = run("gt_rec", "rule { head: p when: p }\n? p\n");
    assert_eq!(code, 0, "{out}");
    assert!(out.contains("\"truncated_queries\":[\"p\"]"), "{out}");
    assert!(
        out.contains("\"reason\":\"search_limit_exceeded\""),
        "{out}"
    );
}

/// Evidence whose search gave up is treated as not observed, so the posterior
/// left it out. The decision must not read as settled.
#[test]
fn truncated_evidence_is_not_a_determinate_decision() {
    let (code, out) = run(
        "gt_ev",
        "prior 0.9 for sick\ncontributes 1000 from fever to sick\n\
         rule { head: fever when: fever }\n? sick\n",
    );
    assert_eq!(code, 0, "{out}");
    assert!(out.contains("\"truncated_queries\":[\"sick\"]"), "{out}");
    assert!(!out.contains("\"type\":\"determinate\""), "{out}");
}

/// An observed fact answers the gate by itself, so the rule that would loop is
/// never needed.
#[test]
fn directly_observed_evidence_is_not_flagged() {
    let (code, out) = run(
        "gt_direct",
        "prior 0.9 for sick\nobserve fever\ncontributes 1000 from fever to sick\n\
         rule { head: fever when: fever }\n? sick\n",
    );
    assert_eq!(code, 0, "{out}");
    assert!(!out.contains("truncated_queries"), "{out}");
    assert!(out.contains("\"type\":\"determinate\""), "{out}");
}
