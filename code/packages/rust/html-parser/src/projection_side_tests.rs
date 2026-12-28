//! # Projection guards that the other unit tests take only one way
//!
//! Each document here is the smallest one that reaches the named side.

use super::*;

fn document(html: &str) -> BrowserDocument {
    parse_browser_document(html).expect("the document parses")
}

/// These two public identifiers select quirks mode, where a table does not
/// close an open paragraph.
#[test]
fn old_public_identifiers_keep_a_table_inside_the_paragraph() {
    for identifier in ["html", "-//W3C//DTD HTML 3.2 Final//EN"] {
        let source = format!("<!DOCTYPE html PUBLIC \"{identifier}\"><p><table>");
        let parsed = parse_html(&source).unwrap();
        let paragraph =
            find_first_element_in_nodes(&parsed.children, "p").expect("there is a paragraph");
        assert!(
            find_first_element_in_nodes(&paragraph.children, "table").is_some(),
            "{identifier}"
        );
    }
}

#[test]
fn a_script_with_a_source_is_external() {
    let parsed = document("<script src=a.js>localStorage; new Worker('w')</script>");
    assert_eq!(
        parsed.script_storage_access_descriptors[0].execution_kind,
        "external"
    );
    assert_eq!(
        parsed.script_worker_messaging_descriptors[0].execution_kind,
        "external"
    );
}

#[test]
fn one_attribute_is_enough_to_be_interactive() {
    for attribute in ["tabindex=0", "spellcheck=false", "command=show-modal"] {
        let parsed = document(&format!("<div {attribute}>x</div>"));
        assert_eq!(parsed.interactive_elements.len(), 1, "{attribute}");
    }
}

#[test]
fn an_empty_inline_element_makes_no_content_node() {
    let tree = parse_browser_content_tree("<span></span>").unwrap();
    assert!(tree.children.is_empty());
}

#[test]
fn inert_and_command_states_reach_the_descriptors() {
    let parsed = document(
        "<div commandfor=x id=c>c</div>\
         <button inert ondragstart=x() onpointerdown=x() id=i>i</button>",
    );
    assert!(parsed
        .keyboard_interaction_descriptors
        .iter()
        .any(|d| d.id.as_deref() == Some("c")));
    assert!(parsed
        .drag_drop_descriptors
        .iter()
        .any(|d| d.drag_block_reasons.iter().any(|r| r == "inert")));
    assert!(parsed
        .pointer_interaction_descriptors
        .iter()
        .any(|d| d.pointer_block_reasons.iter().any(|r| r == "inert")));
}

/// A text field with nothing to observe or block gets no interaction
/// descriptor.
#[test]
fn a_plain_text_field_needs_no_interaction_descriptor() {
    // The click handler makes each field interactive, so the projections have
    // to look at it, and nothing about it concerns text input.
    let parsed =
        document("<form><textarea id=t onclick=x()></textarea><input id=u onclick=x()></form>");
    assert!(parsed.clipboard_interaction_descriptors.is_empty());
    assert!(parsed.selection_interaction_descriptors.is_empty());
    assert!(parsed.composition_interaction_descriptors.is_empty());
}

#[test]
fn fullscreen_menu_policy_and_validation_kinds() {
    let parsed = document(
        "<iframe allowfullscreen onfullscreenchange=x()></iframe>\
         <button aria-haspopup=menu>m</button>\
         <form><input pattern=x></form>",
    );
    assert!(parsed
        .fullscreen_interaction_descriptors
        .iter()
        .any(|d| d.fullscreen_kind == "fullscreen-policy-change"));
    assert!(parsed
        .context_menu_interaction_descriptors
        .iter()
        .any(|d| d.context_menu_kind == "menu-invoker"));
    assert!(!parsed.fetch_policy_descriptors.is_empty());
    assert!(!parsed.form_validation_descriptors.is_empty());
}

/// A value element holding another is charged for the text they share, and is
/// given whole when the budget covers it.
#[test]
fn a_shared_form_value_within_budget_is_whole() {
    let text = "v".repeat(1000);
    let parsed = document(&format!(
        "<form><output name=o><textarea name=t>{text}</textarea></output></form>"
    ));
    assert_eq!(parsed.forms[0].controls[0].value.as_deref(), Some(&*text));
    assert!(parsed
        .diagnostics
        .iter()
        .all(|diagnostic| diagnostic.code != FORM_VALUE_UNAVAILABLE));
}
