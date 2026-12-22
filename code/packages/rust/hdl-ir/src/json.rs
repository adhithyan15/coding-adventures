//! # JSON plumbing for the HIR: writer, strict reader helpers, input limits
//!
//! HIR files are JSON. This crate used to get its JSON from the third-party
//! `serde` and `serde_json` crates through `#[derive]`. Those are gone. This
//! file holds everything that knows about JSON *punctuation*; `codec.rs` holds
//! everything that knows about HIR *types*.
//!
//! ```text
//!   text --(prescan: bytes, depth, containers, commas, "-0")--> text
//!        --(bounded_json::parse)--> JsonValue --(Fields, in codec.rs)--> Hir
//!
//!   Hir --(Emitter, streaming, driven by codec.rs)--> text
//! ```
//!
//! The parser is the in-repo, zero-dependency `coding_adventures_bounded_json`.
//! It gives a value tree in which an object is a list of `(name, value)` pairs
//! in source order, with **duplicate names kept**. That lets us refuse
//! duplicates ourselves (CWE-436: two readers that disagree about which
//! duplicate wins can be shown different documents).
//!
//! ## The bytes `serde_json` used to write
//!
//! The writer reproduces them:
//!
//! * compact form has no spaces at all: `{"a":1,"b":[2,3]}`;
//! * pretty form indents by two spaces, writes `"key": value`, puts every
//!   array element and object member on its own line, and writes an empty
//!   array or object as `[]` / `{}`;
//! * a string escapes `"` `\` and the controls `\b \f \n \r \t`; every other
//!   control below 0x20 becomes `\u00xx` in *lower-case* hex; everything else
//!   (including `/`, DEL and all non-ASCII) is written as itself;
//! * a float is written as the shortest digits that read back as the same
//!   number, laid out as in [`write_f64`].

use coding_adventures_bounded_json::{JsonNumber, JsonValue};

/// Largest document [`crate::Hir::from_json`] looks at, in bytes.
///
/// Pretty-printed HIR is mostly indentation, so this is generous; the two
/// limits below are what bound memory.
pub const MAX_JSON_BYTES: usize = 16 * 1024 * 1024;

/// Most arrays and objects a document may contain.
///
/// Every HIR node is one object and most hold a few more containers, and each
/// non-empty container is a heap allocation in the parsed tree, so this count
/// (not the byte length) is what bounds the number of nodes built.
pub const MAX_JSON_CONTAINERS: usize = 200_000;

/// Most commas (outside strings) a document may contain.
///
/// Containers alone do not bound memory: `[0,0,0,...]` is one container and
/// millions of values, each many times larger in memory than its two bytes of
/// text. Values are at most commas plus containers plus one.
pub const MAX_JSON_COMMAS: usize = 1_000_000;

/// Deepest nesting of arrays and objects a document may have. This is the
/// limit `serde_json` applied by default (its counter starts at 128 and
/// refuses when it reaches zero).
pub const MAX_JSON_DEPTH: usize = 127;

/// What was wrong with a JSON document: a short human-readable message. It is
/// the payload of [`crate::HirError::Json`].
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

    /// The message, without the `JSON error: ` prefix that `HirError` adds.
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
// Pre-scan and parse
// ---------------------------------------------------------------------------

/// Check the limits with one flat pass, then parse.
///
/// The pass is iterative and allocates nothing, so a document over a limit is
/// refused before it can use any stack or build any tree. It skips string
/// contents (brackets and commas inside a string do not count).
///
/// It also refuses a bare `-0`. `serde_json` read `-0` as the float `-0.0`
/// while `bounded_json` reads the integer 0, and this crate's writer never
/// produces it (it writes `-0.0`), so refusing is safer than disagreeing.
pub(crate) fn parse(s: &str) -> Result<JsonValue, JsonError> {
    if s.len() > MAX_JSON_BYTES {
        return Err(JsonError::new(format!(
            "document is longer than {MAX_JSON_BYTES} bytes"
        )));
    }
    let bytes = s.as_bytes();
    let (mut depth, mut containers, mut commas) = (0usize, 0usize, 0usize);
    let (mut in_str, mut escaped) = (false, false);
    for (i, &b) in bytes.iter().enumerate() {
        if in_str {
            if escaped {
                escaped = false;
            } else if b == b'\\' {
                escaped = true;
            } else if b == b'"' {
                in_str = false;
            }
            continue;
        }
        match b {
            b'"' => in_str = true,
            b'[' | b'{' => {
                depth += 1;
                containers += 1;
                if depth > MAX_JSON_DEPTH {
                    return Err(JsonError::new(format!(
                        "recursion limit exceeded: nesting deeper than {MAX_JSON_DEPTH}"
                    )));
                }
                if containers > MAX_JSON_CONTAINERS {
                    return Err(JsonError::new(format!(
                        "more than {MAX_JSON_CONTAINERS} arrays and objects"
                    )));
                }
            }
            b']' | b'}' => depth = depth.saturating_sub(1),
            b',' => {
                commas += 1;
                if commas > MAX_JSON_COMMAS {
                    return Err(JsonError::new(format!(
                        "more than {MAX_JSON_COMMAS} commas (too many values)"
                    )));
                }
            }
            // A `-` right after `e`/`E` is an exponent sign (`1e-0` is the
            // float 1.0), and `-0.5`, `-0e1` are floats: only a *bare* `-0`
            // is refused.
            b'-' if bytes.get(i + 1) == Some(&b'0')
                && !matches!(i.checked_sub(1).map(|k| bytes[k]), Some(b'e' | b'E'))
                && !matches!(bytes.get(i + 2), Some(b'0'..=b'9' | b'.' | b'e' | b'E')) =>
            {
                return Err(JsonError::new("the number -0 is not accepted"));
            }
            _ => {}
        }
    }
    coding_adventures_bounded_json::parse_with_depth_limit(s, MAX_JSON_DEPTH)
        .map_err(|e| JsonError::new(e.to_string()))
}

// ---------------------------------------------------------------------------
// Writer
// ---------------------------------------------------------------------------

/// A streaming JSON writer: HIR is written straight into the output string
/// with no intermediate tree.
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
/// member's value.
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

    fn newline(&mut self) {
        self.out.push('\n');
        for _ in 0..self.open.len() {
            self.out.push_str("  ");
        }
    }

    /// Write the comma (if needed) and line break before a new element.
    fn separate(&mut self) {
        if let Some(seen) = self.open.last_mut() {
            if *seen {
                self.out.push(',');
            }
            *seen = true;
        }
        if self.pretty {
            self.newline();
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
            self.newline();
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

    pub(crate) fn int(&mut self, n: i64) {
        self.out.push_str(&n.to_string());
    }

    pub(crate) fn boolean(&mut self, b: bool) {
        self.out.push_str(if b { "true" } else { "false" });
    }

    pub(crate) fn float(&mut self, x: f64) {
        write_f64(x, &mut self.out);
    }
}

/// Write a float exactly as `serde_json` did (its formatter is the `zmij`
/// crate).
///
/// First take the shortest digits that round-trip (`d₁d₂…dₙ`) and the decimal
/// exponent `e` (the value is `d₁.d₂…dₙ × 10^e`), then lay them out:
///
/// | case            | example digits, `e` | text      |
/// |-----------------|---------------------|-----------|
/// | zero            |                     | `0.0`, `-0.0` |
/// | `n-1 <= e <= 15`| `12`, 3             | `1200.0`  |
/// | `0 <= e < n-1`  | `1234`, 1           | `12.34`   |
/// | `-5 <= e < 0`   | `1234`, -3          | `0.001234`|
/// | otherwise       | `1234`, 30          | `1.234e+30` |
///
/// The exponent has a sign and no padding. NaN and the infinities have no JSON
/// spelling; `serde_json` wrote `null` for them, and so do we (the reader
/// then refuses that `null`, as it always has).
pub(crate) fn write_f64(x: f64, out: &mut String) {
    if !x.is_finite() {
        out.push_str("null");
        return;
    }
    if x.is_sign_negative() {
        out.push('-');
    }
    if x == 0.0 {
        out.push_str("0.0");
        return;
    }
    let scientific = shortest_scientific(x.abs());
    let (mantissa, exponent) = scientific.split_once('e').unwrap_or((&scientific, "0"));
    let e: i32 = exponent.parse().unwrap_or(0);
    let digits: String = mantissa.chars().filter(|c| *c != '.').collect();
    let n = digits.len() as i32;
    if !(-5..=15).contains(&e) {
        out.push_str(mantissa);
        out.push('e');
        if e >= 0 {
            out.push('+');
        }
        out.push_str(&e.to_string());
    } else if e < 0 {
        out.push_str("0.");
        for _ in 0..(-e - 1) {
            out.push('0');
        }
        out.push_str(&digits);
    } else if e >= n - 1 {
        out.push_str(&digits);
        for _ in 0..(e - (n - 1)) {
            out.push('0');
        }
        out.push_str(".0");
    } else {
        let (whole, fraction) = digits.split_at(e as usize + 1);
        out.push_str(whole);
        out.push('.');
        out.push_str(fraction);
    }
}

/// The shortest digits that read back as `x`, as `d[.ddd]e<exp>`.
///
/// `{:e}` gives the shortest length, but when `x` lies *exactly* halfway
/// between two candidates of that length it picks the upper one, while
/// `serde_json` picked the even one. 2⁻²⁵ is such a case:
///
/// ```text
///   exact value   2.98023223876953125e-8
///   {:e}          2.9802322387695313e-8
///   serde_json    2.9802322387695312e-8
/// ```
///
/// Formatting again with a fixed precision rounds the exact value half to
/// even. That result is used whenever it still reads back as `x`.
fn shortest_scientific(x: f64) -> String {
    let shortest = format!("{x:e}");
    let digits = shortest
        .chars()
        .take_while(|c| *c != 'e')
        .filter(|c| *c != '.')
        .count();
    let rounded = format!("{x:.*e}", digits.saturating_sub(1));
    if rounded.parse() == Ok(x) {
        rounded
    } else {
        shortest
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
/// This is the reader `#[derive(Deserialize)]` used to be:
///
/// * a known field that appears twice is an error (`duplicate field`);
/// * unknown fields are ignored (no HIR type ever denied them);
/// * the value of each known field is handed back by position, so the caller
///   decides what a missing one means (default or error).
pub(crate) struct Fields<'a, const N: usize> {
    slots: [Option<&'a JsonValue>; N],
    names: [&'static str; N],
}

impl<'a, const N: usize> Fields<'a, N> {
    /// Read `v` as an object and file its members under `names`.
    pub(crate) fn of(
        v: &'a JsonValue,
        names: [&'static str; N],
        what: &str,
    ) -> Result<Self, JsonError> {
        let JsonValue::Object(members) = v else {
            return Err(wrong_type(v, what));
        };
        let mut slots: [Option<&'a JsonValue>; N] = [None; N];
        for (k, val) in members {
            if let Some(i) = names.iter().position(|name| *name == k.as_str()) {
                if slots[i].is_some() {
                    return Err(JsonError::new(format!("duplicate field `{}`", names[i])));
                }
                slots[i] = Some(val);
            }
        }
        Ok(Self { slots, names })
    }

    /// Field `i`, or a `missing field` error.
    pub(crate) fn require(&self, i: usize) -> Result<&'a JsonValue, JsonError> {
        self.slots[i].ok_or_else(|| JsonError::new(format!("missing field `{}`", self.names[i])))
    }

    /// An `Option<T>` field: absent and `null` both mean `None`.
    pub(crate) fn optional<T>(
        &self,
        i: usize,
        read: impl FnOnce(&'a JsonValue) -> Result<T, JsonError>,
    ) -> Result<Option<T>, JsonError> {
        match self.slots[i] {
            None | Some(JsonValue::Null) => Ok(None),
            Some(v) => read(v).map(Some),
        }
    }

    /// A field with a default: only *absence* gives the default (`null` is
    /// handed to `read`, which refuses it).
    pub(crate) fn defaulted<T>(
        &self,
        i: usize,
        default: impl FnOnce() -> T,
        read: impl FnOnce(&'a JsonValue) -> Result<T, JsonError>,
    ) -> Result<T, JsonError> {
        match self.slots[i] {
            None => Ok(default()),
            Some(v) => read(v),
        }
    }
}

/// The `kind` discriminator of a tagged node (`Expr`, `Stmt`, `Ty`).
pub(crate) fn kind_tag<'a>(v: &'a JsonValue, what: &str) -> Result<&'a str, JsonError> {
    let fields = Fields::of(v, ["kind"], what)?;
    as_str(fields.require(0)?)
}

/// An `unknown variant` error that quotes only a short, escaped prefix.
pub(crate) fn unknown_variant(found: &str, what: &str) -> JsonError {
    let short: String = found.chars().take(32).collect();
    JsonError::new(format!("unknown variant {short:?}, expected {what}"))
}

/// An `invalid type` error; it names the kind of value, never its contents.
pub(crate) fn wrong_type(v: &JsonValue, expected: &str) -> JsonError {
    let found = match v {
        JsonValue::Null => "null",
        JsonValue::Bool(_) => "boolean",
        JsonValue::Number(JsonNumber::Float(_)) => "floating point number",
        JsonValue::Number(_) => "integer",
        JsonValue::String(_) => "string",
        JsonValue::Array(_) => "array",
        JsonValue::Object(_) => "object",
    };
    JsonError::new(format!("invalid type: {found}, expected {expected}"))
}

pub(crate) fn as_str(v: &JsonValue) -> Result<&str, JsonError> {
    v.as_str().ok_or_else(|| wrong_type(v, "a string"))
}

pub(crate) fn as_string(v: &JsonValue) -> Result<String, JsonError> {
    as_str(v).map(str::to_owned)
}

pub(crate) fn as_bool(v: &JsonValue) -> Result<bool, JsonError> {
    v.as_bool().ok_or_else(|| wrong_type(v, "a boolean"))
}

/// An integer spelling in `0..=u32::MAX` (never a float such as `4.0`).
pub(crate) fn as_u32(v: &JsonValue) -> Result<u32, JsonError> {
    v.as_u64()
        .and_then(|n| u32::try_from(n).ok())
        .ok_or_else(|| wrong_type(v, "u32"))
}

/// An array, read element by element.
///
/// The `Vec` is **not** sized from `items.len()`. That is a count the document
/// claims, and a `T` can be hundreds of bytes: a million zeros where
/// statements belong would reserve hundreds of megabytes before the first one
/// was refused, and nested lists would each do it. So it grows only as
/// elements are actually read, and is trimmed once all of them have been.
pub(crate) fn as_vec<T>(
    v: &JsonValue,
    mut read: impl FnMut(&JsonValue) -> Result<T, JsonError>,
) -> Result<Vec<T>, JsonError> {
    let JsonValue::Array(items) = v else {
        return Err(wrong_type(v, "a sequence"));
    };
    let mut out = Vec::new();
    for item in items {
        out.push(read(item)?);
    }
    out.shrink_to_fit();
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn float(x: f64) -> String {
        let mut s = String::new();
        write_f64(x, &mut s);
        s
    }

    /// The expected strings were printed by `serde_json` 1.0.154.
    #[test]
    fn floats_are_laid_out_as_serde_json_did() {
        for (x, text) in FLOAT_VECTORS {
            assert_eq!(float(f64::from_bits(*x)), *text, "bits {x:#x}");
        }
    }

    #[test]
    fn non_finite_floats_become_null() {
        for x in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
            assert_eq!(float(x), "null");
        }
    }

    include!("float_vectors.rs");
}
