//! # Minimal Bounded JSON Parser & Serializer
//!
//! Zero third-party dependencies: implements recursive descent JSON parsing
//! and canonical indented serialization using standard library Rust only.

#![deny(unsafe_code)]

use std::collections::BTreeMap;
use std::fmt;

/// Maximum allowed JSON nesting depth to prevent stack overflow DoS.
pub const MAX_JSON_DEPTH: usize = 64;

#[derive(Clone, Debug, PartialEq)]
pub enum JsonValue {
    Null,
    Bool(bool),
    Number(f64),
    String(String),
    Array(Vec<JsonValue>),
    Object(BTreeMap<String, JsonValue>),
    /// A parsed number whose integral-looking `f64` value lost decimal detail.
    ///
    /// The payload is opaque so callers cannot inject arbitrary text into JSON
    /// serialization. The parser and checked typed integer factory construct it.
    InexactNumber(InexactNumber),
}

/// Exact integer token retained when its `f64` view would serialize differently.
///
/// The private fields prevent constructing an unchecked raw JSON token outside
/// this module while still allowing serializers to preserve the parsed value.
#[derive(Clone, Debug, PartialEq)]
pub struct InexactNumber {
    value: f64,
    raw: String,
}

impl InexactNumber {
    /// Returns the floating-point value used by generic metric consumers.
    pub fn as_f64(&self) -> f64 {
        self.value
    }

    /// Returns the original numeric token for lossless JSON serialization.
    pub fn raw_token(&self) -> &str {
        &self.raw
    }
}

impl JsonValue {
    /// Construct a JSON integer without losing any bits of a `u64` value.
    ///
    /// Values that round-trip through the legacy `f64` representation keep the
    /// `Number` variant. Larger values retain their canonical decimal token so
    /// serialization cannot round them into an accepted count.
    pub fn from_u64(value: u64) -> Self {
        let raw = value.to_string();
        let number = value as f64;
        if format!("{number:.0}") == raw {
            JsonValue::Number(number)
        } else {
            JsonValue::InexactNumber(InexactNumber {
                value: number,
                raw,
            })
        }
    }

    pub fn as_str(&self) -> Option<&str> {
        match self {
            JsonValue::String(s) => Some(s.as_str()),
            _ => None,
        }
    }

    pub fn as_i64(&self) -> Option<i64> {
        match self {
            JsonValue::Number(n) => {
                // `i64::MAX as f64` rounds up to 2^63, so the upper bound is
                // exclusive. The lower bound -2^63 is exactly representable.
                if n.fract() == 0.0 && *n >= (i64::MIN as f64) && *n < 9_223_372_036_854_775_808.0 {
                    Some(*n as i64)
                } else {
                    None
                }
            }
            JsonValue::InexactNumber(number) => exact_i64_from_decimal(&number.raw),
            _ => None,
        }
    }

    /// Returns a number as `f64`, preserving the existing float view for
    /// ordinary metrics even when the source token also needs exact retention.
    pub fn as_f64(&self) -> Option<f64> {
        match self {
            JsonValue::Number(n) => Some(*n),
            JsonValue::InexactNumber(number) => Some(number.value),
            _ => None,
        }
    }

    pub fn as_u32(&self) -> Option<u32> {
        self.as_i64().and_then(|v| u32::try_from(v).ok())
    }

    pub fn as_bool(&self) -> Option<bool> {
        match self {
            JsonValue::Bool(b) => Some(*b),
            _ => None,
        }
    }

    pub fn as_array(&self) -> Option<&[JsonValue]> {
        match self {
            JsonValue::Array(a) => Some(a.as_slice()),
            _ => None,
        }
    }

    pub fn as_object(&self) -> Option<&BTreeMap<String, JsonValue>> {
        match self {
            JsonValue::Object(o) => Some(o),
            _ => None,
        }
    }

    pub fn get(&self, key: &str) -> Option<&JsonValue> {
        self.as_object().and_then(|o| o.get(key))
    }

    pub fn parse(input: &str) -> Result<Self, String> {
        let mut parser = JsonParser::new(input);
        let val = parser.parse_value(0)?;
        parser.skip_whitespace();
        if parser.pos < parser.chars.len() {
            return Err(format!(
                "unexpected trailing character at offset {}",
                parser.pos
            ));
        }
        Ok(val)
    }

    pub fn to_pretty_string(&self, indent: usize) -> String {
        let mut out = String::new();
        self.format_pretty(&mut out, 0, indent);
        out
    }

    fn format_pretty(&self, out: &mut String, depth: usize, indent: usize) {
        match self {
            JsonValue::Null => out.push_str("null"),
            JsonValue::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
            JsonValue::Number(n) => {
                if n.fract() == 0.0 {
                    out.push_str(&format!("{:.0}", n));
                } else {
                    out.push_str(&format!("{}", n));
                }
            }
            JsonValue::InexactNumber(number) => out.push_str(&number.raw),
            JsonValue::String(s) => {
                out.push('"');
                for c in s.chars() {
                    match c {
                        '"' => out.push_str("\\\""),
                        '\\' => out.push_str("\\\\"),
                        '\n' => out.push_str("\\n"),
                        '\r' => out.push_str("\\r"),
                        '\t' => out.push_str("\\t"),
                        c if (c as u32) <= 0x1f => {
                            out.push_str(&format!("\\u{:04x}", c as u32));
                        }
                        other => out.push(other),
                    }
                }
                out.push('"');
            }
            JsonValue::Array(arr) => {
                if arr.is_empty() {
                    out.push_str("[]");
                    return;
                }
                out.push_str("[\n");
                let pad = " ".repeat((depth + 1) * indent);
                for (i, item) in arr.iter().enumerate() {
                    out.push_str(&pad);
                    item.format_pretty(out, depth + 1, indent);
                    if i + 1 < arr.len() {
                        out.push(',');
                    }
                    out.push('\n');
                }
                out.push_str(&" ".repeat(depth * indent));
                out.push(']');
            }
            JsonValue::Object(obj) => {
                if obj.is_empty() {
                    out.push_str("{}");
                    return;
                }
                out.push_str("{\n");
                let pad = " ".repeat((depth + 1) * indent);
                let count = obj.len();
                for (i, (k, v)) in obj.iter().enumerate() {
                    out.push_str(&pad);
                    out.push('"');
                    out.push_str(k);
                    out.push_str("\": ");
                    v.format_pretty(out, depth + 1, indent);
                    if i + 1 < count {
                        out.push(',');
                    }
                    out.push('\n');
                }
                out.push_str(&" ".repeat(depth * indent));
                out.push('}');
            }
        }
    }
}

impl fmt::Display for JsonValue {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.to_pretty_string(2))
    }
}

/// A normalized decimal coefficient and base-10 scale. `digits` has neither
/// leading nor trailing zeroes, so even huge exponent forms stay compact.
struct DecimalParts {
    negative: bool,
    digits: Vec<u8>,
    scale: i128,
}

/// Split a decimal token without creating exponent-sized strings.
///
/// The explicit exponent is saturated only beyond the token length plus 1024.
/// That leaves enough headroom for the decimal point and every coefficient
/// zero to cancel the exponent, while still making any larger exponent
/// unambiguously outside the bounded comparisons below.
fn decimal_parts(raw: &str) -> DecimalParts {
    let (negative, unsigned) = match raw.strip_prefix('-') {
        Some(value) => (true, value),
        None => (false, raw),
    };
    let exponent_at = unsigned.find(['e', 'E']);
    let (mantissa, exponent_text) = match exponent_at {
        Some(index) => (&unsigned[..index], Some(&unsigned[index + 1..])),
        None => (unsigned, None),
    };

    let exponent_limit = i128::try_from(raw.len())
        .unwrap_or(i128::MAX - 1024)
        .saturating_add(1024);
    let exponent = exponent_text.map_or(0, |text| {
        let (exponent_negative, digits) = match text.strip_prefix('-') {
            Some(value) => (true, value),
            None => (false, text.strip_prefix('+').unwrap_or(text)),
        };
        let mut magnitude = 0i128;
        for digit in digits.bytes() {
            magnitude = magnitude
                .saturating_mul(10)
                .saturating_add(i128::from(digit - b'0'))
                .min(exponent_limit);
        }
        if exponent_negative {
            -magnitude
        } else {
            magnitude
        }
    });

    let fractional_digits = mantissa
        .find('.')
        .map_or(0usize, |point| mantissa.len() - point - 1);
    let coefficient: Vec<u8> = mantissa.bytes().filter(u8::is_ascii_digit).collect();
    let first_nonzero = coefficient.iter().position(|digit| *digit != b'0');
    let Some(first_nonzero) = first_nonzero else {
        return DecimalParts {
            negative,
            digits: Vec::new(),
            scale: 0,
        };
    };
    let last_nonzero = coefficient
        .iter()
        .rposition(|digit| *digit != b'0')
        .expect("first nonzero digit guarantees a last nonzero digit");
    let digits = coefficient[first_nonzero..=last_nonzero].to_vec();
    let trailing_zeroes = coefficient.len() - last_nonzero - 1;
    let scale = exponent - fractional_digits as i128 + trailing_zeroes as i128;
    DecimalParts {
        negative,
        digits,
        scale,
    }
}

/// Whether the exact decimal token equals the supplied signed integer text.
fn decimal_matches_integer(raw: &str, integer: &str) -> bool {
    let parts = decimal_parts(raw);
    let (integer_negative, integer_digits) = match integer.strip_prefix('-') {
        Some(value) => (true, value),
        None => (false, integer),
    };
    if parts.digits.is_empty() {
        return integer_digits == "0";
    }
    if parts.scale < 0 || parts.negative != integer_negative {
        return false;
    }

    let expected = integer_digits.as_bytes();
    let Some(total_digits) = i128::try_from(parts.digits.len())
        .ok()
        .and_then(|length| length.checked_add(parts.scale))
    else {
        return false;
    };
    if total_digits != expected.len() as i128 {
        return false;
    }
    for (index, digit) in parts.digits.iter().enumerate() {
        if expected.get(index) != Some(digit) {
            return false;
        }
    }
    let zeroes = usize::try_from(parts.scale).expect("scale is bounded by expected length");
    (parts.digits.len()..parts.digits.len() + zeroes)
        .all(|index| expected.get(index) == Some(&b'0'))
}

/// Recover an exact signed 64-bit integer from a decimal token, if it fits.
fn exact_i64_from_decimal(raw: &str) -> Option<i64> {
    let parts = decimal_parts(raw);
    if parts.digits.is_empty() {
        return Some(0);
    }
    if parts.scale < 0 {
        return None;
    }
    let total_digits = i128::try_from(parts.digits.len())
        .ok()?
        .checked_add(parts.scale)?;
    if total_digits > 19 {
        return None;
    }

    let mut magnitude = 0u64;
    for digit in parts.digits {
        magnitude = magnitude
            .checked_mul(10)?
            .checked_add(u64::from(digit - b'0'))?;
    }
    for _ in 0..usize::try_from(parts.scale).ok()? {
        magnitude = magnitude.checked_mul(10)?;
    }
    if parts.negative {
        if magnitude == (i64::MAX as u64) + 1 {
            Some(i64::MIN)
        } else {
            i64::try_from(magnitude).ok().map(|value| -value)
        }
    } else {
        i64::try_from(magnitude).ok()
    }
}

struct JsonParser<'a> {
    chars: Vec<char>,
    pos: usize,
    _phantom: std::marker::PhantomData<&'a str>,
}

impl<'a> JsonParser<'a> {
    fn new(input: &'a str) -> Self {
        Self {
            chars: input.chars().collect(),
            pos: 0,
            _phantom: std::marker::PhantomData,
        }
    }

    fn skip_whitespace(&mut self) {
        while self.pos < self.chars.len() && self.chars[self.pos].is_whitespace() {
            self.pos += 1;
        }
    }

    fn peek(&self) -> Option<char> {
        self.chars.get(self.pos).copied()
    }

    fn advance(&mut self) -> Option<char> {
        let c = self.peek()?;
        self.pos += 1;
        Some(c)
    }

    fn parse_value(&mut self, depth: usize) -> Result<JsonValue, String> {
        if depth > MAX_JSON_DEPTH {
            return Err(format!(
                "JSON nesting depth exceeded maximum ({MAX_JSON_DEPTH})"
            ));
        }
        self.skip_whitespace();
        let c = self
            .peek()
            .ok_or_else(|| "unexpected end of JSON input".to_string())?;

        match c {
            'n' => self.parse_null(),
            't' | 'f' => self.parse_bool(),
            '"' => self.parse_string().map(JsonValue::String),
            '[' => self.parse_array(depth),
            '{' => self.parse_object(depth),
            '-' | '0'..='9' => self.parse_number(),
            other => Err(format!(
                "unexpected character '{other}' at offset {}",
                self.pos
            )),
        }
    }

    fn parse_null(&mut self) -> Result<JsonValue, String> {
        if self.match_keyword("null") {
            Ok(JsonValue::Null)
        } else {
            Err(format!("invalid literal at offset {}", self.pos))
        }
    }

    fn parse_bool(&mut self) -> Result<JsonValue, String> {
        if self.match_keyword("true") {
            Ok(JsonValue::Bool(true))
        } else if self.match_keyword("false") {
            Ok(JsonValue::Bool(false))
        } else {
            Err(format!("invalid boolean at offset {}", self.pos))
        }
    }

    fn match_keyword(&mut self, kw: &str) -> bool {
        let len = kw.chars().count();
        if self.pos + len <= self.chars.len() {
            let slice: String = self.chars[self.pos..self.pos + len].iter().collect();
            if slice == kw {
                self.pos += len;
                return true;
            }
        }
        false
    }

    fn parse_string(&mut self) -> Result<String, String> {
        if self.advance() != Some('"') {
            return Err("expected '\"'".into());
        }
        let mut s = String::new();
        while self.pos < self.chars.len() {
            match self.advance().unwrap() {
                '"' => return Ok(s),
                '\\' => {
                    let esc = self
                        .advance()
                        .ok_or_else(|| "unterminated string escape".to_string())?;
                    match esc {
                        '"' => s.push('"'),
                        '\\' => s.push('\\'),
                        '/' => s.push('/'),
                        'b' => s.push('\x08'),
                        'f' => s.push('\x0c'),
                        'n' => s.push('\n'),
                        'r' => s.push('\r'),
                        't' => s.push('\t'),
                        'u' => {
                            if self.pos + 4 > self.chars.len() {
                                return Err("truncated unicode escape".into());
                            }
                            let hex: String = self.chars[self.pos..self.pos + 4].iter().collect();
                            self.pos += 4;
                            let code = u32::from_str_radix(&hex, 16)
                                .map_err(|e| format!("invalid unicode escape: {e}"))?;
                            let ch = char::from_u32(code)
                                .ok_or_else(|| "invalid codepoint".to_string())?;
                            s.push(ch);
                        }
                        other => return Err(format!("unknown escape '\\{other}'")),
                    }
                }
                c => s.push(c),
            }
        }
        Err("unterminated string".into())
    }

    fn parse_number(&mut self) -> Result<JsonValue, String> {
        let start = self.pos;
        if self.peek() == Some('-') {
            self.advance();
        }
        while let Some('0'..='9') = self.peek() {
            self.advance();
        }
        if self.peek() == Some('.') {
            self.advance();
            while let Some('0'..='9') = self.peek() {
                self.advance();
            }
        }
        if let Some('e' | 'E') = self.peek() {
            self.advance();
            if let Some('+' | '-') = self.peek() {
                self.advance();
            }
            while let Some('0'..='9') = self.peek() {
                self.advance();
            }
        }
        let raw: String = self.chars[start..self.pos].iter().collect();
        let num: f64 = raw
            .parse()
            .map_err(|e| format!("invalid number '{raw}': {e}"))?;
        let retain_exact_token = if num.is_finite() && num.fract() == 0.0 {
            !decimal_matches_integer(&raw, &format!("{num:.0}"))
        } else {
            // A long coefficient and compensating exponent can be an exact
            // small integer even when the host parser overflows it to infinity.
            // Keep the token in that case so typed count readers still see the
            // exact value and the renderer never emits the non-JSON spelling
            // `inf`. Finite non-integer metrics keep the legacy f64 path.
            !num.is_finite() || exact_i64_from_decimal(&raw).is_some()
        };
        if retain_exact_token {
            Ok(JsonValue::InexactNumber(InexactNumber { value: num, raw }))
        } else {
            Ok(JsonValue::Number(num))
        }
    }

    fn parse_array(&mut self, depth: usize) -> Result<JsonValue, String> {
        if self.advance() != Some('[') {
            return Err("expected '['".into());
        }
        self.skip_whitespace();
        let mut items = Vec::new();
        if self.peek() == Some(']') {
            self.advance();
            return Ok(JsonValue::Array(items));
        }

        loop {
            let item = self.parse_value(depth + 1)?;
            items.push(item);
            self.skip_whitespace();
            match self.peek() {
                Some(',') => {
                    self.advance();
                }
                Some(']') => {
                    self.advance();
                    break;
                }
                other => return Err(format!("expected ',' or ']' in array, found {:?}", other)),
            }
        }
        Ok(JsonValue::Array(items))
    }

    fn parse_object(&mut self, depth: usize) -> Result<JsonValue, String> {
        if self.advance() != Some('{') {
            return Err("expected '{'".into());
        }
        self.skip_whitespace();
        let mut map = BTreeMap::new();
        if self.peek() == Some('}') {
            self.advance();
            return Ok(JsonValue::Object(map));
        }

        loop {
            self.skip_whitespace();
            if self.peek() != Some('"') {
                return Err(format!(
                    "expected string key in object at offset {}",
                    self.pos
                ));
            }
            let key = self.parse_string()?;
            self.skip_whitespace();
            if self.advance() != Some(':') {
                return Err(format!("expected ':' after key '{key}'"));
            }
            let val = self.parse_value(depth + 1)?;
            // A duplicate key is ambiguous (parsers disagree on which value
            // wins), so a document containing one is rejected outright.
            if map.insert(key.clone(), val).is_some() {
                return Err(format!("duplicate key '{key}' in object"));
            }
            self.skip_whitespace();
            match self.peek() {
                Some(',') => {
                    self.advance();
                }
                Some('}') => {
                    self.advance();
                    break;
                }
                other => return Err(format!("expected ',' or '}}' in object, found {:?}", other)),
            }
        }
        Ok(JsonValue::Object(map))
    }
}

#[cfg(test)]
mod tests {
    use super::JsonValue;

    #[test]
    fn integral_float_rounding_keeps_the_exact_decimal_token() {
        for raw in ["9007199254740993", "1.0000000000000001", "1e-999"] {
            let value = JsonValue::parse(raw).unwrap();
            assert_eq!(value.to_pretty_string(0), raw);
            assert_eq!(JsonValue::parse(&value.to_pretty_string(0)).unwrap(), value);
        }

        let rounded = JsonValue::parse("9007199254740993").unwrap();
        assert_eq!(rounded.as_i64(), Some(9_007_199_254_740_993));
        assert_eq!(rounded.as_f64(), Some(9_007_199_254_740_992.0));
        assert_eq!(
            JsonValue::parse("1.0000000000000001").unwrap().as_i64(),
            None
        );
        assert_eq!(JsonValue::parse("1e-999").unwrap().as_i64(), None);
    }

    #[test]
    fn exact_integer_decimal_and_exponent_forms_remain_integers() {
        for raw in ["1", "1.0", "1e0", "100e-2", "1.2300e2"] {
            let value = JsonValue::parse(raw).unwrap();
            let expected = if raw == "1.2300e2" { 123 } else { 1 };
            assert_eq!(value.as_i64(), Some(expected), "{raw}");
        }
        assert_eq!(JsonValue::parse("-0.0").unwrap().as_i64(), Some(0));
    }

    #[test]
    fn exact_i64_boundaries_do_not_saturate() {
        assert_eq!(
            JsonValue::parse("9223372036854775807").unwrap().as_i64(),
            Some(i64::MAX)
        );
        assert_eq!(
            JsonValue::parse("9223372036854775808").unwrap().as_i64(),
            None
        );
        assert_eq!(
            JsonValue::parse("-9223372036854775808").unwrap().as_i64(),
            Some(i64::MIN)
        );
        assert_eq!(
            JsonValue::parse("-9223372036854775809").unwrap().as_i64(),
            None
        );
        assert_eq!(
            JsonValue::Number(9_223_372_036_854_775_808.0).as_i64(),
            None
        );
        assert_eq!(
            JsonValue::Number(-9_223_372_036_854_775_808.0).as_i64(),
            Some(i64::MIN)
        );
    }

    #[test]
    fn typed_u64_values_serialize_without_rounding() {
        let cases = [
            (1u64 << 53, Some(1i64 << 53)),
            ((1u64 << 53) + 1, Some((1i64 << 53) + 1)),
            (i64::MAX as u64, Some(i64::MAX)),
            ((i64::MAX as u64) + 1, None),
            (u64::MAX, None),
        ];

        for (integer, expected_i64) in cases {
            let value = JsonValue::from_u64(integer);
            let raw = integer.to_string();
            let rendered = value.to_pretty_string(0);
            assert_eq!(rendered, raw);

            let reparsed = JsonValue::parse(&rendered).unwrap();
            assert_eq!(reparsed.to_pretty_string(0), raw);
            assert_eq!(reparsed.as_i64(), expected_i64);
        }
    }

    #[test]
    fn exponent_cancellation_is_bounded_by_input_not_exponent_size() {
        let with_trailing_zeroes = format!("1{}e-4000", "0".repeat(4000));
        assert_eq!(
            JsonValue::parse(&with_trailing_zeroes).unwrap().as_i64(),
            Some(1)
        );

        let with_fractional_zeroes = format!("0.{}1e4000", "0".repeat(3999));
        assert_eq!(
            JsonValue::parse(&with_fractional_zeroes).unwrap().as_i64(),
            Some(1)
        );

        let overflowing_float = format!("1{}e-999999", "0".repeat(999_999));
        let exact = JsonValue::parse(&overflowing_float).unwrap();
        assert_eq!(exact.as_i64(), Some(1));
        let host_approximation = overflowing_float.parse::<f64>().unwrap();
        assert_eq!(exact.as_f64(), Some(host_approximation));
        let rendered = exact.to_pretty_string(0);
        if host_approximation == 1.0 {
            assert_eq!(rendered, "1");
        } else {
            assert_eq!(rendered, overflowing_float);
        }
        assert_eq!(JsonValue::parse(&rendered).unwrap().as_i64(), Some(1));
    }

    #[test]
    fn zero_extreme_exponents_and_underflow_are_distinguished() {
        let zero = JsonValue::parse("0e-999999999999999999999999999999999999").unwrap();
        assert_eq!(zero.as_i64(), Some(0));
        assert_eq!(zero.as_f64(), Some(0.0));

        for raw in [
            "1e-999999999999999999999999999999999999",
            "-1e-999999999999999999999999999999999999",
        ] {
            let underflow = JsonValue::parse(raw).unwrap();
            assert_eq!(underflow.as_i64(), None);
            assert_eq!(underflow.as_f64(), Some(0.0));
            assert_eq!(underflow.to_pretty_string(0), raw);
        }
    }

    #[test]
    fn ordinary_float_metrics_keep_their_float_view_and_invalid_exponents_reject() {
        let metric = JsonValue::parse("0.125").unwrap();
        assert_eq!(metric.as_f64(), Some(0.125));
        assert_eq!(metric.as_i64(), None);
        assert_eq!(metric.to_pretty_string(0), "0.125");

        assert!(JsonValue::parse("1e").is_err());
        assert!(JsonValue::parse("-").is_err());
    }
}
