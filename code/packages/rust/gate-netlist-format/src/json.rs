//! # JSON for the HNL document: a hand-written reader and writer
//!
//! The HNL file format is JSON, and this crate used to get its JSON from the
//! third-party `serde` and `serde_json` crates through `#[derive]`. Those are
//! gone. What replaces them is deliberately small, and it is all in this file,
//! so a reviewer can read the whole story of how bytes become a [`Netlist`]
//! and back.
//!
//! ```text
//!   text --(pre-scan: depth, container count, "-0")--> text --(bounded_json::parse)--> JsonValue
//!        --(Fields: strict object reader, in netlist.rs)--> Netlist
//!
//!   Netlist --(Emitter, streaming, in netlist.rs)--> text
//! ```
//!
//! The parser is the in-repo, zero-dependency `coding_adventures_bounded_json`.
//! It gives us a value tree (`JsonValue`) in which an object is a list of
//! `(name, value)` pairs in source order and **duplicate names are kept**. That
//! last detail is what lets us refuse duplicates ourselves (CWE-436: two
//! readers that disagree about which duplicate wins can be shown different
//! documents).
//!
//! ## What "the format does not change" means
//!
//! Receipts and proofs bind to a hash of the text `to_json` produces, so the
//! writer below reproduces, byte for byte, what `serde_json` wrote for every
//! document the reader accepts, and for every hand-built netlist without float
//! parameters (a float parameter is refused on write; see `Emitter::value`):
//!
//! * compact form has no spaces at all: `{"a":1,"b":[2,3]}`;
//! * pretty form indents by two spaces, writes `"key": value`, puts every
//!   array element and object member on its own line, and writes an empty
//!   array or object as `[]` / `{}`;
//! * a string escapes `"` `\` and the controls `\b \f \n \r \t`; every other
//!   control below 0x20 becomes `\u00xx` in *lower-case* hex; everything else
//!   (including `/`, DEL and all non-ASCII) is written as itself;
//! * objects inside a [`JsonValue`] parameter are written with their keys
//!   sorted, because `serde_json::Value` kept its maps sorted.

pub use coding_adventures_bounded_json::{JsonNumber, JsonValue};

/// The parse/shape error of the JSON layer: a human-readable message that
/// never contains more of the document than the (sanitised) names the caller
/// chose to quote. It is the payload of [`crate::NetlistError::Json`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JsonError {
    message: String,
}

impl JsonError {
    pub(crate) fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
        }
    }

    /// The message, without the `JSON: ` prefix that `NetlistError` adds.
    pub fn message(&self) -> &str {
        &self.message
    }
}

impl std::fmt::Display for JsonError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for JsonError {}

// ---------------------------------------------------------------------------
// Pre-scan
// ---------------------------------------------------------------------------

/// What the iterative pre-scan found wrong with a document.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum ScanVerdict {
    /// Nothing wrong (the text may still be invalid JSON; the parser says so).
    Fine,
    /// Arrays/objects nest deeper than the limit.
    TooDeep,
    /// More arrays and objects than the container limit. Each non-empty
    /// container costs one heap allocation in the value tree, so the count,
    /// not the byte length, is what bounds the tree's memory.
    TooManyContainers,
    /// A bare `-0` number. `serde_json` read `-0` as the float `-0.0`, which
    /// the format refuses as an integer, while `bounded_json` reads it as the
    /// integer 0. Refusing it here keeps the two readers' answers identical.
    NegativeZero,
}

/// Scan `s` once, skipping string contents (so brackets and dashes inside
/// strings do not count), and stop at the first problem.
///
/// This is iterative on purpose: it runs *before* the recursive parser, so
/// hostile nesting is refused without ever consuming stack, and a document
/// made of millions of tiny containers is refused without building a tree.
pub(crate) fn prescan(s: &str, depth_limit: usize, container_limit: usize) -> ScanVerdict {
    let bytes = s.as_bytes();
    let (mut depth, mut in_str, mut esc) = (0usize, false, false);
    let mut negative_zero = false;
    let mut containers = 0usize;
    let mut i = 0;
    while i < bytes.len() {
        let b = bytes[i];
        i += 1;
        if in_str {
            if esc {
                esc = false;
            } else if b == b'\\' {
                esc = true;
            } else if b == b'"' {
                in_str = false;
            }
            continue;
        }
        match b {
            b'"' => in_str = true,
            b'[' | b'{' => {
                depth += 1;
                if depth > depth_limit {
                    return ScanVerdict::TooDeep;
                }
                containers += 1;
                if containers > container_limit {
                    return ScanVerdict::TooManyContainers;
                }
            }
            b']' | b'}' => depth = depth.saturating_sub(1),
            // `-0` followed by anything that continues a number is a float
            // (`-0.5`, `-0e1`) or invalid JSON (`-01`); only a *bare* `-0`
            // is the case this scan exists for. A `-` right after `e`/`E`
            // is an exponent sign (`1e-0` is the float 1.0), not a number
            // start. (Outside strings, `e` or `E` can only be a number's
            // exponent marker or part of a literal such as `true`, and
            // neither can be followed by a valid number start.)
            b'-' if bytes.get(i) == Some(&b'0')
                && !matches!(i.checked_sub(2).map(|k| bytes[k]), Some(b'e' | b'E'))
                && !matches!(bytes.get(i + 1), Some(b'0'..=b'9' | b'.' | b'e' | b'E')) =>
            {
                // Remember it, but keep scanning: nesting too deep is the
                // more fundamental refusal and must win wherever it occurs.
                negative_zero = true;
            }
            _ => {}
        }
    }
    if negative_zero {
        ScanVerdict::NegativeZero
    } else {
        ScanVerdict::Fine
    }
}

/// Parse `s` into a value tree, nesting limited to `depth_limit`.
pub(crate) fn parse(s: &str, depth_limit: usize) -> Result<JsonValue, JsonError> {
    coding_adventures_bounded_json::parse_with_depth_limit(s, depth_limit)
        .map_err(|e| JsonError::new(e.to_string()))
}

// ---------------------------------------------------------------------------
// Writer
// ---------------------------------------------------------------------------

/// Deepest value nesting [`Emitter::value`] will follow. The reader never
/// produces anything near this (the format is 12 levels at most); the limit
/// exists because a caller can build a `JsonValue` parameter by hand, and
/// writing one is recursive.
pub(crate) const MAX_WRITE_DEPTH: usize = 128;

/// A streaming JSON writer. The netlist is written straight into the output
/// string with no intermediate tree, so `to_json` costs one `String`, not a
/// second copy of the document.
///
/// The caller drives the structure; the emitter does the punctuation:
///
/// ```text
///   e.begin_object();            {
///   e.key("a"); e.int(1);          "a": 1          (pretty; `"a":1` compact)
///   e.key("b"); e.begin_array();   "b": [
///   e.item(); e.int(2);              2
///   e.end_array();                 ]
///   e.end_object();              }
/// ```
///
/// `item` is called before every array element; `key` before every object
/// member's value. Both write the comma (if this is not the first) and, in
/// pretty mode, the newline and indentation.
pub(crate) struct Emitter {
    out: String,
    pretty: bool,
    /// One entry per open container: has it received a first element yet?
    open: Vec<bool>,
}

impl Emitter {
    pub(crate) fn new(pretty: bool) -> Self {
        Self {
            out: String::new(),
            pretty,
            open: Vec::new(),
        }
    }

    pub(crate) fn finish(self) -> String {
        self.out
    }

    fn separate(&mut self) {
        let depth = self.open.len();
        if let Some(seen) = self.open.last_mut() {
            if *seen {
                self.out.push(',');
            }
            *seen = true;
        }
        if self.pretty {
            self.out.push('\n');
            for _ in 0..depth {
                self.out.push_str("  ");
            }
        }
    }

    pub(crate) fn begin_object(&mut self) {
        self.out.push('{');
        self.open.push(false);
    }

    pub(crate) fn begin_array(&mut self) {
        self.out.push('[');
        self.open.push(false);
    }

    fn end(&mut self, close: char) {
        let had_items = self.open.pop().unwrap_or(false);
        if had_items && self.pretty {
            self.out.push('\n');
            for _ in 0..self.open.len() {
                self.out.push_str("  ");
            }
        }
        self.out.push(close);
    }

    pub(crate) fn end_object(&mut self) {
        self.end('}');
    }

    pub(crate) fn end_array(&mut self) {
        self.end(']');
    }

    /// Start an array element.
    pub(crate) fn item(&mut self) {
        self.separate();
    }

    /// Start an object member: its name and the colon; the value follows.
    pub(crate) fn key(&mut self, k: &str) {
        self.separate();
        write_string(k, &mut self.out);
        self.out.push(':');
        if self.pretty {
            self.out.push(' ');
        }
    }

    pub(crate) fn string(&mut self, s: &str) {
        write_string(s, &mut self.out);
    }

    pub(crate) fn uint(&mut self, n: u64) {
        self.out.push_str(&n.to_string());
    }

    /// Write an arbitrary value. Objects come out with their keys sorted (as
    /// `serde_json::Value` kept them); arrays keep their order.
    pub(crate) fn value(&mut self, v: &JsonValue) -> Result<(), JsonError> {
        self.value_at(v, 0)
    }

    fn value_at(&mut self, v: &JsonValue, depth: usize) -> Result<(), JsonError> {
        if depth > MAX_WRITE_DEPTH {
            return Err(JsonError::new(format!(
                "value nested deeper than {MAX_WRITE_DEPTH} levels"
            )));
        }
        match v {
            JsonValue::Null => self.out.push_str("null"),
            JsonValue::Bool(b) => self.out.push_str(if *b { "true" } else { "false" }),
            JsonValue::Number(JsonNumber::Integer(n)) => self.out.push_str(&n.to_string()),
            JsonValue::Number(JsonNumber::UInteger(n)) => self.out.push_str(&n.to_string()),
            // A float has no byte-identical spelling: `serde_json` wrote
            // `1e+22` where Rust's `f64::to_string` writes
            // `10000000000000000000000`. Parameters are integers or strings
            // (the reader and `validate` refuse floats), so refusing here
            // costs no loadable document anything.
            JsonValue::Number(JsonNumber::Float(_)) => {
                return Err(JsonError::new(
                    "a floating point parameter cannot be written (parameters are integers or strings)",
                ));
            }
            JsonValue::String(s) => self.string(s),
            JsonValue::Array(items) => {
                self.begin_array();
                for item in items {
                    self.item();
                    self.value_at(item, depth + 1)?;
                }
                self.end_array();
            }
            JsonValue::Object(members) => {
                let mut sorted: Vec<&(String, JsonValue)> = members.iter().collect();
                sorted.sort_by(|a, b| a.0.cmp(&b.0));
                // A hand-built object may repeat a name; the reader refuses
                // duplicates, so writing one would produce a document this
                // crate cannot read back (and one two readers could disagree
                // about, CWE-436).
                if sorted.windows(2).any(|w| w[0].0 == w[1].0) {
                    return Err(JsonError::new(
                        "an object with a duplicate key cannot be written",
                    ));
                }
                self.begin_object();
                for (k, member) in sorted {
                    self.key(k);
                    self.value_at(member, depth + 1)?;
                }
                self.end_object();
            }
        }
        Ok(())
    }
}

/// Write `s` as a JSON string literal (see the module docs for the escapes).
fn write_string(s: &str, out: &mut String) {
    const HEX: &[u8; 16] = b"0123456789abcdef";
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
            '\u{0}'..='\u{1f}' => {
                let n = c as usize;
                out.push_str("\\u00");
                out.push(char::from(HEX[n >> 4]));
                out.push(char::from(HEX[n & 0xf]));
            }
            _ => out.push(c),
        }
    }
    out.push('"');
}

// ---------------------------------------------------------------------------
// Reader helpers
// ---------------------------------------------------------------------------

/// The members of one JSON object, matched against the fields a type knows.
///
/// This is the strict reader the derive used to be:
///
/// * a known field that appears twice is an error (`duplicate field`);
/// * unknown fields are ignored (forward compatibility), however often they
///   appear;
/// * the value of each known field is handed back by position, so the caller
///   decides what a missing one means (default or error).
pub(crate) struct Fields<'a, const N: usize> {
    slots: [Option<&'a JsonValue>; N],
}

impl<'a, const N: usize> Fields<'a, N> {
    /// Read `v` as an object and file its members under `known`.
    pub(crate) fn of(v: &'a JsonValue, known: [&str; N], what: &str) -> Result<Self, JsonError> {
        let JsonValue::Object(members) = v else {
            return Err(JsonError::new(format!(
                "invalid type: {}, expected {what} (a JSON object)",
                kind_of(v)
            )));
        };
        let mut slots: [Option<&'a JsonValue>; N] = [None; N];
        for (k, val) in members {
            if let Some(i) = known.iter().position(|name| *name == k.as_str()) {
                if slots[i].is_some() {
                    return Err(JsonError::new(format!("duplicate field `{}`", known[i])));
                }
                slots[i] = Some(val);
            }
        }
        Ok(Self { slots })
    }

    /// The value of field number `i`, if the object had it.
    pub(crate) fn get(&self, i: usize) -> Option<&'a JsonValue> {
        self.slots[i]
    }

    /// Field `i`, or a `missing field` error naming `name`.
    pub(crate) fn require(&self, i: usize, name: &str) -> Result<&'a JsonValue, JsonError> {
        self.slots[i].ok_or_else(|| JsonError::new(format!("missing field `{name}`")))
    }
}

/// A short, fixed description of what kind of value `v` is, for messages.
pub(crate) fn kind_of(v: &JsonValue) -> &'static str {
    match v {
        JsonValue::Null => "null",
        JsonValue::Bool(_) => "boolean",
        JsonValue::Number(JsonNumber::Float(_)) => "floating point number",
        JsonValue::Number(_) => "integer",
        JsonValue::String(_) => "string",
        JsonValue::Array(_) => "array",
        JsonValue::Object(_) => "object",
    }
}

/// `v` as a string, or an `invalid type` error.
pub(crate) fn as_string(v: &JsonValue) -> Result<String, JsonError> {
    match v {
        JsonValue::String(s) => Ok(s.clone()),
        other => Err(JsonError::new(format!(
            "invalid type: {}, expected a string",
            kind_of(other)
        ))),
    }
}

/// `v` as a `u32`: an integer spelling in `0..=u32::MAX`.
pub(crate) fn as_u32(v: &JsonValue) -> Result<u32, JsonError> {
    match v {
        JsonValue::Number(JsonNumber::Integer(n)) => u32::try_from(*n)
            .map_err(|_| JsonError::new(format!("invalid value: integer `{n}`, expected u32"))),
        JsonValue::Number(JsonNumber::UInteger(n)) => Err(JsonError::new(format!(
            "invalid value: integer `{n}`, expected u32"
        ))),
        other => Err(JsonError::new(format!(
            "invalid type: {}, expected u32",
            kind_of(other)
        ))),
    }
}

/// `v` as an array, or an `invalid type` error.
pub(crate) fn as_array(v: &JsonValue) -> Result<&[JsonValue], JsonError> {
    match v {
        JsonValue::Array(items) => Ok(items),
        other => Err(JsonError::new(format!(
            "invalid type: {}, expected a sequence",
            kind_of(other)
        ))),
    }
}

/// `v` as an object's member list, or an `invalid type` error.
pub(crate) fn as_members(v: &JsonValue) -> Result<&[(String, JsonValue)], JsonError> {
    match v {
        JsonValue::Object(members) => Ok(members),
        other => Err(JsonError::new(format!(
            "invalid type: {}, expected a map",
            kind_of(other)
        ))),
    }
}
