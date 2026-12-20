//! The `pgraph` executable, run as a process: every subcommand, the exit
//! statuses, usage errors and the batch protocol. Test-only I/O: the inputs
//! are written to a fresh directory under the system temp directory.

#![cfg(not(feature = "control-skip-v5"))] // these expect V5; see tests/control.rs

use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Output, Stdio};

const PGRAPH: &str = env!("CARGO_BIN_EXE_pgraph");

const DOC: &[u8] = b"Troponin 0.05 ng/mL ref 0.04 ng/mL.";

const SCHEMA: &str = r#"{"name":"cli","types":{"Document":["document"],"Sentence":["sentence"],
"Fact":["troponin_test"],"Quantity":["result_value","reference_limit"]},
"rels":{"result_of":[["result_value","troponin_test"]],"limit_of":[["reference_limit","result_value"]]},
"functional":[["result_of"],["limit_of"]]}"#;

/// The canonical PG-JSON of the troponin graph over `DOC`.
fn graph() -> String {
    let sha = coding_adventures_sha256::sha256_hex(DOC);
    let e = |id: &str, rel: &str, from: &str, to: &str, cue: &str, origin: &str| {
        format!(
            r#"{{"cue_spans":{cue},"from":"{from}","id":"{id}","modality":"Present","origin":"{origin}","polarity":"Affirmed","rel":"{rel}","to":"{to}"}}"#
        )
    };
    let n = |id: &str, kind: &str, ty: &str, spans: &str, origin: &str, value: &str| {
        format!(
            r#"{{"id":"{id}","kind":"{kind}","modality":"Present","origin":"{origin}","polarity":"Affirmed","spans":{spans},"type":"{ty}"{value}}}"#
        )
    };
    let edges = [
        e("e0", "Contains", "n0", "n1", "[]", "structural"),
        e("e1", "Contains", "n1", "n2", "[]", "structural"),
        e("e2", "Contains", "n1", "n3", "[]", "structural"),
        e("e3", "Contains", "n1", "n4", "[]", "structural"),
        e("e4", "result_of", "n3", "n2", "[[20,23]]", "extracted"),
        e("e5", "limit_of", "n4", "n3", "[[20,23]]", "extracted"),
    ];
    let nodes = [
        n("n0", "Document", "document", "[]", "structural", ""),
        n("n2", "Fact", "troponin_test", "[[0,8]]", "extracted", ""), // sorted by first span
        n("n1", "Sentence", "sentence", "[[0,35]]", "structural", ""),
        n(
            "n3",
            "Quantity",
            "result_value",
            "[[9,19]]",
            "extracted",
            r#","value":{"mag":"0.05","t":"quantity","unit":"ng_per_ml"}"#,
        ),
        n(
            "n4",
            "Quantity",
            "reference_limit",
            "[[24,34]]",
            "extracted",
            r#","value":{"mag":"0.04","t":"quantity","unit":"ng_per_ml"}"#,
        ),
    ];
    format!(
        r#"{{"doc_len":35,"doc_sha256":"{sha}","edges":[{}],"nodes":[{}],"pg":1}}"#,
        edges.join(","),
        nodes.join(",")
    )
}

struct Files {
    dir: PathBuf,
}

impl Files {
    fn new(name: &str) -> Files {
        let dir = std::env::temp_dir().join(format!("pgraph-cli-{}-{name}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let f = Files { dir };
        f.write("schema.json", SCHEMA.as_bytes());
        f.write("doc.txt", DOC);
        f.write("graph.json", graph().as_bytes());
        f
    }
    fn write(&self, name: &str, bytes: &[u8]) -> String {
        let p = self.dir.join(name);
        std::fs::write(&p, bytes).unwrap();
        p.to_string_lossy().into_owned()
    }
    fn path(&self, name: &str) -> String {
        self.dir.join(name).to_string_lossy().into_owned()
    }
}

impl Drop for Files {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn pgraph(args: &[&str], stdin: &[u8]) -> Output {
    let mut child = Command::new(PGRAPH)
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child.stdin.take().unwrap().write_all(stdin).unwrap();
    child.wait_with_output().unwrap()
}

fn text(b: &[u8]) -> String {
    String::from_utf8_lossy(b).into_owned()
}

#[test]
fn verify_canon_lower_compare() {
    let f = Files::new("ok");
    let (s, d, g) = (
        f.path("schema.json"),
        f.path("doc.txt"),
        f.path("graph.json"),
    );
    let base = ["--schema", &s, "--doc", &d, "--graph", &g];

    let out = pgraph(&[&["verify"][..], &base].concat(), b"");
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    assert!(
        text(&out.stdout).starts_with(r#"{"ok":true,"failures":[],"digest":""#),
        "{}",
        text(&out.stdout)
    );

    let out = pgraph(&[&["canon"][..], &base].concat(), b"");
    assert_eq!((out.status.code(), text(&out.stdout)), (Some(0), graph()));

    let out = pgraph(&[&["lower"][..], &base, &["--atom", "c3"]].concat(), b"");
    assert_eq!(out.status.code(), Some(0));
    let lines = text(&out.stdout);
    assert!(
        lines.contains("relate value(c3, n3, quantity(0.05, ng_per_ml))\n"),
        "{lines}"
    );
    assert!(lines.contains("relate edge(c3, e5, limit_of, n4, n3, extracted)\n"));

    let out = pgraph(&[&["compare"][..], &base, &["--atom", "c3"]].concat(), b"");
    assert_eq!(
        (out.status.code(), text(&out.stdout)),
        (Some(0), "relate cmp(c3, n3, n4, gt)\n".to_string())
    );

    let out = pgraph(&[&["lower"][..], &base, &["--atom", "C3"]].concat(), b"");
    assert_eq!(out.status.code(), Some(2));
    assert!(text(&out.stderr).contains("document atom"));
}

#[test]
fn a_failing_graph() {
    let f = Files::new("bad");
    let g = f.write(
        "bad.json",
        graph().replace("troponin_test", "myocarditis").as_bytes(),
    );
    let (s, d) = (f.path("schema.json"), f.path("doc.txt"));
    let out = pgraph(&["verify", "--schema", &s, "--doc", &d, "--graph", &g], b"");
    assert_eq!(out.status.code(), Some(1));
    let report = text(&out.stdout);
    assert!(
        report.starts_with(r#"{"ok":false,"failures":[{"code":"V5","#),
        "{report}"
    );
    assert!(
        report.ends_with("\"digest\":null,\"unaccounted\":7}\n"),
        "{report}"
    );
    for cmd in ["canon", "lower", "compare"] {
        let atom: &[&str] = if cmd == "canon" {
            &[]
        } else {
            &["--atom", "c0"]
        };
        let out = pgraph(
            &[&[cmd, "--schema", &s, "--doc", &d, "--graph", &g][..], atom].concat(),
            b"",
        );
        assert_eq!(out.status.code(), Some(1), "{cmd}");
        assert!(out.stdout.is_empty() && text(&out.stderr).contains(r#""code":"V5""#));
    }
}

#[test]
fn usage_and_io_errors() {
    let f = Files::new("usage");
    let (s, d, g) = (
        f.path("schema.json"),
        f.path("doc.txt"),
        f.path("graph.json"),
    );
    // A valid schema padded past 1 MiB: read whole, it is too big; cut at
    // 1 MiB, it would still parse.
    let big = f.write(
        "big.json",
        format!("{SCHEMA}{}", " ".repeat(1 << 20)).as_bytes(),
    );
    let out = pgraph(&[], b"");
    assert_eq!(out.status.code(), Some(2));
    assert!(text(&out.stdout).starts_with("usage:"));
    let out = pgraph(&["--help"], b"");
    assert_eq!(out.status.code(), Some(0));
    for args in [
        vec!["bogus", "--schema", &s],
        vec!["verify", "--schema", &s, "--doc", &d],
        vec![
            "verify",
            "--schema",
            &s,
            "--doc",
            &d,
            "--graph",
            "/nonexistent/graph.json",
        ],
        vec![
            "verify",
            "--schema",
            "/nonexistent/schema.json",
            "--doc",
            &d,
            "--graph",
            &g,
        ],
        vec!["verify", "--schema", &d, "--doc", &d, "--graph", &g], // the document is not a schema
        vec!["verify", "--schema", &big, "--doc", &d, "--graph", &g], // refused, not truncated
    ] {
        let out = pgraph(&args, b"");
        assert_eq!(out.status.code(), Some(2), "{args:?}");
        assert!(text(&out.stderr).starts_with("pgraph: "), "{args:?}");
    }
}

#[test]
fn batch_lines() {
    let f = Files::new("batch");
    let s = f.path("schema.json");
    let quoted = format!("{:?}", graph()); // Rust's Debug quoting is valid JSON for this ASCII text
    let good = format!(
        r#"{{"doc_hex":"{}","atom":"c0","graph":{quoted}}}"#,
        DOC.iter().map(|b| format!("{b:02x}")).collect::<String>(),
    );
    let hex_graph = format!(
        r#"{{"doc_hex":"{}","atom":"C0","graph_hex":"{}"}}"#,
        DOC.iter().map(|b| format!("{b:02x}")).collect::<String>(),
        graph()
            .bytes()
            .map(|b| format!("{b:02x}"))
            .collect::<String>()
    );
    let input = format!("{good}\n{hex_graph}\nnot json\n{good}");
    let out = pgraph(&["batch", "--schema", &s], input.as_bytes());
    assert_eq!(out.status.code(), Some(1)); // one malformed line
    let lines: Vec<String> = text(&out.stdout).lines().map(String::from).collect();
    assert_eq!(lines.len(), 4);
    assert!(
        lines[0].starts_with(r#"{"ok":true,"codes":[],"failures":[],"unaccounted":"#),
        "{}",
        lines[0]
    );
    assert!(
        lines[0].ends_with(r#""cmp":["relate cmp(c0, n3, n4, gt)"]}"#),
        "{}",
        lines[0]
    );
    assert!(
        lines[1].contains(r#""atom_ok":false,"lowered":null,"cmp":null"#),
        "{}",
        lines[1]
    );
    assert!(lines[2].starts_with(r#"{"error":"#));
    assert_eq!(lines[3], lines[0]); // the last line needs no newline
    let out = pgraph(&["batch", "--schema", &s], format!("{good}\n").as_bytes());
    assert_eq!(out.status.code(), Some(0));
}
