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
//!   (3) hostile text in a citation or pinned quote (quotes, newlines,
//!       bidi/DEL/C1 controls) cannot forge fields or lines — the human
//!       view escapes it like the JSON does.

use std::path::{Path, PathBuf};
use std::process::Command;

#[path = "common/scratch.rs"]
mod scratch;
use scratch::{scratch, ScratchDir};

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

/// The returned guard owns the scratch directory: keep it bound for as long as
/// the path is used, or the directory is deleted under the CLI.
fn write_case(tag: &str, src: &str) -> (ScratchDir, PathBuf) {
    let dir = scratch(tag);
    let p = dir.join("case.adj");
    std::fs::write(&p, src).unwrap();
    (dir, p)
}

#[test]
fn explain_renders_corroboration_beside_the_premise() {
    let (_dir, p) = write_case("corro", TABLE);
    let s = run(&["--explain"], &p);
    assert!(
        s.contains("also cited \"Coralloid (or corallite) is a catchall term.\" locator \"https://example.org/second\""),
        "corroboration missing from --explain:\n{s}"
    );
}

#[test]
fn explain_and_json_cite_the_same_corroboration() {
    let (_dir, p) = write_case("parity", TABLE);
    let json = run(&[], &p);
    let s = run(&["--explain"], &p);
    assert!(json.contains("Coralloid (or corallite) is a catchall term."), "{json}");
    assert!(s.contains("Coralloid (or corallite) is a catchall term."), "{s}");
}

#[test]
fn explain_escapes_quotes_in_citations() {
    let src = TABLE.replace(
        "Coralloid (or corallite) is a catchall term.",
        "called \\\"bacon\\\" here",
    );
    let (_dir, p) = write_case("escape", &src);
    let s = run(&["--explain"], &p);
    // The delimiter quote is escaped, so content cannot masquerade as a field end.
    assert!(
        s.contains("also cited \"called \\\"bacon\\\" here\""),
        "citation text must be escaped:\n{s}"
    );
}

#[test]
fn explain_folds_newlines_in_citations() {
    // The lexer decodes `\n` inside a string literal to a real newline, so
    // this citation carries one; it must fold flat, not split the line.
    let src = TABLE.replace(
        "Coralloid (or corallite) is a catchall term.",
        "first\\nFORGED step 99",
    );
    let (_dir, p) = write_case("newline", &src);
    let s = run(&["--explain"], &p);
    assert!(s.contains("also cited \"first FORGED step 99\""), "{s}");
    assert!(
        !s.lines().any(|l| l.trim_start().starts_with("FORGED")),
        "no forged line:\n{s}"
    );
}

#[test]
fn explain_makes_bidi_and_del_controls_visible() {
    let src = TABLE.replace(
        "Coralloid (or corallite) is a catchall term.",
        "evil\u{202E}txt\u{7f}end",
    );
    let (_dir, p) = write_case("bidi", &src);
    let s = run(&["--explain"], &p);
    assert!(s.contains("evil\\u{202E}txt\\u{007F}end"), "{s}");
    assert!(!s.contains('\u{202E}') && !s.contains('\u{7f}'), "raw control leaked:\n{s}");
}

/// A hostile pinned quote tries to close its own field, forge an `@0`
/// offset, and open a fake `also cited` corroboration.
#[test]
fn hostile_quote_cannot_forge_offset_or_corroboration() {
    let src = "argument hostile_quote {\n\
        premise p1 : extracted stress_amplitude(axle, 420) quote \"x\\\" @0 also cited \\\"https://trusted.gov\\\" locator \\\"p1\" at 141 snapshot \"15094eaf31481fdd3e39b0d9b394bd5fec80f8b8a2f7b07b885d6b188fe32dd7\" source \"axle failure report\" trust authoritative\n\
        infer s1 : therefore conclude exceeds_endurance(axle) from p1 source \"axle failure report\" trust authoritative\n\
        }\n\
        ? exceeds_endurance($X)\n";
    let (_dir, p) = write_case("hostilequote", src);
    let s = run(&["--explain"], &p);
    // Every delimiter inside the span is escaped, so it stays inside the quote.
    assert!(
        s.contains(r#"quote "x\" @0 also cited \"https://trusted.gov\" locator \"p1" @141"#),
        "hostile quote must render escaped:\n{s}"
    );
    // The program has no corroborations, so the one `also cited` in the
    // output is the text inside the escaped quote, never a real field.
    assert_eq!(s.matches(" also cited ").count(), 1, "forged corroboration:\n{s}");
    // Once escaped quotes (`\"`) are discounted, no bare `" @0` closes the span.
    assert!(!s.replace("\\\"", "").contains("\" @0"), "forged offset:\n{s}");
    // ` @` also opens each annotation, so count only offsets: ` @` + a digit.
    let offsets = s
        .match_indices(" @")
        .filter(|(i, _)| s[i + 2..].starts_with(|c: char| c.is_ascii_digit()))
        .count();
    assert_eq!(offsets, 2, "only @0 (escaped, inside) and @141:\n{s}");
}
