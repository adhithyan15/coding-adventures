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
    assert!(out.stdout.is_empty() && text(&out.stderr).starts_with("pgraph: "));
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
        // cli-builder words usage errors; pgraph words the rest.
        let err = text(&out.stderr);
        assert!(
            err.starts_with("pgraph: ") || err.starts_with("parse errors:\n"),
            "{args:?}: {err}"
        );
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

// ---------------------------------------------------------------------------
// Golden tests: every byte of stdout, stderr and the exit status.
//
// Help, version and usage-error text are cli-builder's, generated from
// `src/bin/pgraph/pgraph.json`; a change there, or in cli-builder's wording,
// shows up here. The child runs inside the fixture directory, so every path in
// a message is the short relative one given here.
// ---------------------------------------------------------------------------

/// `(exit status, stdout, stderr)` of `pgraph args` run in the fixture dir.
fn golden(f: &Files, args: &[&str], stdin: &[u8]) -> (Option<i32>, String, String) {
    let mut child = Command::new(PGRAPH)
        .args(args)
        .current_dir(&f.dir)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    // A usage error exits without reading stdin, so a broken pipe is fine.
    let _ = child.stdin.take().unwrap().write_all(stdin);
    let out = child.wait_with_output().unwrap();
    (out.status.code(), text(&out.stdout), text(&out.stderr))
}

/// What an error found while running prints: nothing on stdout, exit status 2.
fn refused(message: &str) -> (Option<i32>, String, String) {
    (Some(2), String::new(), format!("pgraph: {message}\n"))
}

/// What a rejected command line prints: cli-builder's numbered list.
fn rejected(errors: &[&str]) -> (Option<i32>, String, String) {
    let mut text = String::from("parse errors:\n");
    for (i, error) in errors.iter().enumerate() {
        text.push_str(&format!("error {}: {error}\n", i + 1));
    }
    (Some(2), String::new(), text)
}

fn ok(stdout: &str) -> (Option<i32>, String, String) {
    (Some(0), stdout.to_string(), String::new())
}

/// The operating system's own text for opening a path that is not there.
fn missing(path: &str) -> String {
    format!("{path}: {}", std::fs::File::open(path).unwrap_err())
}

fn golden_files(name: &str) -> Files {
    let f = Files::new(name);
    f.write("s", SCHEMA.as_bytes());
    f.write("d", DOC);
    f.write("g", graph().as_bytes());
    f.write(
        "bad",
        graph().replace("troponin_test", "myocarditis").as_bytes(),
    );
    f
}

const BASE: [&str; 6] = ["--schema", "s", "--doc", "d", "--graph", "g"];

fn with(command: &'static str, tail: &[&'static str]) -> Vec<&'static str> {
    [&[command][..], &BASE, tail].concat()
}

const ROOT_HELP: &str = "USAGE
  pgraph [OPTIONS] [COMMAND]

DESCRIPTION
  Verify, canonicalise, lower and compare provenance graphs over document bytes.

COMMANDS
  verify      Check a graph against V0 to V10 and print a JSON report.
  canon       Print the canonical PG-JSON of a verified graph.
  lower       Print the Adj-Lang node, value and edge facts.
  compare     Print the cmp/4 facts.
  batch       Read JSON lines on stdin and write one result line for each.

GLOBAL OPTIONS
  -h, --help          Show this help message and exit.
  --version           Show version and exit.
";

fn command_help(command: &str, description: &str, options: &str) -> String {
    format!(
        "USAGE
  pgraph {command} [OPTIONS]

DESCRIPTION
  {description}

OPTIONS
{options}
GLOBAL OPTIONS
  -h, --help          Show this help message and exit.
  --version           Show version and exit.
"
    )
}

const SCHEMA_OPTION: &str = "  --schema <S>        Schema JSON file\n";
const INPUT_OPTIONS: &str = "  --doc <D>           Document file
  --graph <G>         PG-JSON graph file
";
const ATOM_OPTION: &str = "  --atom <A>          Lowercase atom naming the document\n";

#[test]
fn golden_help_version_and_no_arguments() {
    let f = golden_files("golden-help");
    for flag in ["--help", "-h"] {
        assert_eq!(golden(&f, &[flag], b""), ok(ROOT_HELP));
    }
    assert_eq!(golden(&f, &["--version"], b""), ok("0.1.0\n"));
    let no_command = (
        Some(2),
        String::new(),
        "pgraph: a command is required (see pgraph --help)\n".to_string(),
    );
    assert_eq!(golden(&f, &[], b""), no_command);

    let inputs = format!("{SCHEMA_OPTION}{INPUT_OPTIONS}");
    let with_atom = format!("{inputs}{ATOM_OPTION}");
    for (command, description, options) in [
        (
            "verify",
            "Check a graph against V0 to V10 and print a JSON report.",
            inputs.as_str(),
        ),
        (
            "canon",
            "Print the canonical PG-JSON of a verified graph.",
            &inputs,
        ),
        (
            "lower",
            "Print the Adj-Lang node, value and edge facts.",
            &with_atom,
        ),
        ("compare", "Print the cmp/4 facts.", &with_atom),
        (
            "batch",
            "Read JSON lines on stdin and write one result line for each.",
            SCHEMA_OPTION,
        ),
    ] {
        assert_eq!(
            golden(&f, &[command, "--help"], b""),
            ok(&command_help(command, description, options)),
            "{command}"
        );
    }
}

#[test]
fn golden_verify() {
    let f = golden_files("golden-verify");
    let report = "{\"ok\":true,\"failures\":[],\"digest\":\"16d0000343be930c8db622df88735326fe43a8216e5374c7745e3c6681a4d498\",\"unaccounted\":7}\n";
    assert_eq!(golden(&f, &with("verify", &[]), b""), ok(report));
    // `--flag=value` is the same as `--flag value`.
    assert_eq!(
        golden(&f, &["verify", "--schema=s", "--doc=d", "--graph=g"], b""),
        ok(report)
    );
    // Flag order is free.
    assert_eq!(
        golden(
            &f,
            &["verify", "--graph", "g", "--doc", "d", "--schema", "s"],
            b""
        ),
        ok(report)
    );
}

const BAD_REPORT: &str = "{\"ok\":false,\"failures\":[{\"code\":\"V5\",\"message\":\"node n2: type \\\"myocarditis\\\" is not in cli's Fact vocabulary\"},{\"code\":\"V5\",\"message\":\"edge e4: result_of is not allowed from result_value to myocarditis\"}],\"digest\":null,\"unaccounted\":7}\n";

#[test]
fn golden_failing_graph() {
    let f = golden_files("golden-bad");
    let bad = |command: &'static str, tail: &[&'static str]| {
        let mut args = vec![command, "--schema", "s", "--doc", "d", "--graph", "bad"];
        args.extend_from_slice(tail);
        golden(&f, &args, b"")
    };
    assert_eq!(
        bad("verify", &[]),
        (Some(1), BAD_REPORT.to_string(), String::new())
    );
    let on_stderr = (Some(1), String::new(), BAD_REPORT.to_string());
    assert_eq!(bad("canon", &[]), on_stderr);
    assert_eq!(bad("lower", &["--atom", "c0"]), on_stderr);
    assert_eq!(bad("compare", &["--atom", "c0"]), on_stderr);
}

#[test]
fn golden_canon_lower_compare() {
    let f = golden_files("golden-ok");
    assert_eq!(golden(&f, &with("canon", &[]), b""), ok(&graph()));
    let facts = "relate node(c3, n0, document, affirmed, present, structural)
relate node(c3, n2, troponin_test, affirmed, present, extracted)
relate node(c3, n1, sentence, affirmed, present, structural)
relate node(c3, n3, result_value, affirmed, present, extracted)
relate value(c3, n3, quantity(0.05, ng_per_ml))
relate node(c3, n4, reference_limit, affirmed, present, extracted)
relate value(c3, n4, quantity(0.04, ng_per_ml))
relate edge(c3, e0, contains, n0, n1, structural)
relate edge(c3, e1, contains, n1, n2, structural)
relate edge(c3, e2, contains, n1, n3, structural)
relate edge(c3, e3, contains, n1, n4, structural)
relate edge(c3, e4, result_of, n3, n2, extracted)
relate edge(c3, e5, limit_of, n4, n3, extracted)
";
    assert_eq!(
        golden(&f, &with("lower", &["--atom", "c3"]), b""),
        ok(facts)
    );
    assert_eq!(
        golden(&f, &with("compare", &["--atom", "c3"]), b""),
        ok("relate cmp(c3, n3, n4, gt)\n")
    );
    for command in ["lower", "compare"] {
        assert_eq!(
            golden(&f, &with(command, &["--atom", "C3"]), b""),
            refused("document atom \"C3\" is not a lowercase Adj-Lang atom")
        );
        assert_eq!(
            golden(&f, &with(command, &["--atom", ""]), b""),
            rejected(&["[invalid_value] String value must not be empty", NO_ATOM])
        );
    }
}

const NO_SCHEMA: &str = "[missing_required_flag] --schema is required";
const NO_DOC: &str = "[missing_required_flag] --doc is required";
const NO_GRAPH: &str = "[missing_required_flag] --graph is required";
const NO_ATOM: &str = "[missing_required_flag] --atom is required";

#[test]
fn golden_usage_errors() {
    let f = golden_files("golden-usage");
    let cases: &[(&[&str], &[&str])] = &[
        (
            &["bogus"],
            &["[too_many_arguments] Expected at most 0 argument(s), got 1 (extra: [\"bogus\"])"],
        ),
        // Flags belong to a command, so one before it is unknown.
        (
            &["--schema", "s"],
            &[
                "[unknown_flag] Unknown flag '--schema'",
                "[too_many_arguments] Expected at most 0 argument(s), got 1 (extra: [\"s\"])",
            ],
        ),
        // Every mistake is reported at once.
        (&["verify"], &[NO_SCHEMA, NO_DOC, NO_GRAPH]),
        (&["verify", "--schema", "s"], &[NO_DOC, NO_GRAPH]),
        (
            &["lower", "--schema", "s", "--doc", "d", "--graph", "g"],
            &[NO_ATOM],
        ),
        (
            &["compare", "--schema", "s", "--doc", "d", "--graph", "g"],
            &[NO_ATOM],
        ),
        (&["batch"], &[NO_SCHEMA]),
        (
            &["batch", "--schema", "s", "--doc", "d"],
            &[
                "[unknown_flag] Unknown flag '--doc'",
                "[too_many_arguments] Expected at most 0 argument(s), got 1 (extra: [\"d\"])",
            ],
        ),
        (
            &["verify", "--schema", "s", "--doc", "d", "--graph", "g", "x"],
            &["[too_many_arguments] Expected at most 0 argument(s), got 1 (extra: [\"x\"])"],
        ),
        (
            &["batch", "--shema", "s"],
            &[
                "[unknown_flag] Unknown flag '--shema' (suggestion: --schema)",
                "[too_many_arguments] Expected at most 0 argument(s), got 1 (extra: [\"s\"])",
                NO_SCHEMA,
            ],
        ),
        (
            &["batch", "--schema", "s", "--schema", "t"],
            &["[duplicate_flag] --schema specified more than once"],
        ),
        (
            &["batch", "--schema", ""],
            &["[invalid_value] String value must not be empty", NO_SCHEMA],
        ),
    ];
    for (args, errors) in cases {
        assert_eq!(golden(&f, args, b""), rejected(errors), "{args:?}");
    }
}

#[test]
fn golden_io_errors_and_values_taken_verbatim() {
    let f = golden_files("golden-io");
    // A flag's value is the next argument even if it looks like a flag, so
    // each of these is opened as a file name.
    for value in ["nope", "--doc", "--help", "-h", "--", "-", "-d", "a=b", "="] {
        assert_eq!(
            golden(
                &f,
                &["verify", "--schema", value, "--doc", "d", "--graph", "g"],
                b""
            ),
            refused(&missing(value)),
            "{value:?}"
        );
    }
    for command in ["verify", "canon"] {
        for args in [
            [command, "--schema", "s", "--doc", "nope", "--graph", "g"],
            [command, "--schema", "s", "--doc", "d", "--graph", "nope"],
        ] {
            assert_eq!(golden(&f, &args, b""), refused(&missing("nope")));
        }
    }
    assert_eq!(
        golden(&f, &["batch", "--schema", "nope"], b""),
        refused(&missing("nope"))
    );
    assert_eq!(
        golden(
            &f,
            &["verify", "--schema", "d", "--doc", "d", "--graph", "g"],
            b""
        ),
        refused("schema: schema file: not JSON (UnexpectedToken)")
    );
}

#[test]
fn golden_batch() {
    let f = golden_files("golden-batch");
    let batch = |stdin: &[u8]| golden(&f, &["batch", "--schema", "s"], stdin);
    assert_eq!(batch(b""), ok(""));
    let not_an_object = "{\"error\":\"the line is not a JSON object\"}\n";
    assert_eq!(
        batch(b"not json\n\n{}\n"),
        (
            Some(1),
            format!(
                "{not_an_object}{not_an_object}{{\"error\":\"doc_hex and atom are required\"}}\n"
            ),
            String::new()
        )
    );
    // One byte past the 64 MiB line cap, then an ordinary line: the long one
    // is answered and skipped, and reading goes on.
    let mut long = vec![b'x'; (64 << 20) + 1];
    long.extend_from_slice(b"\n{}\n");
    assert_eq!(
        batch(&long),
        (
            Some(1),
            "{\"error\":\"the line is longer than 67108864 bytes\"}\n{\"error\":\"doc_hex and atom are required\"}\n"
                .to_string(),
            String::new()
        )
    );
}

#[cfg(unix)]
#[test]
fn golden_arguments_that_are_not_utf8() {
    use std::os::unix::ffi::OsStrExt;
    let bad = std::ffi::OsStr::from_bytes(b"\xff");
    for args in [
        vec![bad],
        vec![std::ffi::OsStr::new("--help"), bad], // checked before --help
    ] {
        let out = Command::new(PGRAPH).args(&args).output().unwrap();
        assert_eq!(out.status.code(), Some(2));
        assert_eq!(text(&out.stdout), "");
        assert_eq!(text(&out.stderr), "pgraph: arguments must be UTF-8\n");
    }
}
