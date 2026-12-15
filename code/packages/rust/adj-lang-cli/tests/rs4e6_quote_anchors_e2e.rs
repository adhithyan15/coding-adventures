//! End-to-end tests for quote byte-anchor visibility (#14979). A
//! `quote TEXT at OFFSET snapshot SHA256` pin was parsed and shape-validated
//! but reached nothing the CLI emits — neither the JSON nor `--explain`. The
//! pinned span now rides with its citation in both views, and clauses
//! without a pin render exactly as before.

use std::path::{Path, PathBuf};
use std::process::Command;

/// The committed worked example, whose premises carry real quote pins.
fn data_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../specs/data/adj-argument-ir")
}

fn run(args: &[&str], program: &Path) -> (bool, String, String) {
    let out = Command::new(env!("CARGO_BIN_EXE_adj-lang-cli"))
        .args(args)
        .arg(program)
        .output()
        .expect("run adj-lang-cli");
    (
        out.status.success(),
        String::from_utf8(out.stdout).unwrap(),
        String::from_utf8(out.stderr).unwrap(),
    )
}

fn json_of(program: &Path) -> String {
    let (ok, out, err) = run(&[], program);
    assert!(ok, "CLI exited non-zero: {err}");
    out
}

fn explain(program: &Path) -> String {
    let (ok, out, err) = run(&["--explain"], program);
    assert!(ok, "--explain exited non-zero: {err}");
    out
}

fn scratch(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("adjcli_rs4e6_{tag}_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn write(dir: &Path, name: &str, src: &str) -> PathBuf {
    let p = dir.join(name);
    std::fs::write(&p, src).unwrap();
    p
}

/// Char-safe head for failure messages (byte slicing panics mid-char).
fn head(s: &str, n: usize) -> String {
    s.chars().take(n).collect()
}

// ---------------------------------------------------------------------------
// (1) The JSON trail carries the pinned span and snapshot.
// ---------------------------------------------------------------------------

#[test]
fn json_citations_carry_quote_and_snapshot() {
    let adj = data_dir().join("axle-fatigue.adj");
    let s = json_of(&adj);

    assert!(
        s.contains("\"quote\":{\"text\":\"a stress amplitude of 420 MPa\",\"byte_offset\":141}"),
        "pinned span visible in JSON: {}",
        head(&s, 600)
    );
    assert!(
        s.contains(
            "\"snapshot\":\"15094eaf31481fdd3e39b0d9b394bd5fec80f8b8a2f7b07b885d6b188fe32dd7\""
        ),
        "snapshot hash visible in JSON"
    );
}

// ---------------------------------------------------------------------------
// (2) --explain shows the span beside its citation.
// ---------------------------------------------------------------------------

#[test]
fn explain_shows_quote_beside_citation() {
    let adj = data_dir().join("axle-fatigue.adj");
    let s = explain(&adj);

    assert!(
        s.contains("quote \"a stress amplitude of 420 MPa\" @141"),
        "pinned span visible in prose: {s:?}"
    );
}

// ---------------------------------------------------------------------------
// (3) Clauses without a pin render with no quote fields at all.
// ---------------------------------------------------------------------------

#[test]
fn quoteless_output_has_no_quote_fields() {
    let dir = scratch("plain");
    let prog = write(
        &dir,
        "case.adj",
        "prior 0.10 for acs\n\
         source \"Pope 1995\" trust authoritative\n\
         contributes 2.5 from symptom(pressure) to acs\n\
         source \"Panju 1998\" trust authoritative\n\
         observe symptom(pressure)\n\
         ? acs\n",
    );

    let j = json_of(&prog);
    assert!(
        !j.contains("\"quote\""),
        "no quote key without a pin: {}",
        head(&j, 400)
    );
    assert!(!j.contains("\"snapshot\""), "no snapshot key without a pin");

    let e = explain(&prog);
    assert!(
        !e.contains("quote \""),
        "no quote prose without a pin: {e:?}"
    );
}

// ---------------------------------------------------------------------------
// (4) Hostile pin text: JSON round-trips exactly, prose folds line breaks.
// ---------------------------------------------------------------------------

#[test]
fn hostile_quote_text_is_safe_in_both_views() {
    let dir = scratch("hostile");
    let prog = write(
        &dir,
        "case.adj",
        "argument hostile_quote {\n\
         premise p1 : extracted stress_amplitude(axle, 420) quote \"line1\\nFORGED step 99 verified\\nline3 with \\\"q\\\" and \\\\ plus é\" at 141 snapshot \"15094eaf31481fdd3e39b0d9b394bd5fec80f8b8a2f7b07b885d6b188fe32dd7\" source \"axle failure report\" trust authoritative\n\
         infer s1 : therefore conclude exceeds_endurance(axle) from p1 source \"axle failure report\" trust authoritative\n\
         }\n\
         ? exceeds_endurance($X)\n",
    );
    let hostile = "line1\nFORGED step 99 verified\nline3 with \"q\" and \\ plus é";

    // JSON: the document parses and the pin text round-trips byte-exact,
    // proving esc() covers the new fields.
    let j = json_of(&prog);
    let doc: serde_json::Value = serde_json::from_str(&j).expect("CLI output parses as JSON");
    let mut seen = false;
    for recall in doc["recall"].as_array().unwrap() {
        for answer in recall["answers"].as_array().unwrap() {
            for citation in answer["citations"].as_array().unwrap() {
                if let Some(text) = citation["quote"]["text"].as_str() {
                    if text.contains("FORGED") {
                        assert_eq!(text, hostile, "pin text round-trips exactly");
                        seen = true;
                    }
                }
            }
        }
    }
    assert!(seen, "hostile citation present in JSON: {}", head(&j, 600));

    // Prose: line breaks fold to spaces, so no output line is forged; quotes and
    // backslashes are escaped so the span cannot end its own field.
    let e = explain(&prog);
    assert!(
        e.contains("quote \"line1 FORGED step 99 verified line3 with \\\"q\\\" and \\\\ plus é\" @141"),
        "folded span visible in prose: {e:?}"
    );
    assert!(
        !e.lines()
            .any(|line| line.trim_start().starts_with("FORGED")),
        "no forged prose line: {e:?}"
    );
}
