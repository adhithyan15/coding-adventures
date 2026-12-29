//! Projecting a render tree into controls, and writing live state back.

mod common;
use browser_form_controls::*;
use coding_adventures_html_parser::{parse_browser_render_tree, BrowserRenderNode};
use common::*;
use layout_controls::ControlKind;

/// The first node, depth first, with `id`.
fn node<'a>(nodes: &'a [BrowserRenderNode], id: &str) -> Option<&'a BrowserRenderNode> {
    nodes.iter().find_map(|found| {
        if found.id.as_deref() == Some(id) {
            Some(found)
        } else {
            node(&found.children, id)
        }
    })
}

/// Kinds, initial values and sizes come from the element and its attributes.
#[test]
fn kinds_values_and_sizes() {
    let tree = parse_browser_render_tree(
        "<input type=nonsense value=v cols=x size=7><textarea cols=30 rows=5>t</textarea>\
         <textarea></textarea><button></button><input type=submit value=Go><input type=file>\
         <input rows=0 size=0><input type=hidden><input hidden>",
    )
    .unwrap();
    let states = control_states(&tree);
    let summary: Vec<_> = states
        .iter()
        .map(|s| (s.kind, s.value.as_str(), s.columns, s.rows))
        .collect();
    assert_eq!(
        summary,
        vec![
            (ControlKind::Text, "v", 7, 1),
            (ControlKind::TextArea, "t", 30, 5),
            (ControlKind::TextArea, "", 20, 2),
            (ControlKind::Button, "Submit", 20, 1),
            (ControlKind::Button, "Go", 20, 1),
            (ControlKind::File, "", 20, 1),
            (ControlKind::Text, "", 20, 1),
        ]
    );
}

/// Direction is inherited from `dir`; `dir=auto` follows the first strong
/// character of the live value, falling back to the inherited direction.
#[test]
fn directionality() {
    let mut model = model(
        "<div dir=RTL><input id=inherit><input id=ltr dir=Ltr>\
         <input id=c dir=auto value=1><textarea id=t dir=AUTO>hello</textarea></div>\
         <input id=plain dir=sideways>",
    );
    let direction =
        |model: &BrowserControlModel, id: &str| model.directionality(&key(model, id)).unwrap();
    use ControlTextDirection::{Ltr, Rtl};
    assert_eq!(direction(&model, "inherit"), Rtl);
    assert_eq!(direction(&model, "ltr"), Ltr);
    assert_eq!(direction(&model, "c"), Rtl);
    assert_eq!(direction(&model, "t"), Ltr);
    assert_eq!(direction(&model, "plain"), Ltr);
    let auto = key(&model, "c");
    model.focus(&auto);
    model.text_input("abc");
    assert_eq!(direction(&model, "c"), Ltr);
    assert_eq!(model.directionality("nope"), None);
    assert_eq!((Ltr.as_str(), Rtl.as_str()), ("ltr", "rtl"));
}

/// Keys without an `id` are just the index; every key name round-trips.
#[test]
fn keys() {
    assert_eq!(model("<input>").controls()[0].key, "control:0");
    for name in [
        "tab",
        "backspace",
        "delete",
        "arrow-left",
        "arrow-right",
        "arrow-up",
        "arrow-down",
        "home",
        "end",
        "enter",
        "escape",
        "space",
        "word-left",
        "word-right",
        "select-all",
        "undo",
        "redo",
    ] {
        assert_eq!(
            ControlKey::from_name(name).map(ControlKey::name),
            Some(name)
        );
    }
    assert_eq!(ControlKey::from_name("f1"), None);
    assert_eq!(
        [
            LiveValueKind::Output,
            LiveValueKind::Meter,
            LiveValueKind::Progress
        ]
        .map(LiveValueKind::as_str),
        ["output", "meter", "progress"]
    );
    assert_eq!(ControlSelection::collapsed(2).ordered(), (2, 2));
    assert!(!ControlSelection {
        anchor: 1,
        focus: 0
    }
    .is_collapsed());
}

/// Writing back updates values, checkedness, focus, option selectedness,
/// validity marks, descriptions and live values in the render tree.
#[test]
fn sync_render_tree() {
    let mut tree = parse_browser_render_tree(
        "<input id=t aria-describedby=d><input id=u><span id=d>Help</span><input id=k type=checkbox>\
         <select id=s><optgroup><option id=a>a</option></optgroup><option id=b>b</option></select>\
         <input type=hidden><output id=o>old</output><progress id=p value=1></progress>\
         <meter id=m value=1></meter>",
    )
    .unwrap();
    let mut model = BrowserControlModel::from_render_tree(&tree);
    let [t, u, k, s] = ["t", "u", "k", "s"].map(|id| key(&model, id));
    model.select_option(&s, 1, false, false);
    model.pointer_activate(&k);
    model.set_invalid(&t, "Bad");
    model.set_invalid(&u, "Worse");
    let output = model.live_value_states()[0].key.clone();
    model.set_live_value(&output, Some("new"));
    model.sync_render_tree(&mut tree);

    let at = |id: &str| node(&tree.children, id).unwrap();
    assert_eq!(at("t").aria_invalid.as_deref(), Some("true"));
    assert_eq!(at("t").accessible_description.as_deref(), Some("Help. Bad"));
    assert_eq!(at("u").accessible_description.as_deref(), Some("Worse"));
    assert!(at("k").checked && at("k").control_focused);
    assert_eq!(at("s").value.as_deref(), Some("b"));
    assert!(!at("a").selected && at("b").selected);
    assert_eq!(at("o").text.as_deref(), Some("new"));
    assert_eq!(at("o").value.as_deref(), Some("new"));
    assert_eq!(at("p").value.as_deref(), Some("1"));
    assert_eq!(at("p").text.as_deref(), Some("1 of 1"));

    model.clear_validation();
    model.sync_render_tree(&mut tree);
    let at = |id: &str| node(&tree.children, id).unwrap();
    assert_eq!(at("t").aria_invalid, None);
    assert_eq!(at("t").accessible_description.as_deref(), Some("Help"));
}

/// A tree that has grown since the model was built keeps its extra nodes.
#[test]
fn sync_tolerates_a_larger_tree() {
    let model = model("<input value=kept>");
    let mut tree =
        parse_browser_render_tree("<input><input id=extra value=x><output id=o>y</output>")
            .unwrap();
    model.sync_render_tree(&mut tree);
    assert_eq!(
        node(&tree.children, "extra").unwrap().value.as_deref(),
        Some("x")
    );
    assert_eq!(
        node(&tree.children, "o").unwrap().text.as_deref(),
        Some("y")
    );
}

/// A page whose values could not be given whole says so.
#[test]
fn unreadable_values_are_flagged() {
    assert!(!model("<input value=x>").values_unavailable());
}

/// A disabled fieldset disables its controls except those in its first
/// legend; unrendered and hidden-type inputs are not controls, and writing
/// state back skips them.
#[test]
fn fieldsets_and_unrendered_controls() {
    let mut tree = parse_browser_render_tree(
        "<fieldset disabled><legend><input></legend><input><input hidden><input type=hidden>\
         </fieldset><input required aria-describedby=e><span id=e></span><input id=z>",
    )
    .unwrap();
    let flags = |states: &[layout_controls::ControlState]| -> Vec<(bool, bool)> {
        states.iter().map(|s| (s.disabled, s.required)).collect()
    };
    let expected = [(false, false), (true, false), (false, true), (false, false)];
    assert_eq!(flags(&control_states(&tree)), expected);
    let mut model = BrowserControlModel::from_render_tree(&tree);
    assert_eq!(flags(model.controls()), expected);
    let described = model.controls()[2].key.clone();
    model.set_invalid(&described, "why");
    let last = key(&model, "z");
    model.focus(&last);
    model.text_input("z");
    model.sync_render_tree(&mut tree);
    assert_eq!(
        node(&tree.children, "z").unwrap().value.as_deref(),
        Some("z")
    );
    assert_eq!(control_states(&tree)[3].value, "z");
}
