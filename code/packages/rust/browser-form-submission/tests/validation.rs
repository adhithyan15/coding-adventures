//! Constraint validation as the submission algorithm runs it.

mod common;
use browser_form_controls::*;
use browser_form_submission::*;
use common::*;

/// `(code, key)` for every diagnostic of the first form.
fn problems(source: &str) -> Vec<(&'static str, String)> {
    let (model, document) = load(source);
    check_form_validity(&document, &model, 0, |_| {})
        .unwrap()
        .diagnostics
        .into_iter()
        .map(|diagnostic| (diagnostic.code, diagnostic.key.unwrap()))
        .collect()
}

fn codes(source: &str) -> Vec<&'static str> {
    problems(source).into_iter().map(|(code, _)| code).collect()
}

/// `required` is unmet by an empty text field, textarea or file input, an
/// unchecked checkbox, an unchecked radio group and a select with nothing
/// selected.
#[test]
fn value_missing() {
    for control in [
        "<input required>",
        "<textarea required></textarea>",
        "<input type=file required>",
        "<input type=checkbox required>",
        "<input type=radio name=r required>",
        "<select required multiple><option>a</select>",
    ] {
        assert_eq!(
            codes(&format!("<form>{control}</form>")),
            vec!["value-missing"],
            "{control}"
        );
    }
    for control in [
        "<input required value=v>",
        "<input type=checkbox required checked>",
        "<input type=radio name=r required><input type=radio name=r checked>",
        "<select required><option>a</select>",
    ] {
        assert_eq!(
            codes(&format!("<form>{control}</form>")),
            Vec::<&str>::new(),
            "{control}"
        );
    }
}

/// A radio in another form, of another name or of another type does not
/// satisfy a required group.
#[test]
fn radio_groups_are_per_form_and_name() {
    assert_eq!(
        codes(
            "<form><input type=radio name=r required><input type=radio name=s checked>\
             <input type=checkbox name=r checked><input type=radio name=r></form>\
             <form><input type=radio name=r checked></form>"
        ),
        vec!["value-missing"]
    );
}

/// Disabled controls, buttons and read-only text or date fields are barred
/// from constraint validation.
#[test]
fn barred_controls_are_not_validated() {
    assert_eq!(
        codes(
            "<form><input required disabled><input required readonly>\
             <input type=date required readonly><input type=submit required></form>"
        ),
        Vec::<&str>::new()
    );
}

/// `pattern` must match the whole value, is skipped for an empty one, and
/// reports a pattern this engine cannot compile.
#[test]
fn patterns() {
    assert_eq!(
        codes(
            "<form><input pattern='a+' value=aaa><input pattern='a+'>\
             <input pattern='a+' value=aab><input pattern='(' value=x></form>"
        ),
        vec!["pattern-mismatch", "invalid-pattern"]
    );
}

/// Type, range and step problems of the current value block submission.
#[test]
fn typed_value_problems() {
    assert_eq!(
        codes(
            "<form>\
             <input type=email value=nobody><input type=url value=relative>\
             <input type=number value=1 min=2><input type=number value=9 max=5>\
             <input type=number value=3 step=2>\
             <input type=date value=2024-01-01 min=2024-02-01>\
             <input type=month value=2024-05 max=2024-04>\
             <input type=week value=2024-W03 min=2024-W01 step=3>\
             <input type=time value=10:00:30>\
             <input type=datetime-local value=2024-01-02T00:00 max=2024-01-01T00:00></form>"
        ),
        vec![
            "type-mismatch",
            "type-mismatch",
            "range-underflow",
            "range-overflow",
            "step-mismatch",
            "range-underflow",
            "range-overflow",
            "step-mismatch",
            "step-mismatch",
            "range-overflow",
        ]
    );
}

/// `minlength` applies to what the user types.
#[test]
fn a_typed_value_can_be_too_short() {
    let (mut model, document) = load("<form><input id=t minlength=3></form>");
    model.focus(&key(&model, "t"));
    model.text_input("ab");
    let report = check_form_validity(&document, &model, 0, |_| {}).unwrap();
    assert_eq!(
        report
            .diagnostics
            .iter()
            .map(|diagnostic| diagnostic.code)
            .collect::<Vec<_>>(),
        vec!["too-short"]
    );
}

/// `novalidate` on the form, or `formnovalidate` on the submitter, skips
/// validation; another submitter still validates.
#[test]
fn validation_can_be_switched_off() {
    navigation(activate(
        "<form novalidate><input required><button id=b>b</button></form>",
        "b",
    ));
    let page = "<form><input required><button id=skip formnovalidate>s</button>\
                <button id=check>c</button></form>";
    navigation(activate(page, "skip"));
    assert!(matches!(
        activate(page, "check"),
        Ok(FormActivation::Invalid(_))
    ));
}

/// An invalid submission fires one cancelable `invalid` per problem and no
/// `submit`; canceling one suppresses only its report.
#[test]
fn invalid_events_block_submission() {
    let (model, document) = load("<form id=f><input required><input required></form>");
    let mut seen = 0;
    let outcome = dispatch_request_submit(&document, &model, 0, None, URL, |event| {
        seen += 1;
        if seen == 1 {
            assert!(event.prevent_default());
        }
    })
    .unwrap();
    let diagnostic = |key: &str| FormDiagnostic {
        code: "value-missing",
        key: Some(key.into()),
        message: "required control has no value".into(),
    };
    assert_eq!(
        outcome.activation,
        FormActivation::Invalid(vec![diagnostic("control:0"), diagnostic("control:1")])
    );
    assert_eq!(
        outcome.reportable_diagnostics(),
        vec![diagnostic("control:1")]
    );
    assert!(outcome.events.iter().all(|event| matches!(
        event,
        FormLifecycleEvent::Invalid {
            mode: FormValidationMode::Submit,
            cancelable: true,
            ..
        }
    )));
}

/// Diagnostics stop at the shared bound, whichever source would add the next:
/// a later control, a second problem of one control, or a custom element.
#[test]
fn diagnostics_are_bounded() {
    let required = "<input required>".repeat(MAX_DIAGNOSTICS - 1);
    let (mut model, document) = load(&format!(
        "<form>{required}<input type=email value=x pattern=y>\
         <input required><x-a name=c></x-a></form>"
    ));
    let element = model.form_associated_custom_elements()[0].key.clone();
    model
        .attach_form_associated_custom_element(&element)
        .unwrap();
    model
        .set_custom_element_validity(
            &element,
            CustomElementValidity {
                custom_error: true,
                ..CustomElementValidity::default()
            },
            Some("bad".into()),
            None,
        )
        .unwrap();
    let report = check_form_validity(&document, &model, 0, |_| {}).unwrap();
    assert_eq!(report.diagnostics.len(), MAX_DIAGNOSTICS);
    assert_eq!(
        report.diagnostics[MAX_DIAGNOSTICS - 1].code,
        "type-mismatch"
    );

    // With room left after the native controls, the custom element reports.
    let (mut model, document) = load("<form><x-a name=c></x-a></form>");
    let element = model.form_associated_custom_elements()[0].key.clone();
    model
        .attach_form_associated_custom_element(&element)
        .unwrap();
    model
        .set_custom_element_validity(
            &element,
            CustomElementValidity {
                custom_error: true,
                ..CustomElementValidity::default()
            },
            Some("bad".into()),
            None,
        )
        .unwrap();
    assert_eq!(
        check_form_validity(&document, &model, 0, |_| {})
            .unwrap()
            .diagnostics,
        vec![FormDiagnostic {
            code: "custom-element-invalid",
            key: Some(element),
            message: "bad".into(),
        }]
    );
}

/// A required radio that is itself checked has its value.
#[test]
fn a_checked_required_radio_is_satisfied() {
    assert_eq!(
        codes("<form><input type=radio name=r required checked></form>"),
        Vec::<&str>::new()
    );
}
