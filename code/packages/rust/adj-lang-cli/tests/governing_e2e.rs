//! End-to-end test for the ADJ73 `governing` section (defeasible precedence) through the
//! built CLI binary. A binding query gets a precedence-resolved view alongside `recall`:
//! every distinct answer tagged `governing` / `defeated` / `conflict_peer` + its standing.
//!
//! NOTE: the `functional` / `priority:` SURFACE syntax (adj-lang PR-C) is a separate PR; until
//! it merges this binary can't parse those, so this test covers the engine-backed render for a
//! non-functional predicate (every answer governs — the back-compat baseline). The functional
//! override path is proven at the engine + adj-lang lowering level (logic-engine `govern` tests
//! + adj-lang `functional_and_priority_tiers_resolve_a_conflict`).

#[path = "common/scratch.rs"]
mod scratch;
use scratch::scratch;

use std::path::PathBuf;
use std::process::Command;

fn run(program: &PathBuf) -> (bool, String) {
    let out = Command::new(env!("CARGO_BIN_EXE_adj-lang-cli"))
        .arg(program)
        .output()
        .expect("run adj-lang-cli");
    (out.status.success(), String::from_utf8(out.stdout).unwrap())
}

#[test]
fn governing_section_tags_every_binding_answer() {
    let dir = scratch("basic");
    std::fs::write(
        dir.join("case.adj"),
        "relate deficient_in(tay_sachs, hexosaminidase_a) trust authoritative\n\
         relate deficient_in(gaucher, glucocerebrosidase) trust authoritative\n\
         ? deficient_in($Disease, $Enzyme)\n",
    )
    .unwrap();
    let (ok, out) = run(&dir.join("case.adj"));
    assert!(ok, "cli should succeed: {out}");
    // The governing section is present and parallels recall.
    assert!(out.contains("\"governing\""), "has a governing section: {out}");
    // A non-functional predicate ⇒ every answer governs, none defeated, no conflict.
    assert!(out.contains("\"status\":\"governing\""), "answers are governing: {out}");
    assert!(!out.contains("\"status\":\"defeated\""), "nothing defeated: {out}");
    assert!(out.contains("\"has_conflict\":false"), "no conflict: {out}");
    // Bindings + the ground answer term are carried.
    assert!(out.contains("\"Enzyme\":\"hexosaminidase_a\""), "carries bindings: {out}");
    assert!(
        out.contains("deficient_in(tay_sachs, hexosaminidase_a)"),
        "carries the ground answer term: {out}"
    );
}

#[test]
fn governing_section_absent_when_no_binding_query() {
    let dir = scratch("none");
    // A ground hypothesis query (no `$var`) is not a binding query → no governing section.
    std::fs::write(dir.join("case.adj"), "prior 0.1 for acs\n? acs\n").unwrap();
    let (ok, out) = run(&dir.join("case.adj"));
    assert!(ok, "cli should succeed: {out}");
    assert!(!out.contains("\"governing\""), "no governing section for a ground query: {out}");
}

#[test]
fn recall_keeps_each_ordered_derivation_that_governance_groups() {
    let dir = scratch("paired_projections");
    std::fs::write(
        dir.join("case.adj"),
        r#"
relate first(alpha) source "first premise" locator "2:7" trust inferred
relate second(alpha) source "second premise" locator "9:15" trust inferred
rule { head: chosen($C) when: first($C) source "first inference" }
rule { head: chosen($C) when: second($C) source "second inference" }
? chosen($C)
? missing($C)
"#,
    )
    .unwrap();

    let (ok, output) = run(&dir.join("case.adj"));
    assert!(ok, "{output}");
    let doc: serde_json::Value = serde_json::from_str(&output).unwrap();
    let recalls = doc["recall"].as_array().unwrap();
    let governed = doc["governing"].as_array().unwrap();
    assert_eq!(recalls.len(), 2);
    assert_eq!(governed.len(), 2);
    let proofs = recalls[0]["answers"].as_array().unwrap();
    let answers = governed[0]["answers"].as_array().unwrap();
    assert_eq!(proofs.len(), 2);
    assert_eq!(answers.len(), 1);
    for (i, (premise, inference, locator)) in [
        ("first premise", "first inference", "2:7"),
        ("second premise", "second inference", "9:15"),
    ]
    .into_iter()
    .enumerate()
    {
        let proof = &proofs[i];
        assert_eq!(proof["bindings"], answers[0]["bindings"]);
        assert_eq!(proof["bindings"]["C"], "alpha");
        assert_eq!(proof["citations"][0]["source"], premise);
        assert_eq!(proof["citations"][0]["locator"], locator);
        let steps = proof["steps"].as_array().unwrap();
        assert_eq!(steps.len(), 2);
        assert_eq!(steps[0]["source"], inference);
        assert_eq!(steps[1]["source"], premise);
    }
    assert_eq!(answers[0]["term"], "chosen(alpha)");
    assert_eq!(answers[0]["status"], "governing");
    assert_eq!(recalls[1]["answers"], serde_json::json!([]));
    assert_eq!(recalls[1]["abstained"], true);
    assert_eq!(governed[1]["answers"], serde_json::json!([]));
    assert_eq!(governed[1]["has_conflict"], false);
}
