//! Controls that are operated rather than typed into: checkboxes, radios,
//! selects, ranges, numbers, temporal and color pickers, buttons.

mod common;
use browser_form_controls::*;
use common::*;

fn checked(key: &str, checked: bool) -> Option<ControlEffect> {
    Some(ControlEffect::CheckedChanged {
        key: key.to_string(),
        checked,
    })
}

/// Clicking a checkbox toggles it and clears `indeterminate`; the script
/// property is separate and only checkboxes have it.
#[test]
fn checkbox() {
    let (mut model, key) = focused("<input id=c type=checkbox>");
    assert_eq!(model.set_indeterminate(&key, true), checked(&key, false));
    assert_eq!(model.set_indeterminate(&key, true), None);
    assert_eq!(model.key_down(ControlKey::Space), checked(&key, true));
    assert!(!model.control(&key).unwrap().indeterminate);
    assert_eq!(
        model.accessibility_action(ControlAccessibilityAction::Toggle),
        checked(&key, false)
    );
    assert_eq!(
        model.accessibility_action(ControlAccessibilityAction::SetIndeterminate(true)),
        checked(&key, false)
    );
    assert_eq!(model.set_indeterminate("nope", true), None);

    let (mut off, key) = focused("<input id=c type=radio>");
    assert_eq!(off.set_indeterminate(&key, true), None);
    let mut disabled = common::model("<input id=c type=checkbox disabled>");
    let key = common::key(&disabled, "c");
    assert_eq!(disabled.set_indeterminate(&key, true), None);
    assert_eq!(disabled.pointer_activate(&key), None);
}

/// Arrow keys move the checked radio within its group (same form owner and
/// name), skipping disabled members and wrapping around.
#[test]
fn radio_arrow_keys() {
    let mut model = model(
        "<form><input id=a type=radio name=r checked><input id=x type=radio name=s checked>\
         <input id=b type=radio name=r disabled><input id=c type=radio name=r></form>\
         <form><input id=d type=radio name=r checked></form><input id=e type=radio name=r>",
    );
    let [a, c, d, x] = ["a", "c", "d", "x"].map(|id| key(&model, id));
    model.focus(&a);
    assert_eq!(model.key_down(ControlKey::ArrowDown), checked(&c, true));
    assert_eq!(model.focused_key(), Some(c.as_str()));
    assert_eq!(model.key_down(ControlKey::ArrowRight), checked(&a, true));
    assert_eq!(model.key_down(ControlKey::ArrowLeft), checked(&c, true));
    assert_eq!(model.key_down(ControlKey::ArrowUp), checked(&a, true));
    assert_eq!(model.key_down(ControlKey::Home), None);
    let on = |model: &BrowserControlModel, key: &str| model.control(key).unwrap().checked;
    assert!(on(&model, &a) && !on(&model, &c) && on(&model, &d) && on(&model, &x));
}

/// Radios with a `form` attribute group by that owner, and checking one
/// unchecks only its group.
#[test]
fn radios_owned_by_attribute() {
    let mut model = model(
        "<form id=f></form><input id=a type=radio name=r form=f checked>\
         <input id=b type=radio name=r form=f><input id=c type=radio name=r checked>\
         <input id=d type=radio name=other form=f checked>",
    );
    let [a, b, c, d] = ["a", "b", "c", "d"].map(|id| key(&model, id));
    assert_eq!(model.pointer_activate(&b), checked(&b, true));
    let on = |model: &BrowserControlModel, key: &str| model.control(key).unwrap().checked;
    assert!(!on(&model, &a) && on(&model, &c) && on(&model, &d));
    assert_eq!(model.key_down(ControlKey::ArrowDown), checked(&a, true));
    assert!(on(&model, &c) && on(&model, &d));
    // The ownerless radio is a group of its own beside the owned ones.
    model.focus(&c);
    assert_eq!(model.key_down(ControlKey::ArrowDown), checked(&c, true));
    model.pointer_activate(&c);
    assert!(on(&model, &a) && on(&model, &c));
}

/// Keyboard selection in a select moves over enabled options only, wraps,
/// and Home/End go to the first and last enabled option.
#[test]
fn select_keys() {
    let (mut model, key) = focused(
        "<select id=c><option disabled>a<option selected>b<option disabled>c<option>d\
         <option disabled>e</select>",
    );
    assert_eq!(model.key_down(ControlKey::ArrowDown), changed(&key, "d"));
    assert_eq!(model.key_down(ControlKey::ArrowRight), changed(&key, "b"));
    assert_eq!(model.key_down(ControlKey::ArrowUp), changed(&key, "d"));
    assert_eq!(model.key_down(ControlKey::ArrowLeft), changed(&key, "b"));
    assert_eq!(model.key_down(ControlKey::End), changed(&key, "d"));
    assert_eq!(model.key_down(ControlKey::Home), changed(&key, "b"));
    assert_eq!(model.key_down(ControlKey::Backspace), None);
    assert_eq!(model.key_down(ControlKey::Enter), changed(&key, "d"));
    assert_eq!(model.selected_values(&key), Some(vec!["d".into()]));
}

/// A select with no enabled option, or none at all, cannot be moved.
#[test]
fn empty_selects() {
    for source in [
        "<select id=c></select>",
        "<select id=c><option disabled>a</select>",
    ] {
        let (mut model, _) = focused(source);
        assert_eq!(model.key_down(ControlKey::ArrowDown), None, "{source}");
        assert_eq!(model.key_down(ControlKey::Home), None, "{source}");
        assert_eq!(model.key_down(ControlKey::Enter), None, "{source}");
    }
}

/// In a multiple select, plain selection replaces, toggle adds or removes,
/// and extend selects the enabled range from the anchor.
#[test]
fn multiple_select() {
    let (mut model, key) = focused(
        "<select id=c multiple><option>a<option>b<option disabled>x<option>c<option>d</select>",
    );
    let picked = |model: &BrowserControlModel| model.selected_values("control:0:id:c").unwrap();
    model.select_option(&key, 1, false, false);
    assert_eq!(picked(&model), ["b"]);
    model.select_option(&key, 4, true, false);
    assert_eq!(picked(&model), ["b", "c", "d"]);
    model.select_option(&key, 0, true, false);
    assert_eq!(picked(&model), ["a", "b"]);
    model.select_option(&key, 3, false, true);
    assert_eq!(picked(&model), ["a", "b", "c"]);
    model.accessibility_action(ControlAccessibilityAction::SelectOption {
        index: 0,
        extend: false,
        toggle: true,
    });
    assert_eq!(picked(&model), ["b", "c"]);
    // Activation toggles the active option.
    model.key_down(ControlKey::Space);
    assert_eq!(picked(&model), ["a", "b", "c"]);
}

/// Shift+arrows extend a multiple selection from where it started.
#[test]
fn shift_extends_a_multiple_select() {
    let (mut model, key) =
        focused("<select id=c multiple><option selected>a<option>b<option>c</select>");
    model.key_down_with_shift(ControlKey::ArrowDown, true);
    model.key_down_with_shift(ControlKey::ArrowDown, true);
    assert_eq!(model.selected_values(&key).unwrap(), ["a", "b", "c"]);
    model.key_down_with_shift(ControlKey::ArrowUp, true);
    assert_eq!(model.selected_values(&key).unwrap(), ["a", "b"]);
    model.key_down(ControlKey::ArrowDown);
    assert_eq!(model.selected_values(&key).unwrap(), ["c"]);
}

/// Requests naming a disabled, missing or non-select option change nothing.
#[test]
fn refused_selections() {
    let mut model = model(
        "<select id=c><option>a<option disabled>b</select>\
         <select id=d disabled><option>a</select><input id=t>",
    );
    let [c, d, t] = ["c", "d", "t"].map(|id| key(&model, id));
    for (key, index) in [(&c, 1), (&c, 2), (&d, 0), (&t, 0)] {
        assert_eq!(model.select_option(key, index, false, false), None);
    }
    assert_eq!(model.select_option("nope", 0, false, false), None);
    assert_eq!(model.selected_values(&t), None);
    assert_eq!(model.selected_values("nope"), None);
}

/// Accessibility descriptions of each choice control: role, state, options.
#[test]
fn choice_states() {
    let model = model(
        "<input id=k type=checkbox checked><input id=r type=radio disabled>\
         <select id=s><option value=1 selected>one<option disabled value=2>two</select>\
         <select id=m multiple></select><input id=g type=range min=0 max=10 value=4 step=2>\
         <input id=t>",
    );
    let state = |id| model.choice_state(&key(&model, id));
    let check = state("k").unwrap();
    assert_eq!(
        (check.role, check.checked, check.active_index, check.value),
        ("checkbox", Some(true), None, None)
    );
    let radio = state("r").unwrap();
    assert_eq!(
        (radio.role, radio.checked, radio.disabled, radio.step),
        ("radio", Some(false), true, None)
    );
    let select = state("s").unwrap();
    assert_eq!(
        (select.role, select.checked, select.active_index),
        ("combobox", None, Some(0))
    );
    assert_eq!(
        select.options,
        vec![
            ControlChoiceOptionState {
                index: 0,
                value: "1".into(),
                disabled: false,
                selected: true
            },
            ControlChoiceOptionState {
                index: 1,
                value: "2".into(),
                disabled: true,
                selected: false
            },
        ]
    );
    let list = state("m").unwrap();
    assert_eq!(
        (list.role, codes(&list.diagnostics)),
        ("listbox", vec!["no-options"])
    );
    let slider = state("g").unwrap();
    assert_eq!(
        (
            slider.role,
            slider.value,
            slider.minimum,
            slider.maximum,
            slider.step
        ),
        ("slider", Some(4.0), Some(0.0), Some(10.0), Some(2.0))
    );
    assert!(slider.diagnostics.is_empty());
    assert_eq!(state("t"), None);
    assert_eq!(model.choice_state("nope"), None);
}

/// Malformed range attributes are reported and replaced by the defaults
/// (0, 100, step 1); `step=any` is not malformed.
#[test]
fn range_attribute_diagnostics() {
    let model = model(
        "<input id=c type=range min=low max=high step=-1><input id=d type=range step=any>\
         <input id=e type=range step=wide>",
    );
    let state = |id| model.choice_state(&key(&model, id)).unwrap();
    assert_eq!(
        codes(&state("c").diagnostics),
        ["invalid-minimum", "invalid-maximum", "invalid-step"]
    );
    assert_eq!(state("c").value, Some(50.0));
    assert!(state("d").diagnostics.is_empty());
    assert_eq!(codes(&state("e").diagnostics), ["invalid-step"]);
}

/// A range value is always a step inside [min, max]; missing or unreadable
/// values start in the middle, and `max < min` pins the value to `min`.
#[test]
fn range_value_sanitization() {
    for (attributes, expected) in [
        ("", "50"),
        ("value=abc min=10 max=20", "15"),
        ("value=999", "100"),
        ("value=-5", "0"),
        ("value=5 min=0 step=4 max=10", "4"),
        ("value=5.25 step=any", "5.25"),
        ("min=10 max=2 value=5", "10"),
    ] {
        let (model, key) = focused(&format!("<input id=c type=range {attributes}>"));
        assert_eq!(value(&model, &key), expected, "{attributes}");
    }
}

/// Keys move a range by one step or to an end; already being there is no
/// change.
#[test]
fn range_keys() {
    let (mut model, key) = focused("<input id=c type=range min=0 max=10 step=5>");
    assert_eq!(model.key_down(ControlKey::ArrowUp), changed(&key, "10"));
    assert_eq!(model.key_down(ControlKey::ArrowRight), None);
    assert_eq!(model.key_down(ControlKey::ArrowDown), changed(&key, "5"));
    assert_eq!(model.key_down(ControlKey::ArrowLeft), changed(&key, "0"));
    assert_eq!(model.key_down(ControlKey::End), changed(&key, "10"));
    assert_eq!(model.key_down(ControlKey::Home), changed(&key, "0"));
    assert_eq!(model.key_down(ControlKey::Enter), None);
    let mut set =
        |text: &str| model.accessibility_action(ControlAccessibilityAction::SetValue(text.into()));
    assert_eq!(set("7"), changed(&key, "5"));
    assert_eq!(set("5"), None);
    assert_eq!(set("junk"), None);

    let (mut open, key) = focused("<input id=c type=range>");
    assert_eq!(open.key_down(ControlKey::End), changed(&key, "100"));
    assert_eq!(open.key_down(ControlKey::Home), changed(&key, "0"));
}

/// Stepping a number goes to the neighbouring step (aligning first when off
/// step), stays inside the bounds, and starts from a bound when empty.
#[test]
fn number_stepping() {
    let step = |attributes: &str, up: bool| {
        let (mut model, key) = focused(&format!("<input id=c type=number {attributes}>"));
        model.key_down(if up {
            ControlKey::ArrowUp
        } else {
            ControlKey::ArrowDown
        });
        value(&model, &key)
    };
    for (attributes, up, expected) in [
        ("value=4", true, "5"),
        ("value=4", false, "3"),
        ("value=3 min=0 step=2", true, "4"),
        ("value=3 min=0 step=2", false, "2"),
        ("value=9 max=9", true, "9"),
        ("value=1 min=1", false, "1"),
        ("", true, "1"),
        ("", false, "-1"),
        ("min=5 max=8", true, "5"),
        ("min=5 max=8", false, "8"),
        ("value=0 min=-5 step=0", false, "-1"),
    ] {
        assert_eq!(step(attributes, up), expected, "{attributes} up={up}");
    }
    let (mut fixed, _) = focused("<input id=c type=number value=4 readonly>");
    assert_eq!(fixed.key_down(ControlKey::ArrowUp), None);
    assert_eq!(
        fixed.accessibility_action(ControlAccessibilityAction::Decrement),
        None
    );
    let (mut text, _) = focused("<input id=c value=4>");
    assert_eq!(
        text.accessibility_action(ControlAccessibilityAction::Increment),
        None
    );
}

/// Temporal pickers step by their unit (a minute for times), jump to `min`
/// and `max` with Home/End, and only when those exist.
#[test]
fn temporal_keys() {
    let (mut model, key) =
        focused("<input id=c type=date value=2024-03-01 min=2024-02-01 max=2024-04-01>");
    assert_eq!(
        model.key_down(ControlKey::ArrowDown),
        changed(&key, "2024-02-29")
    );
    assert_eq!(
        model.key_down(ControlKey::ArrowUp),
        changed(&key, "2024-03-01")
    );
    assert_eq!(
        model.key_down(ControlKey::ArrowLeft),
        changed(&key, "2024-02-29")
    );
    assert_eq!(
        model.key_down(ControlKey::ArrowRight),
        changed(&key, "2024-03-01")
    );
    assert_eq!(
        model.key_down(ControlKey::Home),
        changed(&key, "2024-02-01")
    );
    assert_eq!(model.key_down(ControlKey::End), changed(&key, "2024-04-01"));
    assert_eq!(model.key_down(ControlKey::Enter), None);

    let (mut open, key) = focused("<input id=c type=time value=10:00>");
    assert_eq!(open.key_down(ControlKey::Home), None);
    assert_eq!(open.key_down(ControlKey::End), None);
    assert_eq!(open.key_down(ControlKey::ArrowUp), changed(&key, "10:01"));

    let (mut fixed, _) = focused("<input id=c type=month value=2024-01 readonly>");
    assert_eq!(fixed.key_down(ControlKey::ArrowUp), None);
}

/// A value set by assistive technology is sanitized like any other: a
/// malformed date or color is refused, and repeating a value changes nothing.
#[test]
fn typed_values_set_through_accessibility() {
    for (kind, initial, input, stored) in [
        ("date", "2024-01-01", "2024-01-02", "2024-01-02"),
        ("color", "#000000", "#AABBCC", "#aabbcc"),
    ] {
        let (mut model, key) = focused(&format!("<input id=c type={kind} value={initial}>"));
        let mut set = |text: &str| {
            model.accessibility_action(ControlAccessibilityAction::SetValue(text.into()))
        };
        assert_eq!(set(input), changed(&key, stored));
        assert_eq!(set(input), None);
        assert_eq!(set("nonsense"), None);
    }
    let (mut text, _) = focused("<input id=c value=same>");
    assert_eq!(
        text.accessibility_action(ControlAccessibilityAction::SetValue("same".into())),
        None
    );
    let (mut check, _) = focused("<input id=c type=checkbox>");
    assert_eq!(
        check.accessibility_action(ControlAccessibilityAction::SetValue("x".into())),
        None
    );
}

/// Activating a button reports the activation, a file input asks the host for
/// its picker, and a text field has no activation.
#[test]
fn activation() {
    let mut model = model("<button id=b>go</button><input id=f type=file><input id=t>");
    let [b, f, t] = ["b", "f", "t"].map(|id| key(&model, id));
    assert_eq!(
        model.pointer_activate(&b),
        Some(ControlEffect::Activated(b.clone()))
    );
    assert_eq!(
        model.pointer_activate(&f),
        Some(ControlEffect::FilePickerRequested(
            ControlFilePickerRequest {
                key: f.clone(),
                accept: Vec::new(),
                multiple: false,
            }
        ))
    );
    assert_eq!(
        model.pointer_activate(&t),
        Some(ControlEffect::Focused(t.clone()))
    );
    assert_eq!(
        model.accessibility_action(ControlAccessibilityAction::Activate),
        None
    );
}

/// Sequential focus navigation visits enabled controls in order, wraps both
/// ways, and can be limited to a host-chosen subset.
#[test]
fn sequential_focus() {
    let mut model = model("<input id=a><input id=b disabled><input id=c>");
    let [a, b, c] = ["a", "b", "c"].map(|id| key(&model, id));
    let to = |key: &str| Some(ControlEffect::Focused(key.to_string()));
    assert_eq!(model.focus_next(true), to(&c));
    assert_eq!(model.focus_next(true), to(&a));
    assert_eq!(model.focus_next(true), to(&c));
    assert_eq!(model.focus_next(false), to(&a));
    assert_eq!(model.focus_next_in(std::slice::from_ref(&b), false), None);
    assert!(model.blur());
    assert!(!model.blur());
    assert_eq!(model.focus_next(false), to(&a));
}

/// An authored `autofocus` control starts focused.
#[test]
fn autofocus() {
    let model = model("<input><input id=c autofocus>");
    assert_eq!(model.focused().unwrap().key, key(&model, "c"));
}

/// Text-only operations are refused on a control that holds no text, and
/// Shift does not extend a single-choice select.
#[test]
fn text_operations_on_non_text_controls() {
    let (mut check, _) = focused("<input id=c type=checkbox>");
    assert_eq!(check.update_composition("x"), None);
    assert_eq!(check.paste_text("x"), None);
    assert_eq!(check.undo(), None);
    assert_eq!(
        check.accessibility_action(ControlAccessibilityAction::Move {
            forward: true,
            unit: ControlNavigationUnit::Word,
            extend: false,
        }),
        None
    );
    let (mut number, _) = focused("<input id=c type=number value=1>");
    assert_eq!(number.key_down(ControlKey::SelectAll), None);

    let (mut single, key) = focused("<select id=c><option>a<option>b</select>");
    assert_eq!(
        single.key_down_with_shift(ControlKey::ArrowDown, true),
        changed(&key, "b")
    );
    assert_eq!(single.selected_values(&key).unwrap(), ["b"]);
}

/// The document order lookup finds the next control with this id, name and
/// type within one form, skipping the ones already used.
#[test]
fn document_order_lookup() {
    let model = model(
        "<form><input id=a name=n><input name=n><input type=hidden name=n></form>\
         <input name=n form=f>",
    );
    let find = |form, index, id, name, kind, used: &[usize]| {
        model.form_control_document_order(form, index, id, name, kind, used)
    };
    let first = find(None, 0, Some("a"), Some("n"), "text", &[]).unwrap();
    let second = find(None, 0, None, Some("n"), "text", &[]).unwrap();
    assert!(second > first);
    assert_eq!(find(None, 0, None, Some("n"), "text", &[second]), None);
    assert!(find(None, 0, None, Some("n"), "hidden", &[]).unwrap() > second);
    assert_eq!(find(None, 0, Some("zz"), Some("n"), "text", &[]), None);
    assert_eq!(find(None, 0, Some("a"), Some("m"), "text", &[]), None);
    assert_eq!(find(None, 0, None, Some("n"), "radio", &[]), None);
    assert!(find(Some("f"), 9, None, Some("n"), "text", &[]).is_some());
    assert_eq!(find(Some("g"), 9, None, Some("n"), "text", &[]), None);
}
