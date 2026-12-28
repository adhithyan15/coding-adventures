//! A disabled button's activation behaviour does nothing, and a disabled
//! control cannot be a form's submitter.

mod common;
use browser_form_submission::*;
use common::*;

const PAGE: &str = "<form action=/a><input name=q value=1>\
     <button id=own disabled name=n value=v formaction=/b>b</button>\
     <input id=image type=image disabled formaction=/b>\
     <input id=submit type=submit disabled formaction=/b>\
     <input id=reset type=reset disabled>\
     <fieldset disabled><button id=nested formaction=/b>b</button></fieldset>\
     </form><button id=orphan disabled>o</button>";

/// Nothing happens: no navigation, no reset and no events, with or without a
/// form owner.
#[test]
fn activating_a_disabled_button_does_nothing() {
    let (model, document) = load(PAGE);
    for id in ["own", "image", "submit", "reset", "nested", "orphan"] {
        let mut fired = 0;
        let outcome = dispatch_activation_with_image_coordinates(
            &document,
            &model,
            &key(&model, id),
            URL,
            ImageSubmitCoordinates::KEYBOARD,
            |_| fired += 1,
        );
        assert_eq!(
            outcome,
            Ok(FormDispatchOutcome {
                activation: FormActivation::None,
                events: Vec::new(),
            }),
            "{id}"
        );
        assert_eq!(fired, 0, "{id}");
    }
}

/// `requestSubmit()` naming a disabled button is refused.
#[test]
fn a_disabled_control_cannot_be_the_requested_submitter() {
    let (model, document) = load(PAGE);
    for id in ["own", "image", "submit", "nested"] {
        let key = key(&model, id);
        assert_eq!(
            dispatch_request_submit(&document, &model, 0, Some(&key), URL, |_| {}),
            Err(FormPlanningError::DisabledSubmitter(key)),
            "{id}"
        );
    }
}
