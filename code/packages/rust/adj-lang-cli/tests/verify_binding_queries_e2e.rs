//! Binding recall must be verified through SLD, just as it is executed by the
//! CLI. Empty differential placeholders are not additional evidence. Mixed
//! cases ensure that genuine ground-hypothesis LR verification is preserved.

#[path = "common/scratch.rs"]
mod scratch;
use scratch::scratch;

use logic_engine::ContentHash;
use serde_json::Value;
use std::process::Command;

fn run(extra: &str, snapshots: bool) -> Value {
    let dir = scratch("verify-binding");
    let doc = b"The note records a question.";
    let hex = ContentHash::of(doc).as_hex().to_string();
    let snaps = dir.join("snapshots");
    std::fs::create_dir(&snaps).unwrap();
    if snapshots {
        std::fs::write(snaps.join(&hex), doc).unwrap();
    }
    let program = format!(
        "relate recorded(question, note)\n    quote \"The note records a question.\" at 0 snapshot \"{hex}\"\n    source \"test note\" trust inferred\n? recorded(question, $Where)\n{extra}\n"
    );
    let path = dir.join("case.adj");
    std::fs::write(&path, program).unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_adj-verify"))
        .args(["--snapshots"])
        .arg(&snaps)
        .arg(&path)
        .output()
        .unwrap();
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stdout));
    serde_json::from_slice(&output.stdout).unwrap()
}

#[test]
fn pinned_binding_recall_is_fully_verified_without_lr_placeholders() {
    let result = run("", true);
    assert_eq!(result["fully_verified"], true, "{result}");
    assert_eq!(result["totals"]["proofs"], 1);
    assert_eq!(result["totals"]["proofs_fully_verified"], 1);
    assert!(result["queries"].as_array().unwrap().iter().all(|q| q["pass"] == "sld"));
}

#[test]
fn an_unresolved_binding_does_not_add_an_empty_lr_proof() {
    let result = run("? absent($Value)", true);
    assert_eq!(result["fully_verified"], true, "{result}");
    assert_eq!(result["totals"]["proofs"], 1);
    assert!(result["queries"].as_array().unwrap().iter().any(|q|
        q["query"] == "absent(Value)" && q["proofs"].as_array().unwrap().is_empty()));
}

#[test]
fn a_missing_snapshot_does_not_become_fully_verified() {
    let result = run("", false);
    assert_eq!(result["fully_verified"], false);
    assert_eq!(result["totals"]["quotes_verified"], 0);
}

#[test]
fn mixed_queries_keep_real_ground_hypothesis_lr_verification() {
    let result = run("prior 0.1 for hypothesis source \"unmigrated prior\" trust empirical\n? hypothesis", true);
    assert_eq!(result["fully_verified"], false);
    let lr = result["queries"].as_array().unwrap().iter().filter(|q| q["pass"] == "lr").collect::<Vec<_>>();
    assert_eq!(lr.len(), 1, "only the ground hypothesis enters LR: {result}");
    assert_eq!(lr[0]["query"], "hypothesis");
    assert!(lr[0]["proofs"].as_array().unwrap().iter().any(|p|
        p["steps"].as_array().unwrap().iter().any(|step| step["quote"]["why"] == "unmigrated")));
}
