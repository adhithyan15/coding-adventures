//! Unit tests.

use super::*;
use coding_adventures_html_parser::{parse_html, BrowserRenderTree};

fn registry(source: &str) -> CustomElementInternalsRegistry {
    let document = parse_html(source).unwrap();
    let tree = BrowserRenderTree::from_document(&document);
    CustomElementInternalsRegistry::from_render_tree(&tree)
}

#[test]
fn projects_candidates_and_element_internals_lifecycle() {
    let mut registry = registry(
        "<label for='rating'>Rating</label><form id='review'>\
         <x-rating id='rating' name='score' role='slider' aria-describedby='hint'></x-rating>\
         <span id='hint'>One to five</span></form>",
    );
    let key = registry.elements()[0].key.clone();
    let candidate = registry.element(&key).unwrap();
    assert_eq!(candidate.definition_name, "x-rating");
    assert_eq!(candidate.name.as_deref(), Some("score"));
    assert_eq!(candidate.labels, vec!["Rating"]);
    assert_eq!(candidate.accessible_name.as_deref(), Some("Rating"));
    assert_eq!(
        candidate.accessible_description.as_deref(),
        Some("One to five")
    );
    assert_eq!(candidate.association.form_index, Some(0));

    registry.attach(&key).unwrap();
    registry
        .set_accessibility_projection(
            &key,
            CustomElementAccessibilityProjection {
                role: Some("spinbutton".into()),
                name: Some("Review rating".into()),
                description: None,
            },
        )
        .unwrap();
    registry
        .set_form_value(
            &key,
            Some(CustomElementFormValue::Text("3".into())),
            Some(CustomElementFormValue::Text("restored:3".into())),
        )
        .unwrap();
    registry
        .set_accessibility_value(
            &key,
            CustomElementAccessibilityValue {
                value_text: Some("3 of 5".into()),
                minimum: Some(1.0),
                maximum: Some(5.0),
                step: Some(1.0),
            },
        )
        .unwrap();
    registry
        .accessibility_action(&key, CustomElementAccessibilityAction::Increment)
        .unwrap();
    let state = registry.accessibility_state(&key).unwrap();
    assert_eq!(state.role.as_deref(), Some("spinbutton"));
    assert_eq!(state.name.as_deref(), Some("Review rating"));
    assert_eq!(state.value.as_deref(), Some("4"));
    assert_eq!(state.minimum, Some(1.0));

    registry
        .set_validity(
            &key,
            CustomElementValidity {
                custom_error: true,
                ..CustomElementValidity::default()
            },
            Some("Choose five stars".into()),
            Some("rating-help".into()),
        )
        .unwrap();
    assert_eq!(registry.diagnostics(Some("review"), 0).len(), 1);
    registry.reset_form(Some("review"), 0);
    registry
        .restore_state(&key, CustomElementStateRestoreMode::Restore)
        .unwrap();
    let events = registry.take_lifecycle_events();
    assert!(matches!(
        events[0],
        CustomElementLifecycleEvent::FormAssociated { .. }
    ));
    assert!(events.iter().any(|event| matches!(
        event,
        CustomElementLifecycleEvent::FormReset { key: event_key } if event_key == &key
    )));
    assert!(events.iter().any(|event| matches!(
        event,
        CustomElementLifecycleEvent::FormStateRestore {
            state: CustomElementFormValue::Text(state),
            ..
        } if state == "restored:3"
    )));
}

#[test]
fn reassociation_disabled_state_and_bounded_values_are_shared() {
    let mut registry = registry(
        "<form id='one'></form><form id='two'></form>\
         <x-token id='token' name='token' form='one'></x-token>",
    );
    let key = registry.elements()[0].key.clone();
    registry.attach(&key).unwrap();
    registry
        .reassociate(
            &key,
            CustomElementFormAssociation {
                form_owner: Some("two".into()),
                form_index: None,
            },
        )
        .unwrap();
    registry.set_disabled(&key, true).unwrap();
    registry
        .set_form_value(
            &key,
            Some(CustomElementFormValue::Text("secret".into())),
            None,
        )
        .unwrap();
    assert!(registry.submission_groups(Some("one"), 0).is_empty());
    assert!(registry.submission_groups(Some("two"), 1).is_empty());

    registry.set_disabled(&key, false).unwrap();
    assert_eq!(
        registry.submission_groups(Some("two"), 1)[0].entries[0].name,
        "token"
    );
    let oversized = "x".repeat(MAX_CUSTOM_ELEMENT_TEXT_BYTES + 1);
    assert!(matches!(
        registry.set_form_value(&key, Some(CustomElementFormValue::Text(oversized)), None,),
        Err(CustomElementInternalsError::TextValueTooLarge { .. })
    ));
}
