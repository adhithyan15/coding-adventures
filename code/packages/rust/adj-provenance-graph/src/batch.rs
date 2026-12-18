//! # The batch protocol and the JSON reports of `pgraph` (spec 10.1)
//!
//! `pgraph batch` reads JSON lines and writes one JSON line per input line.
//! This module is the pure half of it: it turns one input line into one
//! output line. The executable does the reading and writing.
//!
//! ## Input: one object per line
//!
//! ```text
//!   {"doc_hex": "54726f...", "graph": "{\"doc_len\":83,...}", "atom": "c0"}
//! ```
//!
//! * `doc_hex`: the document, hex-encoded (documents are arbitrary bytes);
//! * `graph`: the PG-JSON text as a JSON string, so its bytes are carried
//!   exactly (the string's UTF-8 encoding *is* the PG-JSON input). For a
//!   hostile graph that is not UTF-8 at all, send `graph_hex` instead;
//! * `atom`: the document atom used by lowering.
//!
//! ## Output: one object per line
//!
//! ```text
//!   {"ok":true,"codes":[],"failures":[],"unaccounted":12,"rewrite":"{...}",
//!    "canonical":"{...}","digest":"9f2c...","atom_ok":true,
//!    "lowered":["relate node(c0, n0, document, ...)", ...],"cmp":[...]}
//! ```
//!
//! | field         | meaning |
//! |---------------|---------|
//! | `ok`          | every check passed |
//! | `codes`       | the distinct failed checks, sorted by number (`V0` … `V10`) |
//! | `failures`    | every failure with its message |
//! | `unaccounted` | V9, or `null` when the graph did not parse |
//! | `rewrite`     | the canonical writer's output for the *parsed* graph, valid or not; `null` if it did not parse or has no canonical form. The cross-check compares it with Python's `dumps(loads(raw))`, which tests the writer on every parseable input, not only on valid ones |
//! | `canonical`, `digest` | for a verified graph |
//! | `atom_ok`     | the atom is a lowercase Adj-Lang atom |
//! | `lowered`, `cmp` | the facts, for a verified graph and a good atom; else `null` |
//!
//! A line that is not such an object gets `{"error": "..."}` and the run
//! continues; nothing about one line affects another.

use coding_adventures_bounded_json::{parse_with_depth_limit, serialize, JsonNumber, JsonValue};

use crate::compare::{compare, lower_cmp};
use crate::lower::{atom, lower};
use crate::model::Limits;
use crate::schema::Schema;
use crate::values::ValueReader;
use crate::verify::{verify_and_rewrite, Check, Report};

fn s(v: impl Into<String>) -> JsonValue {
    JsonValue::String(v.into())
}

fn int(v: i64) -> JsonValue {
    JsonValue::Number(JsonNumber::Integer(v))
}

fn opt<T>(v: Option<T>, f: impl FnOnce(T) -> JsonValue) -> JsonValue {
    v.map(f).unwrap_or(JsonValue::Null)
}

fn lines(v: Vec<String>) -> JsonValue {
    JsonValue::Array(v.into_iter().map(JsonValue::String).collect())
}

fn object(members: Vec<(&str, JsonValue)>) -> JsonValue {
    JsonValue::Object(
        members
            .into_iter()
            .map(|(k, v)| (k.to_string(), v))
            .collect(),
    )
}

/// Serialize a report value. The values built here are shallow and finite.
fn render(v: &JsonValue) -> String {
    serialize(v).expect("report values are shallow and hold no floats")
}

/// The distinct failed checks as codes, sorted by check number.
pub fn codes(report: &Report) -> Vec<&'static str> {
    report
        .checks_failed()
        .into_iter()
        .map(Check::code)
        .collect()
}

fn failures(report: &Report) -> JsonValue {
    JsonValue::Array(
        report
            .failures
            .iter()
            .map(|f| {
                object(vec![
                    ("code", s(f.check.code())),
                    ("message", s(f.message.clone())),
                ])
            })
            .collect(),
    )
}

/// The report of `pgraph verify`:
/// `{"ok":…,"failures":[{"code":…,"message":…}],"digest":…,"unaccounted":…}`.
pub fn report_json(report: &Report) -> String {
    render(&object(vec![
        ("ok", JsonValue::Bool(report.ok())),
        ("failures", failures(report)),
        ("digest", opt(report.verified.as_ref(), |v| s(v.digest()))),
        ("unaccounted", opt(report.unaccounted_bytes, int)),
    ]))
}

/// Run one graph through every stage and describe the outcome (the output
/// line of `pgraph batch`, as a value).
pub fn run_one(
    raw: &[u8],
    doc: &[u8],
    doc_atom: &str,
    schema: &Schema,
    limits: &Limits,
    reader: &dyn ValueReader,
) -> JsonValue {
    let (report, rewrite) = verify_and_rewrite(raw, doc, schema, limits, reader);
    let atom_ok = atom(doc_atom, "document atom").is_ok();
    let (lowered, cmp) = match (&report.verified, atom_ok) {
        (Some(v), true) => (
            lower(v, doc_atom).ok(),
            lower_cmp(doc_atom, &compare(v)).ok(),
        ),
        _ => (None, None),
    };
    object(vec![
        ("ok", JsonValue::Bool(report.ok())),
        (
            "codes",
            JsonValue::Array(codes(&report).into_iter().map(s).collect()),
        ),
        ("failures", failures(&report)),
        ("unaccounted", opt(report.unaccounted_bytes, int)),
        (
            "rewrite",
            opt(rewrite, |b| s(String::from_utf8_lossy(&b).into_owned())),
        ),
        (
            "canonical",
            opt(report.verified.as_ref(), |v| {
                s(String::from_utf8_lossy(v.canonical()).into_owned())
            }),
        ),
        ("digest", opt(report.verified.as_ref(), |v| s(v.digest()))),
        ("atom_ok", JsonValue::Bool(atom_ok)),
        ("lowered", opt(lowered, lines)),
        ("cmp", opt(cmp, lines)),
    ])
}

/// Decode lowercase or uppercase hex.
pub fn from_hex(text: &str) -> Option<Vec<u8>> {
    let b = text.as_bytes();
    if !b.len().is_multiple_of(2) {
        return None;
    }
    let digit = |c: u8| (c as char).to_digit(16).map(|d| d as u8);
    b.chunks(2)
        .map(|p| Some(digit(p[0])? << 4 | digit(p[1])?))
        .collect()
}

fn error_line(message: &str) -> String {
    render(&object(vec![("error", s(message))]))
}

/// One input line → one output line (without the newline). Never panics on
/// any input: a malformed line gets an `{"error": ...}` object.
pub fn batch_line(
    line: &[u8],
    schema: &Schema,
    limits: &Limits,
    reader: &dyn ValueReader,
) -> String {
    let Ok(text) = std::str::from_utf8(line) else {
        return error_line("the line is not UTF-8");
    };
    let Ok(JsonValue::Object(members)) = parse_with_depth_limit(text, 2) else {
        return error_line("the line is not a JSON object");
    };
    let mut doc_hex = None;
    let mut graph = None;
    let mut graph_hex = None;
    let mut doc_atom = None;
    for (k, v) in &members {
        let JsonValue::String(v) = v else {
            return error_line(&format!("{k} must be a string"));
        };
        let slot = match k.as_str() {
            "doc_hex" => &mut doc_hex,
            "graph" => &mut graph,
            "graph_hex" => &mut graph_hex,
            "atom" => &mut doc_atom,
            _ => return error_line(&format!("unknown field {k:?}")),
        };
        if slot.replace(v.as_str()).is_some() {
            return error_line(&format!("duplicate field {k:?}"));
        }
    }
    let (Some(doc_hex), Some(doc_atom)) = (doc_hex, doc_atom) else {
        return error_line("doc_hex and atom are required");
    };
    let Some(doc) = from_hex(doc_hex) else {
        return error_line("doc_hex is not hex");
    };
    let raw: Vec<u8> = match (graph, graph_hex) {
        (Some(g), None) => g.as_bytes().to_vec(),
        (None, Some(h)) => match from_hex(h) {
            Some(b) => b,
            None => return error_line("graph_hex is not hex"),
        },
        _ => return error_line("exactly one of graph and graph_hex is required"),
    };
    render(&run_one(&raw, &doc, doc_atom, schema, limits, reader))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::values::DefaultReader;

    fn schema() -> Schema {
        Schema::from_json(
            br#"{"name":"t","types":{"Document":["document"]},"rels":{},"functional":[]}"#,
        )
        .unwrap()
    }

    fn line(text: &str) -> String {
        batch_line(
            text.as_bytes(),
            &schema(),
            &Limits::default(),
            &DefaultReader,
        )
    }

    #[test]
    fn malformed_lines_get_an_error_object() {
        for bad in [
            "\u{0}",
            "[]",
            "{",
            r#"{"doc_hex":"","atom":"c0","graph":"{}","graph_hex":""}"#,
            r#"{"doc_hex":"","atom":"c0"}"#,
            r#"{"doc_hex":"zz","atom":"c0","graph":"{}"}"#,
            r#"{"doc_hex":"","atom":"c0","graph_hex":"0"}"#,
            r#"{"doc_hex":"","graph":"{}"}"#,
            r#"{"doc_hex":"","atom":1,"graph":"{}"}"#,
            r#"{"doc_hex":"","atom":"c0","graph":"{}","x":"y"}"#,
            r#"{"doc_hex":"","atom":"c0","atom":"c1","graph":"{}"}"#,
        ] {
            assert!(line(bad).starts_with(r#"{"error":"#), "{bad}");
        }
        assert!(
            batch_line(b"\xff", &schema(), &Limits::default(), &DefaultReader)
                .starts_with(r#"{"error":"#)
        );
    }

    #[test]
    fn a_bad_graph_reports_codes() {
        let out = line(r#"{"doc_hex":"6869","atom":"c0","graph_hex":"7b7d"}"#);
        assert!(
            out.starts_with(r#"{"ok":false,"codes":["V8"],"failures":[{"code":"V8","#),
            "{out}"
        );
        assert!(out.ends_with(r#""unaccounted":null,"rewrite":null,"canonical":null,"digest":null,"atom_ok":true,"lowered":null,"cmp":null}"#), "{out}");
    }

    #[test]
    fn hex() {
        assert_eq!(from_hex("00fFaB"), Some(vec![0, 255, 171]));
        assert_eq!(from_hex("0"), None);
        assert_eq!(from_hex("0g"), None);
        assert_eq!(from_hex(""), Some(vec![]));
    }
}
