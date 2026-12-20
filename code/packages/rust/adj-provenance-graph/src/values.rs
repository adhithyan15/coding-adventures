//! # The deterministic value reader (spec 3.4, check V7)
//!
//! The extractor *points* at bytes such as `0.04 ng/mL` or `5/3/2021`. It
//! never writes a number. This reader turns the cited bytes into a value, and
//! the verifier re-runs it on the span to confirm the recorded value (V7), so
//! a value in a graph is always reproducible from the document.
//!
//! ```text
//!   text            node kind   value
//!   --------------  ----------  -----------------------------------------
//!   0.04 ng/mL      Quantity    quantity(mag "0.04", unit ng_per_ml)
//!   12 ng/L         Quantity    quantity(mag "12",   unit ng_per_l)
//!   2021-05-03      TimeRef     date(2021, 5, 3)
//!   5/3/2021        TimeRef     date(2021, 5, 3)          (US order)
//!   2 days          TimeRef     duration(n "2", unit days)
//! ```
//!
//! It is a hand-written port of the Python reference's regular expressions
//! (`values.py`), written as small scanners because the crate has no regex
//! engine. Each scanner says which pattern it implements. The patterns are
//! unambiguous: a unit never contains a digit or a dot, so there is only one
//! way to split `100mg/dL` into magnitude and unit.
//!
//! Rules that keep it honest:
//!
//! * **Magnitudes stay strings.** `"0.040"` stays `"0.040"`.
//! * **Units come from a table.** An unknown unit is unreadable (V7 fails);
//!   it is never guessed. A task can inject its own reader ([`ValueReader`]).
//! * **Dates are checked against the proleptic Gregorian calendar** (years 1
//!   to 9999, as Python's `datetime.date`). Nothing reads the clock.
//! * **Unreadable is `None`.**

use crate::model::Value;

/// Surface unit (lower-cased) → canonical unit word.
pub const UNITS: [(&str, &str); 12] = [
    ("ng/ml", "ng_per_ml"),
    ("ng/l", "ng_per_l"),
    ("pg/ml", "pg_per_ml"),
    ("ug/l", "ug_per_l"),
    ("mg/dl", "mg_per_dl"),
    ("mg/l", "mg_per_l"),
    ("u/l", "u_per_l"),
    ("iu/l", "iu_per_l"),
    ("%", "percent"),
    ("ms", "ms"),
    ("bpm", "per_min"),
    ("mmhg", "mmhg"),
];

/// Surface duration unit (lower-cased) → canonical unit word.
pub const DURATION_UNITS: [(&str, &str); 8] = [
    ("day", "days"),
    ("days", "days"),
    ("hour", "hours"),
    ("hours", "hours"),
    ("hr", "hours"),
    ("hrs", "hours"),
    ("week", "weeks"),
    ("weeks", "weeks"),
];

/// Reads the value of a value node's span. Injected into the verifier, as in
/// the Python reference, so a task can bring its own unit table.
pub trait ValueReader {
    /// The value of a node of `kind` whose span holds `span_bytes`, or `None`
    /// if the bytes are not a value of that kind.
    fn read_value(&self, kind: &str, span_bytes: &[u8]) -> Option<Value>;
}

/// The reference reader with the reference unit table.
#[derive(Clone, Copy, Debug, Default)]
pub struct DefaultReader;

impl ValueReader for DefaultReader {
    fn read_value(&self, kind: &str, span_bytes: &[u8]) -> Option<Value> {
        read_value(kind, span_bytes)
    }
}

/// Python: `values.read_value`. Bytes that are not UTF-8 are unreadable.
pub fn read_value(kind: &str, span_bytes: &[u8]) -> Option<Value> {
    let text = std::str::from_utf8(span_bytes).ok()?;
    match kind {
        "Quantity" => read_quantity(text),
        "TimeRef" => read_timeref(text),
        _ => None,
    }
}

/// Count leading bytes of `b` (from `at`) satisfying `pred`.
fn run(b: &[u8], at: usize, pred: impl Fn(u8) -> bool) -> usize {
    b[at..].iter().take_while(|c| pred(**c)).count()
}

/// The integer part `(0|[1-9][0-9]{0,max_rest})` at the start of `b`:
/// returns its length, or `None`. A `0` is the whole integer part, so `05`
/// yields length 1 and the caller then finds `5` where it wanted a unit.
fn integer_part(b: &[u8], max_rest: usize) -> Option<usize> {
    match b.first() {
        Some(b'0') => Some(1),
        Some(b'1'..=b'9') => {
            let digits = run(b, 0, |c| c.is_ascii_digit());
            // A longer run of digits cannot fullmatch: the next byte after the
            // allowed digits would have to be a unit letter or a dot.
            if digits > max_rest + 1 {
                None
            } else {
                Some(digits)
            }
        }
        _ => None,
    }
}

/// Python: `_QUANTITY = (0|[1-9][0-9]{0,11})(\.[0-9]{1,12})? ?([A-Za-z%/]{1,8})`,
/// fullmatch, then the unit looked up lower-cased in [`UNITS`].
pub fn read_quantity(text: &str) -> Option<Value> {
    let b = text.as_bytes();
    let int_len = integer_part(b, 11)?;
    let mut at = int_len;
    if b.get(at) == Some(&b'.') {
        let frac = run(b, at + 1, |c| c.is_ascii_digit());
        if frac == 0 || frac > 12 {
            return None;
        }
        at += 1 + frac;
    }
    let mag = &text[..at];
    if b.get(at) == Some(&b' ') {
        at += 1;
    }
    let unit_len = run(b, at, |c| c.is_ascii_alphabetic() || c == b'%' || c == b'/');
    if unit_len == 0 || unit_len > 8 || at + unit_len != b.len() {
        return None;
    }
    let surface = text[at..].to_ascii_lowercase();
    let unit = UNITS.iter().find(|(s, _)| *s == surface)?.1;
    Some(Value::Quantity {
        mag: mag.to_string(),
        unit: unit.to_string(),
    })
}

/// Python: `read_timeref`: ISO date, then US date, then duration.
pub fn read_timeref(text: &str) -> Option<Value> {
    let b = text.as_bytes();
    // _ISO = ([0-9]{4})-([0-9]{2})-([0-9]{2})
    if b.len() == 10
        && b[4] == b'-'
        && b[7] == b'-'
        && [0, 1, 2, 3, 5, 6, 8, 9]
            .iter()
            .all(|i| b[*i].is_ascii_digit())
    {
        return date(num(&b[0..4]), num(&b[5..7]), num(&b[8..10]));
    }
    // _US = ([0-9]{1,2})/([0-9]{1,2})/([0-9]{4})
    if let Some((m, d, y)) = us_date(b) {
        return date(y, m, d);
    }
    // _DURATION = (0|[1-9][0-9]{0,3}) ?([A-Za-z]{2,5}), unit in DURATION_UNITS
    let int_len = integer_part(b, 3)?;
    let mut at = int_len;
    if b.get(at) == Some(&b' ') {
        at += 1;
    }
    let unit_len = run(b, at, |c| c.is_ascii_alphabetic());
    if !(2..=5).contains(&unit_len) || at + unit_len != b.len() {
        return None;
    }
    let surface = text[at..].to_ascii_lowercase();
    let unit = DURATION_UNITS.iter().find(|(s, _)| *s == surface)?.1;
    Some(Value::Duration {
        n: text[..int_len].to_string(),
        unit: unit.to_string(),
    })
}

/// `([0-9]{1,2})/([0-9]{1,2})/([0-9]{4})`, fullmatch → `(month, day, year)`.
fn us_date(b: &[u8]) -> Option<(i64, i64, i64)> {
    let m = run(b, 0, |c| c.is_ascii_digit());
    if !(1..=2).contains(&m) || b.get(m) != Some(&b'/') {
        return None;
    }
    let d = run(b, m + 1, |c| c.is_ascii_digit());
    if !(1..=2).contains(&d) || b.get(m + 1 + d) != Some(&b'/') {
        return None;
    }
    let y_at = m + 1 + d + 1;
    let y = run(b, y_at, |c| c.is_ascii_digit());
    if y != 4 || y_at + y != b.len() {
        return None;
    }
    Some((num(&b[..m]), num(&b[m + 1..m + 1 + d]), num(&b[y_at..])))
}

/// ASCII digits (at most 4 here) → number.
fn num(digits: &[u8]) -> i64 {
    digits
        .iter()
        .fold(0, |acc, c| acc * 10 + i64::from(c - b'0'))
}

/// Python: `_date`: a date value if `datetime.date(y, m, d)` accepts it.
fn date(y: i64, m: i64, d: i64) -> Option<Value> {
    if !(1..=9999).contains(&y) || !(1..=12).contains(&m) || d < 1 || d > days_in_month(y, m) {
        return None;
    }
    Some(Value::Date { y, m, d })
}

/// Days in month `m` of year `y` in the proleptic Gregorian calendar.
///
/// ```text
///   a leap year is divisible by 4, except centuries, except every 400 years:
///   2020 leap, 2021 not, 1900 not, 2000 leap
/// ```
fn days_in_month(y: i64, m: i64) -> i64 {
    let leap = (y % 4 == 0 && y % 100 != 0) || y % 400 == 0;
    match m {
        2 if leap => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn q(mag: &str, unit: &str) -> Option<Value> {
        Some(Value::Quantity {
            mag: mag.into(),
            unit: unit.into(),
        })
    }

    fn dt(y: i64, m: i64, d: i64) -> Option<Value> {
        Some(Value::Date { y, m, d })
    }

    fn du(n: &str, unit: &str) -> Option<Value> {
        Some(Value::Duration {
            n: n.into(),
            unit: unit.into(),
        })
    }

    #[test]
    fn quantities() {
        let cases = [
            ("0.04 ng/mL", q("0.04", "ng_per_ml")),
            ("0.040 ng/mL", q("0.040", "ng_per_ml")),
            ("12 ng/L", q("12", "ng_per_l")),
            ("12ng/L", q("12", "ng_per_l")),
            ("98%", q("98", "percent")),
            ("120 MMHG", q("120", "mmhg")),
            ("70 bpm", q("70", "per_min")),
            (
                "123456789012.123456789012 mg/dL",
                q("123456789012.123456789012", "mg_per_dl"),
            ),
            ("1234567890123 mg/dL", None),   // 13 integer digits
            ("1.1234567890123 mg/dL", None), // 13 fraction digits
            ("05 ng/mL", None),
            ("0.04  ng/mL", None), // two spaces
            ("0.04 ng/mL ", None),
            ("0.04", None),
            ("0.04 furlongs", None), // 8 letters max, and not in the table
            ("0.04 xx", None),
            ("1. ng/mL", None),
            (".5 ng/mL", None),
            ("-1 ng/mL", None),
            ("", None),
        ];
        for (text, want) in cases {
            assert_eq!(read_value("Quantity", text.as_bytes()), want, "{text}");
        }
    }

    #[test]
    fn dates_and_durations() {
        let cases = [
            ("2021-05-03", dt(2021, 5, 3)),
            ("5/3/2021", dt(2021, 5, 3)),
            ("12/31/2020", dt(2020, 12, 31)),
            ("2/29/2020", dt(2020, 2, 29)),
            ("2/29/2021", None),
            ("2/29/1900", None),
            ("2/29/2000", dt(2000, 2, 29)),
            ("4/31/2021", None),
            ("2021-13-01", None),
            ("0000-01-01", None),
            ("2021-5-03", None),
            ("123/1/2021", None),
            ("1/123/2021", None),
            ("1/1/21", None),
            ("1-1/2021", None),
            ("1/1-2021", None),
            ("1/1/20211", None),
            ("2 days", du("2", "days")),
            ("2days", du("2", "days")),
            ("1 Week", du("1", "weeks")),
            ("3 HRS", du("3", "hours")),
            ("9999 hours", du("9999", "hours")),
            ("10000 hours", None),
            ("02 days", None),
            ("2 d", None),
            ("2 months", None), // 6 letters
            ("2 mins", None),   // not a duration unit
            ("2  days", None),
            ("days", None),
        ];
        for (text, want) in cases {
            assert_eq!(read_value("TimeRef", text.as_bytes()), want, "{text}");
        }
    }

    #[test]
    fn other_kinds_and_bad_utf8_are_unreadable() {
        assert_eq!(read_value("Fact", b"2 days"), None);
        assert_eq!(read_value("Quantity", b"\xff ng/mL"), None);
        assert_eq!(
            DefaultReader.read_value("TimeRef", b"2 days"),
            du("2", "days")
        );
    }

    #[test]
    fn calendar() {
        assert_eq!(days_in_month(2024, 2), 29);
        assert_eq!(days_in_month(2023, 2), 28);
        assert_eq!(days_in_month(2023, 4), 30);
        assert_eq!(days_in_month(2023, 1), 31);
        assert_eq!(date(10000, 1, 1), None);
        assert_eq!(date(2021, 1, 0), None);
    }
}
