//! Unit tests.

use super::*;

#[test]
fn parses_and_normalizes_every_temporal_family() {
    for (kind, authored, normalized) in [
        (ControlKind::Date, "2024-02-29", "2024-02-29"),
        (ControlKind::Month, "2024-07", "2024-07"),
        (ControlKind::Week, "2020-W53", "2020-W53"),
        (ControlKind::Time, "09:30:05.120", "09:30:05.12"),
        (
            ControlKind::DateTimeLocal,
            "2024-02-29T09:30:05.120",
            "2024-02-29T09:30:05.12",
        ),
    ] {
        assert_eq!(
            parse_typed_value(kind, authored).unwrap().normalized,
            normalized
        );
    }
    assert!(parse_typed_value(ControlKind::Date, "2023-02-29").is_none());
    assert!(parse_typed_value(ControlKind::Week, "2021-W53").is_none());
    assert!(parse_typed_value(ControlKind::Time, "24:00").is_none());
}

#[test]
fn steps_temporal_values_with_bounds_and_alignment() {
    let constraints = typed_constraints(
        ControlKind::Date,
        Some("2024-01-01"),
        Some("2024-01-09"),
        Some("2"),
    );
    assert_eq!(
        step_typed_value(ControlKind::Date, "2024-01-02", constraints, true).as_deref(),
        Some("2024-01-03")
    );
    assert_eq!(
        step_typed_value(ControlKind::Date, "2024-01-09", constraints, true).as_deref(),
        Some("2024-01-09")
    );
    let time = typed_constraints(ControlKind::Time, None, None, Some("0.5"));
    assert_eq!(
        step_typed_value(ControlKind::Time, "12:00", time, true).as_deref(),
        Some("12:00:00.5")
    );
    assert_eq!(parse_typed_step(ControlKind::Time, "0.001"), Some(1));
    assert_eq!(parse_typed_step(ControlKind::Date, "2"), Some(2));
    assert!(parse_typed_step(ControlKind::Date, "0.5").is_none());
    assert!(parse_typed_step(ControlKind::Time, "0.0001").is_none());
}

#[test]
fn temporal_scalars_round_trip_across_calendar_boundaries() {
    for days in (-25_567..=47_847).step_by(37) {
        let formatted = format_typed_value(ControlKind::Date, days).unwrap();
        assert_eq!(
            parse_typed_value(ControlKind::Date, &formatted)
                .unwrap()
                .scalar,
            days
        );
    }
    for months in (-840..=1_560).step_by(11) {
        let formatted = format_typed_value(ControlKind::Month, months).unwrap();
        assert_eq!(
            parse_typed_value(ControlKind::Month, &formatted)
                .unwrap()
                .scalar,
            months
        );
    }
    for weeks in (-3_650..=6_780).step_by(13) {
        let formatted = format_typed_value(ControlKind::Week, weeks).unwrap();
        assert_eq!(
            parse_typed_value(ControlKind::Week, &formatted)
                .unwrap()
                .scalar,
            weeks
        );
    }
    assert_eq!(
        parse_typed_value(ControlKind::Week, "1970-W01")
            .unwrap()
            .scalar,
        0
    );
}

#[test]
fn normalizes_simple_colors() {
    assert_eq!(normalize_color("#A0b1C2").as_deref(), Some("#a0b1c2"));
    assert!(normalize_color("red").is_none());
    assert!(normalize_color("#abcd").is_none());
}
