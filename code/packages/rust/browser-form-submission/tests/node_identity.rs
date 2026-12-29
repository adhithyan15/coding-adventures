//! The render projection leaves some of a form's controls out: what sits in a
//! `<button>`, `<progress>`, `<meter>` or `<output>` is read as text, and a
//! `<template>` or `<datalist>` is not shown at all. Live state must still
//! reach the control it belongs to, however many namesakes were left out
//! before it, so records are paired by their element and by nothing else.

mod common;
use browser_form_submission::*;
use common::*;

/// Type into the control with id `typed`, then submit the first form.
fn typed_then_submitted(source: &str) -> Vec<FormEntry> {
    let (mut model, document) = load(source);
    let edited = key(&model, "typed");
    model.focus(&edited);
    model.text_input("!");
    navigation(
        dispatch_request_submit(&document, &model, 0, None, URL, |_| {})
            .map(|outcome| outcome.activation),
    )
    .entries
}

/// A namesake of the same type, written ahead of the real control inside each
/// container, never takes its typed value.
#[test]
fn an_omitted_namesake_does_not_take_the_typed_value() {
    for (open, close, sent_too) in [
        ("<button type=button>", "</button>", true),
        ("<progress>", "</progress>", true),
        ("<meter>", "</meter>", true),
        ("<output>", "</output>", true),
        ("<datalist>", "</datalist>", false),
        ("<template>", "</template>", false),
    ] {
        let sent = typed_then_submitted(&format!(
            "<form>{open}<input name=q value=decoy>{close}<input id=typed name=q value=mine></form>"
        ));
        let expected: &[(&str, &str)] = if sent_too {
            &[("q", "decoy"), ("q", "mine!")]
        } else {
            &[("q", "mine!")]
        };
        assert_eq!(sent, entries(expected), "{open}");
    }
}

/// Nothing inside a `<template>` or a `<datalist>` is sent: template contents
/// are not in the document, and a datalist ancestor bars a control. Nor does
/// either block validation.
#[test]
fn template_and_datalist_controls_send_nothing() {
    let sent = submit(
        "<form id=f>\
         <template><input name=a value=1><input type=radio name=r value=t checked>\
         <select name=s><option>x</select><textarea name=t>y</textarea></template>\
         <datalist id=d><input name=b value=2 required><input type=hidden name=h value=3>\
         <input type=checkbox name=c checked><select name=s2><option>x</select>\
         <div><textarea name=t2>y</textarea></div></datalist>\
         <input name=kept value=4></form>\
         <template><input name=owned form=f value=5></template>",
    );
    assert_eq!(sent.entries, entries(&[("kept", "4")]));
}

/// A form the render tree leaves out does not shift the forms after it: the
/// control's form is still the one it was written in.
#[test]
fn an_omitted_form_does_not_shift_the_forms_after_it() {
    for before in [
        "<template><form action=/wrong></form></template>",
        "<datalist><form action=/wrong></form></datalist>",
    ] {
        let source =
            format!("{before}<form action=/right><input name=q value=1><button id=go>Go</button>");
        let sent = navigation(activate(&source, "go"));
        assert_eq!(sent.url, "http://example.test/right?q=1", "{before}");
    }
}

/// A select that takes one value keeps the last option marked `selected`; a
/// list box with none marked has no value.
#[test]
fn selectedness_follows_the_standard() {
    let sent = submit(
        "<form>\
         <select name=last><option selected>a<option selected>b<option>c</select>\
         <select name=list size=3><option>a<option>b</select>\
         <select name=one size=1><option>a<option>b</select>\
         <select name=marked size=3><option>a<option selected>b</select>\
         <select hidden name=hlast><option selected>a<option selected>b</select>\
         <select hidden name=hlist size=3><option>a</select>\
         <select hidden name=hoff><option selected disabled>a<option>b</select>\
         </form>",
    );
    assert_eq!(
        sent.entries,
        entries(&[("last", "b"), ("one", "a"), ("marked", "b"), ("hlast", "b"),])
    );
}

/// ARIA describes a control to assistive technology and changes nothing it
/// does: the button still submits and the field is still validated only by
/// its HTML attributes.
#[test]
fn aria_states_do_not_change_behaviour() {
    let sent = navigation(activate(
        "<form><input name=q value=1 aria-required=true><input name=e aria-required=true>\
         <button id=go aria-disabled=true name=b value=go>Go</button></form>",
        "go",
    ));
    assert_eq!(sent.entries, entries(&[("q", "1"), ("e", ""), ("b", "go")]));
    assert!(matches!(
        activate(
            "<form><input name=q required aria-disabled=true><button id=go>Go</button></form>",
            "go",
        ),
        Ok(FormActivation::Invalid(_))
    ));
}

/// A custom element's `aria-disabled` is reported to assistive technology
/// without barring the element from submission or validation.
#[test]
fn a_custom_element_marked_aria_disabled_is_only_reported_so() {
    let (mut model, _) = load("<form><x-a id=a name=n aria-disabled=true></x-a></form>");
    let element = model.form_associated_custom_elements()[0].key.clone();
    model
        .attach_form_associated_custom_element(&element)
        .unwrap();
    assert!(!model.form_associated_custom_elements()[0].disabled);
    assert!(
        model
            .custom_element_accessibility_state(&element)
            .unwrap()
            .disabled
    );
}

/// A record built by hand names no element, so nothing is paired with it:
/// every control submits what its own record says was written.
#[test]
fn records_that_name_no_element_are_not_paired() {
    fn unnumber(nodes: &mut [coding_adventures_html_parser::BrowserRenderNode]) {
        for node in nodes {
            node.source_node = None;
            unnumber(&mut node.children);
        }
    }
    let parsed = coding_adventures_html_parser::parse_html(
        "<form><input id=typed name=q value=mine><input name=r value=kept></form>",
    )
    .unwrap();
    let mut tree = coding_adventures_html_parser::BrowserRenderTree::from_document(&parsed);
    unnumber(&mut tree.children);
    let mut model = browser_form_controls::BrowserControlModel::from_render_tree(&tree);
    let mut document = coding_adventures_html_parser::BrowserDocument::from_document(&parsed);
    document.forms[0].controls[1].submission_values.clear();
    let edited = key(&model, "typed");
    model.focus(&edited);
    model.text_input("!");
    let sent = navigation(
        dispatch_request_submit(&document, &model, 0, None, URL, |_| {})
            .map(|outcome| outcome.activation),
    );
    assert_eq!(sent.entries, entries(&[("q", "mine"), ("r", "kept")]));
}
