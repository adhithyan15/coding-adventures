//! A fictional inventory packet has a separate authority registry. An alias can
//! authorize a claim for one field while being excluded for another. The proof
//! must retain the two UTF-8 byte anchors that support each accepted claim.

#[path = "common/scratch.rs"]
mod scratch;

use serde_json::{json, Value};
use std::process::Command;

const CLAIMS: &str = "🗂 claims\n\
    location Å1 b04\n\
    location å1 b11\n\
    status Å1 hold\n\
    status å1 clear\n\
    seal Å1 intact\n\
    count å1 checked\n";

const REGISTRY: &str = "µ registry\n\
    location Å1 current\n\
    location å1 excluded\n\
    status Å1 excluded\n\
    status å1 current\n\
    seal å1 current\n\
    count å1 current\n\
    count å1 excluded\n";

// The producer uses "u" followed by UTF-8 hex to put an opaque source key
// into an ADJ atom. The locators address the original, unencoded text.
const PROGRAM: &str = r#"
relate claim(location, b04, uc38531) source "claims.txt#c0" locator "alias=21:24 row=12:28" trust inferred
relate claim(location, b11, uc3a531) source "claims.txt#c1" locator "alias=38:41 row=29:45" trust inferred
relate claim(status, hold, uc38531) source "claims.txt#c2" locator "alias=53:56 row=46:61" trust inferred
relate claim(status, clear, uc3a531) source "claims.txt#c3" locator "alias=69:72 row=62:78" trust inferred
relate claim(seal, intact, uc38531) source "claims.txt#c4" locator "alias=84:87 row=79:94" trust inferred
relate claim(count, checked, uc3a531) source "claims.txt#c5" locator "alias=101:104 row=95:112" trust inferred

relate source_authority(location, uc38531, current) source "registry.txt#r0" locator "alias=21:24 row=12:32" trust inferred
relate source_authority(location, uc3a531, excluded) source "registry.txt#r1" locator "alias=42:45 row=33:54" trust inferred
relate source_authority(status, uc38531, excluded) source "registry.txt#r2" locator "alias=62:65 row=55:74" trust inferred
relate source_authority(status, uc3a531, current) source "registry.txt#r3" locator "alias=82:85 row=75:93" trust inferred
relate source_authority(seal, uc3a531, current) source "registry.txt#r4" locator "alias=99:102 row=94:110" trust inferred
relate source_authority(count, uc3a531, current) source "registry.txt#r5" locator "alias=117:120 row=111:128" trust inferred
relate source_authority(count, uc3a531, excluded) source "registry.txt#r6" locator "alias=135:138 row=129:147" trust inferred

rule {
    head: accepted_claim($Field, $State, $Alias)
    when: claim($Field, $State, $Alias), source_authority($Field, $Alias, current), not source_authority($Field, $Alias, excluded)
}
rule {
    head: attribution_gap($Field, $State, $Alias, missing_authority)
    when: claim($Field, $State, $Alias), not source_authority($Field, $Alias, current), not source_authority($Field, $Alias, excluded)
}
rule {
    head: attribution_gap($Field, $State, $Alias, conflicting_authority)
    when: claim($Field, $State, $Alias), source_authority($Field, $Alias, current), source_authority($Field, $Alias, excluded)
}
? accepted_claim($Field, $State, $Alias)
? attribution_gap($Field, $State, $Alias, $Reason)
"#;

// Derive expected byte offsets from the human-readable fixture. The program's
// fixed locators must still point to the exact alias and complete source row.
fn citation(source: &str, document: &str, row: &str) -> Value {
    let row_start = document.find(row).expect("source row");
    let alias = row.split_whitespace().nth(1).expect("source alias");
    let alias_start = row_start + row.find(alias).expect("alias in source row");
    let locator = format!(
        "alias={alias_start}:{} row={row_start}:{}",
        alias_start + alias.len(),
        row_start + row.len()
    );
    json!({"source": source, "locator": locator, "trust": "inferred", "corroborations": []})
}

fn answers<'a>(output: &'a Value, query: &str) -> &'a [Value] {
    output["recall"]
        .as_array()
        .expect("recall results")
        .iter()
        .find(|result| result["query"] == query)
        .expect("expected recall query")["answers"]
        .as_array()
        .expect("recall answers")
}

fn proof<'a>(answers: &'a [Value], bindings: Value, expected: &[Value]) -> &'a Value {
    let answer = answers
        .iter()
        .find(|answer| answer["bindings"] == bindings)
        .unwrap_or_else(|| panic!("missing {bindings} in {answers:?}"));
    let citations = answer["citations"].as_array().expect("proof citations");
    assert_eq!(citations.len(), expected.len(), "{bindings}");
    for citation in expected {
        assert!(citations.contains(citation), "{bindings}: {citations:?}");
    }
    answer
}

#[test]
fn source_proofs_join_on_the_field_and_exact_alias() {
    let dir = scratch::scratch("field_scoped_source_proof");
    let path = dir.join("inventory.adj");
    std::fs::write(&path, PROGRAM).unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_adj-lang-cli"))
        .arg(&path)
        .output()
        .expect("run adj-lang-cli");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let output: Value = serde_json::from_slice(&output.stdout).expect("CLI proof JSON");

    // The opposite roles for each alias across the two fields admit exactly
    // the location from Å1 and the status from å1.
    let admitted = answers(&output, "accepted_claim(Field, State, Alias)");
    assert_eq!(admitted.len(), 2, "{admitted:?}");
    proof(
        admitted,
        json!({"Field": "location", "State": "b04", "Alias": "uc38531"}),
        &[
            citation("claims.txt#c0", CLAIMS, "location Å1 b04"),
            citation("registry.txt#r0", REGISTRY, "location Å1 current"),
        ],
    );
    proof(
        admitted,
        json!({"Field": "status", "State": "clear", "Alias": "uc3a531"}),
        &[
            citation("claims.txt#c3", CLAIMS, "status å1 clear"),
            citation("registry.txt#r3", REGISTRY, "status å1 current"),
        ],
    );

    // The seal registry names only å1, so Å1 has a gap. A conflicting count
    // cites both registry rows as well as the original claim.
    let gaps = answers(&output, "attribution_gap(Field, State, Alias, Reason)");
    assert_eq!(gaps.len(), 2, "{gaps:?}");
    let missing = proof(
        gaps,
        json!({"Field": "seal", "State": "intact", "Alias": "uc38531", "Reason": "missing_authority"}),
        &[citation("claims.txt#c4", CLAIMS, "seal Å1 intact")],
    );
    let steps = missing["steps"]
        .as_array()
        .expect("missing authority steps");
    for role in ["current", "excluded"] {
        let absent = format!("source_authority(Field, Alias, {role})");
        assert!(
            steps
                .iter()
                .any(|step| step["kind"] == "negation" && step["absent_goal"] == absent),
            "no absence check for {role} in {steps:?}"
        );
    }
    proof(
        gaps,
        json!({"Field": "count", "State": "checked", "Alias": "uc3a531", "Reason": "conflicting_authority"}),
        &[
            citation("claims.txt#c5", CLAIMS, "count å1 checked"),
            citation("registry.txt#r5", REGISTRY, "count å1 current"),
            citation("registry.txt#r6", REGISTRY, "count å1 excluded"),
        ],
    );
}
