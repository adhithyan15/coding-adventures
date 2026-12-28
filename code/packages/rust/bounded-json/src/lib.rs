//! Zero-dependency bounded RFC 8259 parsing for hostile protocol inputs.

#![forbid(unsafe_code)]
#![deny(missing_docs)]

use std::fmt::{self, Display, Formatter};

mod convert;

pub use convert::{ConvertError, JsonConvert};

/// Default maximum number of nested arrays and objects.
pub const DEFAULT_MAX_DEPTH: usize = 128;

/// One JSON number after exact lexical validation.
///
/// Canonical form: each numeric value has exactly ONE representation.
/// [`JsonNumber::UInteger`] holds ONLY integers past `i64::MAX`
/// (the parser tries `i64` first; [`JsonValue::from`] canonicalizes
/// small `u64` down to [`JsonNumber::Integer`]). Derived `PartialEq`
/// is therefore numerically sound — no dual-representation footgun.
#[derive(Clone, Debug, PartialEq)]
pub enum JsonNumber {
    /// Integer representable as an `i64`.
    Integer(i64),
    /// Integer past `i64::MAX` (never holds a smaller value).
    UInteger(u64),
    /// Finite number requiring an exponent or fractional representation.
    Float(f64),
}

/// One parsed JSON value.
#[derive(Clone, Debug, PartialEq)]
pub enum JsonValue {
    /// Source-ordered object members; duplicate names are intentionally retained.
    Object(Vec<(String, JsonValue)>),
    /// Ordered array members.
    Array(Vec<JsonValue>),
    /// Decoded Unicode string.
    String(String),
    /// Exact integer or finite floating-point number.
    Number(JsonNumber),
    /// Boolean value.
    Bool(bool),
    /// Null value.
    Null,
}

/// Closed serialization failure class.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum JsonSerializeErrorKind {
    /// An array or object exceeded the caller's nesting bound.
    DepthLimit,
    /// A floating-point value was NaN or infinite and has no JSON form.
    NonFiniteNumber,
}

/// Input-free JSON serialization error.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct JsonSerializeError {
    kind: JsonSerializeErrorKind,
}

impl JsonSerializeError {
    /// Return the closed failure class.
    pub const fn kind(&self) -> JsonSerializeErrorKind {
        self.kind
    }
}

impl Display for JsonSerializeError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        write!(formatter, "json serialization {:?}", self.kind)
    }
}

impl std::error::Error for JsonSerializeError {}

/// Serialize one JSON value with [`DEFAULT_MAX_DEPTH`].
pub fn serialize(value: &JsonValue) -> Result<String, JsonSerializeError> {
    serialize_with_depth_limit(value, DEFAULT_MAX_DEPTH)
}

/// Serialize one JSON value while rejecting arrays/objects deeper than
/// `max_depth`.
///
/// `max_depth == 0` permits scalar roots and rejects every container. Object
/// order and duplicate member names are preserved exactly.
pub fn serialize_with_depth_limit(
    value: &JsonValue,
    max_depth: usize,
) -> Result<String, JsonSerializeError> {
    let mut output = String::new();
    write_value(value, 0, max_depth, &mut output)?;
    Ok(output)
}

fn write_value(
    value: &JsonValue,
    depth: usize,
    max_depth: usize,
    output: &mut String,
) -> Result<(), JsonSerializeError> {
    match value {
        JsonValue::Object(members) => {
            enter_serialized_container(depth, max_depth)?;
            output.push('{');
            for (index, (name, member)) in members.iter().enumerate() {
                if index != 0 {
                    output.push(',');
                }
                write_string(name, output);
                output.push(':');
                write_value(member, depth + 1, max_depth, output)?;
            }
            output.push('}');
        }
        JsonValue::Array(values) => {
            enter_serialized_container(depth, max_depth)?;
            output.push('[');
            for (index, member) in values.iter().enumerate() {
                if index != 0 {
                    output.push(',');
                }
                write_value(member, depth + 1, max_depth, output)?;
            }
            output.push(']');
        }
        JsonValue::String(value) => write_string(value, output),
        JsonValue::Number(JsonNumber::Integer(value)) => output.push_str(&value.to_string()),
        JsonValue::Number(JsonNumber::UInteger(value)) => output.push_str(&value.to_string()),
        JsonValue::Number(JsonNumber::Float(value)) => {
            if !value.is_finite() {
                return Err(JsonSerializeError {
                    kind: JsonSerializeErrorKind::NonFiniteNumber,
                });
            }
            let mut rendered = value.to_string();
            if !rendered
                .bytes()
                .any(|byte| matches!(byte, b'.' | b'e' | b'E'))
            {
                rendered.push_str(".0");
            }
            output.push_str(&rendered);
        }
        JsonValue::Bool(true) => output.push_str("true"),
        JsonValue::Bool(false) => output.push_str("false"),
        JsonValue::Null => output.push_str("null"),
    }
    Ok(())
}

fn enter_serialized_container(depth: usize, max_depth: usize) -> Result<(), JsonSerializeError> {
    if depth >= max_depth {
        Err(JsonSerializeError {
            kind: JsonSerializeErrorKind::DepthLimit,
        })
    } else {
        Ok(())
    }
}

fn write_string(value: &str, output: &mut String) {
    const HEX: &[u8; 16] = b"0123456789abcdef";

    output.push('"');
    for character in value.chars() {
        match character {
            '"' => output.push_str("\\\""),
            '\\' => output.push_str("\\\\"),
            '\u{0008}' => output.push_str("\\b"),
            '\u{000c}' => output.push_str("\\f"),
            '\n' => output.push_str("\\n"),
            '\r' => output.push_str("\\r"),
            '\t' => output.push_str("\\t"),
            '\u{0000}'..='\u{001f}' => {
                let code = character as usize;
                output.push_str("\\u00");
                output.push(char::from(HEX[code >> 4]));
                output.push(char::from(HEX[code & 0x0f]));
            }
            _ => output.push(character),
        }
    }
    output.push('"');
}

/// Closed parse failure class.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum JsonErrorKind {
    /// Input ended before the current value was complete.
    UnexpectedEnd,
    /// The next byte was not valid in the current grammar position.
    UnexpectedToken,
    /// A string contained an invalid escape, control byte, or surrogate.
    InvalidString,
    /// A number violated RFC 8259 grammar or exceeded supported representation.
    InvalidNumber,
    /// Array/object nesting exceeded the caller's bound.
    DepthLimit,
    /// Non-whitespace input remained after the first value.
    TrailingData,
}

/// Input-free parse error with a byte offset and closed class.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct JsonError {
    kind: JsonErrorKind,
    offset: usize,
}

impl JsonError {
    /// Return the closed failure class.
    pub const fn kind(&self) -> JsonErrorKind {
        self.kind
    }

    /// Return the byte offset at which parsing stopped.
    pub const fn offset(&self) -> usize {
        self.offset
    }
}

impl Display for JsonError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        write!(
            formatter,
            "json parse {:?} at byte {}",
            self.kind, self.offset
        )
    }
}

impl std::error::Error for JsonError {}

/// Parse one JSON value with [`DEFAULT_MAX_DEPTH`].
pub fn parse(input: &str) -> Result<JsonValue, JsonError> {
    parse_with_depth_limit(input, DEFAULT_MAX_DEPTH)
}

/// Parse one JSON value while rejecting arrays/objects deeper than `max_depth`.
///
/// `max_depth == 0` permits scalar roots and rejects every container.
pub fn parse_with_depth_limit(input: &str, max_depth: usize) -> Result<JsonValue, JsonError> {
    let mut parser = Parser {
        input,
        bytes: input.as_bytes(),
        position: 0,
        max_depth,
    };
    parser.skip_whitespace();
    let value = parser.parse_value(0)?;
    parser.skip_whitespace();
    if parser.position != parser.bytes.len() {
        return Err(parser.error(JsonErrorKind::TrailingData));
    }
    Ok(value)
}

struct Parser<'a> {
    input: &'a str,
    bytes: &'a [u8],
    position: usize,
    max_depth: usize,
}

impl Parser<'_> {
    fn parse_value(&mut self, depth: usize) -> Result<JsonValue, JsonError> {
        self.skip_whitespace();
        match self.peek() {
            Some(b'{') => self.parse_object(depth),
            Some(b'[') => self.parse_array(depth),
            Some(b'"') => self.parse_string().map(JsonValue::String),
            Some(b't') => {
                self.consume_literal(b"true")?;
                Ok(JsonValue::Bool(true))
            }
            Some(b'f') => {
                self.consume_literal(b"false")?;
                Ok(JsonValue::Bool(false))
            }
            Some(b'n') => {
                self.consume_literal(b"null")?;
                Ok(JsonValue::Null)
            }
            Some(b'-' | b'0'..=b'9') => self.parse_number().map(JsonValue::Number),
            Some(_) => Err(self.error(JsonErrorKind::UnexpectedToken)),
            None => Err(self.error(JsonErrorKind::UnexpectedEnd)),
        }
    }

    fn parse_object(&mut self, depth: usize) -> Result<JsonValue, JsonError> {
        self.enter_container(depth)?;
        self.position += 1;
        self.skip_whitespace();
        let mut members = Vec::new();
        if self.consume_if(b'}') {
            return Ok(JsonValue::Object(members));
        }
        loop {
            if self.peek() != Some(b'"') {
                return Err(self.error(self.end_or(JsonErrorKind::UnexpectedToken)));
            }
            let name = self.parse_string()?;
            self.skip_whitespace();
            self.expect(b':')?;
            self.position += 1;
            let value = self.parse_value(depth + 1)?;
            members.push((name, value));
            self.skip_whitespace();
            if self.consume_if(b'}') {
                break;
            }
            self.expect(b',')?;
            self.position += 1;
            self.skip_whitespace();
        }
        Ok(JsonValue::Object(members))
    }

    fn parse_array(&mut self, depth: usize) -> Result<JsonValue, JsonError> {
        self.enter_container(depth)?;
        self.position += 1;
        self.skip_whitespace();
        let mut values = Vec::new();
        if self.consume_if(b']') {
            return Ok(JsonValue::Array(values));
        }
        loop {
            values.push(self.parse_value(depth + 1)?);
            self.skip_whitespace();
            if self.consume_if(b']') {
                break;
            }
            self.expect(b',')?;
            self.position += 1;
            self.skip_whitespace();
        }
        Ok(JsonValue::Array(values))
    }

    fn enter_container(&self, depth: usize) -> Result<(), JsonError> {
        if depth >= self.max_depth {
            Err(self.error(JsonErrorKind::DepthLimit))
        } else {
            Ok(())
        }
    }

    fn parse_string(&mut self) -> Result<String, JsonError> {
        self.expect(b'"')?;
        self.position += 1;
        let mut output = String::new();
        let mut segment_start = self.position;
        loop {
            let Some(byte) = self.peek() else {
                return Err(self.error(JsonErrorKind::UnexpectedEnd));
            };
            match byte {
                b'"' => {
                    output.push_str(&self.input[segment_start..self.position]);
                    self.position += 1;
                    return Ok(output);
                }
                b'\\' => {
                    output.push_str(&self.input[segment_start..self.position]);
                    self.position += 1;
                    self.parse_escape(&mut output)?;
                    segment_start = self.position;
                }
                0x00..=0x1f => return Err(self.error(JsonErrorKind::InvalidString)),
                _ => self.position += 1,
            }
        }
    }

    fn parse_escape(&mut self, output: &mut String) -> Result<(), JsonError> {
        let Some(byte) = self.peek() else {
            return Err(self.error(JsonErrorKind::UnexpectedEnd));
        };
        self.position += 1;
        match byte {
            b'"' => output.push('"'),
            b'\\' => output.push('\\'),
            b'/' => output.push('/'),
            b'b' => output.push('\u{0008}'),
            b'f' => output.push('\u{000c}'),
            b'n' => output.push('\n'),
            b'r' => output.push('\r'),
            b't' => output.push('\t'),
            b'u' => {
                let high = self.parse_hex_quad()?;
                let code_point = if (0xd800..=0xdbff).contains(&high) {
                    if self.bytes.get(self.position..self.position + 2) != Some(b"\\u") {
                        return Err(self.error(JsonErrorKind::InvalidString));
                    }
                    self.position += 2;
                    let low = self.parse_hex_quad()?;
                    if !(0xdc00..=0xdfff).contains(&low) {
                        return Err(self.error(JsonErrorKind::InvalidString));
                    }
                    0x10000 + ((u32::from(high) - 0xd800) << 10) + (u32::from(low) - 0xdc00)
                } else if (0xdc00..=0xdfff).contains(&high) {
                    return Err(self.error(JsonErrorKind::InvalidString));
                } else {
                    u32::from(high)
                };
                output.push(
                    char::from_u32(code_point)
                        .ok_or_else(|| self.error(JsonErrorKind::InvalidString))?,
                );
            }
            _ => return Err(self.error(JsonErrorKind::InvalidString)),
        }
        Ok(())
    }

    fn parse_hex_quad(&mut self) -> Result<u16, JsonError> {
        let end = self
            .position
            .checked_add(4)
            .ok_or_else(|| self.error(JsonErrorKind::InvalidString))?;
        let Some(bytes) = self.bytes.get(self.position..end) else {
            return Err(self.error(JsonErrorKind::UnexpectedEnd));
        };
        let mut value = 0_u16;
        for byte in bytes {
            value = value
                .checked_mul(16)
                .and_then(|current| hex_value(*byte).map(|digit| current + u16::from(digit)))
                .ok_or_else(|| self.error(JsonErrorKind::InvalidString))?;
        }
        self.position = end;
        Ok(value)
    }

    fn parse_number(&mut self) -> Result<JsonNumber, JsonError> {
        let start = self.position;
        if self.consume_if(b'-') && self.peek().is_none() {
            return Err(self.error(JsonErrorKind::UnexpectedEnd));
        }
        match self.peek() {
            Some(b'0') => {
                self.position += 1;
                if matches!(self.peek(), Some(b'0'..=b'9')) {
                    return Err(self.error(JsonErrorKind::InvalidNumber));
                }
            }
            Some(b'1'..=b'9') => self.consume_digits(),
            Some(_) => return Err(self.error(JsonErrorKind::InvalidNumber)),
            None => return Err(self.error(JsonErrorKind::UnexpectedEnd)),
        }
        let mut fractional = false;
        if self.consume_if(b'.') {
            fractional = true;
            if !matches!(self.peek(), Some(b'0'..=b'9')) {
                return Err(self.error(self.end_or(JsonErrorKind::InvalidNumber)));
            }
            self.consume_digits();
        }
        if matches!(self.peek(), Some(b'e' | b'E')) {
            fractional = true;
            self.position += 1;
            if matches!(self.peek(), Some(b'+' | b'-')) {
                self.position += 1;
            }
            if !matches!(self.peek(), Some(b'0'..=b'9')) {
                return Err(self.error(self.end_or(JsonErrorKind::InvalidNumber)));
            }
            self.consume_digits();
        }
        let source = &self.input[start..self.position];
        if fractional {
            let value = source
                .parse::<f64>()
                .map_err(|_| self.error(JsonErrorKind::InvalidNumber))?;
            if !value.is_finite() {
                return Err(self.error(JsonErrorKind::InvalidNumber));
            }
            Ok(JsonNumber::Float(value))
        } else if let Ok(value) = source.parse::<i64>() {
            Ok(JsonNumber::Integer(value))
        } else {
            // `i64` failed: a leading `-` can never be `u64` (the
            // `u64` parse rejects it), so only genuinely big positive
            // integers land here — canonical by construction.
            source
                .parse::<u64>()
                .map(JsonNumber::UInteger)
                .map_err(|_| self.error(JsonErrorKind::InvalidNumber))
        }
    }

    fn consume_digits(&mut self) {
        while matches!(self.peek(), Some(b'0'..=b'9')) {
            self.position += 1;
        }
    }

    fn consume_literal(&mut self, literal: &[u8]) -> Result<(), JsonError> {
        let end = self
            .position
            .checked_add(literal.len())
            .ok_or_else(|| self.error(JsonErrorKind::UnexpectedEnd))?;
        match self.bytes.get(self.position..end) {
            Some(found) if found == literal => {
                self.position = end;
                Ok(())
            }
            Some(_) => Err(self.error(JsonErrorKind::UnexpectedToken)),
            None => Err(self.error(JsonErrorKind::UnexpectedEnd)),
        }
    }

    fn skip_whitespace(&mut self) {
        while matches!(self.peek(), Some(b' ' | b'\t' | b'\n' | b'\r')) {
            self.position += 1;
        }
    }

    fn expect(&self, expected: u8) -> Result<(), JsonError> {
        match self.peek() {
            Some(found) if found == expected => Ok(()),
            Some(_) => Err(self.error(JsonErrorKind::UnexpectedToken)),
            None => Err(self.error(JsonErrorKind::UnexpectedEnd)),
        }
    }

    fn consume_if(&mut self, expected: u8) -> bool {
        if self.peek() == Some(expected) {
            self.position += 1;
            true
        } else {
            false
        }
    }

    fn peek(&self) -> Option<u8> {
        self.bytes.get(self.position).copied()
    }

    fn end_or(&self, other: JsonErrorKind) -> JsonErrorKind {
        if self.position == self.bytes.len() {
            JsonErrorKind::UnexpectedEnd
        } else {
            other
        }
    }

    const fn error(&self, kind: JsonErrorKind) -> JsonError {
        JsonError {
            kind,
            offset: self.position,
        }
    }
}

fn hex_value(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

// ---------------------------------------------------------------------------
// Value accessors, construction, and writer output (serde-migration API)
// ---------------------------------------------------------------------------

impl JsonValue {
    /// Look up an object member by name. Returns the LAST occurrence
    /// (serde `Map` parity: duplicate names collapse last-wins there;
    /// this type retains them, so readers must pick one — last).
    /// Returns `None` for non-objects and absent names.
    pub fn get(&self, key: &str) -> Option<&JsonValue> {
        match self {
            JsonValue::Object(members) => {
                members.iter().rev().find(|(k, _)| k == key).map(|(_, v)| v)
            }
            _ => None,
        }
    }

    /// Remove the LAST occurrence of an object member, returning it.
    /// Returns `None` for non-objects and absent names. Earlier
    /// duplicates survive (call repeatedly to drain all).
    pub fn remove(&mut self, key: &str) -> Option<JsonValue> {
        match self {
            JsonValue::Object(members) => members
                .iter()
                .rposition(|(k, _)| k == key)
                .map(|i| members.remove(i).1),
            _ => None,
        }
    }

    /// Borrow the string, if this value is one (`serde_json` parity).
    pub fn as_str(&self) -> Option<&str> {
        match self {
            JsonValue::String(value) => Some(value),
            _ => None,
        }
    }

    /// Read the integer, if this value is one that fits (`serde_json`
    /// parity: floats never read as integers). Canonical inputs keep
    /// `UInteger` past `i64::MAX`, but a hand-built small `UInteger`
    /// still reads — the conversion decides, not the arm.
    pub fn as_i64(&self) -> Option<i64> {
        match self {
            JsonValue::Number(JsonNumber::Integer(value)) => Some(*value),
            JsonValue::Number(JsonNumber::UInteger(value)) => i64::try_from(*value).ok(),
            _ => None,
        }
    }

    /// Read the unsigned integer, if this value is one that fits
    /// (`serde_json` parity: negatives and floats read as `None`).
    pub fn as_u64(&self) -> Option<u64> {
        match self {
            JsonValue::Number(JsonNumber::Integer(value)) => u64::try_from(*value).ok(),
            JsonValue::Number(JsonNumber::UInteger(value)) => Some(*value),
            _ => None,
        }
    }

    /// Read the number as `f64`, widening integers (`serde_json`
    /// parity). Past 2^53 the result is the nearest `f64` — same
    /// rounding `serde_json` performs.
    pub fn as_f64(&self) -> Option<f64> {
        match self {
            JsonValue::Number(JsonNumber::Integer(value)) => Some(*value as f64),
            JsonValue::Number(JsonNumber::UInteger(value)) => Some(*value as f64),
            JsonValue::Number(JsonNumber::Float(value)) => Some(*value),
            _ => None,
        }
    }

    /// Read the boolean, if this value is one (`serde_json` parity).
    pub fn as_bool(&self) -> Option<bool> {
        match self {
            JsonValue::Bool(value) => Some(*value),
            _ => None,
        }
    }

    /// Borrow the array members, if this value is one (`serde_json`
    /// parity). Index into the slice instead of `value[i]`: there is
    /// deliberately no panicking `Index` impl.
    pub fn as_array(&self) -> Option<&Vec<JsonValue>> {
        match self {
            JsonValue::Array(values) => Some(values),
            _ => None,
        }
    }

    /// Borrow the object members in source order, if this value is
    /// one (`serde_json` parity on shape; duplicates retained —
    /// use [`JsonValue::get`] for last-wins lookup).
    pub fn as_object(&self) -> Option<&Vec<(String, JsonValue)>> {
        match self {
            JsonValue::Object(members) => Some(members),
            _ => None,
        }
    }

    /// Whether this value is null (`serde_json` parity).
    pub fn is_null(&self) -> bool {
        matches!(self, JsonValue::Null)
    }
}

impl From<String> for JsonValue {
    fn from(value: String) -> Self {
        JsonValue::String(value)
    }
}

impl From<&str> for JsonValue {
    fn from(value: &str) -> Self {
        JsonValue::String(value.to_string())
    }
}

impl From<bool> for JsonValue {
    fn from(value: bool) -> Self {
        JsonValue::Bool(value)
    }
}

impl From<i64> for JsonValue {
    fn from(value: i64) -> Self {
        JsonValue::Number(JsonNumber::Integer(value))
    }
}

impl From<i32> for JsonValue {
    fn from(value: i32) -> Self {
        JsonValue::Number(JsonNumber::Integer(i64::from(value)))
    }
}

impl From<i16> for JsonValue {
    fn from(value: i16) -> Self {
        JsonValue::Number(JsonNumber::Integer(i64::from(value)))
    }
}

impl From<i8> for JsonValue {
    fn from(value: i8) -> Self {
        JsonValue::Number(JsonNumber::Integer(i64::from(value)))
    }
}

impl From<u16> for JsonValue {
    fn from(value: u16) -> Self {
        JsonValue::Number(JsonNumber::Integer(i64::from(value)))
    }
}

impl From<u8> for JsonValue {
    fn from(value: u8) -> Self {
        JsonValue::Number(JsonNumber::Integer(i64::from(value)))
    }
}

impl From<u32> for JsonValue {
    fn from(value: u32) -> Self {
        JsonValue::Number(JsonNumber::Integer(i64::from(value)))
    }
}

impl From<u64> for JsonValue {
    fn from(value: u64) -> Self {
        // Canonical: small values fold to `Integer` (one
        // representation per value keeps derived `PartialEq`
        // numerically sound); only past-`i64::MAX` values take the
        // `UInteger` arm (serde-removal spec P3 verdict).
        if value <= i64::MAX as u64 {
            JsonValue::Number(JsonNumber::Integer(value as i64))
        } else {
            JsonValue::Number(JsonNumber::UInteger(value))
        }
    }
}

impl From<usize> for JsonValue {
    fn from(value: usize) -> Self {
        JsonValue::from(value as u64)
    }
}

impl From<f64> for JsonValue {
    fn from(value: f64) -> Self {
        // Non-finite values are representable here but fail CLOSED at
        // emit time (`NonFiniteNumber`) — unlike `serde_json::json!`,
        // which silently maps them to null.
        JsonValue::Number(JsonNumber::Float(value))
    }
}

impl From<f32> for JsonValue {
    fn from(value: f32) -> Self {
        JsonValue::from(f64::from(value))
    }
}

impl From<JsonNumber> for JsonValue {
    fn from(value: JsonNumber) -> Self {
        JsonValue::Number(value)
    }
}

impl<T> From<Vec<T>> for JsonValue
where
    T: Into<JsonValue>,
{
    fn from(values: Vec<T>) -> Self {
        JsonValue::Array(values.into_iter().map(Into::into).collect())
    }
}

impl<T> From<Option<T>> for JsonValue
where
    T: Into<JsonValue>,
{
    fn from(value: Option<T>) -> Self {
        match value {
            Some(inner) => inner.into(),
            None => JsonValue::Null,
        }
    }
}

impl<T> From<Vec<(String, T)>> for JsonValue
where
    T: Into<JsonValue>,
{
    fn from(members: Vec<(String, T)>) -> Self {
        JsonValue::Object(members.into_iter().map(|(k, v)| (k, v.into())).collect())
    }
}

/// Construct a [`JsonValue`] from a JSON literal with interpolations.
///
/// Mirrors `serde_json::json!` (same name on purpose: migrations are
/// a mechanical path swap). Every interpolated expression converts
/// through `Into<JsonValue>`; object keys must be string literals or
/// expressions evaluating to strings. Trailing commas allowed.
/// Two deliberate divergences: non-finite floats stay
/// representable and fail closed at emit time (serde maps them to
/// null), and duplicate keys are retained (this type's standing
/// rule) instead of collapsing. One shared limitation: unsuffixed
/// integer literals fall back to `i32`, so literals past
/// `i32::MAX` must carry a suffix (`json!(7u64)`); `serde_json`
/// behaves the same way.
///
/// ```rust
/// use coding_adventures_bounded_json::{json, JsonValue};
/// let id = 7u32;
/// let v = json!({"id": id, "tags": ["a", "b"], "meta": {"n": null}});
/// assert!(matches!(v, JsonValue::Object(_)));
/// ```
#[macro_export]
macro_rules! json {
    (null) => {
        $crate::JsonValue::Null
    };
    (true) => {
        $crate::JsonValue::Bool(true)
    };
    (false) => {
        $crate::JsonValue::Bool(false)
    };
    ([$($item:tt)*]) => {
        $crate::JsonValue::Array($crate::json_array!([$($item)*]))
    };
    ({$($kv:tt)*}) => {
        $crate::JsonValue::Object($crate::json_object!({$($kv)*}))
    };
    ($other:expr) => {
        $crate::JsonValue::from($other)
    };
}

/// Build the member vec for [`json!`] objects (internal). Group
/// arms precede the expression arm (ordered choice: nested literals
/// parse as JSON, everything else as Rust).
#[macro_export]
#[doc(hidden)]
macro_rules! json_object {
    ({}) => {
        ::std::vec::Vec::new()
    };
    ({$($rest:tt)+}) => {{
        let mut members = ::std::vec::Vec::new();
        $crate::json_object_inner!(members, $($rest)*);
        members
    }};
}

/// One `key : value` pair per expansion (internal). Arms are
/// ordered: groups, then `null`, then arbitrary expressions (which
/// cover all literals). A captured `:expr` cannot re-match the
/// `null` arm (fragment-comparison rule), so `null` needs its own
/// arms here rather than routing through [`json!`]. There is
/// deliberately no `:literal` arm: `-x` would partially match it
/// and fail fatally instead of falling through to `:expr`.
#[macro_export]
#[doc(hidden)]
macro_rules! json_object_inner {
    ($members:ident,) => {};
    ($members:ident) => {};
    ($members:ident, $key:tt : [$($arr:tt)*] $(, $($rest:tt)*)?) => {
        $members.push((
            ::std::string::ToString::to_string(&$crate::json_key!($key)),
            $crate::JsonValue::Array($crate::json_array!([$($arr)*])),
        ));
        $($crate::json_object_inner!($members, $($rest)*);)?
    };
    ($members:ident, $key:tt : {$($obj:tt)*} $(, $($rest:tt)*)?) => {
        $members.push((
            ::std::string::ToString::to_string(&$crate::json_key!($key)),
            $crate::JsonValue::Object($crate::json_object!({$($obj)*})),
        ));
        $($crate::json_object_inner!($members, $($rest)*);)?
    };
    ($members:ident, $key:tt : null $(, $($rest:tt)*)?) => {
        $members.push((
            ::std::string::ToString::to_string(&$crate::json_key!($key)),
            $crate::JsonValue::Null,
        ));
        $($crate::json_object_inner!($members, $($rest)*);)?
    };
    ($members:ident, $key:tt : $value:expr $(, $($rest:tt)*)?) => {
        $members.push((
            ::std::string::ToString::to_string(&$crate::json_key!($key)),
            $crate::JsonValue::from($value),
        ));
        $($crate::json_object_inner!($members, $($rest)*);)?
    };
}

/// Build the element vec for [`json!`] arrays (internal).
#[macro_export]
#[doc(hidden)]
macro_rules! json_array {
    ([]) => {
        ::std::vec::Vec::new()
    };
    ([$($rest:tt)+]) => {{
        let mut items = ::std::vec::Vec::new();
        $crate::json_array_inner!(items, $($rest)*);
        items
    }};
}

/// One element per expansion (internal). Same ordering rule as
/// [`json_object_inner`]: groups, `null`, then expressions.
#[macro_export]
#[doc(hidden)]
macro_rules! json_array_inner {
    ($items:ident,) => {};
    ($items:ident) => {};
    ($items:ident, [$($arr:tt)*] $(, $($rest:tt)*)?) => {
        $items.push($crate::JsonValue::Array($crate::json_array!([$($arr)*])));
        $($crate::json_array_inner!($items, $($rest)*);)?
    };
    ($items:ident, {$($obj:tt)*} $(, $($rest:tt)*)?) => {
        $items.push($crate::JsonValue::Object($crate::json_object!({$($obj)*})));
        $($crate::json_array_inner!($items, $($rest)*);)?
    };
    ($items:ident, null $(, $($rest:tt)*)?) => {
        $items.push($crate::JsonValue::Null);
        $($crate::json_array_inner!($items, $($rest)*);)?
    };
    ($items:ident, $value:expr $(, $($rest:tt)*)?) => {
        $items.push($crate::JsonValue::from($value));
        $($crate::json_array_inner!($items, $($rest)*);)?
    };
}

/// Accept a string literal or an arbitrary key expression (internal).
#[macro_export]
#[doc(hidden)]
macro_rules! json_key {
    ($key:literal) => {
        $key
    };
    ($key:expr) => {
        $key
    };
}

/// Serialize one JSON value into a writer with [`DEFAULT_MAX_DEPTH`].
/// Exists for the `serde_json::to_writer` call sites (7 files); the
/// implementation serializes to a `String` first (bounded by the same
/// depth limit), so writer errors and serialization errors stay
/// distinct in the return type.
pub fn serialize_to_writer<W: std::io::Write>(
    value: &JsonValue,
    writer: &mut W,
) -> Result<(), SerializeOrIoError> {
    let text = serialize(value).map_err(SerializeOrIoError::Serialize)?;
    writer
        .write_all(text.as_bytes())
        .map_err(SerializeOrIoError::Io)
}

/// Either side of [`serialize_to_writer`] can fail; callers match on
/// which one instead of losing the distinction in a string.
#[derive(Debug)]
pub enum SerializeOrIoError {
    /// The value exceeded the depth bound or held a non-finite float.
    Serialize(JsonSerializeError),
    /// The writer failed.
    Io(std::io::Error),
}

impl Display for SerializeOrIoError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        match self {
            SerializeOrIoError::Serialize(e) => write!(formatter, "{e}"),
            SerializeOrIoError::Io(e) => write!(formatter, "json write: {e}"),
        }
    }
}

impl std::error::Error for SerializeOrIoError {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn serializes_every_value_shape_and_preserves_duplicate_members() {
        let value = JsonValue::Object(vec![
            ("a".to_owned(), JsonValue::Number(JsonNumber::Integer(1))),
            (
                "a".to_owned(),
                JsonValue::Number(JsonNumber::Float(-2_500.0)),
            ),
            (
                "v".to_owned(),
                JsonValue::Array(vec![
                    JsonValue::Bool(true),
                    JsonValue::Bool(false),
                    JsonValue::Null,
                    JsonValue::String("x".to_owned()),
                ]),
            ),
        ]);

        let encoded = serialize(&value).unwrap();
        assert_eq!(encoded, r#"{"a":1,"a":-2500.0,"v":[true,false,null,"x"]}"#);
        assert_eq!(parse(&encoded).unwrap(), value);
    }

    #[test]
    fn serialization_escapes_controls_and_preserves_unicode() {
        let value = JsonValue::String(
            "quote \" slash \\ / controls \u{0000}\u{0008}\u{000c}\n\r\t café λ 🚀".to_owned(),
        );
        let encoded = serialize(&value).unwrap();

        assert_eq!(
            encoded,
            r#""quote \" slash \\ / controls \u0000\b\f\n\r\t café λ 🚀""#
        );
        assert_eq!(parse(&encoded).unwrap(), value);
    }

    #[test]
    fn serialization_rejects_non_finite_numbers_without_value_text() {
        for value in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
            let error = serialize(&JsonValue::Number(JsonNumber::Float(value))).unwrap_err();
            assert_eq!(error.kind(), JsonSerializeErrorKind::NonFiniteNumber);
            let rendered = format!("{error:?} {error}");
            assert!(!rendered.contains("NaN"));
            assert!(!rendered.contains("inf"));
        }
    }

    #[test]
    fn serialization_depth_limit_matches_parser_depth_limit() {
        let value = JsonValue::Array(vec![JsonValue::Array(vec![JsonValue::Number(
            JsonNumber::Integer(0),
        )])]);
        assert_eq!(
            serialize_with_depth_limit(&value, 1).unwrap_err().kind(),
            JsonSerializeErrorKind::DepthLimit
        );
        let encoded = serialize_with_depth_limit(&value, 2).unwrap();
        assert!(parse_with_depth_limit(&encoded, 2).is_ok());
        assert_eq!(
            serialize_with_depth_limit(&JsonValue::Null, 0).unwrap(),
            "null"
        );
    }

    #[test]
    fn parses_every_value_shape_and_preserves_duplicate_members() {
        assert_eq!(
            parse(r#"{"a":1,"a":-2.5e+3,"v":[true,false,null,"x"]}"#).unwrap(),
            JsonValue::Object(vec![
                ("a".to_owned(), JsonValue::Number(JsonNumber::Integer(1))),
                (
                    "a".to_owned(),
                    JsonValue::Number(JsonNumber::Float(-2_500.0)),
                ),
                (
                    "v".to_owned(),
                    JsonValue::Array(vec![
                        JsonValue::Bool(true),
                        JsonValue::Bool(false),
                        JsonValue::Null,
                        JsonValue::String("x".to_owned()),
                    ]),
                ),
            ])
        );
    }

    #[test]
    fn strings_decode_unicode_and_reject_invalid_sequences() {
        assert_eq!(
            parse(r#""plain café \\ \" \/ \b \f \n \r \t \u03bb \ud83d\ude80""#).unwrap(),
            JsonValue::String("plain café \\ \" / \u{0008} \u{000c} \n \r \t λ 🚀".to_owned())
        );
        for invalid in [r#""\x""#, r#""\ud800""#, r#""\udc00""#, "\"line\nfeed\""] {
            assert!(matches!(
                parse(invalid),
                Err(JsonError {
                    kind: JsonErrorKind::InvalidString | JsonErrorKind::UnexpectedEnd,
                    ..
                })
            ));
        }
    }

    #[test]
    fn exact_number_grammar_rejects_extensions_and_overflow() {
        for invalid in ["01", "-", "1.", "1e", "+1", "NaN", "1e9999"] {
            assert!(parse(invalid).is_err(), "accepted {invalid}");
        }
        assert_eq!(
            parse("-0").unwrap(),
            JsonValue::Number(JsonNumber::Integer(0))
        );
    }

    #[test]
    fn depth_is_rejected_before_unbounded_recursion() {
        assert_eq!(
            parse_with_depth_limit("[[[0]]]", 2).unwrap_err().kind(),
            JsonErrorKind::DepthLimit
        );
        assert!(parse_with_depth_limit("[[0]]", 2).is_ok());
        let hostile = format!("{}0{}", "[".repeat(100_000), "]".repeat(100_000));
        assert_eq!(
            parse_with_depth_limit(&hostile, 64).unwrap_err().kind(),
            JsonErrorKind::DepthLimit
        );
    }

    #[test]
    fn malformed_structure_and_trailing_data_are_closed() {
        for invalid in ["", "[", "[1,]", "{\"a\"}", "{\"a\":1,}", "true false"] {
            assert!(parse(invalid).is_err(), "accepted {invalid}");
        }
        assert_eq!(
            parse("true false").unwrap_err().kind(),
            JsonErrorKind::TrailingData
        );
    }

    #[test]
    fn errors_never_copy_source_text() {
        let secret = "{\"access_token\":\"top-secret\",}";
        let error = parse(secret).unwrap_err();
        let rendered = format!("{error:?} {error}");
        assert!(!rendered.contains("top-secret"));
        assert!(error.offset() < secret.len());
    }

    #[test]
    fn accessors_read_last_and_remove_last() {
        let mut v = parse(r#"{"a": 1, "a": 2, "b": true}"#).unwrap();
        assert_eq!(v.get("a"), Some(&JsonValue::Number(JsonNumber::Integer(2))));
        assert_eq!(v.get("b"), Some(&JsonValue::Bool(true)));
        assert_eq!(v.get("zzz"), None);
        assert_eq!(JsonValue::Null.get("a"), None);
        assert_eq!(
            v.remove("a"),
            Some(JsonValue::Number(JsonNumber::Integer(2)))
        );
        // Earlier duplicate survives.
        assert_eq!(v.get("a"), Some(&JsonValue::Number(JsonNumber::Integer(1))));
        assert_eq!(v.remove("zzz"), None);
        assert_eq!(JsonValue::Bool(false).remove("a"), None);
    }

    #[test]
    fn from_impls_cover_json_scalars_and_containers() {
        assert_eq!(JsonValue::from("s"), JsonValue::String("s".to_string()));
        assert_eq!(
            JsonValue::from(String::from("o")),
            JsonValue::String("o".to_string())
        );
        assert_eq!(JsonValue::from(true), JsonValue::Bool(true));
        assert_eq!(
            JsonValue::from(-7i64),
            JsonValue::Number(JsonNumber::Integer(-7))
        );
        assert_eq!(
            JsonValue::from(7i32),
            JsonValue::Number(JsonNumber::Integer(7))
        );
        assert_eq!(
            JsonValue::from(7u32),
            JsonValue::Number(JsonNumber::Integer(7))
        );
        assert_eq!(
            JsonValue::from(u64::from(u32::MAX) + 1),
            JsonValue::Number(JsonNumber::Integer(4294967296))
        );
        // Past i64::MAX the UInteger arm wins (P3 verdict: exact,
        // canonical — the old nearest-f64 rule died with it).
        assert_eq!(
            JsonValue::from(u64::MAX),
            JsonValue::Number(JsonNumber::UInteger(u64::MAX))
        );
        assert_eq!(
            JsonValue::from(i64::MAX as u64),
            JsonValue::Number(JsonNumber::Integer(i64::MAX))
        );
        assert_eq!(
            JsonValue::from(i64::MAX as u64 + 1),
            JsonValue::Number(JsonNumber::UInteger(i64::MAX as u64 + 1))
        );
        assert_eq!(
            JsonValue::from(0.5f64),
            JsonValue::Number(JsonNumber::Float(0.5))
        );
        assert_eq!(
            JsonValue::from(vec![1i32, 2]),
            JsonValue::Array(vec![
                JsonValue::Number(JsonNumber::Integer(1)),
                JsonValue::Number(JsonNumber::Integer(2)),
            ])
        );
        assert_eq!(JsonValue::from(Option::<String>::None), JsonValue::Null);
        assert_eq!(
            JsonValue::from(Some("x")),
            JsonValue::String("x".to_string())
        );
        assert_eq!(
            JsonValue::from(vec![("k".to_string(), 1i32)]),
            JsonValue::Object(vec![(
                "k".to_string(),
                JsonValue::Number(JsonNumber::Integer(1))
            )])
        );
    }

    #[test]
    fn json_macro_covers_literal_shapes_and_interpolation() {
        assert_eq!(json!(null), JsonValue::Null);
        assert_eq!(json!(true), JsonValue::Bool(true));
        assert_eq!(json!(false), JsonValue::Bool(false));
        assert_eq!(json!(42), JsonValue::Number(JsonNumber::Integer(42)));
        assert_eq!(json!(-1), JsonValue::Number(JsonNumber::Integer(-1)));
        assert_eq!(json!(0.5), JsonValue::Number(JsonNumber::Float(0.5)));
        assert_eq!(json!("s"), JsonValue::String("s".to_string()));
        assert_eq!(json!([]), JsonValue::Array(vec![]));
        assert_eq!(json!({}), JsonValue::Object(vec![]));
        // Nesting, trailing commas, mixed shapes.
        let v = json!({
            "a": [1, {"b": true},],
            "c": {"d": [{"e": null}]},
        });
        assert_eq!(
            v.get("a").and_then(|a| match a {
                JsonValue::Array(items) => Some(items.len()),
                _ => None,
            }),
            Some(2)
        );
        assert_eq!(
            serialize(&v).unwrap(),
            r#"{"a":[1,{"b":true}],"c":{"d":[{"e":null}]}}"#
        );
        // Interpolations: calls, binops, method chains, vars.
        let n = 6;
        let v = json!({
            "call": n.to_string(),
            "binop": n + 1,
            "neg": -n,
            "var": n,
            "vec": vec![n, n],
            "opt": Some(n),
            "none": Option::<i32>::None,
        });
        assert_eq!(
            serialize(&v).unwrap(),
            r#"{"call":"6","binop":7,"neg":-6,"var":6,"vec":[6,6],"opt":6,"none":null}"#
        );
        // Duplicate keys retained (standing rule).
        let v = json!({"a": 1, "a": 2});
        assert_eq!(
            v,
            JsonValue::Object(vec![
                ("a".to_string(), JsonValue::Number(JsonNumber::Integer(1))),
                ("a".to_string(), JsonValue::Number(JsonNumber::Integer(2))),
            ])
        );
        // Non-finite stays representable, fails closed at emit.
        let v = json!(f64::NAN);
        assert!(matches!(v, JsonValue::Number(JsonNumber::Float(f)) if f.is_nan()));
        assert_eq!(
            serialize(&v).unwrap_err().kind(),
            JsonSerializeErrorKind::NonFiniteNumber
        );
    }

    #[test]
    fn writer_distinguishes_serialize_and_io_failures() {
        let mut ok = Vec::new();
        serialize_to_writer(&json!({"a": [1, true]}), &mut ok).unwrap();
        assert_eq!(ok, br#"{"a":[1,true]}"#);
        // Serialize side: non-finite float.
        let mut sink = Vec::new();
        let err = serialize_to_writer(&JsonValue::from(f64::INFINITY), &mut sink).unwrap_err();
        assert!(matches!(
            err,
            SerializeOrIoError::Serialize(JsonSerializeError { .. })
        ));
        // Io side: a writer that always fails.
        struct FailWriter;
        impl std::io::Write for FailWriter {
            fn write(&mut self, _: &[u8]) -> std::io::Result<usize> {
                Err(std::io::Error::other("boom"))
            }
            fn flush(&mut self) -> std::io::Result<()> {
                Ok(())
            }
        }
        let mut fail = FailWriter;
        let err = serialize_to_writer(&json!(1), &mut fail).unwrap_err();
        assert!(matches!(err, SerializeOrIoError::Io(_)));
        assert!(format!("{err}").contains("boom"));
    }

    #[test]
    fn big_integers_parse_exact_past_i64_max() {
        assert_eq!(
            parse("9223372036854775807").unwrap(),
            JsonValue::Number(JsonNumber::Integer(i64::MAX))
        );
        assert_eq!(
            parse("9223372036854775808").unwrap(),
            JsonValue::Number(JsonNumber::UInteger(i64::MAX as u64 + 1))
        );
        assert_eq!(
            parse("18446744073709551615").unwrap(),
            JsonValue::Number(JsonNumber::UInteger(u64::MAX))
        );
        // Past u64::MAX still rejects; negatives never take the
        // UInteger arm.
        assert!(parse("18446744073709551616").is_err());
        assert!(parse("-9223372036854775809").is_err());
        assert_eq!(
            parse("-9223372036854775808").unwrap(),
            JsonValue::Number(JsonNumber::Integer(i64::MIN))
        );
    }

    #[test]
    fn uintegers_emit_verbatim_and_round_trip() {
        let big = JsonValue::Number(JsonNumber::UInteger(u64::MAX));
        assert_eq!(serialize(&big).unwrap(), "18446744073709551615");
        assert_eq!(parse(&serialize(&big).unwrap()).unwrap(), big);
    }

    #[test]
    fn readers_cover_every_shape_totally() {
        let obj = parse(
            r#"{"s":"x","i":-7,"u":18446744073709551615,"f":1.5,"b":true,"n":null,"a":[1],"o":{}}"#,
        )
        .unwrap();
        assert_eq!(obj.get("s").unwrap().as_str(), Some("x"));
        assert_eq!(obj.get("s").unwrap().as_i64(), None);
        let i = obj.get("i").unwrap();
        assert_eq!(i.as_i64(), Some(-7));
        assert_eq!(i.as_u64(), None);
        assert_eq!(i.as_f64(), Some(-7.0));
        let u = obj.get("u").unwrap();
        assert_eq!(u.as_u64(), Some(u64::MAX));
        assert_eq!(u.as_i64(), None);
        assert_eq!(u.as_f64(), Some(u64::MAX as f64));
        assert_eq!(obj.get("f").unwrap().as_f64(), Some(1.5));
        assert_eq!(obj.get("f").unwrap().as_i64(), None);
        assert_eq!(obj.get("b").unwrap().as_bool(), Some(true));
        assert!(obj.get("n").unwrap().is_null());
        assert!(!obj.get("b").unwrap().is_null());
        assert_eq!(obj.get("a").unwrap().as_array().unwrap().len(), 1);
        assert_eq!(obj.get("o").unwrap().as_object().unwrap().len(), 0);
        assert_eq!(obj.get("missing"), None);
        assert_eq!(obj.as_str(), None);
        // A hand-built small UInteger still reads: the conversion
        // decides, not the arm.
        let small = JsonValue::Number(JsonNumber::UInteger(5));
        assert_eq!(small.as_i64(), Some(5));
        assert_eq!(small.as_u64(), Some(5));
    }

    #[test]
    fn one_value_one_representation() {
        // Canonical form: every construction path agrees, so derived
        // PartialEq is numerically sound.
        let five = JsonValue::Number(JsonNumber::Integer(5));
        assert_eq!(parse("5").unwrap(), five);
        assert_eq!(JsonValue::from(5u8), five);
        assert_eq!(JsonValue::from(5u64), five);
        assert_eq!(JsonValue::from(5i64), five);
        let big = JsonValue::Number(JsonNumber::UInteger(u64::MAX));
        assert_eq!(parse("18446744073709551615").unwrap(), big);
        assert_eq!(JsonValue::from(u64::MAX), big);
    }
}
