//! Bounded iterative RFC 8259 JSON parser and canonical serializer (`AUD10`).
//!
//! - **Zero recursion (`CWE-674`)**: Uses explicit heap state stacks capped at
//!   [`MAX_JSON_DEPTH`] (`32`) in both parsing and serialization.
//! - **Zero regex (`CWE-1333`)**: Pure byte-slice scanning.
//! - **Strict validation (`CWE-20` / `CWE-400`)**: Rejects duplicate object keys,
//!   trailing garbage, non-finite numbers (`NaN`/`Inf`), malformed numbers
//!   (`01`, `+1`, `.5`, `1.`), lone UTF-16 surrogates, unescaped control bytes,
//!   and oversized inputs/strings/arrays/objects/tokens under [`WorkBudget`].

use std::collections::BTreeMap;

use crate::budget::WorkBudget;
use crate::error::{
    BundleError, MAX_JSON_ARRAY_LEN, MAX_JSON_DEPTH, MAX_JSON_OBJECT_KEYS, MAX_JSON_STRING_BYTES,
    MAX_JSON_TOKENS, MAX_MANIFEST_BYTES,
};

/// Canonical JSON number preserving exact integer vs finite floating-point form.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum JsonNumber {
    /// Signed 64-bit integer (`i64::MIN..=i64::MAX`).
    Int(i64),
    /// Unsigned 64-bit integer strictly greater than `i64::MAX`.
    UInt(u64),
    /// Finite floating-point number (never `NaN`, `±Inf`, or `-0.0`).
    Float(f64),
}

/// Owned RFC 8259 JSON value with canonically sorted object keys (`BTreeMap`).
#[derive(Debug, Clone, PartialEq)]
pub enum JsonValue {
    /// JSON `null`.
    Null,
    /// JSON boolean (`true` / `false`).
    Bool(bool),
    /// JSON number.
    Number(JsonNumber),
    /// Decoded UTF-8 JSON string.
    String(String),
    /// Ordered JSON array.
    Array(Vec<JsonValue>),
    /// JSON object with unique keys sorted lexicographically.
    Object(BTreeMap<String, JsonValue>),
}

impl JsonValue {
    /// Return the value as a string slice if it is `JsonValue::String`.
    #[must_use]
    pub fn as_str(&self) -> Option<&str> {
        match self {
            Self::String(s) => Some(s.as_str()),
            _ => None,
        }
    }

    /// Return the value as `u64` if it is a non-negative integer in `0..=u64::MAX`.
    #[must_use]
    pub fn as_u64(&self) -> Option<u64> {
        match self {
            Self::Number(JsonNumber::Int(n)) if *n >= 0 => Some(*n as u64),
            Self::Number(JsonNumber::UInt(n)) => Some(*n),
            _ => None,
        }
    }

    /// Return the value as `bool` if it is `JsonValue::Bool`.
    #[must_use]
    pub fn as_bool(&self) -> Option<bool> {
        match self {
            Self::Bool(b) => Some(*b),
            _ => None,
        }
    }

    /// Return the value as an object map if it is `JsonValue::Object`.
    #[must_use]
    pub fn as_object(&self) -> Option<&BTreeMap<String, JsonValue>> {
        match self {
            Self::Object(map) => Some(map),
            _ => None,
        }
    }

    /// Return the value as an array slice if it is `JsonValue::Array`.
    #[must_use]
    pub fn as_array(&self) -> Option<&[JsonValue]> {
        match self {
            Self::Array(arr) => Some(arr.as_slice()),
            _ => None,
        }
    }
}

enum ParseFrame {
    Array(Vec<JsonValue>),
    Object {
        map: BTreeMap<String, JsonValue>,
        pending_key: Option<String>,
    },
}

struct JsonScanner<'a> {
    bytes: &'a [u8],
    pos: usize,
    tokens: usize,
}

impl<'a> JsonScanner<'a> {
    fn new(bytes: &'a [u8]) -> Self {
        Self {
            bytes,
            pos: 0,
            tokens: 0,
        }
    }

    fn skip_ws(&mut self) {
        while self.pos < self.bytes.len() {
            match self.bytes[self.pos] {
                b' ' | b'\t' | b'\n' | b'\r' => self.pos += 1,
                _ => break,
            }
        }
    }

    fn count_token(&mut self, budget: &mut WorkBudget) -> Result<(), BundleError> {
        self.tokens += 1;
        if self.tokens > MAX_JSON_TOKENS {
            return Err(BundleError::LimitExceeded {
                limit: "MAX_JSON_TOKENS",
                actual: self.tokens as u64,
                max: MAX_JSON_TOKENS as u64,
            });
        }
        budget.charge(1)
    }

    fn parse_hex4(&mut self) -> Result<u16, BundleError> {
        if self.pos + 4 > self.bytes.len() {
            return Err(BundleError::MalformedJson {
                offset: self.pos,
                reason: "truncated \\uXXXX escape",
            });
        }
        let mut val = 0u16;
        for i in 0..4 {
            let b = self.bytes[self.pos + i];
            let digit = match b {
                b'0'..=b'9' => b - b'0',
                b'a'..=b'f' => b - b'a' + 10,
                b'A'..=b'F' => b - b'A' + 10,
                _ => {
                    return Err(BundleError::MalformedJson {
                        offset: self.pos + i,
                        reason: "invalid hex digit in \\uXXXX escape",
                    });
                }
            };
            val = (val << 4) | u16::from(digit);
        }
        self.pos += 4;
        Ok(val)
    }

    fn parse_string(&mut self, budget: &mut WorkBudget) -> Result<String, BundleError> {
        if self.pos >= self.bytes.len() || self.bytes[self.pos] != b'"' {
            return Err(BundleError::MalformedJson {
                offset: self.pos,
                reason: "expected '\"'",
            });
        }
        self.pos += 1;
        let mut out = String::new();
        while self.pos < self.bytes.len() {
            let b = self.bytes[self.pos];
            if b == b'"' {
                self.pos += 1;
                return Ok(out);
            }
            if b < 0x20 {
                return Err(BundleError::MalformedJson {
                    offset: self.pos,
                    reason: "unescaped control byte in JSON string",
                });
            }
            if b == b'\\' {
                self.pos += 1;
                if self.pos >= self.bytes.len() {
                    return Err(BundleError::MalformedJson {
                        offset: self.pos,
                        reason: "unterminated escape in JSON string",
                    });
                }
                let esc = self.bytes[self.pos];
                self.pos += 1;
                match esc {
                    b'"' => push_str_bounded(&mut out, "\"", self.pos, budget)?,
                    b'\\' => push_str_bounded(&mut out, "\\", self.pos, budget)?,
                    b'/' => push_str_bounded(&mut out, "/", self.pos, budget)?,
                    b'b' => push_char_bounded(&mut out, '\u{0008}', self.pos, budget)?,
                    b'f' => push_char_bounded(&mut out, '\u{000C}', self.pos, budget)?,
                    b'n' => push_char_bounded(&mut out, '\n', self.pos, budget)?,
                    b'r' => push_char_bounded(&mut out, '\r', self.pos, budget)?,
                    b't' => push_char_bounded(&mut out, '\t', self.pos, budget)?,
                    b'u' => {
                        let code1 = self.parse_hex4()?;
                        if (0xD800..=0xDBFF).contains(&code1) {
                            if self.pos + 2 > self.bytes.len()
                                || self.bytes[self.pos] != b'\\'
                                || self.bytes[self.pos + 1] != b'u'
                            {
                                return Err(BundleError::MalformedJson {
                                    offset: self.pos,
                                    reason: "lone high UTF-16 surrogate in JSON string",
                                });
                            }
                            self.pos += 2;
                            let code2 = self.parse_hex4()?;
                            if !(0xDC00..=0xDFFF).contains(&code2) {
                                return Err(BundleError::MalformedJson {
                                    offset: self.pos,
                                    reason: "invalid low UTF-16 surrogate in JSON string",
                                });
                            }
                            let cp = 0x10000
                                + ((u32::from(code1 - 0xD800) << 10) | u32::from(code2 - 0xDC00));
                            let ch = char::from_u32(cp).ok_or(BundleError::MalformedJson {
                                offset: self.pos,
                                reason: "invalid Unicode scalar from surrogate pair",
                            })?;
                            push_char_bounded(&mut out, ch, self.pos, budget)?;
                        } else if (0xDC00..=0xDFFF).contains(&code1) {
                            return Err(BundleError::MalformedJson {
                                offset: self.pos,
                                reason: "lone low UTF-16 surrogate in JSON string",
                            });
                        } else {
                            let ch = char::from_u32(u32::from(code1)).ok_or(
                                BundleError::MalformedJson {
                                    offset: self.pos,
                                    reason: "invalid Unicode scalar in \\uXXXX escape",
                                },
                            )?;
                            push_char_bounded(&mut out, ch, self.pos, budget)?;
                        }
                    }
                    _ => {
                        return Err(BundleError::MalformedJson {
                            offset: self.pos - 1,
                            reason: "invalid escape sequence in JSON string",
                        });
                    }
                }
                continue;
            }

            // Fast path for contiguous ASCII literal run.
            let start = self.pos;
            if b < 0x80 {
                while self.pos < self.bytes.len() {
                    let cur = self.bytes[self.pos];
                    if (0x20..0x80).contains(&cur) && cur != b'"' && cur != b'\\' {
                        self.pos += 1;
                    } else {
                        break;
                    }
                }
                let seg = std::str::from_utf8(&self.bytes[start..self.pos]).map_err(|_| {
                    BundleError::MalformedJson {
                        offset: start,
                        reason: "invalid UTF-8 in JSON string",
                    }
                })?;
                push_str_bounded(&mut out, seg, self.pos, budget)?;
            } else {
                // Multi-byte UTF-8 character.
                let rem = &self.bytes[self.pos..];
                let ch_len = utf8_char_width(b).ok_or(BundleError::MalformedJson {
                    offset: self.pos,
                    reason: "invalid UTF-8 leading byte in JSON string",
                })?;
                if rem.len() < ch_len {
                    return Err(BundleError::MalformedJson {
                        offset: self.pos,
                        reason: "truncated UTF-8 sequence in JSON string",
                    });
                }
                let s = std::str::from_utf8(&rem[..ch_len]).map_err(|_| {
                    BundleError::MalformedJson {
                        offset: self.pos,
                        reason: "invalid UTF-8 sequence in JSON string",
                    }
                })?;
                self.pos += ch_len;
                push_str_bounded(&mut out, s, self.pos, budget)?;
            }
        }
        Err(BundleError::MalformedJson {
            offset: self.pos,
            reason: "unterminated JSON string",
        })
    }

    fn parse_number(&mut self) -> Result<JsonNumber, BundleError> {
        let start = self.pos;
        let is_neg = self.bytes.get(self.pos) == Some(&b'-');
        if is_neg {
            self.pos += 1;
        }
        if self.pos >= self.bytes.len() {
            return Err(BundleError::MalformedJson {
                offset: start,
                reason: "incomplete JSON number",
            });
        }
        if self.bytes[self.pos] == b'0' {
            self.pos += 1;
            if self.pos < self.bytes.len() && self.bytes[self.pos].is_ascii_digit() {
                return Err(BundleError::MalformedJson {
                    offset: self.pos,
                    reason: "leading zeros are forbidden in JSON numbers",
                });
            }
        } else if self.bytes[self.pos].is_ascii_digit() {
            while self.pos < self.bytes.len() && self.bytes[self.pos].is_ascii_digit() {
                self.pos += 1;
            }
        } else {
            return Err(BundleError::MalformedJson {
                offset: self.pos,
                reason: "invalid JSON number syntax",
            });
        }

        let mut is_float = false;
        if self.pos < self.bytes.len() && self.bytes[self.pos] == b'.' {
            is_float = true;
            self.pos += 1;
            if self.pos >= self.bytes.len() || !self.bytes[self.pos].is_ascii_digit() {
                return Err(BundleError::MalformedJson {
                    offset: self.pos,
                    reason: "decimal point must be followed by digits",
                });
            }
            while self.pos < self.bytes.len() && self.bytes[self.pos].is_ascii_digit() {
                self.pos += 1;
            }
        }

        if self.pos < self.bytes.len() && matches!(self.bytes[self.pos], b'e' | b'E') {
            is_float = true;
            self.pos += 1;
            if self.pos < self.bytes.len() && matches!(self.bytes[self.pos], b'+' | b'-') {
                self.pos += 1;
            }
            if self.pos >= self.bytes.len() || !self.bytes[self.pos].is_ascii_digit() {
                return Err(BundleError::MalformedJson {
                    offset: self.pos,
                    reason: "exponent must contain digits",
                });
            }
            while self.pos < self.bytes.len() && self.bytes[self.pos].is_ascii_digit() {
                self.pos += 1;
            }
        }

        let raw = std::str::from_utf8(&self.bytes[start..self.pos]).map_err(|_| {
            BundleError::MalformedJson {
                offset: start,
                reason: "non-UTF-8 number",
            }
        })?;
        if raw.len() > 512 {
            return Err(BundleError::LimitExceeded {
                limit: "MAX_JSON_NUMBER_BYTES",
                actual: raw.len() as u64,
                max: 512,
            });
        }

        if !is_float {
            if is_neg {
                if let Ok(v) = raw.parse::<i64>() {
                    return Ok(JsonNumber::Int(v));
                }
            } else if let Ok(u) = raw.parse::<u64>() {
                if u <= i64::MAX as u64 {
                    return Ok(JsonNumber::Int(u as i64));
                }
                return Ok(JsonNumber::UInt(u));
            }
        }

        let f = raw.parse::<f64>().map_err(|_| BundleError::MalformedJson {
            offset: start,
            reason: "failed to parse JSON number",
        })?;
        if !f.is_finite() {
            return Err(BundleError::InvalidInput {
                field: "json_number",
                reason: "non-finite JSON number (NaN/Inf/overflow) rejected".to_string(),
            });
        }
        Ok(JsonNumber::Float(if f == 0.0 { 0.0 } else { f }))
    }
}

#[inline]
fn utf8_char_width(first: u8) -> Option<usize> {
    match first {
        0xC2..=0xDF => Some(2),
        0xE0..=0xEF => Some(3),
        0xF0..=0xF4 => Some(4),
        _ => None,
    }
}

fn push_char_bounded(
    out: &mut String,
    ch: char,
    offset: usize,
    budget: &mut WorkBudget,
) -> Result<(), BundleError> {
    let added = ch.len_utf8();
    let next_len = out.len() + added;
    if next_len > MAX_JSON_STRING_BYTES {
        let _ = offset;
        return Err(BundleError::LimitExceeded {
            limit: "MAX_JSON_STRING_BYTES",
            actual: next_len as u64,
            max: MAX_JSON_STRING_BYTES as u64,
        });
    }
    budget.charge_alloc(added as u64)?;
    out.push(ch);
    Ok(())
}

fn push_str_bounded(
    out: &mut String,
    seg: &str,
    offset: usize,
    budget: &mut WorkBudget,
) -> Result<(), BundleError> {
    let added = seg.len();
    let next_len = out.len() + added;
    if next_len > MAX_JSON_STRING_BYTES {
        let _ = offset;
        return Err(BundleError::LimitExceeded {
            limit: "MAX_JSON_STRING_BYTES",
            actual: next_len as u64,
            max: MAX_JSON_STRING_BYTES as u64,
        });
    }
    budget.charge_alloc(added as u64)?;
    out.push_str(seg);
    Ok(())
}

fn attach_value(
    stack: &mut [ParseFrame],
    root: &mut Option<JsonValue>,
    val: JsonValue,
    budget: &mut WorkBudget,
) -> Result<(), BundleError> {
    match stack.last_mut() {
        None => {
            *root = Some(val);
            Ok(())
        }
        Some(ParseFrame::Array(arr)) => {
            if arr.len() >= MAX_JSON_ARRAY_LEN {
                return Err(BundleError::LimitExceeded {
                    limit: "MAX_JSON_ARRAY_LEN",
                    actual: (arr.len() + 1) as u64,
                    max: MAX_JSON_ARRAY_LEN as u64,
                });
            }
            budget.charge_alloc(std::mem::size_of::<JsonValue>() as u64)?;
            arr.push(val);
            Ok(())
        }
        Some(ParseFrame::Object { map, pending_key }) => {
            let key = pending_key.take().ok_or(BundleError::MalformedJson {
                offset: 0,
                reason: "missing object key before value",
            })?;
            if map.len() >= MAX_JSON_OBJECT_KEYS {
                return Err(BundleError::LimitExceeded {
                    limit: "MAX_JSON_OBJECT_KEYS",
                    actual: (map.len() + 1) as u64,
                    max: MAX_JSON_OBJECT_KEYS as u64,
                });
            }
            if map.contains_key(&key) {
                return Err(BundleError::DuplicateKey { key });
            }
            budget.charge_alloc((std::mem::size_of::<JsonValue>() + 32) as u64)?;
            map.insert(key, val);
            Ok(())
        }
    }
}

/// Parse RFC 8259 JSON bytes iteratively (`<= MAX_JSON_DEPTH = 32`,
/// `<= MAX_MANIFEST_BYTES`), rejecting duplicate keys, trailing garbage, and
/// non-finite numbers under direct `&mut WorkBudget`.
pub fn parse_json_budgeted(
    input: &[u8],
    budget: &mut WorkBudget,
) -> Result<JsonValue, BundleError> {
    budget.charge(1)?;
    if input.is_empty() {
        return Err(BundleError::MalformedJson {
            offset: 0,
            reason: "empty JSON input",
        });
    }
    if input.len() > MAX_MANIFEST_BYTES {
        return Err(BundleError::LimitExceeded {
            limit: "MAX_MANIFEST_BYTES",
            actual: input.len() as u64,
            max: MAX_MANIFEST_BYTES as u64,
        });
    }

    let scan_work = (input.len() as u64).div_ceil(16).max(1);
    budget.check_available(scan_work, 0)?;
    budget.charge(scan_work)?;

    let mut scanner = JsonScanner::new(input);
    let mut stack: Vec<ParseFrame> = Vec::new();
    let mut root: Option<JsonValue> = None;
    let mut expect_value = true;

    loop {
        scanner.skip_ws();
        if expect_value {
            if scanner.pos >= scanner.bytes.len() {
                return Err(BundleError::MalformedJson {
                    offset: scanner.pos,
                    reason: "unexpected end of JSON input",
                });
            }
            scanner.count_token(budget)?;
            let b = scanner.bytes[scanner.pos];
            match b {
                b'{' => {
                    if stack.len() >= MAX_JSON_DEPTH {
                        return Err(BundleError::LimitExceeded {
                            limit: "MAX_JSON_DEPTH",
                            actual: (stack.len() + 1) as u64,
                            max: MAX_JSON_DEPTH as u64,
                        });
                    }
                    scanner.pos += 1;
                    scanner.skip_ws();
                    if scanner.pos < scanner.bytes.len() && scanner.bytes[scanner.pos] == b'}' {
                        scanner.count_token(budget)?;
                        scanner.pos += 1;
                        attach_value(&mut stack, &mut root, JsonValue::Object(BTreeMap::new()), budget)?;
                        expect_value = false;
                    } else {
                        let key = scanner.parse_string(budget)?;
                        scanner.skip_ws();
                        if scanner.pos >= scanner.bytes.len() || scanner.bytes[scanner.pos] != b':' {
                            return Err(BundleError::MalformedJson {
                                offset: scanner.pos,
                                reason: "expected ':' after object key",
                            });
                        }
                        scanner.pos += 1;
                        stack.push(ParseFrame::Object {
                            map: BTreeMap::new(),
                            pending_key: Some(key),
                        });
                        expect_value = true;
                    }
                }
                b'[' => {
                    if stack.len() >= MAX_JSON_DEPTH {
                        return Err(BundleError::LimitExceeded {
                            limit: "MAX_JSON_DEPTH",
                            actual: (stack.len() + 1) as u64,
                            max: MAX_JSON_DEPTH as u64,
                        });
                    }
                    scanner.pos += 1;
                    scanner.skip_ws();
                    if scanner.pos < scanner.bytes.len() && scanner.bytes[scanner.pos] == b']' {
                        scanner.count_token(budget)?;
                        scanner.pos += 1;
                        attach_value(&mut stack, &mut root, JsonValue::Array(Vec::new()), budget)?;
                        expect_value = false;
                    } else {
                        stack.push(ParseFrame::Array(Vec::new()));
                        expect_value = true;
                    }
                }
                b'"' => {
                    let s = scanner.parse_string(budget)?;
                    attach_value(&mut stack, &mut root, JsonValue::String(s), budget)?;
                    expect_value = false;
                }
                b't' => {
                    if scanner.bytes[scanner.pos..].starts_with(b"true") {
                        scanner.pos += 4;
                        attach_value(&mut stack, &mut root, JsonValue::Bool(true), budget)?;
                        expect_value = false;
                    } else {
                        return Err(BundleError::MalformedJson {
                            offset: scanner.pos,
                            reason: "invalid literal",
                        });
                    }
                }
                b'f' => {
                    if scanner.bytes[scanner.pos..].starts_with(b"false") {
                        scanner.pos += 5;
                        attach_value(&mut stack, &mut root, JsonValue::Bool(false), budget)?;
                        expect_value = false;
                    } else {
                        return Err(BundleError::MalformedJson {
                            offset: scanner.pos,
                            reason: "invalid literal",
                        });
                    }
                }
                b'n' => {
                    if scanner.bytes[scanner.pos..].starts_with(b"null") {
                        scanner.pos += 4;
                        attach_value(&mut stack, &mut root, JsonValue::Null, budget)?;
                        expect_value = false;
                    } else {
                        return Err(BundleError::MalformedJson {
                            offset: scanner.pos,
                            reason: "invalid literal",
                        });
                    }
                }
                b'-' | b'0'..=b'9' => {
                    let num = scanner.parse_number()?;
                    attach_value(&mut stack, &mut root, JsonValue::Number(num), budget)?;
                    expect_value = false;
                }
                _ => {
                    return Err(BundleError::MalformedJson {
                        offset: scanner.pos,
                        reason: "unexpected character while expecting JSON value",
                    });
                }
            }
        } else if let Some(top) = stack.last_mut() {
            if scanner.pos >= scanner.bytes.len() {
                return Err(BundleError::MalformedJson {
                    offset: scanner.pos,
                    reason: "unterminated JSON container",
                });
            }
            let b = scanner.bytes[scanner.pos];
            match top {
                ParseFrame::Array(_) => match b {
                    b',' => {
                        scanner.count_token(budget)?;
                        scanner.pos += 1;
                        expect_value = true;
                    }
                    b']' => {
                        scanner.count_token(budget)?;
                        scanner.pos += 1;
                        let Some(ParseFrame::Array(arr)) = stack.pop() else {
                            unreachable!("top was Array");
                        };
                        attach_value(&mut stack, &mut root, JsonValue::Array(arr), budget)?;
                        expect_value = false;
                    }
                    _ => {
                        return Err(BundleError::MalformedJson {
                            offset: scanner.pos,
                            reason: "expected ',' or ']' in JSON array",
                        });
                    }
                },
                ParseFrame::Object { map, pending_key } => match b {
                    b',' => {
                        scanner.count_token(budget)?;
                        scanner.pos += 1;
                        scanner.skip_ws();
                        let key = scanner.parse_string(budget)?;
                        if map.contains_key(&key) {
                            return Err(BundleError::DuplicateKey { key });
                        }
                        scanner.skip_ws();
                        if scanner.pos >= scanner.bytes.len() || scanner.bytes[scanner.pos] != b':' {
                            return Err(BundleError::MalformedJson {
                                offset: scanner.pos,
                                reason: "expected ':' after object key",
                            });
                        }
                        scanner.pos += 1;
                        *pending_key = Some(key);
                        expect_value = true;
                    }
                    b'}' => {
                        scanner.count_token(budget)?;
                        scanner.pos += 1;
                        let Some(ParseFrame::Object { map, .. }) = stack.pop() else {
                            unreachable!("top was Object");
                        };
                        attach_value(&mut stack, &mut root, JsonValue::Object(map), budget)?;
                        expect_value = false;
                    }
                    _ => {
                        return Err(BundleError::MalformedJson {
                            offset: scanner.pos,
                            reason: "expected ',' or '}' in JSON object",
                        });
                    }
                },
            }
        } else {
            // Root value completed; check for trailing garbage.
            scanner.skip_ws();
            if scanner.pos < scanner.bytes.len() {
                return Err(BundleError::MalformedJson {
                    offset: scanner.pos,
                    reason: "trailing garbage after JSON root value",
                });
            }
            return root.ok_or(BundleError::MalformedJson {
                offset: scanner.pos,
                reason: "missing JSON root value",
            });
        }
    }
}

enum SerOp<'a> {
    Value(&'a JsonValue, usize),
    Key(&'a str),
    Byte(u8),
}

pub(crate) fn write_escaped_str(
    out: &mut String,
    s: &str,
    budget: &mut WorkBudget,
) -> Result<(), BundleError> {
    let escaped_len = s.chars().fold(2usize, |acc, ch| {
        acc + match ch {
            '"' | '\\' | '\u{0008}' | '\u{000C}' | '\n' | '\r' | '\t' => 2,
            c if (c as u32) < 0x20 => 6,
            c => c.len_utf8(),
        }
    });
    if out.len() + escaped_len > MAX_MANIFEST_BYTES {
        return Err(BundleError::LimitExceeded {
            limit: "MAX_MANIFEST_BYTES",
            actual: (out.len() + escaped_len) as u64,
            max: MAX_MANIFEST_BYTES as u64,
        });
    }
    budget.charge_alloc(escaped_len as u64)?;
    out.push('"');
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\u{0008}' => out.push_str("\\b"),
            '\u{000C}' => out.push_str("\\f"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => {
                use std::fmt::Write as _;
                let _ = write!(out, "\\u{:04x}", c as u32);
            }
            c => out.push(c),
        }
    }
    out.push('"');
    Ok(())
}

/// Serialize a [`JsonValue`] into canonical compact deterministic UTF-8 JSON
/// bytes iteratively (`<= MAX_JSON_DEPTH = 32`, `<= MAX_MANIFEST_BYTES`) under
/// direct `&mut WorkBudget`.
pub fn serialize_canonical_json_budgeted(
    value: &JsonValue,
    budget: &mut WorkBudget,
) -> Result<Vec<u8>, BundleError> {
    let mut out = String::new();
    let mut ops = Vec::with_capacity(32);
    ops.push(SerOp::Value(value, 0));

    while let Some(op) = ops.pop() {
        budget.charge(1)?;
        match op {
            SerOp::Byte(b) => {
                if out.len() + 1 > MAX_MANIFEST_BYTES {
                    return Err(BundleError::LimitExceeded {
                        limit: "MAX_MANIFEST_BYTES",
                        actual: (out.len() + 1) as u64,
                        max: MAX_MANIFEST_BYTES as u64,
                    });
                }
                budget.charge_alloc(1)?;
                out.push(b as char);
            }
            SerOp::Key(k) => {
                write_escaped_str(&mut out, k, budget)?;
            }
            SerOp::Value(v, depth) => match v {
                JsonValue::Null => {
                    push_canonical_literal(&mut out, "null", budget)?;
                }
                JsonValue::Bool(true) => {
                    push_canonical_literal(&mut out, "true", budget)?;
                }
                JsonValue::Bool(false) => {
                    push_canonical_literal(&mut out, "false", budget)?;
                }
                JsonValue::Number(JsonNumber::Int(n)) => {
                    push_canonical_literal(&mut out, &n.to_string(), budget)?;
                }
                JsonValue::Number(JsonNumber::UInt(n)) => {
                    push_canonical_literal(&mut out, &n.to_string(), budget)?;
                }
                JsonValue::Number(JsonNumber::Float(f)) => {
                    if !f.is_finite() {
                        return Err(BundleError::InvalidInput {
                            field: "json_float",
                            reason: "cannot serialize non-finite float".to_string(),
                        });
                    }
                    let clean = if *f == 0.0 { 0.0 } else { *f };
                    let mut rendered = clean.to_string();
                    if !rendered.bytes().any(|b| matches!(b, b'.' | b'e' | b'E')) {
                        rendered.push_str(".0");
                    }
                    push_canonical_literal(&mut out, &rendered, budget)?;
                }
                JsonValue::String(s) => {
                    write_escaped_str(&mut out, s, budget)?;
                }
                JsonValue::Array(items) => {
                    if depth + 1 > MAX_JSON_DEPTH {
                        return Err(BundleError::LimitExceeded {
                            limit: "MAX_JSON_DEPTH",
                            actual: (depth + 1) as u64,
                            max: MAX_JSON_DEPTH as u64,
                        });
                    }
                    if items.len() > MAX_JSON_ARRAY_LEN {
                        return Err(BundleError::LimitExceeded {
                            limit: "MAX_JSON_ARRAY_LEN",
                            actual: items.len() as u64,
                            max: MAX_JSON_ARRAY_LEN as u64,
                        });
                    }
                    push_canonical_literal(&mut out, "[", budget)?;
                    ops.push(SerOp::Byte(b']'));
                    for (idx, item) in items.iter().enumerate().rev() {
                        ops.push(SerOp::Value(item, depth + 1));
                        if idx > 0 {
                            ops.push(SerOp::Byte(b','));
                        }
                    }
                }
                JsonValue::Object(map) => {
                    if depth + 1 > MAX_JSON_DEPTH {
                        return Err(BundleError::LimitExceeded {
                            limit: "MAX_JSON_DEPTH",
                            actual: (depth + 1) as u64,
                            max: MAX_JSON_DEPTH as u64,
                        });
                    }
                    if map.len() > MAX_JSON_OBJECT_KEYS {
                        return Err(BundleError::LimitExceeded {
                            limit: "MAX_JSON_OBJECT_KEYS",
                            actual: map.len() as u64,
                            max: MAX_JSON_OBJECT_KEYS as u64,
                        });
                    }
                    push_canonical_literal(&mut out, "{", budget)?;
                    ops.push(SerOp::Byte(b'}'));
                    for (idx, (k, val)) in map.iter().enumerate().rev() {
                        ops.push(SerOp::Value(val, depth + 1));
                        ops.push(SerOp::Byte(b':'));
                        ops.push(SerOp::Key(k.as_str()));
                        if idx > 0 {
                            ops.push(SerOp::Byte(b','));
                        }
                    }
                }
            },
        }
    }

    Ok(out.into_bytes())
}

fn push_canonical_literal(
    out: &mut String,
    lit: &str,
    budget: &mut WorkBudget,
) -> Result<(), BundleError> {
    if out.len() + lit.len() > MAX_MANIFEST_BYTES {
        return Err(BundleError::LimitExceeded {
            limit: "MAX_MANIFEST_BYTES",
            actual: (out.len() + lit.len()) as u64,
            max: MAX_MANIFEST_BYTES as u64,
        });
    }
    budget.charge_alloc(lit.len() as u64)?;
    out.push_str(lit);
    Ok(())
}
