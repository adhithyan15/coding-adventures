//! Datalist suggestions: filtering, the picker's keyboard behaviour and
//! committing a choice.

mod common;
use browser_form_controls::*;
use common::*;

fn page(attributes: &str, options: &str) -> String {
    format!("<input id=c list=l {attributes}><datalist id=l>{options}</datalist>")
}

const FRUIT: &str = "<option value=apple label=Pome>Malus</option><option value=banana>\
                     <option value=cherry disabled><option value=apple><option value=damson>";

fn values(state: &ControlSuggestionState) -> Vec<&str> {
    state
        .options
        .iter()
        .map(|option| option.value.as_str())
        .collect()
}

fn picker(key: &str, open: bool, active_index: Option<usize>) -> Option<ControlEffect> {
    Some(ControlEffect::SuggestionPickerChanged {
        key: key.into(),
        open,
        active_index,
    })
}

/// The query matches value, label or text, ignoring case; disabled and
/// duplicate options are left out.
#[test]
fn filtering() {
    let (mut model, key) = focused(&page("", FRUIT));
    let mut find = |query: &str| {
        model.open_suggestions(&key, query, 64);
        values(model.suggestion_state(&key).unwrap())
            .into_iter()
            .map(str::to_string)
            .collect::<Vec<_>>()
    };
    assert_eq!(find(""), ["apple", "banana", "damson"]);
    assert_eq!(find("AN"), ["banana"]);
    assert_eq!(find("pome"), ["apple"]);
    assert_eq!(find("malus"), ["apple"]);
    assert!(find("cherry").is_empty());
    assert!(!model.focused_suggestion_state().unwrap().open);
}

/// Suggestions must be valid for the control's type, and are shown in the
/// form they would be stored.
#[test]
fn options_are_sanitized_by_type() {
    for (attributes, options, expected) in [
        (
            "type=number min=2",
            "<option value=1><option value=03><option value=x>",
            vec!["3"],
        ),
        (
            "type=range max=10",
            "<option value=50><option value=x>",
            vec!["10"],
        ),
        (
            "type=date",
            "<option value=2024-01-01><option value=soon>",
            vec!["2024-01-01"],
        ),
        (
            "type=color",
            "<option value=#AAAAAA><option value=red>",
            vec!["#aaaaaa"],
        ),
        (
            "type=email",
            "<option value=a@b><option value=nope>",
            vec!["a@b"],
        ),
        ("maxlength=2", "<option value=abc>", vec!["ab"]),
    ] {
        let (mut model, key) = focused(&page(attributes, options));
        model.open_suggestions(&key, "", 64);
        assert_eq!(
            values(model.suggestion_state(&key).unwrap()),
            expected,
            "{attributes}"
        );
    }
}

/// Query, source list and result count are bounded, each with a diagnostic.
#[test]
fn bounds() {
    let many: String = (0..MAX_DATALIST_OPTIONS + 1)
        .map(|index| format!("<option value=v{index}>"))
        .collect();
    let (mut model, key) = focused(&page("", &many));
    model.open_suggestions(&key, "", 1000);
    let state = model.suggestion_state(&key).unwrap();
    assert_eq!(state.options.len(), MAX_SUGGESTION_RESULTS);
    assert_eq!(
        state.diagnostics.iter().map(|d| d.code).collect::<Vec<_>>(),
        ["source-option-limit", "result-limit"]
    );

    // A three-byte character straddles the limit, so the query is cut before
    // it.
    let long = "€".repeat(MAX_SUGGESTION_QUERY_BYTES);
    model.open_suggestions(&key, &long, 1);
    let state = model.suggestion_state(&key).unwrap();
    assert_eq!(state.query.len(), MAX_SUGGESTION_QUERY_BYTES / 3 * 3);
    assert_eq!(state.diagnostics[0].code, "query-truncated");
}

/// Arrow keys open the list (at the far end going up), then cycle; Enter
/// commits the active option and Escape dismisses.
#[test]
fn keyboard_picker() {
    let (mut model, key) = focused(&page("", FRUIT));
    assert_eq!(
        model.key_down(ControlKey::ArrowDown),
        picker(&key, true, Some(0))
    );
    assert_eq!(
        model.key_down(ControlKey::ArrowDown),
        picker(&key, true, Some(1))
    );
    assert_eq!(
        model.key_down(ControlKey::ArrowUp),
        picker(&key, true, Some(0))
    );
    assert_eq!(
        model.key_down(ControlKey::ArrowUp),
        picker(&key, true, Some(2))
    );
    assert_eq!(
        model.key_down(ControlKey::ArrowDown),
        picker(&key, true, Some(0))
    );
    assert_eq!(
        model.key_down(ControlKey::Escape),
        picker(&key, false, None)
    );
    assert_eq!(model.key_down(ControlKey::Escape), None);
    assert_eq!(
        model.key_down(ControlKey::ArrowUp),
        picker(&key, true, Some(2))
    );
    // Other keys still edit while the list is open.
    model.key_down(ControlKey::Home);
    assert_eq!(
        model.key_down(ControlKey::Enter),
        Some(ControlEffect::SuggestionCommitted {
            key: key.clone(),
            value: "damson".into()
        })
    );
    assert_eq!(value(&model, &key), "damson");
    assert!(model.default_state(&key).unwrap().dirty_value);
    assert_eq!(model.undo(), changed(&key, ""));
}

/// The same actions through assistive technology and the host picker.
#[test]
fn picker_actions() {
    let (mut model, key) = focused(&page("value=banana", FRUIT));
    use ControlSuggestionPickerAction::*;
    for action in [CommitActive, CommitIndex(0), Cancel] {
        assert_eq!(model.apply_suggestion_picker_action(&key, action), None);
    }
    assert_eq!(model.apply_suggestion_picker_action("nope", Cancel), None);
    // Opening with the current value filters by it.
    assert_eq!(
        model.accessibility_action(ControlAccessibilityAction::MoveSuggestion { forward: false }),
        picker(&key, true, Some(0))
    );
    assert_eq!(
        model.apply_suggestion_picker_action(&key, CommitIndex(9)),
        None
    );
    assert_eq!(
        model.apply_suggestion_picker_action(&key, CommitIndex(0)),
        picker(&key, false, None)
    );
    model.accessibility_action(ControlAccessibilityAction::ShowSuggestions("am".into()));
    assert_eq!(
        model.apply_suggestion_picker_action(&key, MovePrevious),
        picker(&key, true, Some(0))
    );
    assert_eq!(
        model.accessibility_action(ControlAccessibilityAction::CommitSuggestion),
        Some(ControlEffect::SuggestionCommitted {
            key: key.clone(),
            value: "damson".into()
        })
    );
    model.accessibility_action(ControlAccessibilityAction::ShowSuggestions(String::new()));
    assert_eq!(
        model.accessibility_action(ControlAccessibilityAction::MoveSuggestion { forward: true }),
        picker(&key, true, Some(1))
    );
    assert_eq!(
        model.accessibility_action(ControlAccessibilityAction::DismissSuggestions),
        picker(&key, false, None)
    );
}

/// An open list with no match stays without an active option.
#[test]
fn nothing_matches() {
    let (mut model, key) = focused(&page("value=zzz", FRUIT));
    assert_eq!(
        model.key_down(ControlKey::ArrowUp),
        picker(&key, false, None)
    );
    assert_eq!(
        model.key_down(ControlKey::ArrowDown),
        picker(&key, false, None)
    );
}

/// Moving or losing focus closes other controls' lists.
#[test]
fn focus_changes_close_the_list() {
    let mut model = model(&format!("{}<input id=d>", page("", FRUIT)));
    let [c, d] = ["c", "d"].map(|id| key(&model, id));
    for away in [true, false] {
        model.focus(&c);
        model.open_suggestions(&c, "", 64);
        model.focus(&c);
        assert!(model.suggestion_state(&c).unwrap().open);
        if away {
            model.focus(&d);
        } else {
            model.blur();
        }
        assert!(!model.suggestion_state(&c).unwrap().open);
    }
}

/// Controls that take no typed value, or cannot be changed, get no list.
#[test]
fn where_suggestions_do_not_apply() {
    for attributes in [
        "disabled",
        "readonly",
        "type=password",
        "type=checkbox",
        "type=radio",
        "type=file",
        "type=submit",
    ] {
        let mut model = model(&page(attributes, FRUIT));
        let key = key(&model, "c");
        assert_eq!(model.open_suggestions(&key, "", 64), None, "{attributes}");
    }
    let mut plain = model("<input id=c>");
    let key = key(&plain, "c");
    assert_eq!(plain.open_suggestions(&key, "", 64), None);
    assert_eq!(plain.open_suggestions("nope", "", 64), None);
    assert_eq!(plain.suggestion_state(&key), None);
    assert_eq!(plain.suggestion_state("nope"), None);
    assert_eq!(plain.focused_suggestion_state(), None);
}

/// The host projection is valid JSON with every field and escaping.
#[test]
fn host_json() {
    let (mut model, key) = focused(&page("", "<option value='a\"b' label='l\\'>t\tx</option>"));
    model.open_suggestions(&key, "", 1);
    let state = model.suggestion_state(&key).unwrap();
    assert_eq!(
        state.to_host_json(),
        format!(
            "{{\"key\":\"{key}\",\"open\":true,\"query\":\"\",\"activeIndex\":0,\"options\":\
             [{{\"value\":\"a\\\"b\",\"label\":\"l\\\\\",\"text\":\"t x\",\"sourceIndex\":0}}],\
             \"diagnostics\":[]}}"
        )
    );
    let closed = ControlSuggestionState {
        key: "k\u{1}\r\n\t".into(),
        options: vec![ControlSuggestionOption {
            value: "v".into(),
            label: None,
            text: String::new(),
            source_index: 2,
        }],
        diagnostics: vec![ControlSuggestionDiagnostic {
            code: "c",
            message: "m",
        }],
        ..ControlSuggestionState::default()
    };
    assert_eq!(
        closed.to_host_json(),
        "{\"key\":\"k\\u0001\\r\\n\\t\",\"open\":false,\"query\":\"\",\"activeIndex\":null,\
         \"options\":[{\"value\":\"v\",\"label\":null,\"text\":\"\",\"sourceIndex\":2}],\
         \"diagnostics\":[{\"code\":\"c\",\"message\":\"m\"}]}"
    );
}
