//! Every control contributes its own value, in tree order, whatever other
//! controls share its name. A control with the `hidden` attribute is not
//! rendered, but it is still a control of its form.

mod common;
use browser_form_submission::*;
use common::*;

#[test]
fn an_unrendered_control_keeps_its_own_value() {
    let sent = submit(
        "<form><input hidden name=a value=1><input name=a value=2>\
         <textarea hidden name=t>x</textarea><textarea name=t>y</textarea>\
         <input hidden type=checkbox name=c value=off>\
         <input type=checkbox checked name=c value=on>\
         <select hidden name=s><option selected>p<option>q</select>\
         <select name=s><option>r<option selected>u</select>\
         <select hidden name=d><option>first<option>second</select>\
         <input hidden name=w value=own><input name=w value=other></form>",
    );
    assert_eq!(
        sent.entries,
        entries(&[
            ("a", "1"),
            ("a", "2"),
            ("t", "x"),
            ("t", "y"),
            ("c", "on"),
            ("s", "p"),
            ("s", "u"),
            ("d", "first"),
            ("w", "own"),
            ("w", "other"),
        ])
    );
}

/// What an unrendered control was written with follows the usual rules:
/// checkedness, the `on` default, disabled options and multiple selection.
#[test]
fn an_unrendered_control_submits_what_it_was_written_with() {
    let sent = submit(
        "<form><input hidden type=checkbox name=c checked>\
         <select hidden multiple name=m><option selected>a<option>b\
         <option selected disabled>c<option selected>d</select>\
         <select hidden multiple name=none><option>a</select>\
         <select hidden name=s><option disabled>x<option>y</select></form>",
    );
    assert_eq!(
        sent.entries,
        entries(&[("c", "on"), ("m", "a"), ("m", "d"), ("s", "y")])
    );
}

/// The same holds when the unrendered control comes after, has an `id`, or
/// shares it, and an edit to a rendered control stays its own.
#[test]
fn edits_stay_with_the_edited_control() {
    let (mut model, document) = load(
        "<form><input hidden id=x name=a value=1><input id=x name=a value=2>\
         <input id=y name=a value=3><input hidden name=a value=4></form>",
    );
    let edited = key(&model, "y");
    model.focus(&edited);
    model.text_input("!");
    let sent = navigation(
        dispatch_request_submit(&document, &model, 0, None, URL, |_| {})
            .map(|outcome| outcome.activation),
    );
    assert_eq!(
        sent.entries,
        entries(&[("a", "1"), ("a", "2"), ("a", "3!"), ("a", "4")])
    );
}

/// A radio group has one checked member, so choosing a rendered one replaces
/// the choice an unrendered one was written with.
#[test]
fn choosing_a_radio_unchecks_an_unrendered_member_of_its_group() {
    let page = "<form><input hidden type=radio name=g value=a checked>\
         <input hidden type=radio name=h value=kept checked>\
         <input hidden type=radio value=nameless checked>\
         <input type=checkbox name=g value=box checked>\
         <input id=b type=radio name=g value=b></form>\
         <input type=radio name=h value=elsewhere checked>";
    let send = |model: &browser_form_controls::BrowserControlModel, document| {
        navigation(
            dispatch_request_submit(document, model, 0, None, URL, |_| {})
                .map(|outcome| outcome.activation),
        )
        .entries
    };
    let (mut model, document) = load(page);
    assert_eq!(
        send(&model, &document),
        entries(&[("g", "a"), ("h", "kept"), ("g", "box")])
    );
    let chosen = key(&model, "b");
    model.pointer_activate(&chosen);
    assert_eq!(
        send(&model, &document),
        entries(&[("h", "kept"), ("g", "box"), ("g", "b")])
    );
}
