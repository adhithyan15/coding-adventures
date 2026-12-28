//! Replay the bounded Mach-inspired message model from synthetic report bytes.

use serde_json::Value;
use std::{fs, path::Path, process::Command};

const SENTINEL: &str = "MACH-ARTIFICIAL-REDACTION-SENTINEL";

fn repo_root() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .nth(4)
        .expect("repository root")
}

fn verify(query: &Path, snapshots: &Path, sensitive: bool) -> (bool, Value) {
    let output = Command::new(env!("CARGO_BIN_EXE_adj-verify"))
        .env("ADJ_SENSITIVE_INPUT", if sensitive { "1" } else { "0" })
        .arg("--snapshots")
        .arg(snapshots)
        .arg(query)
        .output()
        .expect("run adj-verify");
    let report = serde_json::from_slice(&output.stdout).expect("verification JSON");
    (output.status.success(), report)
}

fn query_answer<'a>(trace: &'a Value, identity: &str) -> &'a Value {
    trace["queries"]
        .as_array()
        .expect("query results")
        .iter()
        .find(|query| query["pass"] == "lr" && query["query"] == identity)
        .unwrap_or_else(|| panic!("missing actual query {identity}: {trace}"))
}

#[test]
fn sparse_saving_replays_but_dense_case_refutes_the_universal_conclusion() {
    let root = repo_root();
    let base = root.join("code/specs/data/papers/experiments/mach-1986");
    let query_path = base.join("mach-1986.query.adj");
    let snapshots = base.join("snapshots/sha256");
    let source = fs::read_to_string(&query_path).expect("generated Mach query");
    let ordered = [
        "observe boundary_eager_bytes(16384)",
        "observe boundary_cow_bytes(8192)",
        "observe boundary_saved_bytes(8192)",
        "observe dense_saved_bytes(0)",
        "? boundary_copy_saving",
        "? cow_saves_in_every_case",
    ];
    let positions: Vec<_> = ordered
        .iter()
        .map(|needle| source.find(needle).expect("ordered query item"))
        .collect();
    assert!(positions.windows(2).all(|pair| pair[0] < pair[1]));

    let report_bytes = fs::read(base.join("report.json")).expect("synthetic report");
    let snapshot_digest = source
        .split("snapshot \"")
        .nth(1)
        .and_then(|tail| tail.split('"').next())
        .expect("the query's evidence snapshot digest");
    assert_eq!(snapshot_digest.len(), 64);
    assert!(snapshot_digest.bytes().all(|byte| byte.is_ascii_hexdigit()));
    assert_eq!(
        report_bytes,
        fs::read(snapshots.join(snapshot_digest)).expect("addressed report snapshot")
    );

    let (ok, trace) = verify(&query_path, &snapshots, false);
    assert!(ok, "{trace}");
    assert_eq!(trace["fully_verified"], true);
    for identity in ["boundary_copy_saving", "cow_saves_in_every_case"] {
        let answer = query_answer(&trace, identity);
        assert!(
            answer["proofs"].as_array().is_some_and(|proofs| {
                !proofs.is_empty()
                    && proofs
                        .iter()
                        .all(|proof| proof["passed"] == true && proof["fully_verified"] == true)
            }),
            "{identity}: {answer}"
        );
    }
    let computed = trace["computations"]
        .as_array()
        .expect("computations")
        .iter()
        .find(|entry| entry["derivation"]["value"] == 8_192)
        .expect("the cited 16,384 minus 8,192 calculation");
    assert_eq!(computed["derivation"]["op"], "-");
    assert_eq!(computed["derivation"]["operands"][0]["value"], 16_384);
    assert_eq!(computed["derivation"]["operands"][1]["value"], 8_192);
    assert_eq!(computed["computation"]["status"], "rechecked");

    let report: Value = serde_json::from_slice(&report_bytes).expect("model report");
    let dense = report["cases"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["case_id"] == "p4096-dense-b")
        .expect("independent dense row");
    assert_eq!(dense["eager"]["payload_bytes_copied"], 16_384);
    assert_eq!(dense["copy_on_write"]["payload_bytes_copied"], 16_384);
    assert_eq!(dense["copy_bytes_saved"], 0);
    // ADJ's successful replay is separate from this independently checked
    // semantic counterexample to the universal conclusion.
    assert_eq!(
        query_answer(&trace, "cow_saves_in_every_case")["pass"],
        "lr"
    );
    assert_eq!(dense["copy_bytes_saved"].as_i64().unwrap() > 0, false);

    let shifted_dir = tempfile::tempdir().expect("temporary shifted query");
    let shifted = shifted_dir.path().join("shifted.adj");
    for name in ["mach-1986.rulebook.adj", "mach-1986.dictionary.adj"] {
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
    let (shift_ok, shifted_trace) = verify(&shifted, &snapshots, false);
    assert!(!shift_ok, "{shifted_trace}");
    assert_eq!(shifted_trace["fully_verified"], false);
    assert_eq!(shifted_trace["first_failure"]["pass"], "input_quote");
    assert_eq!(
        shifted_trace["first_failure"]["quote"]["status"],
        "quote_missing"
    );

    let redacted_dir = tempfile::tempdir().expect("temporary sentinel query");
    let redacted_query = redacted_dir.path().join("sentinel.adj");
    for name in ["mach-1986.rulebook.adj", "mach-1986.dictionary.adj"] {
        fs::copy(base.join(name), redacted_dir.path().join(name)).unwrap();
    }
    let sentinel_source = source.replace("Synthetic Mach experiment", SENTINEL);
    fs::write(&redacted_query, &sentinel_source).unwrap();
    let (ordinary_ok, ordinary_trace) = verify(&redacted_query, &snapshots, false);
    assert!(ordinary_ok, "{ordinary_trace}");
    assert!(ordinary_trace.to_string().contains(SENTINEL));
    let (sensitive_ok, sensitive_trace) = verify(&redacted_query, &snapshots, true);
    assert!(sensitive_ok, "{sensitive_trace}");
    assert_eq!(
        sensitive_trace["fully_verified"],
        ordinary_trace["fully_verified"]
    );
    assert!(!sensitive_trace.to_string().contains(SENTINEL));
}
