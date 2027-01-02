//! Shared fixtures: a page is parsed once and projected twice, exactly as the
//! browser session does it, into the control model (live state) and the
//! document model (form attributes and source order).

#![allow(dead_code)] // Each test binary uses its own subset of these helpers.

use browser_form_controls::BrowserControlModel;
use browser_form_submission::*;
use coding_adventures_html_parser::{parse_html, BrowserDocument, BrowserRenderTree};

/// The address every fixture page is loaded from.
pub const URL: &str = "http://example.test/dir/page";

pub fn load(source: &str) -> (BrowserControlModel, BrowserDocument) {
    let parsed = parse_html(source).unwrap();
    (
        BrowserControlModel::from_render_tree(&BrowserRenderTree::from_document_with_document_url(
            &parsed, URL,
        )),
        BrowserDocument::from_document(&parsed),
    )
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

/// Activate the control with `id`, as a keyboard user would.
pub fn activate(source: &str, id: &str) -> Result<FormActivation, FormPlanningError> {
    let (model, document) = load(source);
    plan_activation(&document, &model, &key(&model, id), URL)
}

pub fn navigation(activation: Result<FormActivation, FormPlanningError>) -> FormNavigation {
    match activation {
        Ok(FormActivation::Navigate(navigation)) => navigation,
        other => panic!("expected a navigation, got {other:?}"),
    }
}

/// `requestSubmit()` with no submitter on the first form, handlers inert.
pub fn submit(source: &str) -> FormNavigation {
    let (model, document) = load(source);
    navigation(
        dispatch_request_submit(&document, &model, 0, None, URL, |_| {})
            .map(|outcome| outcome.activation),
    )
}

pub fn entries(pairs: &[(&str, &str)]) -> Vec<FormEntry> {
    pairs
        .iter()
        .map(|(name, value)| FormEntry {
            name: (*name).to_string(),
            value: (*value).to_string(),
        })
        .collect()
}
