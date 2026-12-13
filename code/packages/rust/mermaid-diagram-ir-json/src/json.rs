//! A tiny, deterministic JSON value and writer.
//!
//! Why hand-written instead of `serde_json`?  The wire format is a *contract*:
//! the bytes must not change because a dependency changed its map type, its
//! float formatting or its escaping.  Objects here are ordered vectors of
//! `(&'static str, Json)`, so member order is exactly the order the bridge
//! built them in.  There is no hash map anywhere, hence nothing whose
//! iteration order could vary between runs.
//!
//! Escaping goes beyond what JSON requires (see [`write_string`]) so the output
//! can be embedded in HTML and so invisible characters are reviewable.

/// A JSON value.  Numbers are split into integers (exact) and floats.
#[derive(Clone, Debug, PartialEq)]
pub enum Json {
    Bool(bool),
    Int(i64),
    /// Must be finite; the bridge validates before constructing one.
    Float(f64),
    Str(String),
    Arr(Vec<Json>),
    Obj(Vec<(&'static str, Json)>),
}

impl Json {
    pub fn str(s: &str) -> Json {
        Json::Str(s.to_string())
    }

    /// Compact form: no whitespace at all.
    pub fn to_compact(&self) -> String {
        let mut out = String::new();
        self.write(&mut out, None, 0);
        out
    }

    /// Two-space indented form for humans and golden files.
    pub fn to_pretty(&self) -> String {
        let mut out = String::new();
        self.write(&mut out, Some(2), 0);
        out
    }

    fn write(&self, out: &mut String, indent: Option<usize>, level: usize) {
        match self {
            Json::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
            Json::Int(i) => out.push_str(&i.to_string()),
            Json::Float(f) => {
                // Rust's `Display` for f64 is the shortest string that
                // round-trips and never uses an exponent, so it is valid
                // JSON.  A non-finite value would be invalid JSON; the bridge
                // rejects those earlier, `null` is only a defensive backstop.
                if f.is_finite() {
                    out.push_str(&f.to_string());
                } else {
                    out.push_str("null");
                }
            }
            Json::Str(s) => write_string(out, s),
            Json::Arr(items) => {
                if items.is_empty() {
                    out.push_str("[]");
                    return;
                }
                out.push('[');
                for (i, item) in items.iter().enumerate() {
                    if i > 0 {
                        out.push(',');
                    }
                    newline(out, indent, level + 1);
                    item.write(out, indent, level + 1);
                }
                newline(out, indent, level);
                out.push(']');
            }
            Json::Obj(members) => {
                if members.is_empty() {
                    out.push_str("{}");
                    return;
                }
                out.push('{');
                for (i, (key, value)) in members.iter().enumerate() {
                    if i > 0 {
                        out.push(',');
                    }
                    newline(out, indent, level + 1);
                    write_string(out, key);
                    out.push(':');
                    if indent.is_some() {
                        out.push(' ');
                    }
                    value.write(out, indent, level + 1);
                }
                newline(out, indent, level);
                out.push('}');
            }
        }
    }
}

fn newline(out: &mut String, indent: Option<usize>, level: usize) {
    if let Some(width) = indent {
        out.push('\n');
        for _ in 0..width * level {
            out.push(' ');
        }
    }
}

/// Write `s` as a JSON string.
///
/// Mandatory JSON escapes (`"`, `\`, U+0000..U+001F) plus, deliberately:
///
/// * `<`, `>`, `&` -> `<`, `>`, `&`: the text can sit inside an
///   HTML `<script type="application/json">` block without ever forming
///   `</script>` or a comment opener.
/// * U+007F..U+009F, U+2028, U+2029: C1 controls and JS line separators.
/// * Bidirectional controls U+200E/F, U+202A..E, U+2066..9: invisible, and
///   able to make reviewed text look different from what it is.
///
/// Every escape decodes back to the identical string, so none of this changes
/// meaning, only how safely the bytes travel.
fn write_string(out: &mut String, s: &str) {
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20
                || matches!(
                    c,
                    '<' | '>'
                        | '&'
                        | '\u{7f}'..='\u{9f}'
                        | '\u{2028}'
                        | '\u{2029}'
                        | '\u{200e}'
                        | '\u{200f}'
                        | '\u{202a}'..='\u{202e}'
                        | '\u{2066}'..='\u{2069}'
                ) =>
            {
                out.push_str(&format!("\\u{:04x}", c as u32));
            }
            c => out.push(c),
        }
    }
    out.push('"');
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scalars_and_containers() {
        let v = Json::Obj(vec![
            ("a", Json::Int(-3)),
            ("b", Json::Float(1.5)),
            ("c", Json::Bool(true)),
            ("d", Json::Arr(vec![])),
            ("e", Json::Obj(vec![])),
            ("f", Json::Arr(vec![Json::str("x"), Json::Float(2.0)])),
        ]);
        assert_eq!(
            v.to_compact(),
            r#"{"a":-3,"b":1.5,"c":true,"d":[],"e":{},"f":["x",2]}"#
        );
        assert_eq!(
            Json::Obj(vec![("k", Json::Arr(vec![Json::Int(1)]))]).to_pretty(),
            "{\n  \"k\": [\n    1\n  ]\n}"
        );
        assert_eq!(Json::Bool(false).to_compact(), "false");
    }

    #[test]
    fn non_finite_floats_never_produce_invalid_json() {
        assert_eq!(Json::Float(f64::NAN).to_compact(), "null");
        assert_eq!(Json::Float(f64::INFINITY).to_compact(), "null");
    }

    #[test]
    fn strings_are_escaped_beyond_the_json_minimum() {
        let s = Json::str("a\"b\\c\nd\re\tf\u{0}g<h>i&j\u{7f}\u{85}\u{2028}\u{202e}k\u{2066}é😀");
        assert_eq!(
            s.to_compact(),
            "\"a\\\"b\\\\c\\nd\\re\\tf\\u0000g\\u003ch\\u003ei\\u0026j\\u007f\\u0085\\u2028\\u202ek\\u2066é😀\""
        );
    }
}
