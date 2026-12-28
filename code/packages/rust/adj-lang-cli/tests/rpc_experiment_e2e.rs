//! Replay the small RPC retry claims from synthetic report bytes only.

use serde_json::Value;
use std::{fs, path::Path, process::Command};

fn repo_root() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .nth(4)
        .expect("repository root")
}

fn verify(query: &Path, snapshots: &Path) -> (bool, Value) {
    let output = Command::new(env!("CARGO_BIN_EXE_adj-verify"))
        .arg("--snapshots")
        .arg(snapshots)
        .arg(query)
        .output()
        .expect("run adj-verify");
    let report = serde_json::from_slice(&output.stdout).expect("verification JSON");
    (output.status.success(), report)
}

#[test]
fn rpc_rs_claims_replay_but_eviction_limits_the_generalization() {
    let root = repo_root();
    let base = root.join("code/specs/data/papers/experiments/rpc-1984");
    let query_path = base.join("rpc-1984.query.adj");
    let snapshots = base.join("snapshots/sha256");
    let source = fs::read_to_string(&query_path).expect("generated RPC query");
    let ordered = [
        "observe baseline_rs_effects(2)",
        "observe cached_rs_effects(1)",
        "observe baseline_rs_result(2)",
        "observe cached_rs_result(1)",
        "? rs_avoids_one_increment",
        "? every_duplicate_has_one_effect",
    ];
    let positions: Vec<_> = ordered
        .iter()
        .map(|needle| source.find(needle).expect("ordered query item"))
        .collect();
    assert!(positions.windows(2).all(|pair| pair[0] < pair[1]));

    let (ok, trace) = verify(&query_path, &snapshots);
    assert!(ok, "{trace}");
    assert_eq!(trace["fully_verified"], true);
    for identity in ["rs_avoids_one_increment", "every_duplicate_has_one_effect"] {
        let answer = trace["queries"]
            .as_array()
            .expect("queries")
            .iter()
            .find(|query| query["pass"] == "lr" && query["query"] == identity)
            .unwrap_or_else(|| panic!("missing actual query {identity}: {trace}"));
        let proofs = answer["proofs"].as_array().expect("replayed proof list");
        assert!(!proofs.is_empty(), "{identity}: {answer}");
        assert!(
            proofs
                .iter()
                .all(|proof| proof["passed"] == true && proof["fully_verified"] == true)
        );
    }

    let computations = trace["computations"].as_array().expect("computations");
    let one = computations
        .iter()
        .find(|entry| entry["derivation"]["value"] == 1)
        .expect("RS computation derives 2 minus 1 as one");
    assert_eq!(one["derivation"]["op"], "-");
    assert_eq!(one["derivation"]["operands"][0]["value"], 2);
    assert_eq!(one["derivation"]["operands"][1]["value"], 1);
    assert_eq!(one["computation"]["status"], "rechecked");
    let report_bytes = fs::read(base.join("report.json")).expect("synthetic report");
    let snapshot_digest = source
        .split("snapshot \"")
        .nth(1)
        .and_then(|tail| tail.split('"').next())
        .expect("the query's evidence snapshot digest");
    assert_eq!(snapshot_digest.len(), 64);
    assert!(
        snapshot_digest
            .bytes()
            .all(|byte| byte.is_ascii_hexdigit() && !byte.is_ascii_uppercase())
    );
    assert_eq!(
        report_bytes,
        fs::read(snapshots.join(snapshot_digest)).expect("the addressed report snapshot")
    );
    let report: Value = serde_json::from_slice(&report_bytes).unwrap();
    let capacity_one = &report["retention"]["capacity_one"];
    let capacity_two = &report["retention"]["capacity_two"];
    assert_eq!(capacity_one["a_initial_result"], 1);
    assert_eq!(capacity_one["a_retry_result"], 3);
    assert_eq!(capacity_one["committed_increments"], 3);
    assert_eq!(capacity_two["a_retry_result"], 1);
    assert_eq!(capacity_two["committed_increments"], 2);
    // Replay verifies the evidence and rule chain. The independent eviction
    // record refutes applying the RS result to every duplicate call.

    let shifted_dir = tempfile::tempdir().expect("temporary shifted query");
    let shifted = shifted_dir.path().join("shifted.adj");
    for name in ["rpc-1984.rulebook.adj", "rpc-1984.dictionary.adj"] {
        fs::copy(base.join(name), shifted_dir.path().join(name)).unwrap();
    }
    let quote_start = source.find("quote ").expect("evidence pin");
    let offset_start = source[quote_start..]
        .find(" at ")
        .map(|offset| quote_start + offset + 4)
        .unwrap();
    let offset_end = source[offset_start..]
        .find(" snapshot ")
        .map(|offset| offset_start + offset)
        .unwrap();
    let old_offset: usize = source[offset_start..offset_end].parse().unwrap();
    fs::write(
        &shifted,
        format!(
            "{}{}{}",
            &source[..offset_start],
            old_offset + 1,
            &source[offset_end..]
        ),
    )
    .unwrap();
    let (shift_ok, shifted_trace) = verify(&shifted, &snapshots);
    assert!(!shift_ok, "{shifted_trace}");
    assert_eq!(shifted_trace["fully_verified"], false);
    assert_eq!(shifted_trace["first_failure"]["pass"], "input_quote");
    assert_eq!(
        shifted_trace["first_failure"]["quote"]["status"],
        "quote_missing"
    );
}
