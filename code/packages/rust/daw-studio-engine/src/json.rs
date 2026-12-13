//! Hand-written iterative, zero-regex JSON serializer and parser (`DAW07`).
//!
//! ## Security Controls
//!
//! - **Zero Regex (`CWE-1333`)**: Pure byte-scanning state machine with no regex dependency.
//! - **Zero Recursion (`CWE-674`)**: Explicit heap-allocated container stack bounded by
//!   `MAX_JSON_DEPTH` (`32`).
//! - **Bounded Resources (`CWE-400 / CWE-835`)**: Enforces `MAX_PROJECT_BYTES` (`4 MiB`),
//!   `MAX_JSON_TOKENS` (`262_144`), and strict monotonic byte cursor advancement.
//! - **Key & String Hygiene (`CWE-20 / CWE-1321`)**: Rejects duplicate object keys,
//!   prototype-pollution keys (`__proto__`, `constructor`, `prototype`), trailing data,
//!   non-finite/overflowing floats, lone UTF-16 surrogates, and control characters
//!   (`0x00..=0x1F`, `0x7F`, C1 controls).

use std::collections::HashSet;
use std::fmt::Write as _;

use crate::error::{
    flush_denormal_unchecked, validate_json_depth_u64, validate_project_bytes_u64, StudioError,
    MAX_JSON_TOKENS, MAX_PROJECT_BYTES,
};
use crate::model::{
    is_prototype_key, InstrumentKind, StudioClip, StudioNote, StudioProject, TrackFxConfig,
    TrackSpec,
};

#[derive(Debug, Clone, Copy, PartialEq)]
struct JsonNumber {
    as_f64: f64,
    as_u64: Option<u64>,
}

#[derive(Debug, Clone, PartialEq)]
enum JsonValue {
    Null,
    Bool(bool),
    Number(JsonNumber),
    String(String),
    Array(Vec<JsonValue>),
    Object(Vec<(String, JsonValue)>),
}

enum ParserFrame {
    Array {
        items: Vec<JsonValue>,
        state: ArrayState,
    },
    Object {
        entries: Vec<(String, JsonValue)>,
        keys: HashSet<String>,
        pending_key: Option<String>,
        state: ObjectState,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ArrayState {
    FirstOrEnd,
    NextOrEnd,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ObjectState {
    FirstKeyOrEnd,
    NextKey,
    Colon,
    CommaOrEnd,
}

/// Parse a [`StudioProject`] from bounded UTF-8 JSON without regexes or recursion.
pub fn from_json(json: &str) -> Result<StudioProject, StudioError> {
    let value = parse_json_root(json)?;
    let obj = match value {
        JsonValue::Object(entries) => entries,
        _ => {
            return Err(StudioError::JsonSyntax(
                "project root must be a JSON object".to_string(),
            ))
        }
    };
    decode_project(&obj)
}

/// Serialize a validated [`StudioProject`] into canonical compact JSON.
pub fn to_json(project: &StudioProject) -> Result<String, StudioError> {
    let valid = project.validate()?;
    let mut out = String::with_capacity(512);
    write_project(&valid, &mut out)?;
    let _ = validate_project_bytes_u64(out.len() as u64)?;
    Ok(out)
}

// ============================================================================
// Iterative JSON Lexer + Explicit-Stack Parser
// ============================================================================

struct JsonScanner<'a> {
    bytes: &'a [u8],
    pos: usize,
    tokens: usize,
}

impl<'a> JsonScanner<'a> {
    fn new(input: &'a str) -> Result<Self, StudioError> {
        let _ = validate_project_bytes_u64(input.len() as u64)?;
        Ok(Self {
            bytes: input.as_bytes(),
            pos: 0,
            tokens: 0,
        })
    }

    fn bump_token(&mut self) -> Result<(), StudioError> {
        self.tokens = self.tokens.saturating_add(1);
        if self.tokens > MAX_JSON_TOKENS {
            return Err(StudioError::LimitExceeded(format!(
                "JSON token count exceeds MAX_JSON_TOKENS ({MAX_JSON_TOKENS})"
            )));
        }
        Ok(())
    }

    fn skip_ws(&mut self) {
        while self.pos < self.bytes.len() {
            match self.bytes[self.pos] {
                b' ' | b'\t' | b'\n' | b'\r' => self.pos += 1,
                _ => break,
            }
        }
    }

    fn peek(&self) -> Option<u8> {
        self.bytes.get(self.pos).copied()
    }

    fn expect_byte(&mut self, expected: u8) -> Result<(), StudioError> {
        self.skip_ws();
        match self.peek() {
            Some(b) if b == expected => {
                self.bump_token()?;
                self.pos += 1;
                Ok(())
            }
            Some(b) => Err(StudioError::JsonSyntax(format!(
                "expected '{}' at byte {}, found '{}'",
                expected as char, self.pos, b as char
            ))),
            None => Err(StudioError::JsonSyntax(format!(
                "unexpected end of JSON while expecting '{}'",
                expected as char
            ))),
        }
    }

    fn parse_string(&mut self) -> Result<String, StudioError> {
        self.skip_ws();
        if self.peek() != Some(b'"') {
            return Err(StudioError::JsonSyntax(format!(
                "expected '\"' at byte {}",
                self.pos
            )));
        }
        self.bump_token()?;
        self.pos += 1;

        let mut out = String::new();
        while self.pos < self.bytes.len() {
            let b = self.bytes[self.pos];
            if b == b'"' {
                self.pos += 1;
                return Ok(out);
            }
            if b < 0x20 || b == 0x7F {
                return Err(StudioError::JsonSyntax(format!(
                    "unescaped control byte 0x{b:02X} in JSON string at byte {}",
                    self.pos
                )));
            }
            if b == b'\\' {
                self.pos += 1;
                let esc = self.peek().ok_or_else(|| {
                    StudioError::JsonSyntax("unterminated escape sequence in JSON string".to_string())
                })?;
                self.pos += 1;
                let decoded_char = match esc {
                    b'"' => '"',
                    b'\\' => '\\',
                    b'/' => '/',
                    b'b' | b'f' | b'n' | b'r' | b't' => {
                        return Err(StudioError::JsonSyntax(
                            "control escape sequences are forbidden in studio strings".to_string(),
                        ))
                    }
                    b'u' => self.parse_unicode_escape()?,
                    _ => {
                        return Err(StudioError::JsonSyntax(format!(
                            "invalid JSON escape '\\{}'",
                            esc as char
                        )))
                    }
                };
                if decoded_char.is_control() {
                    return Err(StudioError::JsonSyntax(
                        "decoded control character is forbidden in studio strings".to_string(),
                    ));
                }
                out.push(decoded_char);
                continue;
            }

            // Advance over valid UTF-8 scalar value.
            let rest = std::str::from_utf8(&self.bytes[self.pos..]).map_err(|_| {
                StudioError::JsonSyntax(format!("invalid UTF-8 at byte {}", self.pos))
            })?;
            let ch = rest.chars().next().ok_or_else(|| {
                StudioError::JsonSyntax("unexpected end of UTF-8 sequence".to_string())
            })?;
            if ch.is_control() {
                return Err(StudioError::JsonSyntax(
                    "control character is forbidden in studio strings".to_string(),
                ));
            }
            out.push(ch);
            self.pos += ch.len_utf8();
        }
        Err(StudioError::JsonSyntax(
            "unterminated JSON string literal".to_string(),
        ))
    }

    fn parse_hex4(&mut self) -> Result<u16, StudioError> {
        if self.pos.saturating_add(4) > self.bytes.len() {
            return Err(StudioError::JsonSyntax(
                "truncated \\uXXXX escape in JSON string".to_string(),
            ));
        }
        let mut val: u16 = 0;
        for idx in 0..4 {
            let b = self.bytes[self.pos + idx];
            let nibble = match b {
                b'0'..=b'9' => b - b'0',
                b'a'..=b'f' => b - b'a' + 10,
                b'A'..=b'F' => b - b'A' + 10,
                _ => {
                    return Err(StudioError::JsonSyntax(format!(
                        "invalid hex digit '{}' in \\uXXXX escape",
                        b as char
                    )))
                }
            };
            val = (val << 4) | u16::from(nibble);
        }
        self.pos += 4;
        Ok(val)
    }

    fn parse_unicode_escape(&mut self) -> Result<char, StudioError> {
        let hi = self.parse_hex4()?;
        if (0xD800..=0xDBFF).contains(&hi) {
            if self.pos.saturating_add(2) > self.bytes.len()
                || self.bytes[self.pos] != b'\\'
                || self.bytes[self.pos + 1] != b'u'
            {
                return Err(StudioError::JsonSyntax(
                    "lone high UTF-16 surrogate in JSON string".to_string(),
                ));
            }
            self.pos += 2;
            let lo = self.parse_hex4()?;
            if !(0xDC00..=0xDFFF).contains(&lo) {
                return Err(StudioError::JsonSyntax(
                    "invalid low UTF-16 surrogate in JSON string".to_string(),
                ));
            }
            let code = 0x1_0000 + ((u32::from(hi - 0xD800) << 10) | u32::from(lo - 0xDC00));
            char::from_u32(code).ok_or_else(|| {
                StudioError::JsonSyntax("invalid Unicode scalar from surrogate pair".to_string())
            })
        } else if (0xDC00..=0xDFFF).contains(&hi) {
            Err(StudioError::JsonSyntax(
                "lone low UTF-16 surrogate in JSON string".to_string(),
            ))
        } else {
            char::from_u32(u32::from(hi)).ok_or_else(|| {
                StudioError::JsonSyntax("invalid Unicode scalar in \\uXXXX escape".to_string())
            })
        }
    }

    fn parse_number(&mut self) -> Result<JsonNumber, StudioError> {
        self.skip_ws();
        self.bump_token()?;
        let start = self.pos;

        let mut is_negative = false;
        if self.peek() == Some(b'-') {
            is_negative = true;
            self.pos += 1;
        }

        match self.peek() {
            Some(b'0') => {
                self.pos += 1;
                if matches!(self.peek(), Some(b'0'..=b'9')) {
                    return Err(StudioError::JsonSyntax(format!(
                        "leading zero in JSON number at byte {start}"
                    )));
                }
            }
            Some(b'1'..=b'9') => {
                while matches!(self.peek(), Some(b'0'..=b'9')) {
                    self.pos += 1;
                }
            }
            _ => {
                return Err(StudioError::JsonSyntax(format!(
                    "invalid JSON number at byte {start}"
                )))
            }
        }

        let mut has_frac_or_exp = false;
        if self.peek() == Some(b'.') {
            has_frac_or_exp = true;
            self.pos += 1;
            if !matches!(self.peek(), Some(b'0'..=b'9')) {
                return Err(StudioError::JsonSyntax(format!(
                    "missing fractional digits in JSON number at byte {start}"
                )));
            }
            while matches!(self.peek(), Some(b'0'..=b'9')) {
                self.pos += 1;
            }
        }

        if matches!(self.peek(), Some(b'e' | b'E')) {
            has_frac_or_exp = true;
            self.pos += 1;
            if matches!(self.peek(), Some(b'+' | b'-')) {
                self.pos += 1;
            }
            if !matches!(self.peek(), Some(b'0'..=b'9')) {
                return Err(StudioError::JsonSyntax(format!(
                    "missing exponent digits in JSON number at byte {start}"
                )));
            }
            while matches!(self.peek(), Some(b'0'..=b'9')) {
                self.pos += 1;
            }
        }

        let raw = std::str::from_utf8(&self.bytes[start..self.pos])
            .map_err(|_| StudioError::JsonSyntax("non-UTF-8 number slice".to_string()))?;
        let parsed_f64: f64 = raw.parse().map_err(|_| {
            StudioError::JsonSyntax(format!("failed to parse JSON number '{raw}'"))
        })?;
        if !parsed_f64.is_finite() {
            return Err(StudioError::NonFinite(format!(
                "JSON number '{raw}' overflows f64 to non-finite value"
            )));
        }

        let as_u64 = if !is_negative && !has_frac_or_exp {
            raw.parse::<u64>().ok()
        } else {
            None
        };

        Ok(JsonNumber {
            as_f64: flush_denormal_unchecked(parsed_f64),
            as_u64,
        })
    }

    fn parse_literal(&mut self, lit: &[u8], value: JsonValue) -> Result<JsonValue, StudioError> {
        self.skip_ws();
        self.bump_token()?;
        if self.pos.saturating_add(lit.len()) > self.bytes.len()
            || &self.bytes[self.pos..self.pos + lit.len()] != lit
        {
            return Err(StudioError::JsonSyntax(format!(
                "invalid JSON token at byte {}",
                self.pos
            )));
        }
        self.pos += lit.len();
        Ok(value)
    }

    fn parse_scalar(&mut self) -> Result<JsonValue, StudioError> {
        self.skip_ws();
        match self.peek() {
            Some(b'"') => Ok(JsonValue::String(self.parse_string()?)),
            Some(b't') => self.parse_literal(b"true", JsonValue::Bool(true)),
            Some(b'f') => self.parse_literal(b"false", JsonValue::Bool(false)),
            Some(b'n') => self.parse_literal(b"null", JsonValue::Null),
            Some(b'-' | b'0'..=b'9') => Ok(JsonValue::Number(self.parse_number()?)),
            Some(b) => Err(StudioError::JsonSyntax(format!(
                "unexpected byte '{}' at byte {}",
                b as char, self.pos
            ))),
            None => Err(StudioError::JsonSyntax("unexpected end of JSON".to_string())),
        }
    }
}

fn deliver_value(
    val: JsonValue,
    stack: &mut [ParserFrame],
    root: &mut Option<JsonValue>,
) -> Result<(), StudioError> {
    match stack.last_mut() {
        None => {
            *root = Some(val);
            Ok(())
        }
        Some(ParserFrame::Array { items, state }) => {
            items.push(val);
            *state = ArrayState::NextOrEnd;
            Ok(())
        }
        Some(ParserFrame::Object {
            entries,
            pending_key,
            state,
            ..
        }) => {
            let key = pending_key.take().ok_or_else(|| {
                StudioError::JsonSyntax("missing object key before value".to_string())
            })?;
            entries.push((key, val));
            *state = ObjectState::CommaOrEnd;
            Ok(())
        }
    }
}

fn parse_json_root(input: &str) -> Result<JsonValue, StudioError> {
    let mut scanner = JsonScanner::new(input)?;
    let mut stack: Vec<ParserFrame> = Vec::new();
    let mut root: Option<JsonValue> = None;

    while root.is_none() {
        scanner.skip_ws();
        let need_value = match stack.last_mut() {
            None => true,
            Some(ParserFrame::Array { items, state }) => match *state {
                ArrayState::FirstOrEnd => {
                    if scanner.peek() == Some(b']') {
                        scanner.bump_token()?;
                        scanner.pos += 1;
                        let finished = JsonValue::Array(std::mem::take(items));
                        stack.pop();
                        deliver_value(finished, &mut stack, &mut root)?;
                        false
                    } else {
                        true
                    }
                }
                ArrayState::NextOrEnd => match scanner.peek() {
                    Some(b',') => {
                        scanner.bump_token()?;
                        scanner.pos += 1;
                        true
                    }
                    Some(b']') => {
                        scanner.bump_token()?;
                        scanner.pos += 1;
                        let finished = JsonValue::Array(std::mem::take(items));
                        stack.pop();
                        deliver_value(finished, &mut stack, &mut root)?;
                        false
                    }
                    Some(b) => {
                        return Err(StudioError::JsonSyntax(format!(
                            "expected ',' or ']' at byte {}, found '{}'",
                            scanner.pos, b as char
                        )))
                    }
                    None => {
                        return Err(StudioError::JsonSyntax(
                            "unterminated JSON array".to_string(),
                        ))
                    }
                },
            },
            Some(ParserFrame::Object {
                entries,
                keys,
                pending_key,
                state,
            }) => match *state {
                ObjectState::FirstKeyOrEnd => {
                    if scanner.peek() == Some(b'}') {
                        scanner.bump_token()?;
                        scanner.pos += 1;
                        let finished = JsonValue::Object(std::mem::take(entries));
                        stack.pop();
                        deliver_value(finished, &mut stack, &mut root)?;
                        false
                    } else {
                        let key = scanner.parse_string()?;
                        if is_prototype_key(&key) {
                            return Err(StudioError::JsonPrototypeKey(key));
                        }
                        if !keys.insert(key.clone()) {
                            return Err(StudioError::JsonSyntax(format!(
                                "duplicate JSON object key '{key}'"
                            )));
                        }
                        *pending_key = Some(key);
                        *state = ObjectState::Colon;
                        false
                    }
                }
                ObjectState::NextKey => {
                    let key = scanner.parse_string()?;
                    if is_prototype_key(&key) {
                        return Err(StudioError::JsonPrototypeKey(key));
                    }
                    if !keys.insert(key.clone()) {
                        return Err(StudioError::JsonSyntax(format!(
                            "duplicate JSON object key '{key}'"
                        )));
                    }
                    *pending_key = Some(key);
                    *state = ObjectState::Colon;
                    false
                }
                ObjectState::Colon => {
                    scanner.expect_byte(b':')?;
                    true
                }
                ObjectState::CommaOrEnd => match scanner.peek() {
                    Some(b',') => {
                        scanner.bump_token()?;
                        scanner.pos += 1;
                        *state = ObjectState::NextKey;
                        false
                    }
                    Some(b'}') => {
                        scanner.bump_token()?;
                        scanner.pos += 1;
                        let finished = JsonValue::Object(std::mem::take(entries));
                        stack.pop();
                        deliver_value(finished, &mut stack, &mut root)?;
                        false
                    }
                    Some(b) => {
                        return Err(StudioError::JsonSyntax(format!(
                            "expected ',' or '}}' at byte {}, found '{}'",
                            scanner.pos, b as char
                        )))
                    }
                    None => {
                        return Err(StudioError::JsonSyntax(
                            "unterminated JSON object".to_string(),
                        ))
                    }
                },
            },
        };

        if !need_value {
            continue;
        }

        scanner.skip_ws();
        match scanner.peek() {
            Some(b'{') => {
                let next_depth = (stack.len() + 1) as u64;
                let _ = validate_json_depth_u64(next_depth)?;
                scanner.bump_token()?;
                scanner.pos += 1;
                stack.push(ParserFrame::Object {
                    entries: Vec::new(),
                    keys: HashSet::new(),
                    pending_key: None,
                    state: ObjectState::FirstKeyOrEnd,
                });
            }
            Some(b'[') => {
                let next_depth = (stack.len() + 1) as u64;
                let _ = validate_json_depth_u64(next_depth)?;
                scanner.bump_token()?;
                scanner.pos += 1;
                stack.push(ParserFrame::Array {
                    items: Vec::new(),
                    state: ArrayState::FirstOrEnd,
                });
            }
            _ => {
                let val = scanner.parse_scalar()?;
                deliver_value(val, &mut stack, &mut root)?;
            }
        }
    }

    scanner.skip_ws();
    if scanner.pos != scanner.bytes.len() {
        return Err(StudioError::JsonSyntax(format!(
            "trailing garbage at byte {}",
            scanner.pos
        )));
    }

    root.ok_or_else(|| StudioError::JsonSyntax("empty JSON document".to_string()))
}

// ============================================================================
// Typed Schema Decoding & Validation
// ============================================================================

fn as_object<'a>(val: &'a JsonValue, ctx: &str) -> Result<&'a [(String, JsonValue)], StudioError> {
    match val {
        JsonValue::Object(entries) => Ok(entries),
        _ => Err(StudioError::JsonSyntax(format!(
            "{ctx} must be a JSON object"
        ))),
    }
}

fn as_array<'a>(val: &'a JsonValue, ctx: &str) -> Result<&'a [JsonValue], StudioError> {
    match val {
        JsonValue::Array(items) => Ok(items),
        _ => Err(StudioError::JsonSyntax(format!(
            "{ctx} must be a JSON array"
        ))),
    }
}

fn as_str<'a>(val: &'a JsonValue, ctx: &str) -> Result<&'a str, StudioError> {
    match val {
        JsonValue::String(s) => Ok(s),
        _ => Err(StudioError::JsonSyntax(format!(
            "{ctx} must be a JSON string"
        ))),
    }
}

fn as_bool(val: &JsonValue, ctx: &str) -> Result<bool, StudioError> {
    match val {
        JsonValue::Bool(b) => Ok(*b),
        _ => Err(StudioError::JsonSyntax(format!(
            "{ctx} must be a JSON boolean"
        ))),
    }
}

fn as_f64(val: &JsonValue, ctx: &str) -> Result<f64, StudioError> {
    match val {
        JsonValue::Number(n) => {
            if !n.as_f64.is_finite() {
                return Err(StudioError::NonFinite(format!("{ctx} is non-finite")));
            }
            Ok(n.as_f64)
        }
        _ => Err(StudioError::JsonSyntax(format!(
            "{ctx} must be a JSON number"
        ))),
    }
}

fn as_u64(val: &JsonValue, ctx: &str) -> Result<u64, StudioError> {
    match val {
        JsonValue::Number(n) => n.as_u64.ok_or_else(|| {
            StudioError::InvalidParameter(format!("{ctx} must be a non-negative integer"))
        }),
        _ => Err(StudioError::JsonSyntax(format!(
            "{ctx} must be a JSON integer"
        ))),
    }
}

fn as_u8(val: &JsonValue, ctx: &str) -> Result<u8, StudioError> {
    let raw = as_u64(val, ctx)?;
    u8::try_from(raw).map_err(|_| {
        StudioError::InvalidParameter(format!("{ctx} value {raw} out of u8 range"))
    })
}

fn as_u16(val: &JsonValue, ctx: &str) -> Result<u16, StudioError> {
    let raw = as_u64(val, ctx)?;
    u16::try_from(raw).map_err(|_| {
        StudioError::InvalidParameter(format!("{ctx} value {raw} out of u16 range"))
    })
}

fn set_alias_flag(seen: &mut bool, camel: &str, snake: &str) -> Result<(), StudioError> {
    if *seen {
        return Err(StudioError::JsonSyntax(format!(
            "conflicting alias keys '{camel}' and '{snake}'"
        )));
    }
    *seen = true;
    Ok(())
}

fn decode_project(entries: &[(String, JsonValue)]) -> Result<StudioProject, StudioError> {
    let mut proj = StudioProject::default();
    let mut has_sr = false;
    let mut has_tempo = false;
    let mut has_ppqn = false;
    let mut has_time_sig_num = false;
    let mut has_time_sig_den = false;
    let mut has_tracks = false;

    for (key, val) in entries {
        match key.as_str() {
            "id" => proj.id = as_str(val, "project.id")?.to_string(),
            "name" => proj.name = as_str(val, "project.name")?.to_string(),
            "sample_rate_hz" | "sampleRateHz" => {
                set_alias_flag(&mut has_sr, "sampleRateHz", "sample_rate_hz")?;
                proj.sample_rate_hz = as_f64(val, "project.sample_rate_hz")?;
            }
            "tempo_bpm" | "tempoBpm" => {
                set_alias_flag(&mut has_tempo, "tempoBpm", "tempo_bpm")?;
                proj.tempo_bpm = as_f64(val, "project.tempo_bpm")?;
            }
            "ppqn" => {
                proj.ppqn = as_u16(val, "project.ppqn")?;
                has_ppqn = true;
            }
            "time_sig_num" | "timeSigNum" => {
                set_alias_flag(&mut has_time_sig_num, "timeSigNum", "time_sig_num")?;
                proj.time_sig_num = as_u8(val, "project.time_sig_num")?;
            }
            "time_sig_den" | "timeSigDen" => {
                set_alias_flag(&mut has_time_sig_den, "timeSigDen", "time_sig_den")?;
                proj.time_sig_den = as_u8(val, "project.time_sig_den")?;
            }
            "tracks" => {
                let items = as_array(val, "project.tracks")?;
                let mut tracks = Vec::with_capacity(items.len().min(64));
                for item in items {
                    tracks.push(decode_track(as_object(item, "track")?)?);
                }
                proj.tracks = tracks;
                has_tracks = true;
            }
            other => {
                return Err(StudioError::JsonSyntax(format!(
                    "unknown StudioProject key '{other}'"
                )))
            }
        }
    }

    if !has_sr || !has_tempo || !has_ppqn || !has_tracks {
        return Err(StudioError::JsonSyntax(
            "StudioProject requires 'sample_rate_hz', 'tempo_bpm', 'ppqn', and 'tracks'"
                .to_string(),
        ));
    }
    proj.validate()
}

fn decode_track(entries: &[(String, JsonValue)]) -> Result<TrackSpec, StudioError> {
    let mut id: Option<String> = None;
    let mut name: Option<String> = None;
    let mut instrument: Option<InstrumentKind> = None;
    let mut midi_channel: u8 = 0;
    let mut has_midi_channel = false;
    let mut gain_db: f64 = 0.0;
    let mut has_gain_db = false;
    let mut pan: f64 = 0.0;
    let mut mute: bool = false;
    let mut solo: bool = false;
    let mut fx = TrackFxConfig::default();
    let mut clips: Vec<StudioClip> = Vec::new();

    for (key, val) in entries {
        match key.as_str() {
            "id" => id = Some(as_str(val, "track.id")?.to_string()),
            "name" => name = Some(as_str(val, "track.name")?.to_string()),
            "instrument" => {
                instrument = Some(InstrumentKind::from_str_name(as_str(
                    val,
                    "track.instrument",
                )?)?)
            }
            "midi_channel" | "midiChannel" => {
                set_alias_flag(&mut has_midi_channel, "midiChannel", "midi_channel")?;
                midi_channel = as_u8(val, "track.midi_channel")?;
            }
            "gain_db" | "gainDb" => {
                set_alias_flag(&mut has_gain_db, "gainDb", "gain_db")?;
                gain_db = as_f64(val, "track.gain_db")?;
            }
            "pan" => pan = as_f64(val, "track.pan")?,
            "mute" => mute = as_bool(val, "track.mute")?,
            "solo" => solo = as_bool(val, "track.solo")?,
            "fx" => fx = decode_fx(as_object(val, "track.fx")?)?,
            "clips" => {
                let items = as_array(val, "track.clips")?;
                clips = Vec::with_capacity(items.len().min(64));
                for item in items {
                    clips.push(decode_clip(as_object(item, "clip")?)?);
                }
            }
            other => {
                return Err(StudioError::JsonSyntax(format!(
                    "unknown TrackSpec key '{other}'"
                )))
            }
        }
    }

    Ok(TrackSpec {
        id: id.ok_or_else(|| StudioError::JsonSyntax("track missing 'id'".to_string()))?,
        name: name.ok_or_else(|| StudioError::JsonSyntax("track missing 'name'".to_string()))?,
        instrument: instrument
            .ok_or_else(|| StudioError::JsonSyntax("track missing 'instrument'".to_string()))?,
        midi_channel,
        gain_db,
        pan,
        mute,
        solo,
        fx,
        clips,
    })
}

fn decode_fx(entries: &[(String, JsonValue)]) -> Result<TrackFxConfig, StudioError> {
    let mut fx = TrackFxConfig::default();
    let mut seen = [false; 10];
    for (key, val) in entries {
        match key.as_str() {
            "eq_low_gain_db" | "eqLowGainDb" => {
                set_alias_flag(&mut seen[0], "eqLowGainDb", "eq_low_gain_db")?;
                fx.eq_low_gain_db = as_f64(val, "fx.eq_low_gain_db")?;
            }
            "eq_mid_gain_db" | "eqMidGainDb" => {
                set_alias_flag(&mut seen[1], "eqMidGainDb", "eq_mid_gain_db")?;
                fx.eq_mid_gain_db = as_f64(val, "fx.eq_mid_gain_db")?;
            }
            "eq_high_gain_db" | "eqHighGainDb" => {
                set_alias_flag(&mut seen[2], "eqHighGainDb", "eq_high_gain_db")?;
                fx.eq_high_gain_db = as_f64(val, "fx.eq_high_gain_db")?;
            }
            "comp_threshold_db" | "compThresholdDb" => {
                set_alias_flag(&mut seen[3], "compThresholdDb", "comp_threshold_db")?;
                fx.comp_threshold_db = as_f64(val, "fx.comp_threshold_db")?;
            }
            "comp_ratio" | "compRatio" => {
                set_alias_flag(&mut seen[4], "compRatio", "comp_ratio")?;
                fx.comp_ratio = as_f64(val, "fx.comp_ratio")?;
            }
            "delay_mix" | "delayMix" => {
                set_alias_flag(&mut seen[5], "delayMix", "delay_mix")?;
                fx.delay_mix = as_f64(val, "fx.delay_mix")?;
            }
            "delay_seconds" | "delaySeconds" => {
                set_alias_flag(&mut seen[6], "delaySeconds", "delay_seconds")?;
                fx.delay_seconds = as_f64(val, "fx.delay_seconds")?;
            }
            "delay_feedback" | "delayFeedback" => {
                set_alias_flag(&mut seen[7], "delayFeedback", "delay_feedback")?;
                fx.delay_feedback = as_f64(val, "fx.delay_feedback")?;
            }
            "reverb_mix" | "reverbMix" => {
                set_alias_flag(&mut seen[8], "reverbMix", "reverb_mix")?;
                fx.reverb_mix = as_f64(val, "fx.reverb_mix")?;
            }
            "reverb_rt60" | "reverbRt60" => {
                set_alias_flag(&mut seen[9], "reverbRt60", "reverb_rt60")?;
                fx.reverb_rt60 = as_f64(val, "fx.reverb_rt60")?;
            }
            other => {
                return Err(StudioError::JsonSyntax(format!(
                    "unknown TrackFxConfig key '{other}'"
                )))
            }
        }
    }
    Ok(fx)
}

fn decode_clip(entries: &[(String, JsonValue)]) -> Result<StudioClip, StudioError> {
    let mut id: Option<String> = None;
    let mut start_tick: Option<u64> = None;
    let mut duration_ticks: Option<u64> = None;
    let mut notes: Vec<StudioNote> = Vec::new();
    let mut bols: Option<String> = None;

    for (key, val) in entries {
        match key.as_str() {
            "id" => id = Some(as_str(val, "clip.id")?.to_string()),
            "start_tick" | "startTick" => {
                if start_tick.is_some() {
                    return Err(StudioError::JsonSyntax(
                        "conflicting alias keys 'startTick' and 'start_tick'".to_string(),
                    ));
                }
                start_tick = Some(as_u64(val, "clip.start_tick")?);
            }
            "duration_ticks" | "durationTicks" => {
                if duration_ticks.is_some() {
                    return Err(StudioError::JsonSyntax(
                        "conflicting alias keys 'durationTicks' and 'duration_ticks'".to_string(),
                    ));
                }
                duration_ticks = Some(as_u64(val, "clip.duration_ticks")?);
            }
            "notes" => {
                let items = as_array(val, "clip.notes")?;
                notes = Vec::with_capacity(items.len().min(64));
                for item in items {
                    notes.push(decode_note(as_object(item, "note")?)?);
                }
            }
            "bols" => match val {
                JsonValue::Null => bols = None,
                JsonValue::String(s) => bols = Some(s.clone()),
                _ => {
                    return Err(StudioError::JsonSyntax(
                        "clip.bols must be a JSON string or null".to_string(),
                    ))
                }
            },
            other => {
                return Err(StudioError::JsonSyntax(format!(
                    "unknown StudioClip key '{other}'"
                )))
            }
        }
    }

    Ok(StudioClip {
        id: id.ok_or_else(|| StudioError::JsonSyntax("clip missing 'id'".to_string()))?,
        start_tick: start_tick
            .ok_or_else(|| StudioError::JsonSyntax("clip missing 'start_tick'".to_string()))?,
        duration_ticks: duration_ticks.ok_or_else(|| {
            StudioError::JsonSyntax("clip missing 'duration_ticks'".to_string())
        })?,
        notes,
        bols,
    })
}

fn decode_note(entries: &[(String, JsonValue)]) -> Result<StudioNote, StudioError> {
    let mut start_tick: Option<u64> = None;
    let mut duration_ticks: Option<u64> = None;
    let mut note: Option<u8> = None;
    let mut velocity: Option<u8> = None;
    let mut pitch_bend_cents: f64 = 0.0;
    let mut has_pitch_bend = false;

    for (key, val) in entries {
        match key.as_str() {
            "start_tick" | "startTick" => {
                if start_tick.is_some() {
                    return Err(StudioError::JsonSyntax(
                        "conflicting alias keys 'startTick' and 'start_tick'".to_string(),
                    ));
                }
                start_tick = Some(as_u64(val, "note.start_tick")?);
            }
            "duration_ticks" | "durationTicks" => {
                if duration_ticks.is_some() {
                    return Err(StudioError::JsonSyntax(
                        "conflicting alias keys 'durationTicks' and 'duration_ticks'".to_string(),
                    ));
                }
                duration_ticks = Some(as_u64(val, "note.duration_ticks")?);
            }
            "note" => note = Some(as_u8(val, "note.note")?),
            "velocity" => velocity = Some(as_u8(val, "note.velocity")?),
            "pitch_bend_cents" | "pitchBendCents" => {
                set_alias_flag(&mut has_pitch_bend, "pitchBendCents", "pitch_bend_cents")?;
                pitch_bend_cents = as_f64(val, "note.pitch_bend_cents")?;
            }
            other => {
                return Err(StudioError::JsonSyntax(format!(
                    "unknown StudioNote key '{other}'"
                )))
            }
        }
    }

    Ok(StudioNote {
        start_tick: start_tick
            .ok_or_else(|| StudioError::JsonSyntax("note missing 'start_tick'".to_string()))?,
        duration_ticks: duration_ticks.ok_or_else(|| {
            StudioError::JsonSyntax("note missing 'duration_ticks'".to_string())
        })?,
        note: note.ok_or_else(|| StudioError::JsonSyntax("note missing 'note'".to_string()))?,
        velocity: velocity
            .ok_or_else(|| StudioError::JsonSyntax("note missing 'velocity'".to_string()))?,
        pitch_bend_cents,
    })
}

// ============================================================================
// Deterministic Canonical JSON Serializer
// ============================================================================

fn push_checked(out: &mut String, s: &str) -> Result<(), StudioError> {
    if out.len().saturating_add(s.len()) > MAX_PROJECT_BYTES {
        return Err(StudioError::LimitExceeded(format!(
            "serialized JSON exceeds MAX_PROJECT_BYTES ({MAX_PROJECT_BYTES})"
        )));
    }
    out.push_str(s);
    Ok(())
}

fn write_json_str(out: &mut String, s: &str) -> Result<(), StudioError> {
    push_checked(out, "\"")?;
    for ch in s.chars() {
        match ch {
            '"' => push_checked(out, "\\\"")?,
            '\\' => push_checked(out, "\\\\")?,
            c if c.is_control() => {
                let code = c as u32;
                if code <= 0xFFFF {
                    let formatted = format!("\\u{:04X}", code);
                    push_checked(out, &formatted)?;
                } else {
                    return Err(StudioError::InvalidParameter(
                        "non-BMP control character cannot be serialized".to_string(),
                    ));
                }
            }
            c => {
                let mut enc = [0u8; 4];
                push_checked(out, c.encode_utf8(&mut enc))?;
            }
        }
    }
    push_checked(out, "\"")
}

fn write_json_f64(out: &mut String, v: f64) -> Result<(), StudioError> {
    if !v.is_finite() {
        return Err(StudioError::NonFinite(
            "cannot serialize non-finite float to JSON".to_string(),
        ));
    }
    let clean = flush_denormal_unchecked(v);
    let mut tmp = String::new();
    let _ = write!(tmp, "{clean}");
    push_checked(out, &tmp)
}

fn write_project(project: &StudioProject, out: &mut String) -> Result<(), StudioError> {
    push_checked(out, "{\"id\":")?;
    write_json_str(out, &project.id)?;
    push_checked(out, ",\"name\":")?;
    write_json_str(out, &project.name)?;
    push_checked(out, ",\"sample_rate_hz\":")?;
    write_json_f64(out, project.sample_rate_hz)?;
    push_checked(out, ",\"tempo_bpm\":")?;
    write_json_f64(out, project.tempo_bpm)?;
    push_checked(out, &format!(",\"ppqn\":{}", project.ppqn))?;
    push_checked(
        out,
        &format!(
            ",\"time_sig_num\":{},\"time_sig_den\":{}",
            project.time_sig_num, project.time_sig_den
        ),
    )?;
    push_checked(out, ",\"tracks\":[")?;
    for (idx, track) in project.tracks.iter().enumerate() {
        if idx > 0 {
            push_checked(out, ",")?;
        }
        write_track(track, out)?;
    }
    push_checked(out, "]}")
}

fn write_track(track: &TrackSpec, out: &mut String) -> Result<(), StudioError> {
    push_checked(out, "{\"id\":")?;
    write_json_str(out, &track.id)?;
    push_checked(out, ",\"name\":")?;
    write_json_str(out, &track.name)?;
    push_checked(out, ",\"instrument\":")?;
    write_json_str(out, track.instrument.as_str())?;
    push_checked(out, &format!(",\"midi_channel\":{}", track.midi_channel))?;
    push_checked(out, ",\"gain_db\":")?;
    write_json_f64(out, track.gain_db)?;
    push_checked(out, ",\"pan\":")?;
    write_json_f64(out, track.pan)?;
    push_checked(
        out,
        &format!(",\"mute\":{},\"solo\":{},\"fx\":", track.mute, track.solo),
    )?;
    write_fx(&track.fx, out)?;
    push_checked(out, ",\"clips\":[")?;
    for (idx, clip) in track.clips.iter().enumerate() {
        if idx > 0 {
            push_checked(out, ",")?;
        }
        write_clip(clip, out)?;
    }
    push_checked(out, "]}")
}

fn write_fx(fx: &TrackFxConfig, out: &mut String) -> Result<(), StudioError> {
    push_checked(out, "{\"eq_low_gain_db\":")?;
    write_json_f64(out, fx.eq_low_gain_db)?;
    push_checked(out, ",\"eq_mid_gain_db\":")?;
    write_json_f64(out, fx.eq_mid_gain_db)?;
    push_checked(out, ",\"eq_high_gain_db\":")?;
    write_json_f64(out, fx.eq_high_gain_db)?;
    push_checked(out, ",\"comp_threshold_db\":")?;
    write_json_f64(out, fx.comp_threshold_db)?;
    push_checked(out, ",\"comp_ratio\":")?;
    write_json_f64(out, fx.comp_ratio)?;
    push_checked(out, ",\"delay_mix\":")?;
    write_json_f64(out, fx.delay_mix)?;
    push_checked(out, ",\"delay_seconds\":")?;
    write_json_f64(out, fx.delay_seconds)?;
    push_checked(out, ",\"delay_feedback\":")?;
    write_json_f64(out, fx.delay_feedback)?;
    push_checked(out, ",\"reverb_mix\":")?;
    write_json_f64(out, fx.reverb_mix)?;
    push_checked(out, ",\"reverb_rt60\":")?;
    write_json_f64(out, fx.reverb_rt60)?;
    push_checked(out, "}")
}

fn write_clip(clip: &StudioClip, out: &mut String) -> Result<(), StudioError> {
    push_checked(out, "{\"id\":")?;
    write_json_str(out, &clip.id)?;
    push_checked(
        out,
        &format!(
            ",\"start_tick\":{},\"duration_ticks\":{}",
            clip.start_tick, clip.duration_ticks
        ),
    )?;
    push_checked(out, ",\"notes\":[")?;
    for (idx, note) in clip.notes.iter().enumerate() {
        if idx > 0 {
            push_checked(out, ",")?;
        }
        write_note(note, out)?;
    }
    push_checked(out, "],\"bols\":")?;
    match &clip.bols {
        Some(b) => write_json_str(out, b)?,
        None => push_checked(out, "null")?,
    }
    push_checked(out, "}")
}

fn write_note(note: &StudioNote, out: &mut String) -> Result<(), StudioError> {
    push_checked(
        out,
        &format!(
            "{{\"start_tick\":{},\"duration_ticks\":{},\"note\":{},\"velocity\":{},\"pitch_bend_cents\":",
            note.start_tick, note.duration_ticks, note.note, note.velocity
        ),
    )?;
    write_json_f64(out, note.pitch_bend_cents)?;
    push_checked(out, "}")
}
