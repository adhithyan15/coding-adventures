//! # Short pages that take one side of a tree-recovery guard
//!
//! Each test is a few tags long and names what the recovery does with them.

use coding_adventures_html_lexer::HtmlScriptingMode;
use coding_adventures_html_parser::{
    parse_html_fragment_with_options, parse_html_with_diagnostics, parse_html_with_options,
    HtmlInitialTokenizerContext, HtmlParseOptions,
};
use dom_core::{Element, Node};

fn body_children(html: &str) -> Vec<Node> {
    let output = parse_html_with_diagnostics(html).expect("the document parses");
    let html_element = output
        .document
        .children
        .iter()
        .find_map(element)
        .expect("there is an html element");
    let body = html_element
        .children
        .iter()
        .filter_map(element)
        .find(|child| child.name == "body")
        .expect("there is a body");
    body.children.clone()
}

fn element(node: &Node) -> Option<&Element> {
    match node {
        Node::Element(element) => Some(element),
        _ => None,
    }
}

fn names(nodes: &[Node]) -> Vec<&str> {
    nodes
        .iter()
        .filter_map(element)
        .map(|element| element.name.as_str())
        .collect()
}

/// `</p>` inside foreign content leaves it and makes an empty paragraph in
/// HTML.
#[test]
fn a_stray_paragraph_end_tag_leaves_foreign_content() {
    let children = body_children("<!DOCTYPE html><body><svg></p>x");
    assert_eq!(names(&children), ["svg", "p"]);
}

/// An unmatched `</sub>` is reported, with where it was.
#[test]
fn an_unmatched_subscript_end_tag_is_positioned() {
    let output = parse_html_with_diagnostics("<!DOCTYPE html></sub>").unwrap();
    let diagnostic = output
        .parser_diagnostics
        .iter()
        .find(|diagnostic| diagnostic.code == "unexpected-end-tag")
        .expect("the stray end tag is reported");
    assert!(diagnostic.position.is_some());
}

/// A second `</html>` changes nothing.
#[test]
fn a_repeated_html_end_tag_is_harmless() {
    let children = body_children("<!DOCTYPE html><body>a</body></html></html>");
    assert_eq!(children, vec![Node::text("a")]);
}

/// Text in an authored head's `<noscript>` stays in it when scripting is on;
/// the default, scripting off, moves it to the body.
#[test]
fn noscript_text_stays_in_the_head_while_scripting() {
    let source = "<!DOCTYPE html><head><noscript>x</noscript>";
    assert_eq!(body_children(source), vec![Node::text("x")]);
    let options = HtmlParseOptions {
        scripting: HtmlScriptingMode::Enabled,
        ..HtmlParseOptions::default()
    };
    let document = parse_html_with_options(source, options).unwrap();
    let root = document.children.iter().find_map(element).unwrap();
    let head = root.children.iter().find_map(element).unwrap();
    let noscript = head.children.iter().find_map(element).unwrap();
    assert_eq!(noscript.children, vec![Node::text("x")]);
}

/// A tokenizer that starts inside raw text or RCDATA can meet the matching end
/// tag with no element open. Nothing is created for it.
#[test]
fn end_tags_that_only_close_the_initial_tokenizer_state() {
    for (context, source) in [
        (HtmlInitialTokenizerContext::Rcdata, "a</textarea>b"),
        (HtmlInitialTokenizerContext::Rcdata, "a</title>b"),
        (HtmlInitialTokenizerContext::Rawtext, "a</style>b"),
        (HtmlInitialTokenizerContext::ScriptData, "a</script>b"),
    ] {
        let options = HtmlParseOptions {
            initial_tokenizer_context: context,
            ..HtmlParseOptions::default()
        };
        let document = parse_html_with_options(source, options).unwrap();
        let fragment = parse_html_fragment_with_options(source, options).unwrap();
        assert!(!document.children.is_empty(), "{source}");
        assert!(!fragment.is_empty(), "{source}");
    }
}
