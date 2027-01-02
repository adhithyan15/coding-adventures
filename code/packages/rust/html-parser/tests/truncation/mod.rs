//! Shared checks for the depth limit: past it the document simply ends.
//!
//! Two facts follow from that, and every test here asks for them:
//!
//! - **Prefix equivalence.** Parsing a page at a small limit gives the tree
//!   that parsing the page *up to the cut* gives at the default limit.
//! - **Nothing comes alive.** A control that is inert (`template`,
//!   `datalist`), disabled (a disabled `fieldset`, outside its first legend)
//!   or only script text stays that way, because nothing is ever moved.

#![allow(dead_code)] // Each test binary uses its own subset of these helpers.

use std::collections::BTreeSet;

use coding_adventures_html_parser::{
    parse_html_with_diagnostics_and_options, BrowserDocument, HtmlParseOptions, HtmlParserLimits,
    ParseOutput, MAX_TREE_DEPTH,
};
use dom_core::{Element, Node};

pub fn parse(source: &str, max_tree_depth: usize) -> ParseOutput {
    let options = HtmlParseOptions {
        limits: HtmlParserLimits {
            max_tree_depth,
            ..HtmlParserLimits::default()
        },
        ..HtmlParseOptions::default()
    };
    parse_html_with_diagnostics_and_options(source, options).expect("parses")
}

/// What a tree offers the reader and the form.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Found {
    /// The `name`s of the controls that could be submitted.
    pub live: BTreeSet<String>,
    /// The words of the text that is neither script, style nor inert.
    pub words: BTreeSet<String>,
    pub deepest: usize,
}

fn walk(nodes: &[Node], depth: usize, inert: bool, disabled: bool, found: &mut Found) {
    for node in nodes {
        match node {
            Node::Element(element) => {
                found.deepest = found.deepest.max(depth);
                visit(element, depth, inert, disabled, found);
            }
            Node::Text(text) if !inert => found
                .words
                .extend(text.data.split_whitespace().map(str::to_string)),
            _ => {}
        }
    }
}

fn visit(element: &Element, depth: usize, inert: bool, disabled: bool, found: &mut Found) {
    let name = element.name.as_str();
    if matches!(name, "input" | "select" | "textarea" | "button" | "object") && !inert && !disabled
    {
        if let Some(control) = element.attribute("name") {
            found.live.insert(control.to_string());
        }
    }
    let inert = inert || matches!(name, "template" | "datalist" | "script" | "style");
    if name == "fieldset" && element.attribute("disabled").is_some() {
        // The first `legend` child of a disabled fieldset stays enabled.
        let legend = element
            .children
            .iter()
            .position(|child| matches!(child, Node::Element(child) if child.name == "legend"));
        for (index, child) in element.children.iter().enumerate() {
            walk(
                std::slice::from_ref(child),
                depth + 1,
                inert,
                disabled || Some(index) != legend,
                found,
            );
        }
    } else {
        walk(&element.children, depth + 1, inert, disabled, found);
    }
}

pub fn found(output: &ParseOutput) -> Found {
    let mut found = Found::default();
    walk(&output.document.children, 1, false, false, &mut found);
    found
}

/// The part of `source` that was read before the document ended at `limit`,
/// if it ended early. The diagnostic points into the tag it ended at.
pub fn prefix_at<'a>(source: &'a str, output: &ParseOutput) -> Option<&'a str> {
    let mut cuts = output
        .parser_diagnostics
        .iter()
        .filter(|diagnostic| diagnostic.code == "tree-depth-limit");
    let cut = cuts.next()?;
    assert!(cuts.next().is_none(), "one cut, one report: {source}");
    let offset = cut.position.expect("a position").byte_offset;
    let start = source[..offset].rfind('<').expect("a tag");
    Some(&source[..start])
}

/// Cut `nodes`, whose level is `depth`, at the first element past `limit` in
/// document order. Returns whether anything was removed.
fn cut(nodes: &mut Vec<Node>, depth: usize, limit: usize) -> bool {
    for index in 0..nodes.len() {
        if let Node::Element(element) = &mut nodes[index] {
            if depth > limit {
                nodes.truncate(index);
                return true;
            }
            if cut(&mut element.children, depth + 1, limit) {
                nodes.truncate(index + 1);
                return true;
            }
        }
    }
    false
}

/// The one thing the parser makes rather than reads that lands deeper than
/// its original is the copy of the selected option in `<selectedcontent>`. It
/// is cut to fit inside itself, so the reference's copies are cut the same way.
fn cut_copies(nodes: &mut [Node], depth: usize, limit: usize) {
    for node in nodes {
        if let Node::Element(element) = node {
            if element.name == "selectedcontent" {
                cut(&mut element.children, depth + 1, limit);
            }
            cut_copies(&mut element.children, depth + 1, limit);
        }
    }
}

/// Parse `source` at `limit` and check it against the parse of its prefix.
pub fn check(source: &str, limit: usize) -> Found {
    let output = parse(source, limit);
    let at_limit = found(&output);
    assert!(
        at_limit.deepest <= limit,
        "{} > {limit}: {source}",
        at_limit.deepest
    );
    let prefix = prefix_at(source, &output).unwrap_or(source);
    let mut reference = parse(prefix, MAX_TREE_DEPTH);
    cut_copies(&mut reference.document.children, 1, limit);
    assert_eq!(
        output.document, reference.document,
        "limit {limit}\n  source {source}\n  prefix {prefix}"
    );
    assert_eq!(at_limit, found(&reference), "{source}");
    let (ours, theirs) = (
        BrowserDocument::from_document(&output.document),
        BrowserDocument::from_document(&reference.document),
    );
    assert_eq!(ours.forms, theirs.forms, "{source}");
    assert_eq!(ours.body_text, theirs.body_text, "{source}");
    at_limit
}
