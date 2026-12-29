//! No authored `step`, `min`, `max` or `value` string can make a numeric or
//! temporal control panic.
//!
//! HTML's "allowed value step" is the `step` attribute times the input type's
//! step scale factor; when that is not a valid positive number (or, here,
//! rounds to zero in the unit the type counts in) the type's default step
//! applies. These tests are a small deterministic fuzzer: a fixed list of odd
//! strings, combined exhaustively or by rotating index, so every run sees the
//! same inputs.

mod common;
use browser_form_controls::*;
use common::*;
use layout_controls::ControlKind::{self, *};

/// Strings a page might put in `step`, `min`, `max` or `value`.
const ODD: &[&str] = &[
    "",
    " ",
    "0",
    "-0",
    "1",
    "-1",
    " 2 ",
    "+3",
    "1.5",
    "any",
    "abc",
    "NaN",
    "inf",
    "-inf",
    "1e-3",
    "0.0004",
    "1e-20",
    "5e-324",
    "1e-400",
    "1e19",
    "9223372036854775807",
    "1e308",
    "-1e308",
    "1e400",
];

/// Valid strings of every temporal family, at the ends of their ranges.
const TEMPORAL: &[&str] = &[
    "0001-01-01",
    "9999-12-31",
    "0001-01",
    "9999-12",
    "0001-W01",
    "9999-W52",
    "00:00",
    "23:59:59.999",
    "0001-01-01T00:00",
    "9999-12-31T23:59:59.999",
    "2024-06-15",
    "2024-06",
    "2024-W24",
    "12:30",
    "2024-06-15T12:30",
];

/// Drive every operation that reads a step or a step base.
fn exercise(source: &str) {
    let mut model = model(source);
    let key = key(&model, "c");
    let inspect = |model: &BrowserControlModel| {
        let _ = model.value_state(&key);
        let _ = model.choice_state(&key);
    };
    inspect(&model);
    model.focus(&key);
    for press in [
        ControlKey::ArrowUp,
        ControlKey::ArrowDown,
        ControlKey::ArrowDown,
        ControlKey::Home,
        ControlKey::ArrowDown,
        ControlKey::End,
        ControlKey::ArrowUp,
    ] {
        model.key_down(press);
        inspect(&model);
    }
    model.accessibility_action(ControlAccessibilityAction::Increment);
    model.accessibility_action(ControlAccessibilityAction::Decrement);
    inspect(&model);
}

#[test]
fn odd_attribute_strings_never_panic() {
    let all: Vec<&str> = ODD.iter().chain(TEMPORAL).copied().collect();
    let pick = |index: usize| all[index % all.len()];
    for kind in [
        "date",
        "month",
        "week",
        "time",
        "datetime-local",
        "number",
        "range",
    ] {
        for (s, step) in ODD.iter().enumerate() {
            // Each step meets every third value, starting where the last
            // step did not, which keeps the sweep quick.
            for (v, value) in all.iter().enumerate().skip(s % 3).step_by(3) {
                // Rotate the bounds so each step meets every value and a
                // spread of minimums and maximums.
                let (min, max) = (pick(v * 7 + s), pick(v * 11 + s * 3 + 5));
                exercise(&format!(
                    "<input id=c type={kind} step='{step}' min='{min}' max='{max}' value='{value}'>"
                ));
                // And with no bounds, so the step base is the default.
                exercise(&format!(
                    "<input id=c type={kind} step='{step}' value='{value}'>"
                ));
            }
        }
    }
}

/// A step that rounds to zero in the type's unit is replaced by the default
/// step: one minute for times, one day, month or week otherwise.
#[test]
fn a_step_that_rounds_to_zero_is_the_default_step() {
    for (kind, default) in [
        (Date, 1),
        (Month, 1),
        (Week, 1),
        (Time, 60_000),
        (DateTimeLocal, 60_000),
    ] {
        for step in ["1e-20", "5e-324", "1e-400", "0", "-1", "NaN", "1e400"] {
            assert_eq!(parse_typed_step(kind, step), None, "{kind:?} {step}");
            assert_eq!(
                typed_constraints(kind, None, None, Some(step)).step,
                default,
                "{kind:?} {step}"
            );
        }
    }
    // A millisecond is the smallest step a time can count.
    assert_eq!(parse_typed_step(Time, "0.001"), Some(1));
}

/// The constraint fields are public, so stepping accepts any `step` a caller
/// writes there; one that is not positive means the default step.
#[test]
fn stepping_tolerates_any_hand_built_constraints() {
    let cases: [(ControlKind, &str, &str); 5] = [
        (Date, "2024-06-15", "2024-06-16"),
        (Month, "2024-06", "2024-07"),
        (Week, "2024-W24", "2024-W25"),
        (Time, "12:30", "12:31"),
        (DateTimeLocal, "2024-06-15T12:30", "2024-06-15T12:31"),
    ];
    let extremes = [i64::MIN, -1, 0, 1, i64::MAX];
    for (kind, value, next) in cases {
        for step in [i64::MIN, -1, 0] {
            let constraints = TypedValueConstraints {
                minimum: None,
                maximum: None,
                step,
                validates_step: true,
            };
            assert_eq!(
                step_typed_value(kind, value, constraints, true).as_deref(),
                Some(next)
            );
        }
        for step in extremes {
            for bound in extremes {
                for forward in [true, false] {
                    let constraints = TypedValueConstraints {
                        minimum: Some(bound),
                        maximum: Some(step),
                        step,
                        validates_step: true,
                    };
                    let _ = step_typed_value(kind, value, constraints, forward);
                    let _ = step_typed_value(kind, "", constraints, forward);
                }
            }
        }
    }
}

/// Stepping a number past what a float can hold leaves it where it is, and a
/// range whose step is too fine to count in keeps the value asked for.
#[test]
fn numeric_stepping_stays_finite() {
    let (mut number, key) = focused("<input id=c type=number step=1e308 value=1.5e308>");
    assert_eq!(number.key_down(ControlKey::ArrowUp), None);
    assert_eq!(value(&number, &key), "1.5e308");

    let (range, key) = focused("<input id=c type=range min=0 max=100 step=5e-324 value=25>");
    assert_eq!(value(&range, &key), "25");
}
