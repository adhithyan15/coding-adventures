//! Shared fixtures: parse a page and project it into the control model the
//! way a browser session does.

#![allow(dead_code)] // Each test binary uses its own subset of these helpers.

use browser_form_controls::*;
use coding_adventures_html_parser::parse_browser_render_tree;

pub fn model(source: &str) -> BrowserControlModel {
    BrowserControlModel::from_render_tree(&parse_browser_render_tree(source).unwrap())
}

/// A model of one control with `id=c`, already focused; returns its key.
pub fn focused(source: &str) -> (BrowserControlModel, String) {
    let mut model = model(source);
    let key = key(&model, "c");
    assert_eq!(model.focus(&key), Some(ControlEffect::Focused(key.clone())));
    (model, key)
}

/// The key of the control whose `id` attribute is `id`.
pub fn key(model: &BrowserControlModel, id: &str) -> String {
    model
        .bindings()
        .iter()
        .find(|binding| binding.id.as_deref() == Some(id))
        .unwrap_or_else(|| panic!("no control with id {id}"))
        .key
        .clone()
}

pub fn value(model: &BrowserControlModel, key: &str) -> String {
    model.control(key).unwrap().value.clone()
}

pub fn changed(key: &str, value: &str) -> Option<ControlEffect> {
    Some(ControlEffect::ValueChanged {
        key: key.to_string(),
        value: value.to_string(),
    })
}

pub fn selected(key: &str, anchor: usize, focus: usize) -> Option<ControlEffect> {
    Some(ControlEffect::SelectionChanged {
        key: key.to_string(),
        selection: ControlSelection { anchor, focus },
    })
}

pub fn codes(diagnostics: &[ControlValueDiagnostic]) -> Vec<&'static str> {
    diagnostics
        .iter()
        .map(|diagnostic| diagnostic.code)
        .collect()
}
