//! # `dump_layout`: Rust's answer for the shared `warrant-layout-v1` fixtures
//!
//! VER04z builds a second, independent Warrant front end in Go. The Go code is
//! written from the specs (VER04a, VER04b), not from this crate. To show that
//! the two readings agree, both run over the same frozen inputs, and this
//! program records what *this* crate says about each one:
//!
//! ```text
//! cargo run -q --release -- [--check]        # from code/programs/rust/warrant-layout-dump
//! ```
//!
//! Without a flag it rewrites `expected.json`. With `--check` it fails if the
//! file on disk differs, so a change in Rust's behaviour fails this crate's
//! build until a person regenerates and reviews the answers. This program
//! depends on `rust/warrant-grammar`, so any change there re-runs the check.
//!
//! It lives in its own program, not as an example of the crate, so that adding
//! or changing it never re-tests the many crates that depend on
//! `warrant-grammar`.
//!
//! The output is hand-written JSON with sorted, fixed keys, so it needs no
//! serializer and is byte-stable:
//!
//! ```text
//! {"format":"warrant-layout-v1","cases":[
//! {"input":"edge-bom.warrant","sha256":"…","error":{"stage":"source","kind":"Bom","range":[0,3]}},
//! {"input":"edge-crlf.warrant","sha256":"…","tokens":[["word","warrant",0,7,0,1,1,7,1,8], …]},
//! …]}
//! ```
//!
//! A token row is `[kind, text, start, end, ostart, oline, ocol, oend,
//! oendline, oendcol]`: the normalized half-open span, then the original
//! span's two positions (byte offset, one-based line, one-based byte column).
//! Synthetic tokens (`indent`, `dedent`, `newline` at a boundary) carry empty
//! text and a zero-width span.

use std::fmt::Write as _;
use std::{env, fs, path::PathBuf};

use coding_adventures_sha256::sha256_hex;
use coding_adventures_warrant_grammar::layout::{
    capture_layout, LayoutLimits, LayoutTokenKind, TokenSpan,
};
use coding_adventures_warrant_grammar::source::{SourceDocument, SourceLimits};
use coding_adventures_warrant_grammar::vectors::read_fixture;

const DIR: &str = "code/specs/fixtures/warrant-layout-v1";
/// Fixture inputs are small; a larger one is a mistake, not a test.
const MAX_INPUT_BYTES: u64 = 256 * 1024;
/// Enough for the frozen set with room to grow; a runaway list is refused.
const MAX_INPUTS: usize = 1024;
/// The expected answers are a few hundred KiB; anything far larger is refused.
const MAX_EXPECTED_BYTES: u64 = 8 * 1024 * 1024;

/// JSON string escaping for the subset this file can contain. Token text is
/// valid UTF-8 (admission guarantees it), so only quotes, backslashes and
/// control characters need escapes; everything else is written as is.
fn push_json_string(out: &mut String, text: &str) {
    out.push('"');
    for ch in text.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => {
                let _ = write!(out, "\\u{:04x}", c as u32);
            }
            c => out.push(c),
        }
    }
    out.push('"');
}

fn push_range(out: &mut String, range: Option<std::ops::Range<usize>>) {
    match range {
        Some(r) => {
            let _ = write!(out, "[{},{}]", r.start, r.end);
        }
        None => out.push_str("null"),
    }
}

/// One fixture's line of `expected.json`.
fn dump_case(name: &str, bytes: &[u8]) -> Result<String, String> {
    let mut out = String::new();
    out.push_str("{\"input\":");
    push_json_string(&mut out, name);
    let _ = write!(out, ",\"sha256\":\"{}\"", sha256_hex(bytes));

    let doc = match SourceDocument::admit(bytes, SourceLimits::default()) {
        Ok(doc) => doc,
        Err(e) => {
            let _ = write!(out, ",\"error\":{{\"stage\":\"source\",\"kind\":\"{:?}\",\"range\":", e.kind());
            push_range(&mut out, e.byte_range());
            out.push_str("}}");
            return Ok(out);
        }
    };
    let tokens = match capture_layout(&doc, LayoutLimits::default()) {
        Ok(tokens) => tokens,
        Err(e) => {
            let _ = write!(out, ",\"error\":{{\"stage\":\"layout\",\"kind\":\"{:?}\",\"range\":", e.kind());
            push_range(&mut out, e.byte_range());
            out.push_str("}}");
            return Ok(out);
        }
    };
    out.push_str(",\"tokens\":[");
    for (i, token) in tokens.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        let (kind, text) = match token.kind {
            LayoutTokenKind::Indent => ("indent", ""),
            LayoutTokenKind::Dedent => ("dedent", ""),
            LayoutTokenKind::Newline => ("newline", ""),
            LayoutTokenKind::Word(t) => ("word", t),
            LayoutTokenKind::Symbol(t) => ("symbol", t),
            LayoutTokenKind::Number(t) => ("number", t),
            LayoutTokenKind::Bytes(t) => ("bytes", t),
            LayoutTokenKind::Text(t) => ("text", t),
        };
        let (start, end) = match token.span {
            TokenSpan::Real { start, end } => (start, end),
            TokenSpan::Synthetic { at } => (at, at),
        };
        let span = token
            .original_span(&doc)
            .ok_or_else(|| format!("{name}: token span does not map back to the original"))?;
        let _ = write!(out, "[\"{kind}\",");
        push_json_string(&mut out, text);
        let _ = write!(
            out,
            ",{start},{end},{},{},{},{},{},{}]",
            span.start.byte_offset,
            span.start.line,
            span.start.byte_column,
            span.end.byte_offset,
            span.end.line,
            span.end.byte_column
        );
    }
    out.push_str("]}");
    Ok(out)
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = env::args().skip(1).collect();
    let check = match args.as_slice() {
        [] => false,
        [flag] if flag == "--check" => true,
        _ => return Err("usage: warrant-layout-dump [--check]".into()),
    };
    let package = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let root = package.ancestors().nth(4).ok_or("missing repository root")?;
    let inputs_dir = root.join(DIR).join("inputs");

    // Sorted by byte order of the file name, so the output never depends on
    // the order a directory listing happens to return.
    let mut names = Vec::new();
    for entry in fs::read_dir(&inputs_dir)? {
        let entry = entry?;
        let name = entry
            .file_name()
            .into_string()
            .map_err(|_| "a fixture name is not UTF-8")?;
        names.push(name);
        if names.len() > MAX_INPUTS {
            return Err("too many fixture inputs".into());
        }
    }
    names.sort();

    let mut json = String::from("{\"format\":\"warrant-layout-v1\",\"cases\":[\n");
    for (i, name) in names.iter().enumerate() {
        // read_fixture refuses symlinks, non-regular files and paths outside
        // the path alphabet, and bounds the read.
        let rel = format!("{DIR}/inputs/{name}");
        let bytes = read_fixture(root, &rel, MAX_INPUT_BYTES)?;
        json.push_str(&dump_case(name, &bytes)?);
        json.push_str(if i + 1 == names.len() { "\n" } else { ",\n" });
    }
    json.push_str("]}\n");

    let expected_rel = format!("{DIR}/expected.json");
    let expected = root.join(&expected_rel);
    if check {
        // The same guarded read as the inputs: no symlinks, a regular file,
        // bounded in size.
        let on_disk = read_fixture(root, &expected_rel, MAX_EXPECTED_BYTES)?;
        if on_disk != json.as_bytes() {
            return Err(format!(
                "{} is stale: run `cargo run --release` in code/programs/rust/warrant-layout-dump and review the diff",
                expected.display()
            )
            .into());
        }
        println!("warrant-layout-v1: {} cases match", names.len());
    } else {
        // Never write through a link: refuse unless the path is absent or a
        // plain file.
        if let Ok(meta) = fs::symlink_metadata(&expected) {
            if !meta.file_type().is_file() {
                return Err(format!("{} is not a regular file", expected.display()).into());
            }
        }
        fs::write(&expected, json)?;
        println!("warrant-layout-v1: wrote {} cases", names.len());
    }
    Ok(())
}
