//! `value_state`: the constraint validation facts about one control's value.

mod common;
use browser_form_controls::*;
use common::*;

fn state(source: &str) -> ControlValueState {
    let model = model(source);
    model.value_state(&model.controls()[0].key.clone()).unwrap()
}

fn problems(source: &str) -> Vec<&'static str> {
    codes(&state(source).diagnostics)
}

/// Email: one `local@domain` address, or a comma list with `multiple`.
#[test]
fn email() {
    for good in ["", "value=a@b", "value=a.b+c@d.example"] {
        assert!(
            problems(&format!("<input type=email {good}>")).is_empty(),
            "{good}"
        );
    }
    for bad in ["plain", "@b", "a@", "a@.b", "a@b.", "a@b@c", "'a b@c'"] {
        assert_eq!(
            problems(&format!("<input type=email value={bad}>")),
            ["type-mismatch"],
            "{bad}"
        );
    }
    assert!(problems("<input type=email multiple value=a@b,c@d>").is_empty());
    assert_eq!(
        problems("<input type=email multiple value=a@b,nope>"),
        ["type-mismatch"]
    );
}

/// URL: the value must be an absolute URL without spaces, with a sound host.
#[test]
fn url() {
    for good in ["''", "http://example.test/x", "http://[::1]/", "mailto:a@b"] {
        assert!(
            problems(&format!("<input type=url value={good}>")).is_empty(),
            "{good}"
        );
    }
    for bad in [
        "'   '",
        "http://a[b/",
        "relative",
        "'http://a b/'",
        "http://[::1/",
        "http://[zz]/",
        "http://a]/",
    ] {
        assert_eq!(
            problems(&format!("<input type=url value={bad}>")),
            ["type-mismatch"],
            "{bad}"
        );
    }
}

/// Number: parseable, within `min`/`max`, and on a step counted from `min`.
#[test]
fn number() {
    for (attributes, expected) in [
        ("value=''", vec![]),
        ("value=1 min=2", vec!["range-underflow"]),
        ("value=1.5 min=2", vec!["range-underflow", "step-mismatch"]),
        ("value=2 min=2 max=2", vec![]),
        ("value=4 max=3", vec!["range-overflow"]),
        ("value=0.3 step=0.1", vec![]),
        ("value=0.35 min=0 step=0.1", vec!["step-mismatch"]),
        ("value=0.35 step=any", vec![]),
        ("value=5 min=1 step=2", vec![]),
        ("value=5 min=x max=y step=z", vec![]),
    ] {
        assert_eq!(
            problems(&format!("<input type=number {attributes}>")),
            expected,
            "{attributes}"
        );
    }
    let measured = state("<input type=number value=4 min=0 max=10 step=2 inputmode=decimal>");
    assert_eq!(
        (
            measured.numeric_value,
            measured.minimum,
            measured.maximum,
            measured.step,
            measured.input_mode.as_deref(),
            measured.selection_supported,
            measured.is_valid()
        ),
        (
            Some(4.0),
            Some(0.0),
            Some(10.0),
            Some(2.0),
            Some("decimal"),
            false,
            true
        )
    );
    assert_eq!(state("<input type=number step=any>").step, None);
}

/// Temporal values are compared on their own scale; bounds are inclusive.
#[test]
fn temporal_bounds_and_steps() {
    for (kind, low, inside, high, min, max) in [
        (
            "date",
            "2023-12-31",
            "2024-01-15",
            "2024-02-02",
            "2024-01-01",
            "2024-02-01",
        ),
        (
            "month", "2023-12", "2024-01", "2024-03", "2024-01", "2024-02",
        ),
        (
            "week", "2023-W52", "2024-W01", "2024-W09", "2024-W01", "2024-W08",
        ),
        ("time", "08:59", "12:00", "17:01", "09:00", "17:00"),
        (
            "datetime-local",
            "2023-12-31T23:59",
            "2024-01-01T12:00",
            "2024-01-02T00:01",
            "2024-01-01T00:00",
            "2024-01-02T00:00",
        ),
    ] {
        let at = |value: &str| {
            problems(&format!(
                "<input type={kind} value={value} min={min} max={max}>"
            ))
        };
        assert_eq!(at(low), ["range-underflow"], "{kind}");
        for good in [min, inside, max] {
            assert!(at(good).is_empty(), "{kind} {good}");
        }
        assert_eq!(at(high), ["range-overflow"], "{kind}");
    }
    assert_eq!(
        problems("<input type=time min=00:00 value=10:00:30>"),
        ["step-mismatch"]
    );
    assert!(problems("<input type=time value=10:00:30 step=30>").is_empty());
    assert!(problems("<input type=time value=10:00:30.5 step=any>").is_empty());
    assert!(problems("<input type=date>").is_empty());
}

/// Malformed temporal attributes are reported and then not applied.
#[test]
fn temporal_attribute_diagnostics() {
    let measured = state("<input type=date value=2024-01-02 min=soon max=later step=-1>");
    assert_eq!(
        codes(&measured.diagnostics),
        ["invalid-minimum", "invalid-maximum", "invalid-step"]
    );
    assert_eq!(
        (measured.minimum, measured.maximum, measured.step),
        (None, None, Some(1.0))
    );
    assert_eq!(measured.value_text.as_deref(), Some("2024-01-02"));
    assert_eq!(state("<input type=date step=any>").step, None);
}

/// Color is always a lowercase `#rrggbb`, black when unreadable.
#[test]
fn color() {
    for (authored, stored) in [("#ABCDEF", "#abcdef"), ("red", "#000000")] {
        let measured = state(&format!("<input type=color value='{authored}'>"));
        assert_eq!(measured.value, stored);
        assert_eq!(measured.value_text.as_deref(), Some(stored));
        assert_eq!((measured.minimum, measured.step), (None, None));
        assert!(measured.is_valid());
    }
}

/// Unknown keys have no state, and ordinary text has nothing to report.
#[test]
fn plain_text_and_unknown_keys() {
    let model = model("<input value=x minlength=junk maxlength=junk>");
    assert_eq!(model.value_state("nope"), None);
    assert!(model
        .value_state(&model.controls()[0].key)
        .unwrap()
        .is_valid());
}

/// A value the user typed that is shorter than `minlength` is too short.
#[test]
fn typed_value_too_short() {
    let (mut model, key) = focused("<input id=c minlength=2>");
    model.text_input("a");
    assert_eq!(
        codes(&model.value_state(&key).unwrap().diagnostics),
        ["too-short"]
    );
}

/// Text typed into a number field that is not a number is bad input.
#[test]
fn typed_junk_in_a_number_field() {
    let (mut model, key) = focused("<input id=c type=number>");
    model.text_input("abc");
    assert_eq!(
        codes(&model.value_state(&key).unwrap().diagnostics),
        ["bad-input"]
    );
}
