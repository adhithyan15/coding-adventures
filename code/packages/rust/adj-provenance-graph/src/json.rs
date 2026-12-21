//! # PG-JSON: the canonical writer and the strict reader (spec 5, checks V8 and V10)
//!
//! ## The canonical form
//!
//! UTF-8 (in fact ASCII), sorted keys, no insignificant whitespace, integers
//! for offsets, strings for magnitudes, no floats anywhere. Nodes are sorted by
//! `(first span start, first span end, id number)`, with span-less nodes
//! first; edges by id number. Optional fields (`value`, `score`) are omitted
//! when absent, never written as `null`. So one graph has exactly one byte
//! string, and its sha256 is the graph's digest.
//!
//! ```text
//! {"doc_len":83,"doc_sha256":"9f2c…","edges":[{"cue_spans":[],"from":"n0",
//!  "id":"e0","modality":"Present","origin":"structural","polarity":"Affirmed",
//!  "rel":"Contains","to":"n1"}],"nodes":[…],"pg":1}
//! ```
//!
//! The writer must produce exactly the bytes of the Python reference's
//! `json.dumps(obj, sort_keys=True, separators=(",", ":"), ensure_ascii=True)`,
//! because V10 compares the input with the writer's output. Strings are
//! escaped as Python escapes them (see [`escape_into`]).
//!
//! ## The strict reader
//!
//! A graph is untrusted input, so the reader's order matters (V8):
//!
//! 1. the size cap, on the raw bytes, before anything else;
//! 2. the nesting depth, by a linear byte scan, before any parse;
//! 3. UTF-8, then the `bounded-json` parse (which also caps depth);
//! 4. no duplicate keys anywhere (`bounded-json` keeps them, so we look), and
//!    no floats anywhere (offsets are integers, magnitudes are strings);
//! 5. the exact field set of every object, and the type and length of every
//!    field.
//!
//! Every failure here is V8. Vocabulary and document checks are the
//! verifier's.

use std::collections::BTreeSet;

use coding_adventures_bounded_json::{parse_with_depth_limit, JsonNumber, JsonValue};

use crate::model::{
    id_number, is_decimal, is_score, is_sha256_hex, Edge, Graph, IdNumber, Limits, Node, Span,
    Value,
};
use crate::verify::{Check, Failure};

// ---------------------------------------------------------------------------
// Reading
// ---------------------------------------------------------------------------

/// The deepest `[`/`{` nesting in `raw`, scanning bytes and skipping string
/// contents (with backslash escapes). Stops early and returns `cap + 1` once
/// the cap is passed, so a 4 MB run of `[` costs one linear scan, not a
/// recursive parse.
///
/// ```text
///   raw                 depth
///   ------------------  -----
///   {"a":1}             1
///   {"a":[[1]]}         3
///   {"a":"[[[["}        1     (brackets inside a string do not count)
/// ```
///
/// Unbalanced closers may drive the running depth below zero, as in the
/// Python reference; such input is not JSON and fails the parse anyway.
pub fn nesting_depth(raw: &[u8], cap: usize) -> usize {
    let mut depth: i64 = 0;
    let mut deepest: i64 = 0;
    let (mut in_str, mut esc) = (false, false);
    for &b in raw {
        if in_str {
            if esc {
                esc = false;
            } else if b == b'\\' {
                esc = true;
            } else if b == b'"' {
                in_str = false;
            }
        } else if b == b'"' {
            in_str = true;
        } else if b == b'[' || b == b'{' {
            depth += 1;
            if depth > deepest {
                deepest = depth;
                if deepest as u64 > cap as u64 {
                    return cap + 1;
                }
            }
        } else if b == b']' || b == b'}' {
            depth -= 1;
        }
    }
    deepest as usize
}

fn v8(message: impl Into<String>) -> Failure {
    Failure::new(Check::V8, message)
}

/// Size, depth, UTF-8, parse, then no duplicate keys and no floats. Shared by
/// the graph reader and the schema reader.
pub(crate) fn parse_strict(
    raw: &[u8],
    max_bytes: usize,
    max_depth: usize,
) -> Result<JsonValue, String> {
    if raw.len() > max_bytes {
        return Err(format!("{} bytes, over the {max_bytes} limit", raw.len()));
    }
    if nesting_depth(raw, max_depth) > max_depth {
        return Err(format!("nesting deeper than {max_depth}"));
    }
    let text = std::str::from_utf8(raw).map_err(|_| "not UTF-8".to_string())?;
    let value = parse_with_depth_limit(text, max_depth)
        .map_err(|e| format!("not JSON ({:?})", e.kind()))?;
    check_tree(&value)?;
    Ok(value)
}

/// Refuse duplicate keys and floats anywhere in a parsed tree. The tree is
/// already depth-capped, so the recursion is bounded. A PG object has at most
/// nine keys, so small objects are checked pairwise without allocating; a
/// big (hostile) one goes through a set, so it stays O(n log n).
fn check_tree(v: &JsonValue) -> Result<(), String> {
    match v {
        JsonValue::Object(members) => {
            let duplicate = if members.len() <= 16 {
                members
                    .iter()
                    .enumerate()
                    .find(|(i, (k, _))| members[..*i].iter().any(|(j, _)| j == k))
                    .map(|(_, (k, _))| k)
            } else {
                let mut seen = BTreeSet::new();
                members
                    .iter()
                    .map(|(k, _)| k)
                    .find(|k| !seen.insert(k.as_str()))
            };
            if let Some(k) = duplicate {
                return Err(format!("duplicate key {k:?}"));
            }
            members.iter().try_for_each(|(_, child)| check_tree(child))
        }
        JsonValue::Array(items) => items.iter().try_for_each(check_tree),
        JsonValue::Number(JsonNumber::Float(_)) => {
            Err("floats are not allowed (offsets are integers, magnitudes are strings)".into())
        }
        _ => Ok(()),
    }
}

/// An object's members, after checking its exact key set (Python: `_keys`).
/// `what` names the object in the error, and is only called on failure.
pub(crate) fn object<'a>(
    v: &'a JsonValue,
    required: &[&str],
    optional: &[&str],
    what: impl Fn() -> String,
) -> Result<&'a [(String, JsonValue)], String> {
    let JsonValue::Object(members) = v else {
        return Err(format!("{} must be an object", what()));
    };
    let has = |k: &str| members.iter().any(|(m, _)| m == k);
    let known = |k: &str| required.contains(&k) || optional.contains(&k);
    if required.iter().all(|k| has(k)) && members.iter().all(|(k, _)| known(k)) {
        return Ok(members);
    }
    let missing: Vec<&&str> = required.iter().filter(|k| !has(k)).collect();
    let extra: BTreeSet<&str> = members
        .iter()
        .map(|(k, _)| k.as_str())
        .filter(|k| !known(k))
        .collect();
    Err(format!(
        "{}: missing {missing:?}, unexpected {extra:?}",
        what()
    ))
}

/// The value of `key` in an object already checked by [`object`].
pub(crate) fn field<'a>(members: &'a [(String, JsonValue)], key: &str) -> Option<&'a JsonValue> {
    members.iter().find(|(k, _)| k == key).map(|(_, v)| v)
}

fn required<'a>(members: &'a [(String, JsonValue)], key: &str) -> Result<&'a JsonValue, Failure> {
    field(members, key).ok_or_else(|| v8(format!("missing {key}")))
}

/// Python: `_str`: a string of at most `max_str` characters.
fn string(v: &JsonValue, lim: &Limits, what: &str) -> Result<String, Failure> {
    match v {
        JsonValue::String(s) if s.chars().count() <= lim.max_str => Ok(s.clone()),
        JsonValue::String(_) => Err(v8(format!(
            "{what} is longer than {} characters",
            lim.max_str
        ))),
        _ => Err(v8(format!("{what} must be a string"))),
    }
}

fn integer(v: &JsonValue) -> Option<i64> {
    match v {
        JsonValue::Number(JsonNumber::Integer(i)) => Some(*i),
        _ => None,
    }
}

/// Python: `_spans`: a list of at most `max_spans` pairs of integers.
fn spans(v: &JsonValue, lim: &Limits, what: impl Fn() -> String) -> Result<Vec<Span>, Failure> {
    let JsonValue::Array(items) = v else {
        return Err(v8(format!("{} must be a list", what())));
    };
    if items.len() > lim.max_spans {
        return Err(v8(format!(
            "{} has more than {} spans",
            what(),
            lim.max_spans
        )));
    }
    items
        .iter()
        .map(|s| match s {
            JsonValue::Array(pair) if pair.len() == 2 => {
                match (integer(&pair[0]), integer(&pair[1])) {
                    (Some(a), Some(b)) => Ok((a, b)),
                    _ => Err(v8(format!("{}: a span is a list of two integers", what()))),
                }
            }
            _ => Err(v8(format!("{}: a span is a list of two integers", what()))),
        })
        .collect()
}

/// Python: `_value`: one of the three value shapes, exactly.
fn value(v: &JsonValue, lim: &Limits) -> Result<Value, Failure> {
    let t = match v {
        JsonValue::Object(members) => match field(members, "t") {
            Some(JsonValue::String(t))
                if matches!(t.as_str(), "quantity" | "date" | "duration") =>
            {
                t.as_str()
            }
            _ => {
                return Err(v8(
                    "value must be an object with t in quantity/date/duration",
                ))
            }
        },
        _ => {
            return Err(v8(
                "value must be an object with t in quantity/date/duration",
            ))
        }
    };
    match t {
        "date" => {
            let m = object(v, &["t", "y", "m", "d"], &[], || "value".into()).map_err(v8)?;
            let get = |k| field(m, k).and_then(integer);
            match (get("y"), get("m"), get("d")) {
                (Some(y), Some(mo), Some(d)) => Ok(Value::Date { y, m: mo, d }),
                _ => Err(v8("date fields are integers")),
            }
        }
        _ => {
            let mag_key = if t == "quantity" { "mag" } else { "n" };
            let m = object(v, &["t", mag_key, "unit"], &[], || "value".into()).map_err(v8)?;
            let mag = string(required(m, mag_key)?, lim, "magnitude")?;
            if !is_decimal(&mag) {
                return Err(v8("a magnitude is an exact decimal string"));
            }
            let unit = string(required(m, "unit")?, lim, "unit")?;
            Ok(if t == "quantity" {
                Value::Quantity { mag, unit }
            } else {
                Value::Duration { n: mag, unit }
            })
        }
    }
}

const TOP_KEYS: [&str; 5] = ["pg", "doc_sha256", "doc_len", "nodes", "edges"];
const NODE_KEYS: [&str; 7] = [
    "id", "kind", "type", "spans", "polarity", "modality", "origin",
];
const NODE_OPTIONAL: [&str; 2] = ["value", "score"];
const EDGE_KEYS: [&str; 8] = [
    "id",
    "rel",
    "from",
    "to",
    "cue_spans",
    "polarity",
    "modality",
    "origin",
];

/// Parse untrusted PG-JSON (Python: `pg.loads`). Every error is V8.
pub fn read(raw: &[u8], lim: &Limits) -> Result<Graph, Failure> {
    let top = parse_strict(raw, lim.max_bytes, lim.max_depth).map_err(v8)?;
    let t = object(&top, &TOP_KEYS, &[], || "top level".into()).map_err(v8)?;
    if integer(required(t, "pg")?) != Some(1) {
        return Err(v8("unknown PG-JSON version"));
    }
    let doc_sha256 = match required(t, "doc_sha256")? {
        JsonValue::String(s) if is_sha256_hex(s) => s.clone(),
        _ => return Err(v8("doc_sha256 must be 64 lowercase hex digits")),
    };
    let doc_len = match integer(required(t, "doc_len")?) {
        Some(n) if n >= 0 && (n as u64) <= lim.max_doc as u64 => n,
        _ => {
            return Err(v8(format!(
                "doc_len must be an integer in [0, {}]",
                lim.max_doc
            )))
        }
    };
    let (JsonValue::Array(nodes), JsonValue::Array(edges)) =
        (required(t, "nodes")?, required(t, "edges")?)
    else {
        return Err(v8("nodes and edges are lists"));
    };
    if nodes.len() > lim.n_max || edges.len() > lim.e_max {
        return Err(v8(format!(
            "over N_max={} nodes or E_max={} edges",
            lim.n_max, lim.e_max
        )));
    }
    let mut out_nodes = Vec::with_capacity(nodes.len());
    for (i, o) in nodes.iter().enumerate() {
        let m = object(o, &NODE_KEYS, &NODE_OPTIONAL, || format!("node {i}")).map_err(v8)?;
        let score = match field(m, "score") {
            None | Some(JsonValue::Null) => None, // null is read as absent, so V10 refuses it later
            Some(JsonValue::String(s)) if is_score(s) => Some(s.clone()),
            Some(_) => return Err(v8(format!("node {i}: score is a decimal string in [0, 1]"))),
        };
        out_nodes.push(Node {
            id: string(required(m, "id")?, lim, "id")?,
            kind: string(required(m, "kind")?, lim, "kind")?,
            ty: string(required(m, "type")?, lim, "type")?,
            spans: spans(required(m, "spans")?, lim, || format!("node {i} spans"))?,
            polarity: string(required(m, "polarity")?, lim, "polarity")?,
            modality: string(required(m, "modality")?, lim, "modality")?,
            origin: string(required(m, "origin")?, lim, "origin")?,
            value: field(m, "value").map(|v| value(v, lim)).transpose()?,
            score,
        });
    }
    let mut out_edges = Vec::with_capacity(edges.len());
    for (i, o) in edges.iter().enumerate() {
        let m = object(o, &EDGE_KEYS, &[], || format!("edge {i}")).map_err(v8)?;
        out_edges.push(Edge {
            id: string(required(m, "id")?, lim, "id")?,
            rel: string(required(m, "rel")?, lim, "rel")?,
            from: string(required(m, "from")?, lim, "from")?,
            to: string(required(m, "to")?, lim, "to")?,
            cue_spans: spans(required(m, "cue_spans")?, lim, || {
                format!("edge {i} cue_spans")
            })?,
            polarity: string(required(m, "polarity")?, lim, "polarity")?,
            modality: string(required(m, "modality")?, lim, "modality")?,
            origin: string(required(m, "origin")?, lim, "origin")?,
        });
    }
    Ok(Graph {
        doc_sha256,
        doc_len,
        nodes: out_nodes,
        edges: out_edges,
    })
}

// ---------------------------------------------------------------------------
// Writing
// ---------------------------------------------------------------------------

/// Append `s` as a JSON string, escaped exactly as Python's
/// `json.dumps(..., ensure_ascii=True)` escapes it:
///
/// | character                        | written as          |
/// |----------------------------------|---------------------|
/// | `"` and `\`                      | `\"` and `\\`       |
/// | backspace, form feed, `\n\r\t`   | `\b \f \n \r \t`    |
/// | printable ASCII (space to `~`)   | itself (`/` too)    |
/// | anything else below U+10000      | `\u` + 4 lowercase hex digits |
/// | U+10000 and above                | a surrogate pair, `\ud83d\ude00` |
pub fn escape_into(out: &mut String, s: &str) {
    fn push_u(out: &mut String, unit: u16) {
        const HEX: &[u8; 16] = b"0123456789abcdef";
        out.push_str("\\u");
        for shift in [12, 8, 4, 0] {
            out.push(char::from(HEX[usize::from((unit >> shift) & 0xf)]));
        }
    }
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\u{8}' => out.push_str("\\b"),
            '\u{c}' => out.push_str("\\f"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            ' '..='~' => out.push(c),
            _ => {
                let mut units = [0u16; 2];
                for u in c.encode_utf16(&mut units) {
                    push_u(out, *u);
                }
            }
        }
    }
    out.push('"');
}

fn write_spans(out: &mut String, spans: &[Span]) {
    out.push('[');
    for (i, (s, e)) in spans.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        out.push_str(&format!("[{s},{e}]"));
    }
    out.push(']');
}

fn write_value(out: &mut String, v: &Value) {
    match v {
        Value::Quantity { mag, unit } => {
            out.push_str("{\"mag\":");
            escape_into(out, mag);
            out.push_str(",\"t\":\"quantity\",\"unit\":");
            escape_into(out, unit);
            out.push('}');
        }
        Value::Date { y, m, d } => {
            out.push_str(&format!("{{\"d\":{d},\"m\":{m},\"t\":\"date\",\"y\":{y}}}"))
        }
        Value::Duration { n, unit } => {
            out.push_str("{\"n\":");
            escape_into(out, n);
            out.push_str(",\"t\":\"duration\",\"unit\":");
            escape_into(out, unit);
            out.push('}');
        }
    }
}

/// `(key, value)` pairs written in the order given, which callers keep sorted.
fn write_member(out: &mut String, first: &mut bool, key: &str, write: impl FnOnce(&mut String)) {
    if !*first {
        out.push(',');
    }
    *first = false;
    escape_into(out, key);
    out.push(':');
    write(out);
}

fn write_node(out: &mut String, n: &Node) {
    let mut first = true;
    out.push('{');
    write_member(out, &mut first, "id", |o| escape_into(o, &n.id));
    write_member(out, &mut first, "kind", |o| escape_into(o, &n.kind));
    write_member(out, &mut first, "modality", |o| escape_into(o, &n.modality));
    write_member(out, &mut first, "origin", |o| escape_into(o, &n.origin));
    write_member(out, &mut first, "polarity", |o| escape_into(o, &n.polarity));
    if let Some(score) = &n.score {
        write_member(out, &mut first, "score", |o| escape_into(o, score));
    }
    write_member(out, &mut first, "spans", |o| write_spans(o, &n.spans));
    write_member(out, &mut first, "type", |o| escape_into(o, &n.ty));
    if let Some(v) = &n.value {
        write_member(out, &mut first, "value", |o| write_value(o, v));
    }
    out.push('}');
}

fn write_edge(out: &mut String, e: &Edge) {
    let mut first = true;
    out.push('{');
    write_member(out, &mut first, "cue_spans", |o| {
        write_spans(o, &e.cue_spans)
    });
    write_member(out, &mut first, "from", |o| escape_into(o, &e.from));
    write_member(out, &mut first, "id", |o| escape_into(o, &e.id));
    write_member(out, &mut first, "modality", |o| escape_into(o, &e.modality));
    write_member(out, &mut first, "origin", |o| escape_into(o, &e.origin));
    write_member(out, &mut first, "polarity", |o| escape_into(o, &e.polarity));
    write_member(out, &mut first, "rel", |o| escape_into(o, &e.rel));
    write_member(out, &mut first, "to", |o| escape_into(o, &e.to));
    out.push('}');
}

/// The canonical sort key of a node: `(first span, id number)`, span-less
/// nodes as `(-1, -1)`. `None` when the id has no number.
pub fn node_key(n: &Node) -> Option<(i64, i64, IdNumber<'_>)> {
    let (s, e) = n.spans.first().copied().unwrap_or((-1, -1));
    Some((s, e, id_number(&n.id)?))
}

/// Nodes in canonical order, or `None` if an id has no number. The sort is
/// stable, so equal keys keep input order (as Python's `sorted`).
pub fn sorted_nodes(nodes: &[Node]) -> Option<Vec<&Node>> {
    let mut keyed = nodes
        .iter()
        .map(|n| node_key(n).map(|k| (k, n)))
        .collect::<Option<Vec<_>>>()?;
    keyed.sort_by(|a, b| a.0.cmp(&b.0));
    Some(keyed.into_iter().map(|(_, n)| n).collect())
}

/// Edges in canonical (id number) order, or `None` if an id has no number.
pub fn sorted_edges(edges: &[Edge]) -> Option<Vec<&Edge>> {
    let mut keyed = edges
        .iter()
        .map(|e| id_number(&e.id).map(|k| (k, e)))
        .collect::<Option<Vec<_>>>()?;
    keyed.sort_by(|a, b| a.0.cmp(&b.0));
    Some(keyed.into_iter().map(|(_, e)| e).collect())
}

/// The canonical PG-JSON bytes of `g` (Python: `pg.dumps`). Sorting happens
/// here, so callers may build nodes in any order. `None` when some id has no
/// number, so the graph has no canonical form (Python: `dumps` raises).
pub fn write(g: &Graph) -> Option<Vec<u8>> {
    let nodes = sorted_nodes(&g.nodes)?;
    let edges = sorted_edges(&g.edges)?;
    let mut out = String::with_capacity(64 + 200 * (nodes.len() + edges.len()));
    out.push_str(&format!("{{\"doc_len\":{},\"doc_sha256\":", g.doc_len));
    escape_into(&mut out, &g.doc_sha256);
    out.push_str(",\"edges\":[");
    for (i, e) in edges.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        write_edge(&mut out, e);
    }
    out.push_str("],\"nodes\":[");
    for (i, n) in nodes.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        write_node(&mut out, n);
    }
    out.push_str("],\"pg\":1}");
    Some(out.into_bytes())
}
