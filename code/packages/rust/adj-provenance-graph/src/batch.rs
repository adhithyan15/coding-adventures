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
//! In the test-only `control-skip-v5` build every output object also carries
//! `"control_build": true`.
//!
//! A line that is not such an object gets `{"error": "..."}` and the run
//! continues; nothing about one line affects another.

use coding_adventures_bounded_json::{parse_with_depth_limit, serialize, JsonNumber, JsonValue};

use crate::compare::{compare, lower_cmp};
use crate::lower::{atom, lower};
use crate::model::Limits;
use crate::schema::Schema;
use crate::values::ValueReader;
use crate::verify::{document_too_big, graph_too_big, rewrite, verify_and_rewrite, Check, Report};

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
/// A top-level output object (a report, a batch result or an error line).
/// The negative-control build marks every one with `"control_build": true`,
/// so its output can never be mistaken for the real verifier's: it skips V5.
fn top(mut members: Vec<(&str, JsonValue)>) -> JsonValue {
    if cfg!(feature = "control-skip-v5") {
        members.push(("control_build", JsonValue::Bool(true)));
    }
    object(members)
}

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
    render(&top(vec![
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
    result(report, rewrite, doc_atom)
}

/// The output object for a finished verification.
fn result(report: Report, rewrite: Option<Vec<u8>>, doc_atom: &str) -> JsonValue {
    let atom_ok = atom(doc_atom, "document atom").is_ok();
    let (lowered, cmp) = match (&report.verified, atom_ok) {
        (Some(v), true) => (
            lower(v, doc_atom).ok(),
            lower_cmp(doc_atom, &compare(v)).ok(),
        ),
        _ => (None, None),
    };
    top(vec![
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

/// Is `text` hex (an even number of hex digits)? Checked without allocating.
fn is_hex(text: &str) -> bool {
    text.len().is_multiple_of(2) && text.bytes().all(|c| c.is_ascii_hexdigit())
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
    render(&top(vec![("error", s(message))]))
}

/// The output line for an input line longer than the reader's cap. It goes
/// through the same constructor as every other error line, so the
/// negative-control build marks it `"control_build": true` too.
pub fn line_too_long(max_line: usize) -> String {
    error_line(&format!("the line is longer than {max_line} bytes"))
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
    if !is_hex(doc_hex) {
        return error_line("doc_hex is not hex");
    }
    let graph_len = match (graph, graph_hex) {
        (Some(g), None) => g.len(),
        (None, Some(h)) if is_hex(h) => h.len() / 2,
        (None, Some(_)) => return error_line("graph_hex is not hex"),
        _ => return error_line("exactly one of graph and graph_hex is required"),
    };
    // Size caps before any decoding or copying (the PG-3 security review):
    // an oversize document or graph is answered from its length alone, with
    // the codes the full path would give (V8 either way; the document check
    // comes first, as in `verify`). A graph within its cap is still read, so
    // the `rewrite` field matches the full path too.
    let decoded;
    let raw: Option<&[u8]> = match (graph, graph_hex) {
        _ if graph_len > limits.max_bytes => None,
        (Some(g), _) => Some(g.as_bytes()),
        (_, Some(h)) => {
            decoded = from_hex(h).expect("checked by is_hex");
            Some(&decoded)
        }
        (None, None) => unreachable!("one of graph and graph_hex is present"),
    };
    let (report, rewrite) = if doc_hex.len() / 2 > limits.max_doc {
        let rewrite = raw.and_then(|r| rewrite(r, limits));
        (Report::failed(document_too_big(limits)), rewrite)
    } else if let Some(raw) = raw {
        let doc = from_hex(doc_hex).expect("checked by is_hex");
        verify_and_rewrite(raw, &doc, schema, limits, reader)
    } else {
        (Report::failed(graph_too_big(graph_len, limits)), None)
    };
    render(&result(report, rewrite, doc_atom))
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
        let end = r#""unaccounted":null,"rewrite":null,"canonical":null,"digest":null,"atom_ok":true,"lowered":null,"cmp":null"#;
        assert!(out.ends_with(&format!("{end}{}", marker())), "{out}");
    }

    /// The end of every output object: the control build adds its marker.
    fn marker() -> &'static str {
        if cfg!(feature = "control-skip-v5") {
            r#","control_build":true}"#
        } else {
            "}"
        }
    }

    fn hex_of(b: &[u8]) -> String {
        b.iter().map(|c| format!("{c:02x}")).collect()
    }

    /// A one-node graph over `doc`: just the Document.
    fn doc_only(doc: &[u8]) -> String {
        format!(
            r#"{{"doc_len":{},"doc_sha256":"{}","edges":[],"nodes":[{{"id":"n0","kind":"Document","modality":"Present","origin":"structural","polarity":"Affirmed","spans":[],"type":"document"}}],"pg":1}}"#,
            doc.len(),
            coding_adventures_sha256::sha256_hex(doc)
        )
    }

    /// Oversize documents and graphs are answered from their lengths, before
    /// any hex is decoded or the graph copied, and the answer is exactly the
    /// full path's (the PG-3 security review).
    #[test]
    fn size_caps_come_before_decoding_and_agree_with_the_full_path() {
        let graph = doc_only(b"hi");
        let lim = Limits {
            max_doc: 2,
            max_bytes: graph.len(),
            ..Limits::default()
        };
        let full = |raw: &[u8], doc: &[u8]| {
            render(&run_one(raw, doc, "c0", &schema(), &lim, &DefaultReader))
        };
        let batch = |doc: &[u8], graph_field: &str| {
            let text = format!(
                r#"{{"doc_hex":"{}","atom":"c0",{graph_field}}}"#,
                hex_of(doc)
            );
            batch_line(text.as_bytes(), &schema(), &lim, &DefaultReader)
        };
        let as_string = |g: &str| format!(r#""graph":{g:?}"#);
        let as_hex = |g: &str| format!(r#""graph_hex":"{}""#, hex_of(g.as_bytes()));
        let padded = format!("{graph} ");
        for field in [as_string, as_hex] {
            // Within both caps: verified.
            let ok = batch(b"hi", &field(&graph));
            assert!(ok.starts_with(r#"{"ok":true"#), "{ok}");
            assert_eq!(ok, full(graph.as_bytes(), b"hi"));
            // Document over its cap: V8, and the graph is still rewritten.
            let out = batch(b"hi!", &field(&graph));
            assert_eq!(out, full(graph.as_bytes(), b"hi!"));
            assert!(
                out.contains(
                    r#""codes":["V8"],"failures":[{"code":"V8","message":"document over 2 bytes"}]"#
                ),
                "{out}"
            );
            assert!(!out.contains(r#""rewrite":null"#), "{out}");
            // Graph over its cap: V8, no rewrite.
            let out = batch(b"hi", &field(&padded));
            assert_eq!(out, full(padded.as_bytes(), b"hi"));
            assert!(
                out.contains(r#""codes":["V8"]"#) && out.contains(r#""rewrite":null"#),
                "{out}"
            );
            // Both: the document check comes first, as in `verify`.
            assert_eq!(
                batch(b"hi!", &field(&padded)),
                full(padded.as_bytes(), b"hi!")
            );
        }
        // Oversize but malformed hex is still a malformed line.
        let text = format!(
            r#"{{"doc_hex":"{}zz","atom":"c0","graph":"{{}}"}}"#,
            "00".repeat(9)
        );
        assert!(batch_line(text.as_bytes(), &schema(), &lim, &DefaultReader)
            .starts_with(r#"{"error":"#));
        let text = format!(
            r#"{{"doc_hex":"","atom":"c0","graph_hex":"{}zz"}}"#,
            "00".repeat(400)
        );
        assert!(batch_line(text.as_bytes(), &schema(), &lim, &DefaultReader)
            .starts_with(r#"{"error":"#));
    }

    #[test]
    fn hex() {
        assert_eq!(from_hex("00fFaB"), Some(vec![0, 255, 171]));
        assert_eq!(from_hex("0"), None);
        assert_eq!(from_hex("0g"), None);
        assert_eq!(from_hex(""), Some(vec![]));
    }
}
