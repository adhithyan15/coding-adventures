//! Unit tests.

use super::*;
use coding_adventures_html_parser::parse_browser_render_tree;

#[test]
fn keyboard_pointer_and_disabled_semantics_are_host_neutral() {
    let mut tree = parse_browser_render_tree(
        "<input id='q' value='go'><input id='off' disabled>\
         <input id='check' type='checkbox'><button id='save'>Save</button>",
    )
    .unwrap();
    let mut model = BrowserControlModel::from_render_tree(&tree);

    assert_eq!(
        model.focus_next(false),
        Some(ControlEffect::Focused("control:0:id:q".into()))
    );
    assert!(matches!(
        model.text_input("!"),
        Some(ControlEffect::ValueChanged { value, .. }) if value == "go!"
    ));
    assert_eq!(model.focus("control:1:id:off"), None);
    assert_eq!(
        model.pointer_activate("control:2:id:check"),
        Some(ControlEffect::CheckedChanged {
            key: "control:2:id:check".into(),
            checked: true,
        })
    );
    model.sync_render_tree(&mut tree);
    let states = control_states(&tree);
    assert_eq!(states[0].value, "go!");
    assert!(states[2].checked && states[2].focused);
}

#[test]
fn disabled_fieldsets_exempt_only_their_first_legend_subtree() {
    let mut tree = parse_browser_render_tree(
        "<form><fieldset disabled>\
         <legend><input id='legend-control'></legend>\
         <input id='blocked'>\
         <legend><input id='second-legend-control'></legend>\
         <fieldset><legend>Nested</legend><input id='nested-blocked'></fieldset>\
         </fieldset><input id='outside'></form>",
    )
    .unwrap();
    let mut model = BrowserControlModel::from_render_tree(&tree);

    let disabled = |id: &str| {
        model
            .controls()
            .iter()
            .find(|control| control.key.ends_with(&format!("id:{id}")))
            .map(|control| control.disabled)
    };
    assert_eq!(disabled("legend-control"), Some(false));
    assert_eq!(disabled("blocked"), Some(true));
    assert_eq!(disabled("second-legend-control"), Some(true));
    assert_eq!(disabled("nested-blocked"), Some(true));
    assert_eq!(disabled("outside"), Some(false));
    assert_eq!(model.focus("control:1:id:blocked"), None);

    model.sync_render_tree(&mut tree);
    let states = control_states(&tree);
    assert!(states[1].disabled);
    assert!(states[2].disabled);
    assert!(states[3].disabled);
}

#[test]
fn select_and_radio_transitions_are_deterministic() {
    let tree = parse_browser_render_tree(
        "<select id='choice'><option>One</option><option>Two</option></select>\
         <input id='a' type='radio' name='group' checked>\
         <input id='b' type='radio' name='group'>",
    )
    .unwrap();
    let mut model = BrowserControlModel::from_render_tree(&tree);
    model.focus("control:0:id:choice");
    assert!(matches!(
        model.key_down(ControlKey::ArrowDown),
        Some(ControlEffect::ValueChanged { value, .. }) if value == "Two"
    ));
    model.pointer_activate("control:2:id:b");
    assert!(!model.controls()[1].checked);
    assert!(model.controls()[2].checked);
}

#[test]
fn radio_groups_and_reset_baselines_are_scoped_to_their_form() {
    let tree = parse_browser_render_tree(
        "<form id='first'><input id='a' type='radio' name='scope' checked value='a'>\
         <input id='b' type='radio' name='scope' value='b'><input id='q' value='initial'></form>\
         <form id='second'><input id='c' type='radio' name='scope' checked value='c'></form>",
    )
    .unwrap();
    let mut model = BrowserControlModel::from_render_tree(&tree);

    model.pointer_activate("control:1:id:b");
    model.focus("control:2:id:q");
    model.text_input(" changed");
    assert!(!model.controls()[0].checked);
    assert!(model.controls()[1].checked);
    assert!(model.controls()[3].checked);

    model.reset_form(Some("first"), Some(0));
    assert!(model.controls()[0].checked);
    assert!(!model.controls()[1].checked);
    assert_eq!(model.controls()[2].value, "initial");
    assert!(model.controls()[3].checked);
}

#[test]
fn selection_replacement_and_deletion_are_utf8_safe() {
    let tree = parse_browser_render_tree("<input id='q' value='café'>").unwrap();
    let mut model = BrowserControlModel::from_render_tree(&tree);
    let key = "control:0:id:q";
    model.focus(key);

    model.set_selection(key, 3, 4);
    model.text_input("è");
    assert_eq!(model.control(key).unwrap().value, "cafè");
    assert_eq!(
        model.editor(key).unwrap().selection,
        ControlSelection::collapsed(4)
    );

    model.key_down(ControlKey::Backspace);
    assert_eq!(model.control(key).unwrap().value, "caf");
    model.set_selection(key, 2, 2);
    model.key_down(ControlKey::Delete);
    assert_eq!(model.control(key).unwrap().value, "ca");
}

#[test]
fn shifted_navigation_composition_and_multiline_boundaries_share_editor_state() {
    let tree = parse_browser_render_tree("<textarea id='notes'>one\ntwo</textarea>").unwrap();
    let mut model = BrowserControlModel::from_render_tree(&tree);
    let key = "control:0:id:notes";
    assert_eq!(model.control(key).unwrap().value, "one\ntwo");
    model.focus(key);

    model.key_down(ControlKey::Home);
    assert_eq!(
        model.editor(key).unwrap().selection,
        ControlSelection::collapsed(4)
    );
    model.key_down_with_shift(ControlKey::ArrowRight, true);
    model.key_down_with_shift(ControlKey::ArrowRight, true);
    assert_eq!(
        model.editor(key).unwrap().selection,
        ControlSelection {
            anchor: 4,
            focus: 6
        }
    );

    model.update_composition("三");
    assert_eq!(model.control(key).unwrap().value, "one\ntwo");
    model.commit_composition();
    assert_eq!(model.control(key).unwrap().value, "one\n三o");
    assert_eq!(model.editor(key).unwrap().composition, None);

    model.key_down(ControlKey::End);
    model.key_down(ControlKey::Enter);
    assert_eq!(model.control(key).unwrap().value, "one\n三o\n");
}

#[test]
fn validation_metadata_focuses_first_invalid_and_syncs_without_duplication() {
    let mut tree = parse_browser_render_tree(
        "<input id='first' aria-description='Helpful'><input id='second'>",
    )
    .unwrap();
    let mut model = BrowserControlModel::from_render_tree(&tree);
    let first = "control:0:id:first";
    model.set_invalid(first, "This field is required.");
    model.focus_first_invalid();
    model.sync_render_tree(&mut tree);
    model.sync_render_tree(&mut tree);

    let node = &tree.children[0];
    assert_eq!(model.focused_key(), Some(first));
    assert_eq!(node.aria_invalid.as_deref(), Some("true"));
    assert_eq!(
        node.accessible_description.as_deref(),
        Some("Helpful. This field is required.")
    );

    model.clear_validation();
    model.sync_render_tree(&mut tree);
    assert_eq!(tree.children[0].aria_invalid, None);
    assert_eq!(
        tree.children[0].accessible_description.as_deref(),
        Some("Helpful")
    );
}

#[test]
fn password_editing_keeps_the_value_private_from_display_projection() {
    let tree =
        parse_browser_render_tree("<input id='password' type='password' value='secret'>").unwrap();
    let mut model = BrowserControlModel::from_render_tree(&tree);
    let key = "control:0:id:password";
    model.focus(key);
    model.set_selection(key, 0, 6);
    model.text_input("private");

    let control = model.control(key).unwrap();
    assert_eq!(control.value, "private");
    assert_eq!(control.display_value(), "*******");
}

#[test]
fn clipboard_edits_unicode_ranges_without_disclosing_passwords() {
    let tree = parse_browser_render_tree(
        "<input id='plain' value='café'><input id='secret' type='password' value='hidden'>",
    )
    .unwrap();
    let mut model = BrowserControlModel::from_render_tree(&tree);
    let plain = "control:0:id:plain";
    model.focus(plain);
    model.set_selection(plain, 3, 4);
    assert_eq!(model.copy_selection().as_deref(), Some("é"));
    let cut = model.cut_selection().unwrap();
    assert_eq!(cut.text, "é");
    model.paste_text("è");
    assert_eq!(model.control(plain).unwrap().value, "cafè");

    let secret = "control:1:id:secret";
    model.focus(secret);
    model.set_selection(secret, 0, 6);
    assert_eq!(model.copy_selection(), None);
    assert_eq!(model.cut_selection(), None);
    assert_eq!(model.control(secret).unwrap().value, "hidden");
}

#[test]
fn pointer_drag_viewport_blink_and_composition_geometry_are_deterministic() {
    let tree =
        parse_browser_render_tree("<textarea id='notes'>zero\none two three four</textarea>")
            .unwrap();
    let mut model = BrowserControlModel::from_render_tree(&tree);
    let key = "control:0:id:notes";
    let metrics = ControlTextMetrics::default();
    model.pointer_place(key, 8.0, 0.0, metrics);
    model.pointer_drag(32.0, 18.0, metrics);
    assert_eq!(
        model.editor(key).unwrap().selection,
        ControlSelection {
            anchor: 1,
            focus: 9
        }
    );
    model.pointer_release();
    model.set_selection(key, 23, 23);
    model.update_composition("界");
    let presentation = model
        .editor_presentation(
            key,
            ControlRect {
                x: 10.0,
                y: 20.0,
                width: 64.0,
                height: 28.0,
            },
            metrics,
        )
        .unwrap();
    assert!(presentation.scroll_x > 0.0);
    assert!(presentation.scroll_y > 0.0);
    assert_eq!(presentation.composition_underlines.len(), 1);
    assert!(presentation.candidate_rect.is_some());
    assert!(presentation.caret.is_some());
    assert!(model.advance_caret_blink(500));
    assert!(model
        .editor_presentation(key, presentation.viewport, metrics)
        .unwrap()
        .caret
        .is_none());
}

#[test]
fn grapheme_and_word_navigation_never_split_user_perceived_characters() {
    let tree = parse_browser_render_tree("<input id='q' value='A👩‍🚀 café two'>").unwrap();
    let mut model = BrowserControlModel::from_render_tree(&tree);
    let key = "control:0:id:q";
    model.focus(key);
    model.set_selection(key, 4, 4);
    model.key_down(ControlKey::ArrowLeft);
    assert_eq!(
        model.editor(key).unwrap().selection,
        ControlSelection::collapsed(1)
    );
    model.set_selection(key, 4, 4);
    model.key_down(ControlKey::Backspace);
    assert_eq!(model.control(key).unwrap().value, "A café two");

    model.key_down(ControlKey::End);
    model.key_down(ControlKey::WordLeft);
    assert_eq!(
        model.editor(key).unwrap().selection,
        ControlSelection::collapsed(7)
    );
    model.key_down(ControlKey::WordLeft);
    assert_eq!(
        model.editor(key).unwrap().selection,
        ControlSelection::collapsed(2)
    );
    model.key_down_with_shift(ControlKey::WordRight, true);
    assert_eq!(model.editor(key).unwrap().selection.ordered(), (2, 7));
}

#[test]
fn undo_redo_and_clipboard_flavors_are_shared_bounded_transactions() {
    let tree = parse_browser_render_tree("<input id='q' value='one &lt; two'>").unwrap();
    let mut model = BrowserControlModel::from_render_tree(&tree);
    let key = "control:0:id:q";
    model.focus(key);
    model.set_selection(key, 0, 3);
    let payload = model.copy_selection_payload().unwrap();
    assert_eq!(payload.plain_text.as_deref(), Some("one"));
    assert_eq!(payload.html.as_deref(), Some("<span>one</span>"));

    model.paste_text("three");
    assert_eq!(model.control(key).unwrap().value, "three < two");
    model.key_down(ControlKey::Undo);
    assert_eq!(model.control(key).unwrap().value, "one < two");
    assert_eq!(model.editor(key).unwrap().selection.ordered(), (0, 3));
    model.key_down(ControlKey::Redo);
    assert_eq!(model.control(key).unwrap().value, "three < two");

    model.set_selection(key, 0, 5);
    model.paste_payload(&ControlClipboardPayload {
        plain_text: None,
        html: Some("<b>four &amp; five</b><br>six".into()),
    });
    assert_eq!(model.control(key).unwrap().value, "four & five\nsix < two");

    for _ in 0..(EDIT_HISTORY_LIMIT + 25) {
        model.text_input("!");
    }
    assert_eq!(model.histories[0].undo.len(), EDIT_HISTORY_LIMIT);
}

#[test]
fn click_count_autoscroll_and_accessibility_actions_share_selection_policy() {
    let tree = parse_browser_render_tree(
        "<textarea id='notes'>one two three four five\nsecond line</textarea>",
    )
    .unwrap();
    let mut model = BrowserControlModel::from_render_tree(&tree);
    let key = "control:0:id:notes";
    let metrics = ControlTextMetrics::default();

    model.pointer_select(key, 5.0 * metrics.advance, 0.0, metrics, 2);
    assert_eq!(model.editor(key).unwrap().selection.ordered(), (4, 7));
    model.pointer_select(key, 5.0 * metrics.advance, 0.0, metrics, 3);
    assert_eq!(model.editor(key).unwrap().selection.ordered(), (0, 23));

    model.pointer_select(key, 0.0, 0.0, metrics, 1);
    model.pointer_drag_autoscroll(160.0, 80.0, 32.0, 18.0, metrics);
    assert!(model.editor(key).unwrap().scroll_x > 0.0);
    assert!(model.editor(key).unwrap().scroll_y > 0.0);

    model.accessibility_action(ControlAccessibilityAction::SelectAll);
    model.accessibility_action(ControlAccessibilityAction::ReplaceSelection(
        "accessible".into(),
    ));
    assert_eq!(model.control(key).unwrap().value, "accessible");
    model.accessibility_action(ControlAccessibilityAction::Undo);
    assert_eq!(
        model.control(key).unwrap().value,
        "one two three four five\nsecond line"
    );
}

#[test]
fn maxlength_is_live_unicode_aware_and_number_selection_is_restricted() {
    let tree = parse_browser_render_tree(
        "<input id='text' maxlength='4' value='é'>\
         <input id='number' type='number' maxlength='1' inputmode='decimal' value='3'>",
    )
    .unwrap();
    let mut model = BrowserControlModel::from_render_tree(&tree);
    let text = "control:0:id:text";
    let number = "control:1:id:number";

    model.focus(text);
    model.text_input("abcde");
    assert_eq!(model.control(text).unwrap().value, "éabc");
    model.set_selection(text, 1, 4);
    model.text_input("xyzw");
    assert_eq!(model.control(text).unwrap().value, "éxyz");

    assert_eq!(model.set_selection(number, 0, 1), None);
    let state = model.value_state(number).unwrap();
    assert!(!state.selection_supported);
    assert_eq!(state.input_mode.as_deref(), Some("decimal"));
    assert_eq!(state.value, "3");
}

#[test]
fn typed_value_states_report_email_url_and_number_diagnostics() {
    let tree = parse_browser_render_tree(
        "<input id='mail' type='email' value='not mail'>\
         <input id='site' type='url' value='http://['>\
         <input id='count' type='number' value='3' min='0' max='10' step='2'>\
         <input id='any' type='number' value='3.5' step='any'>",
    )
    .unwrap();
    let model = BrowserControlModel::from_render_tree(&tree);

    for key in ["control:0:id:mail", "control:1:id:site"] {
        assert_eq!(
            model.value_state(key).unwrap().diagnostics[0].code,
            "type-mismatch"
        );
    }
    let number = model.value_state("control:2:id:count").unwrap();
    assert_eq!(number.numeric_value, Some(3.0));
    assert_eq!(number.minimum, Some(0.0));
    assert_eq!(number.maximum, Some(10.0));
    assert_eq!(number.step, Some(2.0));
    assert_eq!(number.diagnostics[0].code, "step-mismatch");
    assert!(model.value_state("control:3:id:any").unwrap().is_valid());
}

#[test]
fn number_keyboard_and_accessibility_steps_align_clamp_and_undo() {
    let tree = parse_browser_render_tree(
        "<input id='count' type='number' value='3' min='0' max='6' step='2'>",
    )
    .unwrap();
    let mut model = BrowserControlModel::from_render_tree(&tree);
    let key = "control:0:id:count";
    model.focus(key);

    model.key_down(ControlKey::ArrowUp);
    assert_eq!(model.control(key).unwrap().value, "4");
    model.accessibility_action(ControlAccessibilityAction::Increment);
    assert_eq!(model.control(key).unwrap().value, "6");
    assert_eq!(
        model.accessibility_action(ControlAccessibilityAction::Increment),
        None
    );
    model.accessibility_action(ControlAccessibilityAction::Decrement);
    assert_eq!(model.control(key).unwrap().value, "4");
    model.accessibility_action(ControlAccessibilityAction::SetValue("invalid".into()));
    assert_eq!(
        model.value_state(key).unwrap().diagnostics[0].code,
        "bad-input"
    );
    model.accessibility_action(ControlAccessibilityAction::Increment);
    assert_eq!(model.control(key).unwrap().value, "0");
    model.accessibility_action(ControlAccessibilityAction::Undo);
    assert_eq!(model.control(key).unwrap().value, "invalid");
}

#[test]
fn multi_select_skips_disabled_options_and_exposes_accessible_choice_state() {
    let tree = parse_browser_render_tree(
        "<select id='tags' name='tag' multiple>\
         <option value='a' selected>A</option>\
         <optgroup label='locked' disabled><option value='b' selected>B</option></optgroup>\
         <option value='c'>C</option><option value='d' disabled>D</option>\
         </select>",
    )
    .unwrap();
    let mut model = BrowserControlModel::from_render_tree(&tree);
    let key = "control:0:id:tags";

    let state = model.choice_state(key).unwrap();
    assert_eq!(state.role, "listbox");
    assert_eq!(state.options.len(), 4);
    assert!(state.options[1].disabled);
    assert!(state.options[3].disabled);
    assert_eq!(model.selected_values(key).unwrap(), vec!["a"]);

    model.focus(key);
    model.key_down_with_shift(ControlKey::ArrowDown, true);
    assert_eq!(model.control(key).unwrap().selected_indices, vec![0, 2]);
    assert_eq!(model.selected_values(key).unwrap(), vec!["a", "c"]);
    assert_eq!(
        model.select_option(key, 3, false, true),
        None,
        "disabled options never enter the selection reducer"
    );
    model.accessibility_action(ControlAccessibilityAction::SelectOption {
        index: 2,
        extend: false,
        toggle: true,
    });
    assert_eq!(model.selected_values(key).unwrap(), vec!["a"]);
}

#[test]
fn checkbox_radio_and_range_actions_share_one_non_text_reducer() {
    let tree = parse_browser_render_tree(
        "<input id='check' type='checkbox'>\
         <input id='one' type='radio' name='mode' checked>\
         <input id='two' type='radio' name='mode' disabled>\
         <input id='three' type='radio' name='mode'>\
         <input id='level' type='range' min='0' max='10' step='2' value='3'>",
    )
    .unwrap();
    let mut model = BrowserControlModel::from_render_tree(&tree);

    let checkbox = "control:0:id:check";
    model.focus(checkbox);
    model.accessibility_action(ControlAccessibilityAction::SetIndeterminate(true));
    assert!(model.choice_state(checkbox).unwrap().indeterminate);
    model.accessibility_action(ControlAccessibilityAction::Toggle);
    let check_state = model.choice_state(checkbox).unwrap();
    assert_eq!(check_state.checked, Some(true));
    assert!(!check_state.indeterminate);

    model.focus("control:1:id:one");
    model.key_down(ControlKey::ArrowRight);
    assert_eq!(model.focused_key(), Some("control:3:id:three"));
    assert!(model.control("control:3:id:three").unwrap().checked);
    assert!(!model.control("control:1:id:one").unwrap().checked);

    let range = "control:4:id:level";
    model.focus(range);
    assert_eq!(model.control(range).unwrap().value, "4");
    model.key_down(ControlKey::ArrowRight);
    assert_eq!(model.control(range).unwrap().value, "6");
    model.accessibility_action(ControlAccessibilityAction::SetValue("9".into()));
    assert_eq!(model.control(range).unwrap().value, "10");
    model.key_down(ControlKey::Home);
    let range_state = model.choice_state(range).unwrap();
    assert_eq!(range_state.role, "slider");
    assert_eq!(range_state.value, Some(0.0));
    assert_eq!(range_state.minimum, Some(0.0));
    assert_eq!(range_state.maximum, Some(10.0));
    assert_eq!(range_state.step, Some(2.0));
}

#[test]
fn temporal_and_color_values_share_normalization_diagnostics_and_actions() {
    let tree = parse_browser_render_tree(
        "<input id='day' type='date' value='2024-01-02' min='2024-01-01' max='2024-01-09' step='2'>\
         <input id='month' type='month' value='2024-7'>\
         <input id='week' type='week' value='2020-W53'>\
         <input id='clock' type='time' value='09:30:05.120' step='0.5'>\
         <input id='local' type='datetime-local' value='2024-02-29T09:30'>\
         <input id='ink' type='color' value='#A0b1C2'>",
    )
    .unwrap();
    let mut model = BrowserControlModel::from_render_tree(&tree);

    let day = "control:0:id:day";
    let day_state = model.value_state(day).unwrap();
    assert!(!day_state.selection_supported);
    assert_eq!(day_state.value_text.as_deref(), Some("2024-01-02"));
    assert_eq!(day_state.diagnostics[0].code, "step-mismatch");
    model.focus(day);
    model.key_down(ControlKey::ArrowUp);
    assert_eq!(model.control(day).unwrap().value, "2024-01-03");
    model.accessibility_action(ControlAccessibilityAction::Increment);
    assert_eq!(model.control(day).unwrap().value, "2024-01-05");
    model.key_down(ControlKey::End);
    assert_eq!(model.control(day).unwrap().value, "2024-01-09");

    assert_eq!(model.control("control:1:id:month").unwrap().value, "");
    assert_eq!(
        model.control("control:2:id:week").unwrap().value,
        "2020-W53"
    );
    assert_eq!(
        model.control("control:3:id:clock").unwrap().value,
        "09:30:05.12"
    );
    assert_eq!(
        model.control("control:4:id:local").unwrap().value,
        "2024-02-29T09:30"
    );

    let color = "control:5:id:ink";
    assert_eq!(model.control(color).unwrap().value, "#a0b1c2");
    model.focus(color);
    model.accessibility_action(ControlAccessibilityAction::SetValue("#00FF7f".into()));
    let color_state = model.value_state(color).unwrap();
    assert_eq!(color_state.value_text.as_deref(), Some("#00ff7f"));
    assert!(color_state.is_valid());
    assert_eq!(
        model.accessibility_action(ControlAccessibilityAction::SetValue("blue".into())),
        None
    );
}

#[test]
fn temporal_metadata_diagnostics_are_reusable() {
    let tree = parse_browser_render_tree(
        "<input id='day' type='date' value='2024-06-01' min='bad' max='2024-05-01' step='zero'>",
    )
    .unwrap();
    let model = BrowserControlModel::from_render_tree(&tree);
    let state = model.value_state("control:0:id:day").unwrap();
    assert_eq!(
        state
            .diagnostics
            .iter()
            .map(|diagnostic| diagnostic.code)
            .collect::<Vec<_>>(),
        vec!["invalid-minimum", "invalid-step", "range-overflow"]
    );
}

#[test]
fn file_picker_contract_filters_without_retaining_host_paths() {
    let tree = coding_adventures_html_parser::parse_browser_render_tree(
        "<form id='upload'><input id='asset' name='asset' type='file' accept='image/*,.txt' multiple></form>",
    )
    .unwrap();
    let mut model = BrowserControlModel::from_render_tree(&tree);
    let key = "control:0:id:asset";
    assert_eq!(model.control(key).unwrap().kind, ControlKind::File);
    assert_eq!(
        model.pointer_activate(key),
        Some(ControlEffect::FilePickerRequested(
            ControlFilePickerRequest {
                key: key.into(),
                accept: vec![
                    FileAcceptFilter::MediaRange("image".into()),
                    FileAcceptFilter::Extension(".txt".into()),
                ],
                multiple: true,
            }
        ))
    );

    model.apply_file_selection(
        key,
        vec![
            HostFileSelection::new(
                "host:1",
                "/private/user/photo.PNG",
                Some("IMAGE/PNG; charset=binary".into()),
                vec![1, 2, 3],
            ),
            HostFileSelection::new(
                "host:2",
                "notes.txt",
                Some("text/plain".into()),
                b"notes".to_vec(),
            ),
            HostFileSelection::new(
                "host:3",
                "program.exe",
                Some("application/octet-stream".into()),
                vec![0],
            ),
        ],
    );
    let state = model.file_state(key).unwrap();
    assert_eq!(
        state
            .files
            .iter()
            .map(|file| file.name.as_str())
            .collect::<Vec<_>>(),
        vec!["photo.PNG", "notes.txt"]
    );
    assert_eq!(state.value_text, "2 files selected");
    assert_eq!(state.diagnostics[0].code, "accept-mismatch");
    assert!(!model.control(key).unwrap().value.contains("private"));

    model.apply_file_selection(
        key,
        vec![
            HostFileSelection::new(
                "host:large-1",
                "one.txt",
                Some("text/plain".into()),
                vec![0; 9 * 1024 * 1024],
            ),
            HostFileSelection::new(
                "host:large-2",
                "two.txt",
                Some("text/plain".into()),
                vec![0; 9 * 1024 * 1024],
            ),
        ],
    );
    let bounded = model.file_state(key).unwrap();
    assert_eq!(bounded.files.len(), 1);
    assert_eq!(bounded.diagnostics[0].code, "selection-too-large");

    model.reset_form(Some("upload"), Some(0));
    assert!(model.file_state(key).unwrap().files.is_empty());
    assert_eq!(
        model.file_state(key).unwrap().value_text,
        "No file selected"
    );
}

#[test]
fn dirty_default_state_survives_edits_and_clears_on_reset() {
    let tree = parse_browser_render_tree(
        "<form id='profile'><input id='name' name='name' value='Ada'>\
         <input id='news' name='news' type='checkbox' checked></form>",
    )
    .unwrap();
    let mut model = BrowserControlModel::from_render_tree(&tree);
    let name = "control:0:id:name";
    let news = "control:1:id:news";
    assert!(!model.default_state(name).unwrap().dirty_value);

    model.focus(name);
    model.set_selection(name, 0, 3);
    model.text_input("Grace");
    model.pointer_activate(news);
    assert!(model.default_state(name).unwrap().dirty_value);
    assert!(model.default_state(news).unwrap().dirty_checkedness);
    assert_eq!(model.default_state(name).unwrap().default_value, "Ada");

    model.reset_form(Some("profile"), Some(0));
    let name_state = model.default_state(name).unwrap();
    assert_eq!(name_state.value, "Ada");
    assert!(!name_state.dirty_value);
    assert!(model.default_state(news).unwrap().checked);
    assert!(!model.default_state(news).unwrap().dirty_checkedness);
}

#[test]
fn autofill_groups_fields_and_emits_input_before_change() {
    let tree = parse_browser_render_tree(
        "<form autocomplete='on'>\
         <input id='given' name='given-name' autocomplete='section-contact shipping given-name'>\
         <input id='password' type='password' autocomplete='current-password'>\
         <select id='country' name='country' autocomplete='section-contact country-name'>\
         <option>GB</option><option>US</option></select></form>",
    )
    .unwrap();
    let mut model = BrowserControlModel::from_render_tree(&tree);
    let descriptors = model.autofill_descriptors();
    assert_eq!(descriptors[0].section.as_deref(), Some("section-contact"));
    assert_eq!(descriptors[0].address_type.as_deref(), Some("shipping"));
    assert_eq!(descriptors[0].purpose, "given-name");
    assert!(descriptors[1].sensitive);

    let outcome = model.apply_autofill(&ControlAutofillTransaction {
        privacy: ControlStatePrivacy::Public,
        values: vec![
            ControlAutofillValue {
                section: Some("section-contact".into()),
                purpose: "given-name".into(),
                value: "Grace".into(),
            },
            ControlAutofillValue {
                section: None,
                purpose: "current-password".into(),
                value: "secret".into(),
            },
            ControlAutofillValue {
                section: Some("section-contact".into()),
                purpose: "country-name".into(),
                value: "US".into(),
            },
        ],
    });
    assert_eq!(model.control("control:0:id:given").unwrap().value, "Grace");
    assert_eq!(model.control("control:1:id:password").unwrap().value, "");
    assert_eq!(model.control("control:2:id:country").unwrap().value, "US");
    assert_eq!(outcome.effects.len(), 2);
    assert_eq!(
        outcome
            .events
            .iter()
            .map(|event| event.kind)
            .collect::<Vec<_>>(),
        vec![
            ControlMutationEventKind::Input,
            ControlMutationEventKind::Change,
            ControlMutationEventKind::Input,
            ControlMutationEventKind::Change,
        ]
    );
}

#[test]
fn history_snapshot_restores_native_state_and_custom_callbacks() {
    let source = "<form><input id='query' name='search' value='before'>\
                  <x-rating id='rating' name='rating'></x-rating></form>";
    let tree = parse_browser_render_tree(source).unwrap();
    let mut model = BrowserControlModel::from_render_tree(&tree);
    let custom_key = model.form_associated_custom_elements()[0].key.clone();
    model
        .attach_form_associated_custom_element(&custom_key)
        .unwrap();
    model
        .set_custom_element_form_value(
            &custom_key,
            Some(CustomElementFormValue::Text("4".into())),
            Some(CustomElementFormValue::Text("restore:4".into())),
        )
        .unwrap();
    model.take_custom_element_lifecycle_events();
    model.focus("control:0:id:query");
    model.set_selection("control:0:id:query", 0, 6);
    model.text_input("saved");
    let snapshot = model.capture_state(ControlStatePrivacy::Public);

    model.set_selection("control:0:id:query", 0, 5);
    model.text_input("later");
    model.restore_state(&snapshot);
    assert_eq!(model.control("control:0:id:query").unwrap().value, "saved");
    assert!(matches!(
        model.take_custom_element_lifecycle_events().as_slice(),
        [CustomElementLifecycleEvent::FormStateRestore {
            mode: CustomElementStateRestoreMode::Restore,
            state: CustomElementFormValue::Text(state),
            ..
        }] if state == "restore:4"
    ));
}

#[test]
fn history_snapshot_never_persists_custom_file_payloads() {
    let tree =
        parse_browser_render_tree("<form><x-upload id='upload' name='upload'></x-upload></form>")
            .unwrap();
    let mut model = BrowserControlModel::from_render_tree(&tree);
    let custom_key = model.form_associated_custom_elements()[0].key.clone();
    model
        .attach_form_associated_custom_element(&custom_key)
        .unwrap();
    model
        .set_custom_element_form_value(
            &custom_key,
            None,
            Some(CustomElementFormValue::File(HostFileSelection::new(
                "opaque-file",
                "secret.txt",
                Some("text/plain".into()),
                b"not history state".to_vec(),
            ))),
        )
        .unwrap();

    let snapshot = model.capture_state(ControlStatePrivacy::Credentials);

    assert!(snapshot.custom_elements.is_empty());
    assert_eq!(snapshot.diagnostics[0].code, "state-file-omitted");
    assert_eq!(
        snapshot.diagnostics[0].key.as_deref(),
        Some(custom_key.as_str())
    );
}

#[test]
fn datalist_queries_and_picker_transactions_share_typed_value_policy() {
    let tree = parse_browser_render_tree(
        "<input id='city' list='cities'><datalist id='cities'>\
         <option value='SFO' label='San Francisco'>Bay Area</option>\
         <option value='SEA'>Seattle</option><option value='SFO'>Duplicate</option>\
         <option value='PDX' disabled>Portland</option></datalist>\
         <input id='count' type='number' min='0' max='10' step='2' list='counts'>\
         <datalist id='counts'><option value='4'><option value='3'><option value='many'></datalist>",
    )
    .unwrap();
    let mut model = BrowserControlModel::from_render_tree(&tree);
    let city = "control:0:id:city";
    let count = "control:1:id:count";

    model.open_suggestions(city, "bay", 8).unwrap();
    let state = model.suggestion_state(city).unwrap();
    assert_eq!(state.options.len(), 1);
    assert_eq!(state.options[0].value, "SFO");
    assert!(state.to_host_json().contains("\"sourceIndex\":0"));

    model.open_suggestions(city, "", 1).unwrap();
    assert_eq!(model.suggestion_state(city).unwrap().options.len(), 1);
    assert_eq!(
        model.suggestion_state(city).unwrap().diagnostics[0].code,
        "result-limit"
    );

    model.open_suggestions(count, "", 8).unwrap();
    assert_eq!(
        model
            .suggestion_state(count)
            .unwrap()
            .options
            .iter()
            .map(|option| option.value.as_str())
            .collect::<Vec<_>>(),
        vec!["4"]
    );

    model.focus(city).unwrap();
    model
        .apply_suggestion_picker_action(city, ControlSuggestionPickerAction::Cancel)
        .unwrap();
    model.key_down(ControlKey::ArrowDown).unwrap();
    assert_eq!(
        model.focused_suggestion_state().unwrap().active_index,
        Some(0)
    );
    model
        .accessibility_action(ControlAccessibilityAction::MoveSuggestion { forward: true })
        .unwrap();
    assert_eq!(
        model.focused_suggestion_state().unwrap().active_index,
        Some(1)
    );
    assert_eq!(
        model.key_down(ControlKey::Enter),
        Some(ControlEffect::SuggestionCommitted {
            key: city.into(),
            value: "SEA".into(),
        })
    );
    assert_eq!(model.control(city).unwrap().value, "SEA");
    assert!(model.default_state(city).unwrap().dirty_value);
    assert!(!model.focused_suggestion_state().unwrap().open);
}

#[test]
fn constrained_focus_traversal_skips_controls_outside_the_projection() {
    let tree = parse_browser_render_tree(
        "<button id='before'>Before</button><button id='inside'>Inside</button>\
         <button id='after'>After</button>",
    )
    .unwrap();
    let mut model = BrowserControlModel::from_render_tree(&tree);
    let projected = vec!["control:1:id:inside".to_string()];

    assert_eq!(
        model.focus_next_in(&projected, false),
        Some(ControlEffect::Focused("control:1:id:inside".into()))
    );
    assert_eq!(
        model.focus_next_in(&projected, true),
        Some(ControlEffect::Focused("control:1:id:inside".into()))
    );
}

#[test]
fn output_dependencies_recalculate_and_reset_transactionally() {
    let mut tree = parse_browser_render_tree(
        "<form id='calc'><input id='a' value='2'><input id='b' value='3'>\
         <output id='sum' for='a b' value='ignored'>waiting</output></form>",
    )
    .unwrap();
    let mut model = BrowserControlModel::from_render_tree(&tree);
    let output = "live:0:id:sum";
    assert_eq!(model.live_value_state(output).unwrap().text, "waiting");
    assert_eq!(
        model
            .output_dependencies(output)
            .iter()
            .map(|dependency| (dependency.id.as_str(), dependency.value.as_str()))
            .collect::<Vec<_>>(),
        vec![("a", "2"), ("b", "3")]
    );

    model.focus("control:0:id:a").unwrap();
    model
        .accessibility_action(ControlAccessibilityAction::SetValue("7".into()))
        .unwrap();
    assert_eq!(
        model.recalculate_output(output, |values| {
            values
                .iter()
                .filter_map(|value| value.value.parse::<i32>().ok())
                .sum::<i32>()
                .to_string()
        }),
        Some(ControlEffect::LiveValueChanged {
            key: output.into(),
            value: "10".into(),
        })
    );
    model.sync_render_tree(&mut tree);
    assert_eq!(model.live_value_state(output).unwrap().text, "10");

    model.reset_form(Some("calc"), Some(0));
    assert_eq!(model.live_value_state(output).unwrap().text, "waiting");
}

#[test]
fn meter_and_progress_publish_normalized_accessibility_state() {
    let tree = parse_browser_render_tree(
        "<meter id='health' min='0' max='10' low='3' high='7' optimum='9' value='2'>Low</meter>\
         <progress id='download' max='20'>Loading</progress>",
    )
    .unwrap();
    let mut model = BrowserControlModel::from_render_tree(&tree);
    assert_eq!(
        model.recalculate_output("live:0:id:health", |_| {
            panic!("meter must not invoke an output calculator")
        }),
        None
    );
    let meter = model.live_value_state("live:0:id:health").unwrap();
    assert_eq!(meter.value, Some(2.0));
    assert_eq!(meter.position, Some(0.2));
    assert_eq!(meter.meter_region, Some(MeterValueRegion::EvenLessGood));
    assert_eq!(meter.value_text, "2 of 10");

    let progress = model.live_value_state("live:1:id:download").unwrap();
    assert!(progress.indeterminate);
    assert_eq!(progress.position, None);
    assert_eq!(progress.value_text, "indeterminate");

    model
        .set_live_value("live:1:id:download", Some("25"))
        .unwrap();
    let progress = model.live_value_state("live:1:id:download").unwrap();
    assert_eq!(progress.value, Some(20.0));
    assert_eq!(progress.position, Some(1.0));
    assert!(model
        .live_value_states_host_json()
        .contains("\"kind\":\"progress\""));
}
