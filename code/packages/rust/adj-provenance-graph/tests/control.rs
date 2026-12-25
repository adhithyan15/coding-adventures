//! # The negative control: a build that skips check V5
//!
//! The PG-3 cross-check (`pgraph/pg3_crosscheck.py`) shows that the Rust and
//! Python verifiers agree. Agreement only means something if the harness can
//! *see* a disagreement, so it also runs a deliberately broken build:
//!
//! ```text
//!   cargo build --release --features control-skip-v5
//! ```
//!
//! which never reports V5 (vocabulary and schema). The cross-check must find
//! disagreements against that build, or the comparison is blind.
//!
//! This file runs in both builds and pins the difference: the same graphs
//! fail V5 in the default build and pass in the control build.
//!
//! ```text
//!   cargo test -p adj-provenance-graph --test control
//!   cargo test -p adj-provenance-graph --features control-skip-v5 --test control
//! ```
//!
//! (The other integration tests expect V5, so the feature build skips them.)

use adj_provenance_graph::compare::{compare, lower_cmp};
use adj_provenance_graph::lower::lower;
use adj_provenance_graph::values::DefaultReader;
use adj_provenance_graph::{verify, Limits, Report, Schema};

const DOC: &[u8] = b"Troponin 0.05 ng/mL.";

const SCHEMA: &str = r#"{"name":"control","types":{"Document":["document"],"Sentence":["sentence"],
"Fact":["troponin_test"],"Quantity":["result_value"]},
"rels":{"result_of":[["result_value","troponin_test"]]},"functional":[["result_of"]]}"#;

/// A canonical graph over `DOC` whose Fact has type `fact_type`.
fn graph(fact_type: &str) -> Vec<u8> {
    graph_with(fact_type, "Affirmed", "result_of")
}

/// The same graph with the Fact's type, the Fact's polarity and the semantic
/// edge's relation chosen by the caller (all three are V5's business).
fn graph_with(fact_type: &str, polarity: &str, rel: &str) -> Vec<u8> {
    let sha = coding_adventures_sha256::sha256_hex(DOC);
    format!(
        concat!(
            r#"{{"doc_len":20,"doc_sha256":"{sha}","edges":["#,
            r#"{{"cue_spans":[],"from":"n0","id":"e0","modality":"Present","origin":"structural","polarity":"Affirmed","rel":"Contains","to":"n1"}},"#,
            r#"{{"cue_spans":[],"from":"n1","id":"e1","modality":"Present","origin":"structural","polarity":"Affirmed","rel":"Contains","to":"n2"}},"#,
            r#"{{"cue_spans":[],"from":"n1","id":"e2","modality":"Present","origin":"structural","polarity":"Affirmed","rel":"Contains","to":"n3"}},"#,
            r#"{{"cue_spans":[[0,8]],"from":"n3","id":"e3","modality":"Present","origin":"extracted","polarity":"Affirmed","rel":"{rel}","to":"n2"}}],"nodes":["#,
            r#"{{"id":"n0","kind":"Document","modality":"Present","origin":"structural","polarity":"Affirmed","spans":[],"type":"document"}},"#,
            r#"{{"id":"n2","kind":"Fact","modality":"Present","origin":"extracted","polarity":"{polarity}","spans":[[0,8]],"type":"{ty}"}},"#,
            r#"{{"id":"n1","kind":"Sentence","modality":"Present","origin":"structural","polarity":"Affirmed","spans":[[0,20]],"type":"sentence"}},"#,
            r#"{{"id":"n3","kind":"Quantity","modality":"Present","origin":"extracted","polarity":"Affirmed","spans":[[9,19]],"type":"result_value","value":{{"mag":"0.05","t":"quantity","unit":"ng_per_ml"}}}}],"pg":1}}"#
        ),
        sha = sha,
        ty = fact_type,
        polarity = polarity,
        rel = rel
    )
    .into_bytes()
}

fn run(raw: &[u8]) -> Report {
    let schema = Schema::from_json(SCHEMA.as_bytes()).unwrap();
    verify(raw, DOC, &schema, &Limits::default(), &DefaultReader)
}

fn codes(fact_type: &str) -> Vec<&'static str> {
    run(&graph(fact_type))
        .checks_failed()
        .iter()
        .map(|c| c.code())
        .collect()
}

#[test]
fn both_builds_pass_a_valid_graph() {
    assert_eq!(codes("troponin_test"), Vec::<&str>::new());
}

#[test]
fn only_the_control_build_misses_vocabulary_failures() {
    let expected: &[&str] = if cfg!(feature = "control-skip-v5") {
        &[]
    } else {
        &["V5"]
    };
    assert_eq!(codes("myocarditis"), expected); // not in the schema
    assert_eq!(codes("Troponin"), expected); // not even a word
}

/// Without V5, hostile type, polarity and relation strings reach a `Verified`
/// graph in the control build. Lowering must still refuse to write them into
/// program text (it checks every token itself); the default build never gets
/// that far, because V5 fails.
#[test]
fn lowering_refuses_what_v5_would_have_caught() {
    let cases = [
        (
            graph_with("x), evil(y", "Affirmed", "result_of"),
            "node type",
        ),
        (
            graph_with("troponin_test", "Affirmed), evil(y", "result_of"),
            "polarity",
        ),
        (
            graph_with("troponin_test", "Inherit", "result_of"),
            "polarity",
        ),
        (
            graph_with("troponin_test", "Affirmed", "r), evil(y"),
            "relation",
        ),
    ];
    for (raw, slot) in cases {
        let r = run(&raw);
        if cfg!(feature = "control-skip-v5") {
            let v = r.verified.expect("V5 is skipped, so the graph verifies");
            let e = lower(&v, "c0").unwrap_err();
            assert_eq!(e.what, slot, "{e}");
            assert!(lower_cmp("c0", &compare(&v)).is_ok()); // no comparison facts here
        } else {
            assert_eq!(
                r.checks_failed()
                    .iter()
                    .map(|c| c.code())
                    .collect::<Vec<_>>(),
                ["V5"]
            );
        }
    }
}

/// The control executable cannot be mistaken for the real one: it refuses
/// `lower` and `compare` (exit 2), and marks every batch and report line with
/// `"control_build": true`. The default build does neither. (Test-only I/O:
/// the inputs go to a fresh directory under the system temp directory.)
#[test]
fn the_control_executable_refuses_facts_and_marks_its_output() {
    use std::io::Write;
    use std::process::{Command, Stdio};

    let control = cfg!(feature = "control-skip-v5");
    let dir = std::env::temp_dir().join(format!("pgraph-control-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = |name: &str| dir.join(name).to_string_lossy().into_owned();
    std::fs::write(path("schema.json"), SCHEMA).unwrap();
    std::fs::write(path("doc.txt"), DOC).unwrap();
    std::fs::write(path("graph.json"), graph("troponin_test")).unwrap();
    let pgraph = |args: &[&str], stdin: &[u8]| {
        let mut child = Command::new(env!("CARGO_BIN_EXE_pgraph"))
            .args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        child.stdin.take().unwrap().write_all(stdin).unwrap();
        child.wait_with_output().unwrap()
    };
    let (s, d, g) = (path("schema.json"), path("doc.txt"), path("graph.json"));
    for cmd in ["canon", "lower", "compare"] {
        let mut args = vec![cmd, "--schema", &s, "--doc", &d, "--graph", &g];
        if cmd != "canon" {
            args.extend(["--atom", "c0"]);
        }
        let out = pgraph(&args, b"");
        if control {
            assert_eq!(out.status.code(), Some(2), "{cmd}");
            assert!(out.stdout.is_empty());
            assert!(String::from_utf8_lossy(&out.stderr)
                .contains("refused in the control-skip-v5 build"));
        } else {
            assert_eq!(out.status.code(), Some(0), "{cmd}");
        }
    }
    let out = pgraph(&["verify", "--schema", &s, "--doc", &d, "--graph", &g], b"");
    let report = String::from_utf8_lossy(&out.stdout).into_owned();
    let doc_hex: String = DOC.iter().map(|b| format!("{b:02x}")).collect();
    let graph_hex: String = graph("troponin_test")
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    let input = format!(
        "{{\"doc_hex\":\"{doc_hex}\",\"atom\":\"c0\",\"graph_hex\":\"{graph_hex}\"}}\nnot json\n"
    );
    let out = pgraph(&["batch", "--schema", &s], input.as_bytes());
    let batch = String::from_utf8_lossy(&out.stdout).into_owned();
    let _ = std::fs::remove_dir_all(&dir);
    let lines: Vec<&str> = batch.lines().collect();
    assert_eq!(lines.len(), 2);
    // The over-long-line answer is built by the same constructor, so it is
    // marked too (a 64 MiB line is too big for a test; call it directly).
    let too_long = adj_provenance_graph::batch::line_too_long(64 << 20);
    for line in lines.iter().chain([&report.trim_end(), &too_long.as_str()]) {
        assert_eq!(
            line.ends_with(",\"control_build\":true}"),
            control,
            "{line}"
        );
    }
}

/// Golden output of the control executable's own text, written against the
/// hand-rolled argument parser and unchanged by the move to `cli-builder`: the
/// warning comes first on every run, even a help or usage one, and the refusal
/// comes after the command line is checked but before any file is opened.
#[cfg(feature = "control-skip-v5")]
#[test]
fn golden_control_warning_and_refusals() {
    use std::process::Command;

    const WARNING: &str =
        "pgraph: WARNING: built with control-skip-v5, a test-only build that skips check V5\n";
    const USAGE: &str = "usage:
  pgraph verify  --schema S --doc D --graph G
  pgraph canon   --schema S --doc D --graph G
  pgraph lower   --schema S --doc D --graph G --atom A
  pgraph compare --schema S --doc D --graph G --atom A
  pgraph batch   --schema S   (JSON lines on stdin)
";
    let run = |args: &[&str]| {
        let out = Command::new(env!("CARGO_BIN_EXE_pgraph"))
            .args(args)
            .output()
            .unwrap();
        (
            out.status.code(),
            String::from_utf8_lossy(&out.stdout).into_owned(),
            String::from_utf8_lossy(&out.stderr).into_owned(),
        )
    };
    assert_eq!(
        run(&["--help"]),
        (Some(0), USAGE.to_string(), WARNING.to_string())
    );
    assert_eq!(run(&[]), (Some(2), USAGE.to_string(), WARNING.to_string()));
    for (command, atom) in [("canon", false), ("lower", true), ("compare", true)] {
        let mut args = vec![command, "--schema", "nope", "--doc", "d", "--graph", "g"];
        if atom {
            args.extend(["--atom", "c0"]);
        }
        let refusal = format!(
            "{WARNING}pgraph: {command} is refused in the control-skip-v5 build (it skips V5)\n{USAGE}"
        );
        assert_eq!(run(&args), (Some(2), String::new(), refusal));
    }
}
