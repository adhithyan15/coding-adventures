//! The same successful replay must expose a correct or an incorrect answer's
//! recorded inputs, computation, and rule application.

#[path = "common/scratch.rs"]
mod scratch;

use logic_engine::ContentHash;
use serde_json::{json, Value};
use std::{fs, process::Command};

const OBSERVATION: &str = "A square has four sides.";
const WRONG_FORMULA: &str = "Subtract one from the recorded count.";
const CORRECT_FORMULA: &str = "Use the recorded count.";
const RULE: &str = "Classify by matching the reported side count.";
const PRIOR: &str = "Equal prior odds.";

fn geometry_report(count: u64, shift_pin: bool, sensitive: bool) -> (bool, Value, String) {
    let dir = scratch::scratch("verify-geometry");
    let formula = if count == 3 {
        WRONG_FORMULA
    } else {
        CORRECT_FORMULA
    };
    let document = format!("{OBSERVATION}\n{formula}\n{RULE}\n{PRIOR}\n");
    let hash = ContentHash::of(document.as_bytes()).as_hex().to_string();
    fs::write(dir.join(&hash), &document).unwrap();
    let pin = |quote: &str| {
        let offset = document.find(quote).unwrap();
        format!(r#"quote "{quote}" at {offset} snapshot "{hash}""#)
    };
    let observation_pin = if shift_pin {
        pin(OBSERVATION).replace(" at 0 ", " at 1 ")
    } else {
        pin(OBSERVATION)
    };
    let adjustment = 4 - count;
    let program = dir.join("geometry.adj");
    fs::write(
        &program,
        format!(
            r#"dictionary geometry {{ define square_side_count_{count} : hypothesis }}
formulabook geometry_formula {{
    formula reported_count(recorded_count) = recorded_count - {adjustment}
        source "Geometry fixture" trust authoritative
        {formula_pin}
}}
rulebook square_classifier {{
    use geometry
    prior 0.5 for square_side_count_{count}
        source "Geometry fixture" trust authoritative
        {prior_pin}
    contributes 1000000 from reported_count(recorded_count) == {count} to square_side_count_{count}
        source "Geometry fixture" trust authoritative
        {rule_pin}
}}
observe recorded_count(4)
    source "Geometry fixture" trust authoritative
    {observation_pin}
? square_side_count_{count}
"#,
            formula_pin = pin(formula),
            prior_pin = pin(PRIOR),
            rule_pin = pin(RULE),
        ),
    )
    .unwrap();

    let out = Command::new(env!("CARGO_BIN_EXE_adj-verify"))
        .env("ADJ_SENSITIVE_INPUT", if sensitive { "1" } else { "0" })
        .arg("--snapshots")
        .arg(&dir)
        .arg(program)
        .output()
        .unwrap();
    let report = serde_json::from_slice(&out.stdout).expect("valid verification JSON");
    (out.status.success(), report, hash)
}

fn predicate_step(report: &Value) -> &Value {
    let lr = report["queries"]
        .as_array()
        .unwrap()
        .iter()
        .find(|q| q["pass"] == "lr")
        .unwrap();
    let steps = lr["proofs"][0]["steps"].as_array().unwrap();
    assert_eq!(steps.len(), 2);
    assert_eq!(steps[0]["kind"], "FromPrior");
    assert_eq!(steps[1]["kind"], "FromPredicateContribution");
    &steps[1]
}

#[test]
fn the_wrong_square_answer_replays_and_exposes_the_faulty_calculation() {
    for (count, adjustment, formula) in [(3, 1, WRONG_FORMULA), (4, 0, CORRECT_FORMULA)] {
        let (ok, report, hash) = geometry_report(count, false, false);
        assert!(ok, "{report}");
        assert_eq!(report["fully_verified"], true);

        let step = predicate_step(&report);
        assert_eq!(step["goal"], format!("square_side_count_{count}"));
        assert_eq!(step["logic"], "rechecked");
        assert!(step["clause_id"].is_u64());
        assert_eq!(step["quote"]["status"], "verified");
        assert_eq!(step["citation"]["snapshot"], hash);
        assert_eq!(step["citation"]["quote"]["text"], RULE);
        assert_eq!(step["predicate"]["op"], "==");
        assert_eq!(step["predicate"]["observed"], count);
        assert_eq!(step["predicate"]["threshold"], count);
        assert_eq!(step["predicate"]["slot"], "reported_count");

        let index = step["predicate"]["computation_index"].as_u64().unwrap() as usize;
        let computed = &report["computations"][index];
        assert_eq!(computed["computation"]["status"], "rechecked");
        assert_eq!(computed["derivation"]["op"], "-");
        assert_eq!(computed["derivation"]["value"], count);
        let operands = computed["derivation"]["operands"].as_array().unwrap();
        assert_eq!(operands[0]["slot"], "recorded_count");
        assert_eq!(operands[0]["value"], 4);
        assert_eq!(operands[1], json!({"node": "lit", "value": adjustment}));
        assert_eq!(computed["formula_citations"][0]["quote"]["text"], formula);
        let input = &computed["input_quotes"][0];
        assert_eq!(operands[0]["fact_id"], input["fact_id"]);
        assert_eq!(input["citation"]["snapshot"], hash);
        assert_eq!(input["citation"]["quote"]["text"], OBSERVATION);
        assert_eq!(
            input["quote"],
            json!({"status": "verified", "byte_offset": 0, "byte_len": OBSERVATION.len()})
        );
    }
}

#[test]
fn a_shifted_anchor_is_localized_to_the_formula_operand() {
    let (ok, report, _) = geometry_report(3, true, false);
    assert!(!ok, "{report}");
    let computed = &report["computations"][0];
    assert_eq!(computed["computation"]["status"], "rechecked");
    assert_eq!(computed["derivation"]["value"], 3);
    let failure = &report["first_failure"];
    assert_eq!(failure["pass"], "input_quote");
    assert_eq!(failure["fact_id"], computed["input_quotes"][0]["fact_id"]);
    assert_eq!(failure["quote"]["status"], "quote_missing");
    assert_eq!(failure["quote"]["why"], "text_differs");
    assert_eq!(failure["quote"]["byte_offset"], 1);
}

#[test]
fn a_sensitive_replay_preserves_verdicts_and_withholds_trace_payloads() {
    let (ok, report, hash) = geometry_report(3, false, true);
    assert!(ok, "{report}");
    let output = report.to_string();
    for private in [
        OBSERVATION,
        WRONG_FORMULA,
        RULE,
        PRIOR,
        &hash,
        "Geometry fixture",
        "reported_count",
        "recorded_count",
        "square_side_count_3",
    ] {
        assert!(!output.contains(private), "leaked {private}");
    }
    let step = predicate_step(&report);
    assert_eq!(step["quote"]["status"], "verified");
    assert_eq!(step["logic"], "rechecked");
    assert!(step["predicate"].is_null());
    let computed = &report["computations"][0];
    assert_eq!(computed["computation"]["status"], "rechecked");
    assert!(computed["derivation"].is_null());
    assert_eq!(computed["input_quotes"][0]["quote"]["byte_offset"], 0);
}

#[test]
fn a_long_citation_caps_the_preview_and_checks_the_full_utf8_span() {
    let dir = scratch::scratch("verify-citation-preview");
    let document = "Café geometry. ".repeat(100);
    let quote = document.trim_end();
    let hash = ContentHash::of(document.as_bytes()).as_hex().to_string();
    fs::write(dir.join(&hash), &document).unwrap();
    let program = dir.join("long-citation.adj");
    fs::write(
        &program,
        format!(
            "relate geometry(square)\n  source \"Geometry fixture\" trust authoritative\n  quote \"{quote}\" at 0 snapshot \"{hash}\"\n? geometry(square)\n",
        ),
    )
    .unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_adj-verify"))
        .env("ADJ_SENSITIVE_INPUT", "0")
        .arg("--snapshots")
        .arg(&dir)
        .arg(program)
        .output()
        .unwrap();
    let report: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert!(out.status.success(), "{report}");
    let step = &report["queries"][0]["proofs"][0]["steps"][0];
    assert_eq!(step["citation"]["snapshot"], hash);
    assert_eq!(step["citation"]["quote"]["byte_len"], quote.len());
    let preview = step["citation"]["quote"]["text"].as_str().unwrap();
    assert!(preview.ends_with("…(truncated)"));
    assert_eq!(step["quote"]["status"], "verified");
    assert_eq!(step["quote"]["byte_len"], quote.len());
}

#[test]
fn a_sensitive_narrowing_preserves_the_check_and_withholds_the_binding_name() {
    let dir = scratch::scratch("verify-sensitive-narrowing");
    let program = dir.join("narrowing.adj");
    fs::write(
        &program,
        "let private_rounded_count = round_to(100 / 3, 2)\n? private_rounded_count\n",
    )
    .unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_adj-verify"))
        .env("ADJ_SENSITIVE_INPUT", "1")
        .arg(program)
        .output()
        .unwrap();
    let report: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert!(out.status.success(), "{report}");
    assert!(!report.to_string().contains("private_rounded_count"));
    assert_eq!(report["narrowings"][0]["name"], "[redacted]");
    assert_eq!(report["narrowings"][0]["checks"][0]["status"], "rechecked");
}
