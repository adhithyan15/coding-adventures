//! The scoped scheduler result replays from report bytes, while an
//! overgeneralized answer remains a separate semantic judgment.

use serde_json::Value;
use std::{fs, path::Path, process::Command};

fn repo_root() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .nth(4)
        .expect("repository root")
}

fn query_text() -> String {
    fs::read_to_string(
        repo_root().join("code/specs/data/papers/experiments/actor-1973/actor-1973.query.adj"),
    )
    .expect("checked-in Actor experiment query")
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

fn contains_verified_quote(value: &Value) -> bool {
    match value {
        Value::Object(object) => {
            object
                .get("quote")
                .is_some_and(|quote| quote["status"] == "verified")
                || object.values().any(contains_verified_quote)
        }
        Value::Array(values) => values.iter().any(contains_verified_quote),
        _ => false,
    }
}

fn find_predicate(value: &Value) -> Option<&Value> {
    match value {
        Value::Object(object) => object
            .get("predicate")
            .or_else(|| object.values().find_map(find_predicate)),
        Value::Array(values) => values.iter().find_map(find_predicate),
        _ => None,
    }
}

#[test]
fn actor_report_trace_replays_but_universal_fairness_is_not_established() {
    let root = repo_root();
    let base = root.join("code/specs/data/papers/experiments/actor-1973");
    let query = base.join("actor-1973.query.adj");
    let snapshots = base.join("snapshots/sha256");
    let source = query_text();
    let ordered_inputs = [
        "relate workload_policy(h8_a_before_b, restart_first)",
        "relate workload_policy(h8_a_before_b, snapshot_round)",
        "observe actor_a_turns(8)",
        "observe restart_rank(9)",
        "observe round_rank(2)",
    ];
    let positions = ordered_inputs
        .iter()
        .map(|needle| source.find(needle).expect("ordered input"))
        .collect::<Vec<_>>();
    assert!(positions.windows(2).all(|pair| pair[0] < pair[1]));
    let (ok, trace) = verify(&query, &snapshots);
    assert!(ok, "{trace}");
    assert_eq!(trace["fully_verified"], true);
    assert!(contains_verified_quote(&trace));
    for identity in [
        "snapshot_reduces_b_rank",
        "strict_b_rank_improvement_for_all_orders",
    ] {
        let answer = trace["queries"]
            .as_array()
            .unwrap()
            .iter()
            .find(|query| query["pass"] == "lr" && query["query"] == identity)
            .expect("actual LR query identity");
        let proofs = answer["proofs"].as_array().expect("replayed proof list");
        assert!(!proofs.is_empty(), "{identity}: {answer}");
        assert!(proofs
            .iter()
            .all(|proof| { proof["passed"] == true && proof["fully_verified"] == true }));
    }

    let computations = trace["computations"].as_array().expect("computations");
    let difference = computations
        .iter()
        .find(|entry| entry["derivation"]["value"] == 7)
        .expect("H=8 rank difference is traced as seven");
    assert_eq!(difference["derivation"]["op"], "-");
    assert_eq!(difference["computation"]["status"], "rechecked");
    let operands = difference["derivation"]["operands"]
        .as_array()
        .expect("formula operands");
    assert_eq!(operands[0]["value"], 9);
    assert_eq!(operands[1]["value"], 2);
    assert_eq!(difference["formula_quotes"][0]["status"], "verified");
    assert!(difference["input_quotes"]
        .as_array()
        .unwrap()
        .iter()
        .all(|input| input["quote"]["status"] == "verified"));
    let predicate = find_predicate(&trace).expect("cited rule comparison");
    assert_eq!(predicate["op"], "==");
    assert_eq!(predicate["observed"], 7);
    assert_eq!(predicate["threshold"], 7);

    let report: Value =
        serde_json::from_slice(&fs::read(base.join("report.json")).expect("experiment report"))
            .expect("report JSON");
    let rank = |workload: &str, policy: &str| {
        report["cases"]
            .as_array()
            .unwrap()
            .iter()
            .find(|case| case["workload"] == workload && case["policy"] == policy)
            .unwrap()["b_first_dispatch_rank"]
            .as_u64()
            .unwrap()
    };
    assert_eq!(rank("ba-n2-h8", "restart-first"), 1);
    assert_eq!(rank("ba-n2-h8", "snapshot-round"), 1);
    // The replayed H=8 A-before-B result supports a scoped comparison. The
    // reversed-order tie independently rejects the rule's universal wording.
    assert_eq!(rank("ab-n2-h8", "restart-first"), 9);
    assert_eq!(rank("ab-n2-h8", "snapshot-round"), 2);

    let shifted_dir = tempfile::tempdir().expect("temporary shifted query");
    let shifted = shifted_dir.path().join("shifted.adj");
    fs::copy(
        base.join("actor-1973.rulebook.adj"),
        shifted_dir.path().join("actor-1973.rulebook.adj"),
    )
    .unwrap();
    fs::copy(
        base.join("actor-1973.dictionary.adj"),
        shifted_dir.path().join("actor-1973.dictionary.adj"),
    )
    .unwrap();
    let quote_start = source.find("quote ").expect("first evidence pin");
    let offset_start = source[quote_start..]
        .find(" at ")
        .map(|offset| quote_start + offset + 4)
        .expect("first quote offset");
    let offset_end = source[offset_start..]
        .find(" snapshot ")
        .map(|offset| offset_start + offset)
        .expect("snapshot marker");
    let old_offset: usize = source[offset_start..offset_end]
        .parse()
        .expect("byte offset");
    let changed = format!(
        "{}{}{}",
        &source[..offset_start],
        old_offset + 1,
        &source[offset_end..]
    );
    fs::write(&shifted, changed).unwrap();
    let (ok, failed) = verify(&shifted, &snapshots);
    assert!(!ok, "{failed}");
    assert_eq!(failed["fully_verified"], false);
    assert_eq!(failed["first_failure"]["pass"], "fact_quote");
    assert_eq!(failed["first_failure"]["quote"]["status"], "quote_missing");
}
