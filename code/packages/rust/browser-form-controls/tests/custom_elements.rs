//! Form-associated custom elements (`ElementInternals`): attachment,
//! association, value, validity, accessibility and lifecycle callbacks.

mod common;
use browser_form_controls::*;
use common::*;

fn text(value: &str) -> CustomElementFormValue {
    CustomElementFormValue::Text(value.into())
}

fn entry(name: &str, value: CustomElementFormEntryValue) -> CustomElementFormEntry {
    CustomElementFormEntry {
        name: name.into(),
        value,
    }
}

fn file(size: usize) -> HostFileSelection {
    HostFileSelection::new("o", "f.bin", None, vec![0; size])
}

/// One attached element per candidate in `source`; returns their keys.
fn attached(source: &str) -> (BrowserControlModel, Vec<String>) {
    let mut model = model(source);
    let keys: Vec<String> = model
        .form_associated_custom_elements()
        .iter()
        .map(|element| element.key.clone())
        .collect();
    for key in &keys {
        model.attach_form_associated_custom_element(key).unwrap();
    }
    model.take_custom_element_lifecycle_events();
    (model, keys)
}

/// Attaching announces the form, and disabledness when inherited from a
/// fieldset (the first legend excepted); attaching twice is silent.
#[test]
fn attachment() {
    let mut model = model(
        "<form><fieldset disabled><legend><x-a></x-a></legend><x-b id=b></x-b></fieldset></form>",
    );
    let elements = model.form_associated_custom_elements().to_vec();
    assert_eq!(
        elements.iter().map(|e| e.disabled).collect::<Vec<_>>(),
        [false, true]
    );
    assert_eq!(elements[0].key, "custom:0");
    assert_eq!(elements[1].key, "custom:1:id:b");
    let b = elements[1].key.clone();
    model.attach_form_associated_custom_element(&b).unwrap();
    model.attach_form_associated_custom_element(&b).unwrap();
    assert!(
        !model
            .form_associated_custom_element(&b)
            .unwrap()
            .will_validate
    );
    assert_eq!(
        model.take_custom_element_lifecycle_events(),
        vec![
            CustomElementLifecycleEvent::FormAssociated {
                key: b.clone(),
                association: CustomElementFormAssociation {
                    form_owner: None,
                    form_index: Some(0)
                },
            },
            CustomElementLifecycleEvent::FormDisabled {
                key: b,
                disabled: true
            },
        ]
    );
}

/// Internals do not exist before attachment or for unknown keys.
#[test]
fn internals_require_attachment() {
    let mut model = model("<x-a></x-a>");
    let key = "custom:0".to_string();
    let detached = Err(CustomElementInternalsError::NotAttached(key.clone()));
    assert_eq!(
        model.set_custom_element_form_value(&key, None, None),
        detached
    );
    assert_eq!(model.set_custom_element_disabled(&key, true), detached);
    assert_eq!(
        model.set_custom_element_validity(&key, CustomElementValidity::default(), None, None),
        detached
    );
    assert_eq!(
        model.set_custom_element_accessibility_value(&key, Default::default()),
        detached
    );
    assert_eq!(
        model.set_custom_element_accessibility_projection(&key, Default::default()),
        detached
    );
    assert_eq!(
        model
            .custom_element_accessibility_action(&key, CustomElementAccessibilityAction::Increment),
        detached
    );
    assert_eq!(
        model.reassociate_form_associated_custom_element(&key, Default::default()),
        detached
    );
    assert_eq!(
        model.restore_custom_element_state(&key, CustomElementStateRestoreMode::Restore),
        detached
    );
    let unknown = Err(CustomElementInternalsError::UnknownElement("zz".into()));
    assert_eq!(model.attach_form_associated_custom_element("zz"), unknown);
    assert_eq!(model.set_custom_element_disabled("zz", true), unknown);
    assert_eq!(model.form_associated_custom_element("zz"), None);
    assert_eq!(model.custom_element_accessibility_state("zz"), None);
}

/// Each validity flag alone makes the element invalid, needs a message, and
/// shows in the form's diagnostics until cleared.
#[test]
fn validity() {
    let (mut model, keys) = attached("<x-a></x-a>");
    let key = &keys[0];
    let valid = CustomElementValidity::default();
    assert!(valid.is_valid());
    let flags: [fn(&mut CustomElementValidity); 10] = [
        |v| v.value_missing = true,
        |v| v.type_mismatch = true,
        |v| v.pattern_mismatch = true,
        |v| v.too_long = true,
        |v| v.too_short = true,
        |v| v.range_underflow = true,
        |v| v.range_overflow = true,
        |v| v.step_mismatch = true,
        |v| v.bad_input = true,
        |v| v.custom_error = true,
    ];
    for set in flags {
        let mut validity = valid.clone();
        set(&mut validity);
        assert!(!validity.is_valid(), "{validity:?}");
    }
    let invalid = CustomElementValidity {
        custom_error: true,
        ..valid.clone()
    };
    for message in [None, Some(String::new())] {
        assert_eq!(
            model.set_custom_element_validity(key, invalid.clone(), message, None),
            Err(CustomElementInternalsError::MissingValidationMessage)
        );
    }
    model
        .set_custom_element_validity(key, invalid, Some("why".into()), Some("part".into()))
        .unwrap();
    // A custom element outside any form belongs to no form's diagnostics.
    assert!(model.custom_element_diagnostics(None, 0).is_empty());
    let state = model.custom_element_accessibility_state(key).unwrap();
    assert_eq!(
        (
            state.invalid,
            state.validation_message.as_deref(),
            state.validation_anchor.as_deref()
        ),
        (true, Some("why"), Some("part"))
    );
    model
        .set_custom_element_validity(key, valid, Some(String::new()), None)
        .unwrap();
    assert!(
        !model
            .custom_element_accessibility_state(key)
            .unwrap()
            .invalid
    );
}

/// Diagnostics come only from attached, enabled, invalid elements of the
/// form asked about.
#[test]
fn diagnostics_by_form() {
    let (mut model, keys) =
        attached("<form><x-a></x-a><x-b></x-b></form><form id=two></form><x-c form=two></x-c>");
    let invalid = CustomElementValidity {
        value_missing: true,
        ..Default::default()
    };
    for key in &keys {
        model
            .set_custom_element_validity(key, invalid.clone(), Some("m".into()), None)
            .unwrap();
    }
    model.set_custom_element_disabled(&keys[1], true).unwrap();
    let diagnosed = |form_id, index| -> Vec<String> {
        model
            .custom_element_diagnostics(form_id, index)
            .into_iter()
            .map(|d| d.key)
            .collect()
    };
    assert_eq!(diagnosed(None, 0), [keys[0].clone()]);
    // An element never attached has no validity to report, no value to
    // submit, nothing to persist and no reset callback.
    let mut detached = common::model("<form><x-a name=a></x-a></form>");
    assert!(detached.custom_element_diagnostics(None, 0).is_empty());
    assert!(detached
        .custom_element_submission_groups(None, 0)
        .is_empty());
    assert!(detached
        .capture_state(ControlStatePrivacy::Public)
        .custom_elements
        .is_empty());
    detached.reset_form(None, Some(0));
    assert!(detached.take_custom_element_lifecycle_events().is_empty());
    assert_eq!(diagnosed(Some("two"), 1), [keys[2].clone()]);
}

/// Disabling and re-association announce only real changes.
#[test]
fn state_change_callbacks() {
    let (mut model, keys) = attached("<form><x-a></x-a></form>");
    let key = keys[0].clone();
    model.set_custom_element_disabled(&key, false).unwrap();
    let same = model
        .form_associated_custom_element(&key)
        .unwrap()
        .association
        .clone();
    model
        .reassociate_form_associated_custom_element(&key, same)
        .unwrap();
    assert!(model.take_custom_element_lifecycle_events().is_empty());
    model.set_custom_element_disabled(&key, true).unwrap();
    model
        .reassociate_form_associated_custom_element(&key, Default::default())
        .unwrap();
    assert_eq!(
        model.take_custom_element_lifecycle_events(),
        vec![
            CustomElementLifecycleEvent::FormDisabled {
                key: key.clone(),
                disabled: true
            },
            CustomElementLifecycleEvent::FormAssociated {
                key,
                association: Default::default()
            },
        ]
    );
}

/// Submission groups: a string or file needs the element's name; an entry
/// list brings its own names; empty lists contribute nothing.
#[test]
fn submission_values() {
    let (mut model, keys) =
        attached("<form><x-a name=a></x-a><x-b></x-b><x-c name=''></x-c><x-d></x-d></form>");
    let values = [
        CustomElementFormValue::File(file(1)),
        text("unnamed"),
        CustomElementFormValue::File(file(1)),
        CustomElementFormValue::Entries(Vec::new()),
    ];
    for (key, value) in keys.iter().zip(values) {
        model
            .set_custom_element_form_value(key, Some(value), None)
            .unwrap();
    }
    let groups = model.custom_element_submission_groups(None, 0);
    assert_eq!(groups.len(), 1);
    assert_eq!(
        groups[0].entries,
        vec![entry("a", CustomElementFormEntryValue::File(file(1)))]
    );
    for key in &keys {
        model
            .set_custom_element_form_value(key, Some(text("v")), None)
            .unwrap();
    }
    assert_eq!(model.custom_element_submission_groups(None, 0).len(), 1);
}

/// Values and messages are bounded before they are retained.
#[test]
fn bounds() {
    let (mut model, keys) = attached("<x-a></x-a>");
    let key = &keys[0];
    let long = "x".repeat(MAX_CUSTOM_ELEMENT_TEXT_BYTES + 1);
    let big = file(MAX_SELECTED_FILE_BYTES + 1);
    let too_long = Err(CustomElementInternalsError::TextValueTooLarge {
        limit: MAX_CUSTOM_ELEMENT_TEXT_BYTES,
    });
    let too_big = Err(CustomElementInternalsError::FileValueTooLarge {
        limit: MAX_SELECTED_FILE_BYTES,
    });
    use CustomElementFormEntryValue as Value;
    for (value, error) in [
        (CustomElementFormValue::File(big.clone()), too_big.clone()),
        (
            CustomElementFormValue::Entries(vec![
                entry("n", Value::Text(String::new()));
                MAX_CUSTOM_ELEMENT_ENTRIES + 1
            ]),
            Err(CustomElementInternalsError::TooManyEntries {
                limit: MAX_CUSTOM_ELEMENT_ENTRIES,
            }),
        ),
        (
            CustomElementFormValue::Entries(vec![entry(&long, Value::Text(String::new()))]),
            too_long.clone(),
        ),
        (
            CustomElementFormValue::Entries(vec![entry("n", Value::Text(long.clone()))]),
            too_long.clone(),
        ),
        (
            CustomElementFormValue::Entries(vec![entry("n", Value::File(big))]),
            too_big,
        ),
        (
            CustomElementFormValue::Entries(vec![
                entry("n", Value::File(file(MAX_SELECTED_FILE_BYTES))),
                entry("m", Value::Text("x".into())),
            ]),
            Err(CustomElementInternalsError::ValuePayloadTooLarge {
                limit: MAX_SELECTED_TOTAL_BYTES,
            }),
        ),
    ] {
        assert_eq!(
            model.set_custom_element_form_value(key, Some(value.clone()), None),
            error
        );
        assert_eq!(
            model.set_custom_element_form_value(key, None, Some(value)),
            error
        );
    }
    let valid = CustomElementValidity::default;
    assert_eq!(
        model.set_custom_element_validity(key, valid(), Some(long.clone()), None),
        too_long
    );
    assert_eq!(
        model.set_custom_element_validity(key, valid(), None, Some(long.clone())),
        too_long
    );
    for projection in [
        CustomElementAccessibilityProjection {
            role: Some(long.clone()),
            ..Default::default()
        },
        CustomElementAccessibilityProjection {
            name: Some(long.clone()),
            ..Default::default()
        },
    ] {
        assert_eq!(
            model.set_custom_element_accessibility_projection(key, projection),
            too_long
        );
    }
    assert_eq!(
        model.custom_element_accessibility_action(
            key,
            CustomElementAccessibilityAction::SetValue(long)
        ),
        too_long
    );
}

/// Projections replace only the fields they carry.
#[test]
fn accessibility_projection() {
    let (mut model, keys) = attached("<x-a role=slider aria-label=old></x-a>");
    let key = &keys[0];
    let project = |model: &mut BrowserControlModel, projection| {
        model
            .set_custom_element_accessibility_projection(key, projection)
            .unwrap();
        let state = model.custom_element_accessibility_state(key).unwrap();
        (state.role, state.name, state.description)
    };
    let some = |text: &str| Some(text.to_string());
    assert_eq!(
        project(&mut model, Default::default()),
        (some("slider"), some("old"), None)
    );
    assert_eq!(
        project(
            &mut model,
            CustomElementAccessibilityProjection {
                role: some("slider"),
                name: some("old"),
                description: None
            }
        ),
        (some("slider"), some("old"), None)
    );
    assert_eq!(
        project(
            &mut model,
            CustomElementAccessibilityProjection {
                role: None,
                name: None,
                description: some("d")
            }
        ),
        (some("slider"), some("old"), some("d"))
    );
}

/// Increment and decrement work on a numeric value within finite bounds; a
/// disabled element ignores actions.
#[test]
fn accessibility_actions() {
    use CustomElementAccessibilityAction::*;
    let (mut model, keys) = attached("<x-a></x-a>");
    let key = &keys[0];
    let act = |model: &mut BrowserControlModel, action| {
        model.custom_element_accessibility_action(key, action)?;
        Ok(model.custom_element_accessibility_state(key).unwrap().value)
    };
    let some = |text: &str| Ok(Some(text.to_string()));
    let unsupported = Err(CustomElementInternalsError::UnsupportedAccessibilityAction(
        key.clone(),
    ));
    assert_eq!(act(&mut model, Increment), unsupported);
    assert_eq!(act(&mut model, SetValue("x".into())), some("x"));
    assert_eq!(act(&mut model, Increment), unsupported);
    assert_eq!(act(&mut model, SetValue("inf".into())), some("inf"));
    assert_eq!(act(&mut model, Decrement), unsupported);
    act(&mut model, SetValue("2".into())).unwrap();
    assert_eq!(act(&mut model, Increment), some("3"));
    model
        .set_custom_element_accessibility_value(
            key,
            CustomElementAccessibilityValue {
                value_text: None,
                minimum: Some(2.5),
                maximum: Some(4.0),
                step: Some(0.75),
            },
        )
        .unwrap();
    assert_eq!(act(&mut model, Increment), some("3.75"));
    assert_eq!(act(&mut model, Increment), some("4"));
    act(&mut model, Decrement).unwrap();
    act(&mut model, Decrement).unwrap();
    assert_eq!(act(&mut model, Decrement), some("2.5"));
    model
        .set_custom_element_accessibility_value(
            key,
            CustomElementAccessibilityValue {
                value_text: Some("t".into()),
                minimum: Some(f64::NAN),
                maximum: Some(f64::INFINITY),
                step: Some(f64::INFINITY),
            },
        )
        .unwrap();
    let state = model.custom_element_accessibility_state(key).unwrap();
    assert_eq!(
        (state.minimum, state.maximum, state.step),
        (None, None, None)
    );
    assert_eq!(act(&mut model, ClearValue), Ok(None));
    model.set_custom_element_disabled(key, true).unwrap();
    assert_eq!(act(&mut model, SetValue("9".into())), Ok(None));
}

/// The accessibility value of a file or entry list is its first name or text.
#[test]
fn accessibility_value_of_structured_values() {
    let (mut model, keys) = attached("<x-a></x-a>");
    let key = &keys[0];
    use CustomElementFormEntryValue as Value;
    for (value, expected) in [
        (CustomElementFormValue::File(file(0)), Some("f.bin")),
        (
            CustomElementFormValue::Entries(vec![entry("n", Value::Text("t".into()))]),
            Some("t"),
        ),
        (
            CustomElementFormValue::Entries(vec![entry("n", Value::File(file(0)))]),
            Some("f.bin"),
        ),
        (CustomElementFormValue::Entries(Vec::new()), None),
    ] {
        model
            .set_custom_element_form_value(key, Some(value), None)
            .unwrap();
        let state = model.custom_element_accessibility_state(key).unwrap();
        assert_eq!(state.value.as_deref(), expected);
    }
}

/// `formResetCallback` fires for attached members of the reset form only.
#[test]
fn reset_callbacks() {
    let (mut model, keys) = attached("<form><x-a></x-a></form><form><x-b></x-b></form>");
    model.reset_form(None, Some(0));
    assert_eq!(
        model.take_custom_element_lifecycle_events(),
        vec![CustomElementLifecycleEvent::FormReset {
            key: keys[0].clone()
        }]
    );
    model.reset_form(None, None);
    assert!(model.take_custom_element_lifecycle_events().is_empty());
}

/// Restoration state comes back through `formStateRestoreCallback`, at once
/// when attached or on attachment otherwise; the latest mode wins.
#[test]
fn state_restoration() {
    let page = "<x-a></x-a><x-b></x-b>";
    let (mut source, keys) = attached(page);
    for key in &keys {
        source
            .set_custom_element_form_value(key, None, Some(text("saved")))
            .unwrap();
    }
    let snapshot = source.capture_state(ControlStatePrivacy::Public);
    assert_eq!(snapshot.custom_elements.len(), 2);
    let restored = |key: &str, mode| CustomElementLifecycleEvent::FormStateRestore {
        key: key.into(),
        state: text("saved"),
        mode,
    };
    use CustomElementStateRestoreMode::*;
    source.restore_state(&snapshot);
    assert_eq!(
        source.take_custom_element_lifecycle_events(),
        vec![restored(&keys[0], Restore), restored(&keys[1], Restore)]
    );
    source
        .restore_custom_element_state(&keys[0], Autocomplete)
        .unwrap();
    assert_eq!(
        source.take_custom_element_lifecycle_events(),
        vec![restored(&keys[0], Autocomplete)]
    );

    let mut later = model(page);
    let mut stale = snapshot.clone();
    stale.custom_elements.push(CustomElementRestorationEntry {
        key: "gone".into(),
        state: text("saved"),
    });
    later.restore_state(&stale);
    later.restore_state(&stale);
    later.apply_autofill(&Default::default());
    later
        .attach_form_associated_custom_element(&keys[0])
        .unwrap();
    assert_eq!(
        later.take_custom_element_lifecycle_events()[1..],
        [restored(&keys[0], Restore)]
    );

    // Attached with nothing saved: restoring does nothing.
    let (mut empty, keys) = attached(page);
    empty
        .restore_custom_element_state(&keys[0], Restore)
        .unwrap();
    assert!(empty.take_custom_element_lifecycle_events().is_empty());
}

/// File-backed state is never persisted, and snapshots stay bounded.
#[test]
fn snapshot_limits() {
    use CustomElementFormEntryValue as Value;
    let (mut model, keys) = attached("<x-a></x-a><x-b></x-b><x-c></x-c>");
    for (key, state) in keys.iter().zip([
        CustomElementFormValue::File(file(1)),
        CustomElementFormValue::Entries(vec![entry("n", Value::File(file(1)))]),
        CustomElementFormValue::Entries(vec![entry("n", Value::Text("t".into()))]),
    ]) {
        model
            .set_custom_element_form_value(key, None, Some(state))
            .unwrap();
    }
    let snapshot = model.capture_state(ControlStatePrivacy::Public);
    assert_eq!(snapshot.custom_elements.len(), 1);
    assert_eq!(
        snapshot
            .diagnostics
            .iter()
            .map(|d| d.code)
            .collect::<Vec<_>>(),
        ["state-file-omitted", "state-file-omitted"]
    );

    model
        .set_custom_element_form_value(
            &keys[2],
            None,
            Some(text(&"x".repeat(MAX_CUSTOM_ELEMENT_TEXT_BYTES))),
        )
        .unwrap();
    let snapshot = model.capture_state(ControlStatePrivacy::Public);
    assert_eq!(snapshot.diagnostics[2].code, "state-byte-limit");

    let (mut full, keys) = attached(&format!("{}<x-a></x-a>", "<input>".repeat(512)));
    full.set_custom_element_form_value(&keys[0], None, Some(text("s")))
        .unwrap();
    let snapshot = full.capture_state(ControlStatePrivacy::Public);
    assert!(snapshot.custom_elements.is_empty());
    assert_eq!(snapshot.diagnostics[0].code, "state-control-limit");
}

/// Internals errors describe themselves.
#[test]
fn errors_display_their_cause() {
    use CustomElementInternalsError::*;
    for (error, message) in [
        (UnknownElement("k".into()), "unknown custom element k"),
        (NotAttached("k".into()), "custom element k has no internals"),
        (
            MissingValidationMessage,
            "invalid custom-element state requires a message",
        ),
        (
            TooManyEntries { limit: 1 },
            "custom-element value exceeds the 1-entry limit",
        ),
        (
            TextValueTooLarge { limit: 2 },
            "custom-element text exceeds the 2-byte limit",
        ),
        (
            FileValueTooLarge { limit: 3 },
            "custom-element file exceeds the 3-byte limit",
        ),
        (
            ValuePayloadTooLarge { limit: 4 },
            "custom-element value exceeds the 4-byte limit",
        ),
        (
            UnsupportedAccessibilityAction("k".into()),
            "custom element k does not expose a numeric value",
        ),
    ] {
        assert_eq!(error.to_string(), message);
    }
}
