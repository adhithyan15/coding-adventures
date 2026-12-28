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
