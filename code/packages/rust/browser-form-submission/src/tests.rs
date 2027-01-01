//! Unit tests for the submission planner.

use super::*;
use coding_adventures_html_parser::{parse_html, BrowserRenderTree};

fn model_and_document(source: &str, url: &str) -> (BrowserControlModel, BrowserDocument) {
    let parsed = parse_html(source).unwrap();
    (
        BrowserControlModel::from_render_tree(&BrowserRenderTree::from_document_with_document_url(
            &parsed, url,
        )),
        BrowserDocument::from_document(&parsed),
    )
}

#[test]
fn custom_element_values_join_native_controls_in_document_order() {
    let url = "http://example.test/form";
    let (mut model, document) = model_and_document(
        "<form id='checkout' action='/save'>\
         <input name='before' value='a'>\
         <x-tags id='tags' name='tag'></x-tags>\
         <input name='after' value='z'>\
         <button id='go'>Save</button></form>",
        url,
    );
    let key = model.form_associated_custom_elements()[0].key.clone();
    model.attach_form_associated_custom_element(&key).unwrap();
    model
        .set_custom_element_form_value(
            &key,
            Some(browser_form_controls::CustomElementFormValue::Entries(
                vec![
                    browser_form_controls::CustomElementFormEntry {
                        name: "tag".into(),
                        value: CustomElementFormEntryValue::Text("rust".into()),
                    },
                    browser_form_controls::CustomElementFormEntry {
                        name: "tag".into(),
                        value: CustomElementFormEntryValue::Text("browser".into()),
                    },
                ],
            )),
            Some(browser_form_controls::CustomElementFormValue::Text(
                "rust,browser".into(),
            )),
        )
        .unwrap();

    let activation = plan_activation(&document, &model, "control:2:id:go", url).unwrap();
    let FormActivation::Navigate(navigation) = activation else {
        panic!("expected navigation");
    };
    assert_eq!(
        navigation.url,
        "http://example.test/save?before=a&tag=rust&tag=browser&after=z"
    );
}

#[test]
fn custom_element_validity_blocks_submission_with_shared_diagnostic() {
    let url = "http://example.test/form";
    let (mut model, document) = model_and_document(
        "<form><x-rating id='rating' name='rating'></x-rating><button id='go'>Go</button></form>",
        url,
    );
    let key = model.form_associated_custom_elements()[0].key.clone();
    model.attach_form_associated_custom_element(&key).unwrap();
    model
        .set_custom_element_validity(
            &key,
            browser_form_controls::CustomElementValidity {
                value_missing: true,
                ..browser_form_controls::CustomElementValidity::default()
            },
            Some("Choose a rating".into()),
            Some("rating".into()),
        )
        .unwrap();
    let FormActivation::Invalid(diagnostics) =
        plan_activation(&document, &model, "control:0:id:go", url).unwrap()
    else {
        panic!("expected invalid activation");
    };
    assert_eq!(diagnostics[0].code, "custom-element-invalid");
    assert_eq!(diagnostics[0].key.as_deref(), Some(key.as_str()));
    assert_eq!(diagnostics[0].message, "Choose a rating");
}

#[test]
fn request_submit_dispatches_submit_then_mutable_formdata() {
    let url = "http://example.test/form";
    let (mut model, document) = model_and_document(
        "<form id='checkout' action='/save'><input name='before' value='a'>\
         <x-code id='code' name='code'></x-code>\
         <button id='draft' name='intent' value='draft'>Draft</button>\
         <button id='publish' name='intent' value='publish'>Publish</button></form>",
        url,
    );
    let custom_key = model.form_associated_custom_elements()[0].key.clone();
    model
        .attach_form_associated_custom_element(&custom_key)
        .unwrap();
    model
        .set_custom_element_form_value(
            &custom_key,
            Some(browser_form_controls::CustomElementFormValue::Text(
                "ABC".into(),
            )),
            None,
        )
        .unwrap();

    let outcome = dispatch_request_submit(
        &document,
        &model,
        0,
        Some("control:2:id:publish"),
        url,
        |event| {
            if let Some(entries) = event.form_data_mut() {
                entries.retain(|entry| entry.name != "before");
                entries.push(FormDataEntry {
                    name: "scripted".into(),
                    value: FormDataValue::Text("yes".into()),
                });
            }
        },
    )
    .unwrap();
    assert!(matches!(
        outcome.events[0],
        FormLifecycleEvent::Submit { .. }
    ));
    assert!(matches!(
        outcome.events[1],
        FormLifecycleEvent::FormData { .. }
    ));
    let FormActivation::Navigate(navigation) = outcome.activation else {
        panic!("expected navigation");
    };
    assert_eq!(
        navigation.url,
        "http://example.test/save?code=ABC&intent=publish&scripted=yes"
    );
}

#[test]
fn submit_and_reset_events_can_cancel_default_actions() {
    let url = "http://example.test/form";
    let (model, document) = model_and_document(
        "<form><input name='q' value='rust'><button id='go'>Go</button>\
         <button id='clear' type='reset'>Clear</button></form>",
        url,
    );
    let submitted = dispatch_request_submit(&document, &model, 0, None, url, |event| {
        if matches!(event, FormLifecycleEvent::Submit { .. }) {
            assert!(event.prevent_default());
        }
    })
    .unwrap();
    assert_eq!(submitted.activation, FormActivation::None);
    assert_eq!(submitted.events.len(), 1);

    let reset = dispatch_activation_with_image_coordinates(
        &document,
        &model,
        "control:2:id:clear",
        url,
        ImageSubmitCoordinates::KEYBOARD,
        |event| {
            if matches!(event, FormLifecycleEvent::Reset { .. }) {
                event.prevent_default();
            }
        },
    )
    .unwrap();
    assert_eq!(reset.activation, FormActivation::None);
    assert!(reset.events[0].default_prevented());
}

#[test]
fn check_and_report_validity_share_cancelable_invalid_events() {
    let url = "http://example.test/form";
    let (model, document) = model_and_document(
        "<form><input id='required' required><button>Go</button></form>",
        url,
    );
    let checked = check_form_validity(&document, &model, 0, |event| {
        assert!(matches!(
            event,
            FormLifecycleEvent::Invalid {
                mode: FormValidationMode::Check,
                ..
            }
        ));
        event.prevent_default();
    })
    .unwrap();
    assert!(!checked.valid);
    assert!(checked.reportable_diagnostics().is_empty());

    let reported = report_form_validity(&document, &model, 0, |_| {}).unwrap();
    assert!(!reported.valid);
    assert_eq!(reported.reportable_diagnostics(), reported.diagnostics);
    assert!(matches!(
        reported.events[0],
        FormLifecycleEvent::Invalid {
            mode: FormValidationMode::Report,
            ..
        }
    ));
}

#[test]
fn request_submit_rejects_non_submit_and_disabled_submitters() {
    let url = "http://example.test/form";
    let (model, document) = model_and_document(
        "<form><input id='field'><button id='disabled' disabled>Go</button></form>",
        url,
    );
    assert!(matches!(
        dispatch_request_submit(
            &document,
            &model,
            0,
            Some("control:0:id:field"),
            url,
            |_| {}
        ),
        Err(FormPlanningError::InvalidSubmitter(_))
    ));
    assert!(matches!(
        dispatch_request_submit(
            &document,
            &model,
            0,
            Some("control:1:id:disabled"),
            url,
            |_| {}
        ),
        Err(FormPlanningError::DisabledSubmitter(_))
    ));
}

#[test]
fn serializes_successful_controls_and_active_submitter_in_order() {
    let url = "http://example.test/form";
    let (mut model, document) = model_and_document(
        "<form action='/search'><input id='q' name='q' required>\
         <input id='off' name='off' disabled value='no'>\
         <input id='a' type='radio' name='scope' value='a'>\
         <input id='b' type='radio' name='scope' value='b' checked>\
         <select id='sort' name='sort'><option value='new'>Newest</option>\
         <option value='old' selected>Oldest</option></select>\
         <button id='go' name='commit' value='yes'>Go</button></form>",
        url,
    );
    model.focus("control:0:id:q");
    model.text_input("rust language");
    let activation = plan_activation(&document, &model, "control:5:id:go", url).unwrap();
    let FormActivation::Navigate(request) = activation else {
        panic!("expected navigation");
    };
    assert_eq!(request.method, FormMethod::Get);
    assert_eq!(
        request.url,
        "http://example.test/search?q=rust+language&scope=b&sort=old&commit=yes"
    );
}

#[test]
fn disabled_fieldset_controls_are_not_validated_or_serialized_except_in_first_legend() {
    let url = "http://example.test/form";
    let (model, document) = model_and_document(
        "<form action='/save'><fieldset disabled>\
         <legend><input id='legend' name='legend' value='yes'></legend>\
         <input id='blocked' name='blocked' required>\
         <legend><input id='second' name='second' value='no'></legend>\
         </fieldset><input id='outside' name='outside' value='ok'>\
         <button id='go'>Go</button></form>",
        url,
    );

    assert!(!model.control("control:0:id:legend").unwrap().disabled);
    assert!(model.control("control:1:id:blocked").unwrap().disabled);
    assert!(model.control("control:2:id:second").unwrap().disabled);
    let FormActivation::Navigate(request) =
        plan_activation(&document, &model, "control:4:id:go", url).unwrap()
    else {
        panic!("expected navigation");
    };
    assert_eq!(
        request.url,
        "http://example.test/save?legend=yes&outside=ok"
    );
}

#[test]
fn validation_is_bounded_and_blocks_navigation() {
    let url = "http://example.test/form";
    let (model, document) = model_and_document(
        "<form><input id='mail' name='mail' type='email' required pattern='.+@example\\.com'>\
         <button id='go'>Go</button></form>",
        url,
    );
    let FormActivation::Invalid(diagnostics) =
        plan_activation(&document, &model, "control:1:id:go", url).unwrap()
    else {
        panic!("expected invalid activation");
    };
    assert_eq!(diagnostics[0].code, "value-missing");
    assert!(diagnostics.len() <= MAX_DIAGNOSTICS);
}

#[test]
fn shared_typed_value_diagnostics_block_and_then_allow_submission() {
    let url = "http://example.test/form";
    let (mut model, document) = model_and_document(
        "<form><input id='site' name='site' type='url' value='http://['>\
         <input id='count' name='count' type='number' min='0' max='10' step='2' value='3'>\
         <button id='go'>Go</button></form>",
        url,
    );
    let FormActivation::Invalid(diagnostics) =
        plan_activation(&document, &model, "control:2:id:go", url).unwrap()
    else {
        panic!("expected invalid activation");
    };
    assert_eq!(
        diagnostics
            .iter()
            .map(|diagnostic| diagnostic.code)
            .collect::<Vec<_>>(),
        vec!["type-mismatch", "step-mismatch"]
    );

    model.focus("control:0:id:site");
    model.accessibility_action(browser_form_controls::ControlAccessibilityAction::SetValue(
        "https://example.test/path".into(),
    ));
    model.focus("control:1:id:count");
    model.accessibility_action(browser_form_controls::ControlAccessibilityAction::Increment);
    assert!(matches!(
        plan_activation(&document, &model, "control:2:id:go", url).unwrap(),
        FormActivation::Navigate(_)
    ));
}

#[test]
fn plans_urlencoded_post_and_reset_effects() {
    let url = "http://example.test/form";
    let (model, document) = model_and_document(
        "<form id='profile' action='/save' method='post'>\
         <textarea id='bio' name='bio'>hello\nworld</textarea>\
         <button id='reset' type='reset'>Reset</button>\
         <button id='save' name='intent' value='save'>Save</button></form>",
        url,
    );
    assert_eq!(
        plan_activation(&document, &model, "control:1:id:reset", url).unwrap(),
        FormActivation::Reset {
            form_id: Some("profile".into()),
            form_index: 0,
        }
    );
    let FormActivation::Navigate(request) =
        plan_activation(&document, &model, "control:2:id:save", url).unwrap()
    else {
        panic!("expected post navigation");
    };
    assert_eq!(request.method, FormMethod::Post);
    assert_eq!(request.url, "http://example.test/save");
    assert_eq!(
        request.content_type.as_deref(),
        Some("application/x-www-form-urlencoded")
    );
    assert_eq!(request.body, b"bio=hello%0D%0Aworld&intent=save".to_vec());
}

#[test]
fn encoding_uses_utf8_percent_bytes_and_form_spaces() {
    assert_eq!(
        encode_form_entries(&[FormEntry {
            name: "query".into(),
            value: "caf\u{e9} & tea".into(),
        }]),
        "query=caf%C3%A9+%26+tea"
    );
}

#[test]
fn multi_select_serialization_uses_live_enabled_selections() {
    let url = "http://example.test/form";
    let (mut model, document) = model_and_document(
        "<form><select id='tags' name='tag' multiple required>\
         <option value='a' selected>A</option>\
         <optgroup disabled><option value='b' selected>B</option></optgroup>\
         <option value='c'>C</option><option value='d' disabled>D</option>\
         </select><button id='go'>Go</button></form>",
        url,
    );
    model.select_option("control:0:id:tags", 2, false, true);
    assert_eq!(
        model.select_option("control:0:id:tags", 3, false, true),
        None
    );

    let FormActivation::Navigate(request) =
        plan_activation(&document, &model, "control:1:id:go", url).unwrap()
    else {
        panic!("expected navigation");
    };
    assert_eq!(
        request.entries,
        vec![
            FormEntry {
                name: "tag".into(),
                value: "a".into(),
            },
            FormEntry {
                name: "tag".into(),
                value: "c".into(),
            },
        ]
    );
}

#[test]
fn temporal_and_color_controls_validate_and_serialize_canonical_values() {
    let url = "http://example.test/form";
    let (mut model, document) = model_and_document(
        "<form action='/values'>\
         <input id='day' name='day' type='date' value='2024-01-02' min='2024-01-01' step='2'>\
         <input id='clock' name='clock' type='time' value='09:30:05.120' step='0.01'>\
         <input id='ink' name='ink' type='color' value='#A0b1C2'>\
         <button id='go'>Go</button></form>",
        url,
    );
    let FormActivation::Invalid(diagnostics) =
        plan_activation(&document, &model, "control:3:id:go", url).unwrap()
    else {
        panic!("expected step mismatch");
    };
    assert_eq!(diagnostics[0].code, "step-mismatch");

    model.focus("control:0:id:day");
    model.accessibility_action(browser_form_controls::ControlAccessibilityAction::Increment);
    let FormActivation::Navigate(request) =
        plan_activation(&document, &model, "control:3:id:go", url).unwrap()
    else {
        panic!("expected navigation");
    };
    assert_eq!(
        request.url,
        "http://example.test/values?day=2024-01-03&clock=09%3A30%3A05.12&ink=%23a0b1c2"
    );
}

#[test]
fn multipart_submission_is_deterministic_and_path_free() {
    let url = "http://example.test/form";
    let (mut model, document) = model_and_document(
        "<form action='/upload' method='post' enctype='multipart/form-data'>\
         <input name='title' value='Field notes'>\
         <input id='assets' name='asset' type='file' accept='image/*,.txt' multiple required>\
         <button id='go'>Upload</button></form>",
        url,
    );
    model.apply_file_selection(
        "control:1:id:assets",
        vec![
            browser_form_controls::HostFileSelection::new(
                "picker:photo",
                "/Users/example/secret/photo.png",
                Some("image/png".into()),
                vec![0x89, b'P', b'N', b'G'],
            ),
            browser_form_controls::HostFileSelection::new(
                "picker:notes",
                "notes.txt",
                Some("text/plain".into()),
                b"hello\r\nworld".to_vec(),
            ),
        ],
    );

    let first = plan_activation(&document, &model, "control:2:id:go", url).unwrap();
    let second = plan_activation(&document, &model, "control:2:id:go", url).unwrap();
    assert_eq!(first, second);
    let FormActivation::Navigate(request) = first else {
        panic!("expected multipart navigation");
    };
    assert_eq!(request.files.len(), 2);
    assert_eq!(request.files[0].file.name, "photo.png");
    assert_eq!(request.entries[1].value, "photo.png");
    let content_type = request.content_type.unwrap();
    let boundary = content_type
        .strip_prefix("multipart/form-data; boundary=")
        .unwrap();
    assert!(request
        .body
        .starts_with(format!("--{boundary}\r\n").as_bytes()));
    assert!(request
        .body
        .ends_with(format!("--{boundary}--\r\n").as_bytes()));
    let body = String::from_utf8_lossy(&request.body);
    assert!(body.contains("name=\"title\"\r\n\r\nField notes"));
    assert!(body.contains("filename=\"photo.png\"\r\nContent-Type: image/png"));
    assert!(!body.contains("/Users/example/secret"));
}

#[test]
fn multipart_payload_limit_is_enforced_before_navigation() {
    let url = "http://example.test/form";
    let (mut model, document) = model_and_document(
        "<form method='post' enctype='multipart/form-data'>\
         <input id='assets' name='asset' type='file' multiple>\
         <button id='go'>Upload</button></form>",
        url,
    );
    model.apply_file_selection(
        "control:0:id:assets",
        vec![browser_form_controls::HostFileSelection::new(
            "one",
            "one.bin",
            None,
            vec![0; MAX_MULTIPART_BYTES],
        )],
    );
    assert_eq!(
        plan_activation(&document, &model, "control:1:id:go", url),
        Err(FormPlanningError::PayloadTooLarge {
            limit: MAX_MULTIPART_BYTES,
        })
    );
}

#[test]
fn image_submit_coordinates_expand_in_document_order() {
    let url = "http://example.test/form";
    let (model, document) = model_and_document(
        "<form action='/map'><input name='before' value='a'>\
         <input id='pin' type='image' name='pin' alt='Choose'>\
         <input name='after' value='b'></form>",
        url,
    );
    let FormActivation::Navigate(request) = plan_activation_with_image_coordinates(
        &document,
        &model,
        "control:1:id:pin",
        url,
        ImageSubmitCoordinates::from_local_point(12.9, 7.2),
    )
    .unwrap() else {
        panic!("expected image submission");
    };
    assert_eq!(
        request.entries,
        vec![
            FormEntry {
                name: "before".into(),
                value: "a".into()
            },
            FormEntry {
                name: "pin.x".into(),
                value: "12".into()
            },
            FormEntry {
                name: "pin.y".into(),
                value: "7".into()
            },
            FormEntry {
                name: "after".into(),
                value: "b".into()
            },
        ]
    );
    assert_eq!(
        request.url,
        "http://example.test/map?before=a&pin.x=12&pin.y=7&after=b"
    );
}

#[test]
fn keyboard_image_submit_and_dirname_are_deterministic() {
    let url = "http://example.test/form";
    let (mut model, document) = model_and_document(
        "<form action='/search' dir='rtl'>\
         <input id='query' name='q' dirname='q.dir' dir='auto' value='שלום'>\
         <textarea id='notes' dirname='notes.dir' dir='ltr'>neutral 123</textarea>\
         <input id='go' type='image' alt='Search'></form>",
        url,
    );
    assert_eq!(
        model.directionality("control:0:id:query").unwrap().as_str(),
        "rtl"
    );
    model.focus("control:0:id:query");
    model.accessibility_action(browser_form_controls::ControlAccessibilityAction::SetValue(
        "123 -".into(),
    ));
    assert_eq!(
        model.directionality("control:0:id:query").unwrap().as_str(),
        "rtl"
    );
    model.accessibility_action(browser_form_controls::ControlAccessibilityAction::SetValue(
        "Venture".into(),
    ));
    let FormActivation::Navigate(request) =
        plan_activation(&document, &model, "control:2:id:go", url).unwrap()
    else {
        panic!("expected keyboard image submission");
    };
    assert_eq!(
        request.entries,
        vec![
            FormEntry {
                name: "q".into(),
                value: "Venture".into()
            },
            FormEntry {
                name: "q.dir".into(),
                value: "ltr".into()
            },
            FormEntry {
                name: "notes.dir".into(),
                value: "ltr".into()
            },
            FormEntry {
                name: "x".into(),
                value: "0".into()
            },
            FormEntry {
                name: "y".into(),
                value: "0".into()
            },
        ]
    );
}

#[test]
fn image_coordinate_normalization_is_bounded() {
    assert_eq!(
        ImageSubmitCoordinates::from_local_point(-2.0, f64::NAN),
        ImageSubmitCoordinates::KEYBOARD
    );
    assert_eq!(
        ImageSubmitCoordinates::from_local_point(f64::INFINITY, u32::MAX as f64 + 10.0),
        ImageSubmitCoordinates { x: 0, y: u32::MAX }
    );
}

#[test]
fn submission_preserves_effective_form_and_submitter_targets() {
    let url = "http://example.test/form";
    let (model, document) = model_and_document(
        "<head><base target='reports'></head><body><form action='/save' rel='noreferrer'>\
         <button id='default' name='mode' value='default'>Default</button>\
         <button id='blank' name='mode' value='blank' formtarget='_blank'>Blank</button>\
         </form></body>",
        url,
    );

    let FormActivation::Navigate(default) =
        plan_activation(&document, &model, "control:0:id:default", url).unwrap()
    else {
        panic!("expected default submission navigation");
    };
    assert_eq!(default.target.as_deref(), Some("reports"));
    assert!(default.rel_noopener);
    assert!(default.rel_noreferrer);

    let FormActivation::Navigate(blank) =
        plan_activation(&document, &model, "control:1:id:blank", url).unwrap()
    else {
        panic!("expected submitter navigation");
    };
    assert_eq!(blank.target.as_deref(), Some("_blank"));
}

/// Markup that uses up a projection's copy budget on text that is only
/// shown, before anything after it is read.
fn budget_spent() -> String {
    "<label>".repeat(100) + &"shown ".repeat(20_000) + &"</label>".repeat(100)
}

fn refused(diagnostics: &[coding_adventures_html_parser::ParserDiagnostic]) -> bool {
    diagnostics
        .iter()
        .any(|diagnostic| diagnostic.code == "projection-copy-limit")
}

/// The one navigation that submitting `form` with its button makes.
fn submitted(source: &str, url: &str) -> (BrowserDocument, FormNavigation) {
    let (model, document) = model_and_document(source, url);
    let button = model
        .bindings()
        .iter()
        .find(|binding| binding.control_type == "submit")
        .expect("the form has a button")
        .key
        .clone();
    match plan_activation(&document, &model, &button, url).unwrap() {
        FormActivation::Navigate(navigation) => (document, navigation),
        other => panic!("expected navigation, got {other:?}"),
    }
}

#[test]
fn long_values_are_submitted_byte_for_byte_with_the_budget_spent() {
    let long = "v".repeat(20_000);
    let source = budget_spent()
        + "<form action=/save method=post>"
        + &"<fieldset><label>l".repeat(40)
        + &format!(
            "<textarea name=area>{long}</textarea>\
             <select name=text><option>{long}</select>\
             <select name=marked><option><b>{long}</b></select>\
             <select name=labelled><option label={long}></select>\
             <input name=hidden type=hidden value={long}>\
             <input name=typed value={long}>\
             <button>Go</button>"
        );
    let (document, navigation) = submitted(&source, "http://example.test/form");
    assert!(refused(&document.diagnostics), "the budget was spent");
    let parsed = parse_html(&source).unwrap();
    let render = BrowserRenderTree::from_document(&parsed);
    assert!(refused(&render.diagnostics), "for the control model too");
    let names = ["area", "text", "marked", "labelled", "hidden", "typed"];
    let expected: Vec<FormEntry> = names
        .iter()
        .map(|name| FormEntry {
            name: name.to_string(),
            value: long.clone(),
        })
        .collect();
    assert_eq!(navigation.entries, expected);
}

#[test]
fn a_form_with_a_value_that_cannot_be_read_whole_is_not_submitted() {
    // One option's text holds another's, at every level, so the outer
    // ones cannot all be given whole.
    let source = "<form action=/save>".to_string()
        + &"<select name=s><option><object>".repeat(100)
        + "<select name=s><option>"
        + &"w".repeat(100_000)
        + &"</select></object></select>".repeat(100)
        + "<button>Go</button>";
    let url = "http://example.test/form";
    let (model, document) = model_and_document(&source, url);
    assert!(model.values_unavailable());
    let button = model
        .bindings()
        .iter()
        .find(|binding| binding.control_type == "submit")
        .expect("the form has a button")
        .key
        .clone();
    assert_eq!(
        plan_activation(&document, &model, &button, url),
        Err(FormPlanningError::ValueUnavailable)
    );
}

#[test]
fn a_base_left_unused_by_the_projection_still_says_where_a_form_goes() {
    let base = format!("http://other.test/{}/", "b".repeat(10_000));
    let source = format!("<base href={base} target=_blank>")
        + &"<a href=x>a</a>".repeat(400)
        + "<form action=save method=post><input name=q value=1><button>Go</button>";
    let (document, navigation) = submitted(&source, "http://example.test/form");
    assert!(document.forms[0].resolved_action.is_none(), "refused");
    assert_eq!(navigation.url, format!("{base}save"));
    assert_eq!(navigation.target.as_deref(), Some("_blank"));
}
