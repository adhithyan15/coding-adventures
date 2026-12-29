//! HTML's date, month, week, time, local date-time and color microsyntaxes.

use browser_form_controls::*;
use layout_controls::ControlKind::{self, *};

fn normal(kind: ControlKind, text: &str) -> Option<String> {
    parse_typed_value(kind, text).map(|value| value.normalized)
}

/// Strings outside the microsyntax, or naming no real date or time, do not
/// parse.
#[test]
fn rejected_strings() {
    for (kind, texts) in [
        (
            Date,
            &[
                "",
                "2024",
                "2024-01",
                "2024-01-01-01",
                "0000-01-01",
                "2024-00-01",
                "2024-13-01",
                "2024-01-00",
                "2024-04-31",
                "1900-02-29",
                "24-01-01",
                "2024-1-01",
                "2024-01-1",
                "+024-01-01",
            ][..],
        ),
        (
            Month,
            &["2024", "0000-01", "2024-00", "2024-13", "x-01", "2024-x"],
        ),
        (
            Week,
            &[
                "2024", "0000-W01", "2024-W00", "2024-W54", "x-W01", "2024-Wxx",
            ],
        ),
        (
            Time,
            &[
                "",
                "10",
                "10:",
                "24:00",
                "10:60",
                "10:00:60",
                "10:00:00:00",
                "10:00:0",
                "10:00:00.",
                "10:00:00.1234",
                "10:00:00.a",
            ],
        ),
        (
            DateTimeLocal,
            &["2024-01-01", "2024-01-01T25:00", "2024-13-01T10:00"],
        ),
        (Text, &["2024-01-01"]),
    ] {
        for text in texts {
            assert_eq!(normal(kind, text), None, "{kind:?} {text}");
        }
    }
}

/// Valid strings come back in the shortest canonical spelling.
#[test]
fn canonical_spelling() {
    for (kind, text, expected) in [
        (Date, "2000-02-29", "2000-02-29"),
        (Date, "0001-01-01", "0001-01-01"),
        (Date, "9999-12-31", "9999-12-31"),
        (Month, "1969-12", "1969-12"),
        (Week, "2015-W53", "2015-W53"),
        (Time, "00:00:00.000", "00:00"),
        (Time, "23:59:30", "23:59:30"),
        (Time, "01:02:03.5", "01:02:03.5"),
        (Time, "01:02:00.007", "01:02:00.007"),
        (DateTimeLocal, "1969-12-31T23:59", "1969-12-31T23:59"),
    ] {
        assert_eq!(normal(kind, text).as_deref(), Some(expected), "{text}");
    }
}

/// Scalars outside years 1 to 9999, or outside a day for times, cannot be
/// written.
#[test]
fn unrepresentable_scalars() {
    for (kind, scalar) in [
        (Date, -719_163),
        (Date, 2_932_897),
        (Month, -23_629),
        (Month, 96_360),
        (Week, i64::MAX),
        (Week, i64::MAX / 7),
        (Week, -200_000),
        (Week, 500_000),
        (Time, -1),
        (Time, 86_400_000),
        (DateTimeLocal, i64::MAX),
        (Text, 0),
    ] {
        assert_eq!(format_typed_value(kind, scalar), None, "{kind:?} {scalar}");
    }
}

/// `step` must be positive and finite, in whole days, months or weeks, or in
/// seconds down to milliseconds; otherwise the default step applies.
#[test]
fn steps() {
    for (kind, text, expected) in [
        (Date, " 2 ", Some(2)),
        (Month, "3", Some(3)),
        (Week, "4", Some(4)),
        (Time, "1.5", Some(1_500)),
        (DateTimeLocal, "60", Some(60_000)),
        (Date, "0", None),
        (Date, "-1", None),
        (Date, "nan", None),
        (Date, "inf", None),
        (Date, "x", None),
        (Time, "1e308", None),
        (Date, "1e30", None),
        (Date, "1.5", None),
        (Text, "1", None),
    ] {
        assert_eq!(parse_typed_step(kind, text), expected, "{kind:?} {text}");
    }
    assert_eq!(
        typed_constraints(Time, None, None, None),
        TypedValueConstraints {
            minimum: None,
            maximum: None,
            step: 60_000,
            validates_step: true
        }
    );
    assert!(!typed_constraints(Date, None, None, Some(" any ")).validates_step);
}

/// Stepping aligns to the step base first, starts from a bound when empty and
/// stays within bounds.
#[test]
fn stepping() {
    let dates = typed_constraints(Date, Some("2024-01-01"), Some("2024-01-09"), Some("2"));
    let any = typed_constraints(Date, None, None, Some("any"));
    let open = typed_constraints(Date, None, None, None);
    for (value, constraints, forward, expected) in [
        ("2024-01-02", dates, false, "2024-01-01"),
        ("2024-01-02", dates, true, "2024-01-03"),
        ("2024-01-03", dates, false, "2024-01-01"),
        ("2024-01-01", dates, false, "2024-01-01"),
        ("", dates, true, "2024-01-01"),
        ("", dates, false, "2024-01-09"),
        ("", open, true, "1970-01-01"),
        ("", open, false, "1970-01-01"),
        ("2024-01-02", any, true, "2024-01-03"),
    ] {
        assert_eq!(
            step_typed_value(Date, value, constraints, forward).as_deref(),
            Some(expected),
            "{value} {forward}"
        );
    }
    assert_eq!(step_typed_value(Date, "9999-12-31", open, true), None);
}

/// A simple color is `#` and six hex digits.
#[test]
fn colors() {
    assert_eq!(normalize_color("0123456"), None);
    assert_eq!(normalize_color("#12345g"), None);
    assert_eq!(normalize_color("#FfFfFf").as_deref(), Some("#ffffff"));
}
