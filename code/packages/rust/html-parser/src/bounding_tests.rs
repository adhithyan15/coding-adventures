//! What each bound on the browser projections does: counted in records and
//! bytes, never in seconds (CWE-400, CWE-407).

use crate::*;

fn page(source: &str) -> Document {
    parse_html(source).expect("parses")
}

fn facts(source: &str) -> BrowserDocument {
    extract_browser_document(&page(source))
}

fn refused(diagnostics: &[ParserDiagnostic]) -> bool {
    diagnostics
        .iter()
        .any(|diagnostic| diagnostic.code == "projection-copy-limit")
}

/// A base URL long enough that a few hundred references do not fit.
fn long_base() -> String {
    format!("https://example.test/{}/", "b".repeat(10_000))
}

fn head_page(head: &str) -> BrowserDocument {
    facts(&format!(
        "<head><base href=\"{}\">{head}</head><body></body>",
        long_base()
    ))
}

#[test]
fn the_heads_links_are_counted_before_any_is_resolved() {
    let many = head_page(&"<link rel=preload href=a>".repeat(400));
    assert!(refused(&many.diagnostics));
    assert_eq!(many.resources.len(), 400);
    assert!(many
        .resources
        .iter()
        .all(|link| link.resolved_url.is_none()));
    assert!(many
        .metadata
        .resource_hints
        .iter()
        .all(|hint| hint.resolved_url.is_none()));
    assert_eq!(many.base_href, Some(long_base()), "reported as written");

    let few = head_page(&"<link rel=preload href=a>".repeat(2));
    assert!(!refused(&few.diagnostics));
    assert!(few.resources.iter().all(|link| link.resolved_url.is_some()));
}

#[test]
fn the_base_target_is_counted_for_any_element_that_can_repeat_it() {
    let target = "t".repeat(10_000);
    let many = facts(&format!(
        "<base target={target}>{}",
        "<p role=button>x</p>".repeat(400)
    ));
    assert!(refused(&many.diagnostics));
    assert!(many
        .command_elements
        .iter()
        .all(|command| command.effective_target.is_none()));
    assert_eq!(many.base_target, Some(target));
}

#[test]
fn every_image_source_set_candidate_is_counted() {
    let candidates = vec!["a 1w"; 400].join(",");
    let facts = head_page(&format!(
        "<link rel=preload as=image href=a imagesrcset=\"{candidates}\">"
    ));
    assert!(refused(&facts.diagnostics));
    let set = facts.resources[0].resolved_imagesrcset.as_deref();
    assert!(set.expect("the set is kept").len() <= candidates.len() * 2);
}

/// The fieldset ids each control of the first form reports.
fn fieldsets_of(source: &str) -> Vec<Vec<String>> {
    facts(source)
        .form_control_descriptors
        .into_iter()
        .map(|control| control.fieldset_ids)
        .collect()
}

#[test]
fn a_control_belongs_to_the_fieldsets_around_it_and_no_others() {
    assert_eq!(
        fieldsets_of(
            "<form><fieldset id=a><input name=q><fieldset id=b><input></fieldset></fieldset>\
             <input name=q></form>"
        ),
        [
            vec!["a".to_string()],
            vec!["a".to_string(), "b".to_string()],
            vec![],
        ]
    );
}

#[test]
fn a_fieldset_of_another_form_is_not_listed() {
    let ids =
        fieldsets_of("<form id=f></form><form><fieldset id=a form=f><input></fieldset></form>");
    assert_eq!(ids, [Vec::<String>::new()]);
}

#[test]
fn controls_that_share_a_name_do_not_share_fieldsets() {
    let source: String = (0..200)
        .map(|i| format!("<fieldset id=s{i}><input name=q></fieldset>"))
        .collect();
    let ids = fieldsets_of(&format!("<form>{source}</form>"));
    assert_eq!(ids.len(), 200);
    assert!(ids.iter().all(|ids| ids.len() == 1));
}

#[test]
fn a_deep_fieldset_chain_is_paid_for_before_it_is_walked() {
    let source = "<fieldset id=s>".repeat(100) + &"<input>".repeat(2000);
    let facts = facts(&format!("<form>{source}</form>"));
    assert!(refused(&facts.diagnostics));
    let listed: usize = facts
        .form_control_descriptors
        .iter()
        .map(|control| control.fieldset_ids.len())
        .sum();
    assert!(listed < 100 * 2000 / 2, "{listed}");
}

#[test]
fn nested_fieldsets_do_not_each_list_every_control_below() {
    let controls: String = (0..300)
        .map(|i| format!("<input id=control-{i:0>60}>"))
        .collect();
    let facts = facts(&format!(
        "<form>{}{controls}</form>",
        "<fieldset>".repeat(100)
    ));
    let fieldsets = &facts.forms[0].fieldsets;
    assert_eq!(
        fieldsets[0].control_ids.len(),
        300,
        "the outermost is whole"
    );
    let repeated: usize = fieldsets[1..]
        .iter()
        .flat_map(|set| &set.control_ids)
        .map(String::len)
        .sum();
    assert!(repeated <= DEFAULT_MAX_COPY_BYTES / 4, "{repeated}");
    assert!(refused(&facts.diagnostics));
}
