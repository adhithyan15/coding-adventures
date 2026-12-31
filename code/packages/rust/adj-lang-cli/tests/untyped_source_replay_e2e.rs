//! An attributed inventory observation can retain evidence of a missing state.
//! The registry links exact field and alias keys before any proof is emitted.

#[path = "common/scratch.rs"]
mod scratch;

use serde_json::{json, Value};
use std::{fs, process::Command};

const CLAIMS: &str = "📦 Intake\n\
    bay Ö8 bay tag reads B‑?\n\
    bay ö8 another faded mark\n\
    hold ö8 stock is held\n\
    hold Ö8 hold wording erased\n\
    seal ö8 seal text illegible\n";

const REGISTRY: &str = "É Registry\n\
    bay Ö8 current\n\
    bay ö8 excluded\n\
    hold Ö8 excluded\n\
    hold ö8 current\n\
    seal Ö8 current\n";

// Two spellings differ only in the case of their multibyte first character.
// The producer represents their original UTF-8 octets as distinct ADJ atoms,
// and locators still address the source text rather than the encoded atoms.
const PROGRAM: &str = r#"
relate claim(bay, untyped, uc39638) source "claims.txt#c0" locator "alias=16:19 claim=20:39" trust inferred
relate claim(bay, untyped, uc3b638) source "claims.txt#c1" locator "alias=44:47 claim=48:66" trust inferred
relate claim(hold, held, uc3b638) source "claims.txt#c2" locator "alias=72:75 claim=76:89" trust inferred
relate claim(hold, untyped, uc39638) source "claims.txt#c3" locator "alias=95:98 claim=99:118" trust inferred
relate claim(seal, untyped, uc3b638) source "claims.txt#c4" locator "alias=124:127 claim=128:147" trust inferred

relate source_authority(bay, uc39638, current) source "registry.txt#r0" locator "alias=16:19 role=20:27 authority=12:27" trust inferred
relate source_authority(bay, uc3b638, excluded) source "registry.txt#r1" locator "alias=32:35 role=36:44 authority=28:44" trust inferred
relate source_authority(hold, uc39638, excluded) source "registry.txt#r2" locator "alias=50:53 role=54:62 authority=45:62" trust inferred
relate source_authority(hold, uc3b638, current) source "registry.txt#r3" locator "alias=68:71 role=72:79 authority=63:79" trust inferred
relate source_authority(seal, uc39638, current) source "registry.txt#r4" locator "alias=85:88 role=89:96 authority=80:96" trust inferred

relate typed_value(hold, held) source "inventory type table" trust authoritative

rule {
    head: current_claim($Field, $State, $Alias)
    when: claim($Field, $State, $Alias), source_authority($Field, $Alias, current), not source_authority($Field, $Alias, excluded)
}
rule {
    head: finding($Field, $State, $Alias)
    when: current_claim($Field, $State, $Alias), typed_value($Field, $State)
}
rule {
    head: uncertainty($Field, $Alias, untyped)
    when: current_claim($Field, untyped, $Alias)
}
rule {
    head: relevant_gap($Field, $Alias, missing_typed_state)
    when: uncertainty($Field, $Alias, untyped)
}
? finding($Field, $State, $Alias)
? uncertainty($Field, $Alias, $Cause)
? relevant_gap($Field, $Alias, $Cause)
"#;

fn run() -> String {
    let dir = scratch::scratch("untyped_source_replay");
    let path = dir.join("inventory.adj");
    fs::write(&path, PROGRAM).unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_adj-lang-cli"))
        .arg(path)
        .output()
        .expect("run adj-lang-cli in a new process");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).expect("CLI output is UTF-8")
}

// The expected offsets are recomputed from the original documents and the
// complete source row. A character-index locator fails on these documents.
fn citation(source: &str, document: &str, row: &str, part: &str) -> Value {
    let row_start = document.find(row).expect("expected original row");
    let row_end = row_start + row.len();
    let alias = row
        .split_whitespace()
        .nth(1)
        .expect("expected source alias");
    let alias_start = row_start + row.find(alias).expect("alias in source row");
    let alias_end = alias_start + alias.len();
    let mut locator = format!(
        "alias={alias_start}:{alias_end} {part}={}:{row_end}",
        alias_end + 1
    );
    if part == "role" {
        locator.push_str(&format!(" authority={row_start}:{row_end}"));
    }
    json!({"source": source, "locator": locator, "trust": "inferred", "corroborations": []})
}

fn assert_proof(report: &Value, query: &str, bindings: Value, expected_citations: &[Value]) {
    let answer = report["recall"]
        .as_array()
        .expect("recall results")
        .iter()
        .find(|row| row["query"] == query)
        .expect("query present");
    let answers = answer["answers"].as_array().expect("query answers");
    assert_eq!(answers.len(), 1, "{query}: {answers:?}");
    assert_eq!(answers[0]["bindings"], bindings, "{query}");
    let citations = answers[0]["citations"].as_array().expect("proof citations");
    assert_eq!(citations.len(), expected_citations.len(), "{query}");
    for citation in expected_citations {
        assert!(citations.contains(citation), "{query}: {citations:?}");
    }
}

#[test]
fn current_untyped_claim_replays_as_only_uncertainty_and_a_relevant_gap() {
    let first = run();
    assert_eq!(first, run(), "proof and citations replay byte for byte");
    let report = serde_json::from_str(&first).expect("native proof JSON");

    // The typed hold is a positive control. No untyped claim may join the
    // typed value relation or add another finding.
    assert_proof(
        &report,
        "finding(Field, State, Alias)",
        json!({"Field": "hold", "State": "held", "Alias": "uc3b638"}),
        &[
            citation("claims.txt#c2", CLAIMS, "hold ö8 stock is held", "claim"),
            citation("registry.txt#r3", REGISTRY, "hold ö8 current", "role"),
            json!({"source": "inventory type table", "locator": null, "trust": "authoritative", "corroborations": []}),
        ],
    );

    // Both gap proofs need the exact untyped observation and current
    // registry row. The seal's similar alias and excluded rows do not qualify.
    let bay_citations = [
        citation("claims.txt#c0", CLAIMS, "bay Ö8 bay tag reads B‑?", "claim"),
        citation("registry.txt#r0", REGISTRY, "bay Ö8 current", "role"),
    ];
    assert_proof(
        &report,
        "uncertainty(Field, Alias, Cause)",
        json!({"Field": "bay", "Alias": "uc39638", "Cause": "untyped"}),
        &bay_citations,
    );
    assert_proof(
        &report,
        "relevant_gap(Field, Alias, Cause)",
        json!({"Field": "bay", "Alias": "uc39638", "Cause": "missing_typed_state"}),
        &bay_citations,
    );
}
