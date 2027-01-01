//! Retained state: dirtiness, reset, history snapshot and restore, autofill.

mod common;
use browser_form_controls::*;
use common::*;

/// Editing marks a control dirty; the default stays what the page authored.
#[test]
fn default_state() {
    let (mut model, key) = focused("<input id=c value=a>");
    model.text_input("b");
    assert_eq!(
        model.default_state(&key),
        Some(ControlDefaultState {
            key: key.clone(),
            default_value: "a".into(),
            value: "ab".into(),
            default_checked: false,
            checked: false,
            dirty_value: true,
            dirty_checkedness: false,
        })
    );
    assert_eq!(model.default_state("nope"), None);
}

/// Reset restores only the named form: values, checkedness, indeterminate,
/// selection, files and outputs, and reports each control that changed.
#[test]
fn reset() {
    let mut model = model(
        "<form id=f><input id=t value=a><input id=k type=checkbox><input id=i type=checkbox>\
         <select id=s multiple><option selected>x<option>y</select>\
         <select id=o><option>x<option>y</select><input id=file type=file>\
         <input id=same value=s><select id=m multiple><option>x<option>y</select><output id=out>0</output><output id=quiet>q</output>\
         <meter value=1></meter></form>\
         <input id=owned form=f><form><input id=other value=o></form><input id=loose>",
    );
    let [t, k, i, s, o, m, file, owned, other, loose] = [
        "t", "k", "i", "s", "o", "m", "file", "owned", "other", "loose",
    ]
    .map(|id| key(&model, id));
    for control in [&t, &owned, &other, &loose] {
        model.focus(control);
        model.text_input("!");
    }
    model.pointer_activate(&k);
    model.set_indeterminate(&i, true);
    model.select_option(&s, 1, false, true);
    // Same selection, different active option.
    model.select_option(&o, 1, false, false);
    model.select_option(&o, 0, false, false);
    // Toggling twice restores the selection but moves the active option.
    model.select_option(&m, 1, false, true);
    model.select_option(&m, 1, false, true);
    model.apply_file_selection(&file, vec![HostFileSelection::new("1", "a", None, vec![])]);
    let output = model.live_value_states()[0].key.clone();
    model.set_live_value(&output, Some("5"));
    model.focus(&t);

    let effects = model.reset_form(Some("f"), Some(0));
    let reset: Vec<&str> = effects
        .iter()
        .map(|effect| match effect {
            ControlEffect::ValueChanged { key, .. } => key.as_str(),
            ControlEffect::LiveValueChanged { key, .. } => key.as_str(),
            other => panic!("unexpected {other:?}"),
        })
        .collect();
    assert_eq!(reset, [&t, &k, &i, &s, &file, &m, &owned, &output]);
    assert_eq!(value(&model, &t), "a");
    assert!(model.control(&t).unwrap().focused);
    assert_eq!(value(&model, &other), "o!");
    assert_eq!(value(&model, &loose), "!");
    assert!(model.selected_files(&file).unwrap().is_empty());
    assert!(!model.default_state(&k).unwrap().dirty_checkedness);
}

/// An output outside any form, or owned by attribute, resets with its owner;
/// controls with no form reset together.
#[test]
fn reset_outside_forms_and_by_attribute() {
    let mut model = model(
        "<input id=loose value=l><output>o</output><form></form>\
         <form id=g></form><output form=g>p</output>",
    );
    let loose = key(&model, "loose");
    model.focus(&loose);
    model.text_input("!");
    let keys: Vec<String> = model
        .live_value_states()
        .iter()
        .map(|s| s.key.clone())
        .collect();
    model.set_live_value(&keys[0], Some("new"));
    model.set_live_value(&keys[1], Some("new"));
    assert_eq!(model.reset_form(None, None).len(), 2);
    assert_eq!(model.live_value_state(&keys[1]).unwrap().text, "new");
    assert_eq!(model.reset_form(Some("g"), Some(1)).len(), 1);
    assert_eq!(model.live_value_state(&keys[1]).unwrap().text, "p");
}

/// A snapshot leaves out buttons, files and, unless credentials were asked
/// for, passwords; restoring it reproduces values and dirtiness.
#[test]
fn capture_and_restore() {
    let page = "<input id=t><input id=p type=password><input type=file><button>b</button>\
                <input id=k type=checkbox><input id=r type=radio>\
                <select id=s multiple><option>x<option>y</select><input id=n value=n>";
    let mut source = model(page);
    let [t, p, k, r, s] = ["t", "p", "k", "r", "s"].map(|id| key(&source, id));
    source.focus(&t);
    source.text_input("typed");
    source.focus(&p);
    source.text_input("secret");
    source.pointer_activate(&k);
    source.pointer_activate(&r);
    source.select_option(&s, 1, false, false);

    let public = source.capture_state(ControlStatePrivacy::Public);
    assert_eq!(public.controls.len(), 5);
    assert!(public.controls.iter().all(|entry| entry.key != p));
    let private = source.capture_state(ControlStatePrivacy::Credentials);
    assert_eq!(private.controls.len(), 6);

    let mut restored = model(page);
    let effects = restored.restore_state(&private);
    assert_eq!(
        effects,
        vec![
            changed(&t, "typed").unwrap(),
            changed(&p, "secret").unwrap(),
            ControlEffect::CheckedChanged {
                key: k.clone(),
                checked: true
            },
            ControlEffect::CheckedChanged {
                key: r.clone(),
                checked: true
            },
            changed(&s, "y").unwrap(),
        ]
    );
    assert!(restored.default_state(&t).unwrap().dirty_value);
    // Restoring the same state again changes nothing.
    assert!(restored.restore_state(&private).is_empty());
}

/// Entries that no longer match a control are skipped, and restored select
/// indices are filtered to options that exist and are enabled.
#[test]
fn restore_ignores_stale_entries() {
    let mut model = model(
        "<select id=s multiple><option>a<option disabled>b</select><button id=b>b</button>\
         <input id=f type=file><input id=t>",
    );
    let entry = |key: String, control_type: &str| ControlRestorationEntry {
        key,
        control_type: control_type.into(),
        value: "zzz".into(),
        checked: false,
        indeterminate: false,
        selected_indices: vec![0, 1, 9],
        selected_index: 9,
        dirty_value: true,
        dirty_checkedness: false,
    };
    let [s, b, f, t] = ["s", "b", "f", "t"].map(|id| key(&model, id));
    let snapshot = ControlStateSnapshot {
        controls: vec![
            entry("gone".into(), "text"),
            entry(t.clone(), "password"),
            entry(b, "submit"),
            entry(f, "file"),
            entry(s.clone(), "select"),
        ],
        ..ControlStateSnapshot::default()
    };
    assert_eq!(
        model.restore_state(&snapshot),
        vec![changed(&s, "a").unwrap()]
    );
    assert_eq!(model.control(&s).unwrap().selected_index, 1);
    assert_eq!(value(&model, &t), "");
}

/// Each component of control state on its own counts as a change.
#[test]
fn restore_detects_each_difference() {
    let mut model = model("<input id=k type=checkbox><select id=s multiple><option>a</select>");
    let base = model.capture_state(ControlStatePrivacy::Public);
    let restore = |model: &mut BrowserControlModel, edit: &dyn Fn(&mut ControlRestorationEntry)| {
        let mut snapshot = base.clone();
        edit(&mut snapshot.controls[1]);
        let count = model.restore_state(&snapshot).len();
        model.restore_state(&base);
        count
    };
    assert_eq!(restore(&mut model, &|e| e.checked = true), 1);
    assert_eq!(restore(&mut model, &|e| e.indeterminate = true), 1);
    assert_eq!(restore(&mut model, &|e| e.selected_indices = vec![0]), 1);
    assert_eq!(restore(&mut model, &|e| e.selected_index = 1), 1);
    assert_eq!(restore(&mut model, &|_| {}), 0);
}

/// Snapshots are bounded by control count and by bytes, with a diagnostic.
#[test]
fn snapshot_bounds() {
    let many = model(&"<input>".repeat(513)).capture_state(ControlStatePrivacy::Public);
    assert_eq!(many.controls.len(), 512);
    assert_eq!(many.diagnostics.len(), 1);
    assert_eq!(many.diagnostics[0].code, "state-control-limit");

    let (mut big, key) = focused("<input id=c>");
    big.paste_text(&"x".repeat(1024 * 1024));
    let snapshot = big.capture_state(ControlStatePrivacy::Public);
    assert!(snapshot.controls.is_empty());
    assert_eq!(
        snapshot.diagnostics,
        vec![ControlStateDiagnostic {
            code: "state-byte-limit",
            key: Some(key),
            message: "form state exceeds the shared byte limit",
        }]
    );
}

fn transaction(
    privacy: ControlStatePrivacy,
    values: &[(&str, &str)],
) -> ControlAutofillTransaction {
    ControlAutofillTransaction {
        values: values
            .iter()
            .map(|(purpose, value)| ControlAutofillValue {
                section: None,
                purpose: (*purpose).into(),
                value: (*value).into(),
            })
            .collect(),
        privacy,
    }
}

/// The autocomplete tokens give section, address kind, contact kind and
/// purpose; without them the purpose is guessed from name or type.
#[test]
fn autofill_descriptors() {
    let model = model(
        "<input autocomplete='section-a shipping home TEL'>\
         <input autocomplete='billing work street-address'><input name=Contact_Email>\
         <input type=search name=q><input type=password name=pw><input name=zzz>\
         <input type=checkbox name=email><button name=email>b</button>\
         <input autocomplete=cc-number><input autocomplete=off name=email>\
         <input name=email disabled><input name=email readonly>\
         <form autocomplete=off><input name=email></form>\
         <form id=on autocomplete=on></form><input name=email form=on>",
    );
    let found: Vec<_> = model
        .autofill_descriptors()
        .into_iter()
        .map(|d| (d.purpose, d.enabled, d.sensitive))
        .collect();
    let expect = |purpose: &str, enabled, sensitive| (purpose.to_string(), enabled, sensitive);
    assert_eq!(
        found,
        vec![
            expect("tel", true, false),
            expect("street-address", true, false),
            expect("email", true, false),
            expect("search", true, false),
            expect("current-password", true, true),
            expect("cc-number", true, true),
            expect("email", false, false),
            expect("email", false, false),
            expect("email", false, false),
            expect("email", false, false),
            expect("email", true, false),
        ]
    );
    let first = &model.autofill_descriptors()[0];
    assert_eq!(first.section.as_deref(), Some("section-a"));
    assert_eq!(first.address_type.as_deref(), Some("shipping"));
    assert_eq!(first.contact_type.as_deref(), Some("home"));
}

/// Autofill writes each matching control, sanitized for its type, emitting
/// input then change; unusable or unchanged values are skipped silently.
#[test]
fn autofill_applies_typed_values() {
    let page = "<select autocomplete=country><option selected>fr<option>de\
                <option disabled>xx</select>\
                <input type=number autocomplete=transaction-amount>\
                <input type=date autocomplete=bday><input type=color autocomplete=photo>\
                <input type=range autocomplete=bday-day max=31>\
                <input autocomplete=name maxlength=3>";
    let fill = |values: &[(&str, &str)]| {
        let mut model = model(page);
        let outcome = model.apply_autofill(&transaction(ControlStatePrivacy::Public, values));
        assert_eq!(outcome.events.len(), outcome.effects.len() * 2);
        model
            .controls()
            .iter()
            .map(|control| control.value.clone())
            .collect::<Vec<_>>()
    };
    let untouched = fill(&[]);
    assert_eq!(untouched, ["fr", "", "", "#000000", "16", ""]);
    assert_eq!(
        fill(&[
            ("COUNTRY", "de"),
            ("transaction-amount", "007.5"),
            ("bday", "2000-02-29"),
            ("photo", "#ABCDEF"),
            ("bday-day", "99"),
            ("name", "Ada Lovelace"),
        ]),
        ["de", "7.5", "2000-02-29", "#abcdef", "31", "Ada"]
    );
    for junk in [
        ("country", "xx"),
        ("country", "zz"),
        ("country", "fr"),
        ("transaction-amount", "lots"),
        ("bday", "yesterday"),
        ("photo", "red"),
        ("bday-day", "soon"),
        ("bday-day", "16"),
        ("name", ""),
    ] {
        assert_eq!(fill(&[junk]), untouched, "{junk:?}");
    }
}

/// Passwords need a credentials transaction; a value for one section fills
/// only that section.
#[test]
fn autofill_privacy_and_sections() {
    let page = "<input id=p type=password><input id=a autocomplete='section-a email'>\
                <input id=b autocomplete='section-b email'>";
    let mut public = model(page);
    let [p, a, b] = ["p", "a", "b"].map(|id| key(&public, id));
    let mut wanted = transaction(
        ControlStatePrivacy::Public,
        &[("current-password", "s"), ("email", "b@x")],
    );
    wanted.values[1].section = Some("section-b".into());
    public.apply_autofill(&wanted);
    assert_eq!(value(&public, &p), "");
    assert_eq!(value(&public, &a), "");
    assert_eq!(value(&public, &b), "b@x");

    let mut private = model(page);
    wanted.privacy = ControlStatePrivacy::Credentials;
    let outcome = private.apply_autofill(&wanted);
    assert_eq!(value(&private, &p), "s");
    assert_eq!(
        outcome.events[..2],
        [
            ControlMutationEventKind::Input,
            ControlMutationEventKind::Change
        ]
        .map(|kind| {
            ControlMutationEvent {
                key: p.clone(),
                kind,
                source: ControlMutationSource::Autofill,
            }
        })
    );
}

/// Oversized transactions and values are reported and bounded.
#[test]
fn autofill_bounds() {
    let mut model = model("<input autocomplete=name>");
    let long = "x".repeat(MAX_AUTOFILL_VALUE_BYTES + 1);
    let mut wanted = transaction(ControlStatePrivacy::Public, &[("name", long.as_str())]);
    let outcome = model.apply_autofill(&wanted);
    assert_eq!(outcome.diagnostics[0].code, "autofill-value-limit");
    assert!(outcome.effects.is_empty());

    wanted.values = vec![wanted.values[0].clone(); MAX_AUTOFILL_FIELDS + 1];
    let outcome = model.apply_autofill(&wanted);
    assert_eq!(outcome.diagnostics[0].code, "autofill-field-limit");
}

/// A disabled field is described but never filled.
#[test]
fn autofill_skips_disabled_fields() {
    let mut model = model("<input autocomplete=name disabled>");
    let outcome = model.apply_autofill(&transaction(ControlStatePrivacy::Public, &[("name", "x")]));
    assert_eq!(outcome, ControlAutofillOutcome::default());
}

/// Autofilling the option already selected in a multiple select still moves
/// the active option to it.
#[test]
fn autofill_of_a_selected_option() {
    let mut model = model("<select id=m multiple autocomplete=country><option>a<option>b</select>");
    let key = key(&model, "m");
    model.select_option(&key, 1, false, true);
    model.select_option(&key, 0, false, true);
    model.select_option(&key, 0, false, true);
    let outcome = model.apply_autofill(&transaction(
        ControlStatePrivacy::Public,
        &[("country", "b")],
    ));
    assert_eq!(outcome.effects, vec![changed(&key, "b").unwrap()]);
}
