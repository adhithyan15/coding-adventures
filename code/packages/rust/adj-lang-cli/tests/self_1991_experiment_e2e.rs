//! Replay the synthetic 1991-revision Self cache experiment from exact report bytes.

use serde_json::Value;
use std::{fs, path::Path, process::Command};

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

fn answer<'a>(trace: &'a Value, identity: &str) -> &'a Value {
    trace["queries"]
        .as_array()
        .expect("query results")
        .iter()
        .find(|query| query["pass"] == "lr" && query["query"] == identity)
        .unwrap_or_else(|| panic!("missing actual query {identity}: {trace}"))
}

#[test]
fn value_edit_replays_and_shadow_churn_refutes_the_universal_cache_claim() {
    let root = repo_root();
    let base = root.join("code/specs/data/papers/experiments/self-1991");
    let query_path = base.join("self-1991.query.adj");
    let snapshots = base.join("snapshots/sha256");
    let source = fs::read_to_string(&query_path).expect("generated Self query");
    let ordered = [
        "observe conservative_value_probes(24)",
        "observe selective_value_probes(3)",
        "observe churn_uncached_probes(20)",
        "observe churn_conservative_probes(20)",
        "observe churn_selective_probes(20)",
        "? value_edit_selective_saves_probes",
        "? selective_cache_always_saves",
        "? shadow_churn_saves_zero",
    ];
    let positions: Vec<_> = ordered
        .iter()
        .map(|needle| source.find(needle).expect("ordered query item"))
        .collect();
    assert!(positions.windows(2).all(|pair| pair[0] < pair[1]));

    let report_bytes = fs::read(base.join("report.json")).expect("synthetic report");
    let digest = source
        .split("snapshot \"")
        .nth(1)
        .and_then(|tail| tail.split('\"').next())
        .expect("evidence snapshot digest");
    assert_eq!(digest.len(), 64);
    assert!(digest
        .bytes()
        .all(|byte| byte.is_ascii_hexdigit() && !byte.is_ascii_uppercase()));
    assert_eq!(
        report_bytes,
        fs::read(snapshots.join(digest)).expect("addressed report snapshot")
    );

    let (ok, trace) = verify(&query_path, &snapshots, false);
    assert!(ok, "{trace}");
    assert_eq!(trace["fully_verified"], true);
    for identity in [
        "value_edit_selective_saves_probes",
        "selective_cache_always_saves",
        "shadow_churn_saves_zero",
    ] {
        let result = answer(&trace, identity);
        let proofs = result["proofs"].as_array().expect("proof list");
        assert!(!proofs.is_empty(), "{identity}: {result}");
        assert!(proofs
            .iter()
            .all(|proof| proof["passed"] == true && proof["fully_verified"] == true));
    }
    let computed = trace["computations"]
        .as_array()
        .expect("computations")
        .iter()
        .find(|entry| entry["derivation"]["value"] == 21)
        .expect("24 minus 3 probe calculation");
    assert_eq!(computed["derivation"]["op"], "-");
    assert_eq!(computed["derivation"]["operands"][0]["value"], 24);
    assert_eq!(computed["derivation"]["operands"][1]["value"], 3);
    assert_eq!(computed["computation"]["status"], "rechecked");

    let report: Value = serde_json::from_slice(&report_bytes).expect("model report");
    let case = |schedule: &str, policy: &str| {
        report["cases"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["schedule"] == schedule && row["policy"] == policy)
            .unwrap_or_else(|| panic!("missing {schedule}/{policy}"))
    };
    for (schedule, policy, hits, misses, capacity, mutations) in [
        ("stable", "uncached", 0, 0, 0, 0),
        ("stable", "conservative", 7, 1, 1, 0),
        ("stable", "selective", 7, 1, 1, 0),
        ("value-edits", "uncached", 0, 0, 0, 7),
        ("value-edits", "conservative", 0, 8, 1, 7),
        ("value-edits", "selective", 7, 1, 1, 7),
        ("shadow-parent", "uncached", 0, 0, 0, 3),
        ("shadow-parent", "conservative", 4, 4, 1, 3),
        ("shadow-parent", "selective", 4, 4, 1, 3),
        ("shadow-churn", "uncached", 0, 0, 0, 7),
        ("shadow-churn", "conservative", 0, 8, 1, 7),
        ("shadow-churn", "selective", 0, 8, 1, 7),
    ] {
        let row = case(schedule, policy);
        assert_eq!(row["cache_hits"], hits, "{schedule}/{policy} hits");
        assert_eq!(row["cache_misses"], misses, "{schedule}/{policy} misses");
        assert_eq!(
            row["cache_entry_capacity"], capacity,
            "{schedule}/{policy} space"
        );
        assert_eq!(
            row["mutation_count"], mutations,
            "{schedule}/{policy} edits"
        );
    }
    assert_eq!(case("value-edits", "conservative")["name_probes"], 24);
    assert_eq!(case("value-edits", "selective")["name_probes"], 3);
    assert_eq!(case("shadow-churn", "uncached")["name_probes"], 20);
    assert_eq!(case("shadow-churn", "conservative")["name_probes"], 20);
    assert_eq!(case("shadow-churn", "selective")["name_probes"], 20);
    assert_eq!(case("shadow-churn", "selective")["weighted_cost"], 230);
    let churn_tie = trace["computations"]
        .as_array()
        .expect("computations")
        .iter()
        .find(|entry| entry["derivation"]["value"] == 0)
        .expect("conservative-versus-selective churn calculation");
    assert_eq!(churn_tie["derivation"]["op"], "-");
    assert_eq!(churn_tie["derivation"]["operands"][0]["value"], 20);
    assert_eq!(churn_tie["derivation"]["operands"][1]["value"], 20);
    assert_eq!(churn_tie["computation"]["status"], "rechecked");
    // Adj replay validates the intentionally wrong universal answer. The literal
    // churn record independently refutes that conclusion.
    assert_eq!(answer(&trace, "selective_cache_always_saves")["pass"], "lr");

    let shifted_dir = tempfile::tempdir().expect("temporary shifted query");
    let shifted = shifted_dir.path().join("shifted.adj");
    for name in ["self-1991.rulebook.adj", "self-1991.dictionary.adj"] {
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
    let sentinel_query = redacted_dir.path().join("sentinel.adj");
    for name in ["self-1991.rulebook.adj", "self-1991.dictionary.adj"] {
        fs::copy(base.join(name), redacted_dir.path().join(name)).unwrap();
    }
    let sentinel = "SELF-ARTIFICIAL-REDACTION-SENTINEL";
    fs::write(
        &sentinel_query,
        source.replace("Synthetic Self slot-cache report", sentinel),
    )
    .unwrap();
    let (ordinary_ok, ordinary_trace) = verify(&sentinel_query, &snapshots, false);
    assert!(ordinary_ok, "{ordinary_trace}");
    assert!(ordinary_trace.to_string().contains(sentinel));
    let (sensitive_ok, sensitive_trace) = verify(&sentinel_query, &snapshots, true);
    assert!(sensitive_ok, "{sensitive_trace}");
    assert_eq!(
        sensitive_trace["fully_verified"],
        ordinary_trace["fully_verified"]
    );
    assert!(!sensitive_trace.to_string().contains(sentinel));
}
