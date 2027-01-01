//! Planning a submission never panics on authored `step`, `min`, `max` or
//! `value` strings: a fixed, deterministic sweep over odd inputs.

mod common;
use browser_form_submission::*;
use common::*;

const ODD: &[&str] = &[
    "",
    "0",
    "-1",
    "any",
    "abc",
    "NaN",
    "inf",
    "1e-3",
    "1e-20",
    "5e-324",
    "1e19",
    "-1e308",
    "1e400",
    "0001-01-01",
    "9999-12-31",
    "0001-01",
    "9999-W52",
    "23:59:59.999",
    "9999-12-31T23:59",
];

#[test]
fn odd_step_min_max_and_value_strings_never_panic() {
    let pick = |index: usize| ODD[index % ODD.len()];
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
            // Every third value, offset by the step, keeps the sweep quick.
            for (v, value) in ODD.iter().enumerate().skip(s % 3).step_by(3) {
                let (min, max) = (pick(v * 7 + s), pick(v * 11 + s * 3 + 5));
                for bounds in [format!("min='{min}' max='{max}'"), String::new()] {
                    let source = format!(
                        "<form><input id=c name=n type={kind} step='{step}' {bounds} \
                         value='{value}'><button id=go>Go</button></form>"
                    );
                    assert!(activate(&source, "go").is_ok(), "{source}");
                }
            }
        }
    }
}

/// A valid value beside a step too small to count in is submitted: the default
/// step applies, so the control is not reported as misaligned.
#[test]
fn a_tiny_step_on_a_date_does_not_stop_planning() {
    let activation = activate(
        "<form><input name=d type=date step=1e-20 min=2024-01-01 value=2024-06-15>\
         <button id=go>Go</button></form>",
        "go",
    );
    let Ok(FormActivation::Invalid(diagnostics)) = activation else {
        panic!("expected diagnostics, got {activation:?}");
    };
    assert_eq!(
        diagnostics.iter().map(|d| d.code).collect::<Vec<_>>(),
        ["invalid-step"]
    );
}
