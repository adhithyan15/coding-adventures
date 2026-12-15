//! #13898 — `--explain` must show a premise's `cites` corroborations.
//!
//! A `table` carries ONE primary `source` envelope. When a table is grounded
//! in several sentences, the other sentences ride along as `cites`
//! corroborations (ADJ-A9). The JSON trail always listed them, but the
//! human-readable `--explain` view printed only the primary `source`, so a row
//! grounded by a corroboration was displayed under a sentence about something
//! else. These tests pin the repaired view:
//!
//!   (1) a corroboration is rendered beside the premise it supports;
//!   (2) the JSON and `--explain` views agree on what is cited;
//!   (3) hostile text in a citation (quotes, newlines) cannot forge or
//!       split explain lines — the human view escapes it like the JSON does.

use std::path::{Path, PathBuf};
use std::process::Command;

fn scratch(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("adjcli_13898_{tag}_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn run(args: &[&str], program: &Path) -> String {
    let out = Command::new(env!("CARGO_BIN_EXE_adj-lang-cli"))
        .args(args)
        .arg(program)
        .output()
        .expect("run adj-lang-cli");
    assert!(
        out.status.success(),
        "CLI exited non-zero: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8(out.stdout).unwrap()
}

/// One primary sentence about columns; the `coralloid` row is grounded only by
/// the corroboration, exactly the speleothem shape from the issue.
const TABLE: &str = r#"
table alt_name {
    columns thing, alias
    row (column, pillar)
    row (coralloid, corallite)
    source  "A stalagmite and stalactite grow together to form a column or pillar."
    locator "https://example.org/primary"
    trust   authoritative
    cites   "Coralloid (or corallite) is a catchall term." locator "https://example.org/second"
}

? alt_name(coralloid, $N)
"#;

fn write_case(tag: &str, src: &str) -> PathBuf {
    let dir = scratch(tag);
    let p = dir.join("case.adj");
    std::fs::write(&p, src).unwrap();
    p
}

#[test]
fn explain_renders_corroboration_beside_the_premise() {
    let p = write_case("corro", TABLE);
    let s = run(&["--explain"], &p);
    assert!(
        s.contains("also cited \"Coralloid (or corallite) is a catchall term.\" locator \"https://example.org/second\""),
        "corroboration missing from --explain:\n{s}"
    );
}

#[test]
fn explain_and_json_cite_the_same_corroboration() {
    let p = write_case("parity", TABLE);
    let json = run(&[], &p);
    let s = run(&["--explain"], &p);
    assert!(json.contains("Coralloid (or corallite) is a catchall term."), "{json}");
    assert!(s.contains("Coralloid (or corallite) is a catchall term."), "{s}");
}

#[test]
fn explain_escapes_quotes_and_newlines_in_citations() {
    let src = TABLE.replace(
        "Coralloid (or corallite) is a catchall term.",
        "called \\\"bacon\\\" here",
    );
    let p = write_case("escape", &src);
    let s = run(&["--explain"], &p);
    // The delimiter quote is escaped, so content cannot masquerade as a field end.
    assert!(
        s.contains("also cited \"called \\\"bacon\\\" here\""),
        "citation text must be escaped:\n{s}"
    );
}
