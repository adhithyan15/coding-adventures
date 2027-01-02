//! Regressions for places where control behaviour once differed from the
//! HTML standard.

use browser_form_controls::*;
use coding_adventures_html_parser::{parse_html, BrowserRenderTree};

/// Only radios sharing a non-empty name form a group, so checking a nameless
/// radio (by click or arrow key) leaves other nameless radios alone.
#[test]
fn nameless_radios_are_not_one_group() {
    let parsed = parse_html("<form><input type=radio checked><input type=radio></form>").unwrap();
    let mut model =
        BrowserControlModel::from_render_tree(&BrowserRenderTree::from_document(&parsed));

    model.pointer_activate("control:1");
    assert_eq!(model.control("control:0").map(|c| c.checked), Some(true));
    assert_eq!(model.control("control:1").map(|c| c.checked), Some(true));

    assert_eq!(
        model.key_down(ControlKey::ArrowDown),
        Some(ControlEffect::CheckedChanged {
            key: "control:1".into(),
            checked: true,
        })
    );
    assert_eq!(model.control("control:0").map(|c| c.checked), Some(true));
}

/// `select.value` is the empty string when no option is selected.
#[test]
fn a_select_with_nothing_selected_has_an_empty_value() {
    let parsed = parse_html("<select multiple><option>a</option></select>").unwrap();
    let model = BrowserControlModel::from_render_tree(&BrowserRenderTree::from_document(&parsed));
    assert_eq!(
        model.control("control:0").map(|c| c.value.as_str()),
        Some("")
    );
}
