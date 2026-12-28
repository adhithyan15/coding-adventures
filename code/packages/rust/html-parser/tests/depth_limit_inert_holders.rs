//! What a `<template>` or `<datalist>` holds is inert only because of where it
//! is. The depth limit moves elements, so these tests check that it never moves
//! one out of such a holder, at limits just below, at and past the boundary.

use coding_adventures_html_parser::{
    parse_html_with_diagnostics_and_options, BrowserDocument, HtmlParseOptions, HtmlParserLimits,
    ParseOutput, MAX_TREE_DEPTH,
};
use dom_core::{Document, Element, Node};

fn parse(source: &str, max_tree_depth: usize) -> ParseOutput {
    let options = HtmlParseOptions {
        limits: HtmlParserLimits {
            max_tree_depth,
            ..HtmlParserLimits::default()
        },
        ..HtmlParseOptions::default()
    };
    parse_html_with_diagnostics_and_options(source, options).expect("parses")
}

/// The `name` of every `input` in the tree, split into those outside any
/// holder (`live`) and those inside one, plus the depth of the deepest element
/// and all text outside `script` elements.
#[derive(Default)]
struct Found {
    live: Vec<String>,
    inert: Vec<String>,
    deepest: usize,
    text: String,
}

fn walk(nodes: &[Node], depth: usize, held: bool, found: &mut Found) {
    for node in nodes {
        match node {
            Node::Element(element) => {
                found.deepest = found.deepest.max(depth);
                if element.name == "input" {
                    let name = element.attribute("name").unwrap_or_default().to_string();
                    if held {
                        found.inert.push(name);
                    } else {
                        found.live.push(name);
                    }
                }
                let held = held || matches!(element.name.as_str(), "template" | "datalist");
                walk(&element.children, depth + 1, held, found);
            }
            Node::Text(text) => found.text.push_str(&text.data),
            _ => {}
        }
    }
}

fn found(source: &str, limit: usize) -> Found {
    let mut found = Found::default();
    walk(
        &parse(source, limit).document.children,
        1,
        false,
        &mut found,
    );
    assert!(found.deepest <= limit, "{} > {limit}", found.deepest);
    found
}

/// Depths for the holder from well inside the limit to well past it. `html`,
/// `body` and `form` are levels 1 to 3.
fn around(limit: usize) -> impl Iterator<Item = usize> {
    limit - 8..limit + 4
}

#[test]
fn holder_contents_stay_inert_at_every_depth() {
    for limit in [16, MAX_TREE_DEPTH] {
        for holder in ["template", "datalist"] {
            for divs in around(limit) {
                for inner in [0, 1, 3] {
                    let source = format!(
                        "<form>{}<{holder}>{}<input type=hidden name=secret>\
                         <input type=checkbox checked name=box></{holder}>\
                         <input name=after></form>",
                        "<div>".repeat(divs),
                        "<p><span>".repeat(inner),
                    );
                    let found = found(&source, limit);
                    let context = format!("{holder} limit {limit} divs {divs} inner {inner}");
                    // Ordinary content after the holder is kept.
                    assert_eq!(found.live, ["after"], "{context}");
                    assert!(found.inert.len() <= 2, "{context}");
                }
            }
        }
    }
}

#[test]
fn a_holder_that_overflows_inside_keeps_what_follows_its_end_tags_inert() {
    let limit = 16;
    let deep = "<div>".repeat(limit);
    let close = "</div>".repeat(limit);
    for holder in ["template", "datalist"] {
        for body in [
            // Balanced: the surplus end tags belong to dropped elements.
            format!("{deep}{close}<input name=secret>"),
            // A script is still read as a script when it is dropped.
            format!(
                "{deep}<script>'</{holder}><input name=secret>'</script>{close}<input name=secret>"
            ),
            // A nested holder that is dropped takes its own end tag with it.
            format!("{deep}<{holder}></{holder}>{close}<input name=secret>"),
            // Foreign names are not text-mode elements.
            format!("{deep}<svg><style></style></svg><math><style></style></math>{close}<input name=secret>"),
        ] {
            for outer in [0, 2, limit - 4] {
                let source = format!(
                    "<form>{}<{holder}>{body}</{holder}><input name=after>",
                    "<div>".repeat(outer)
                );
                let found = found(&source, limit);
                assert_eq!(found.live, ["after"], "{source}");
                assert!(!found.text.contains("secret"), "{source}");
            }
        }
    }
}

#[test]
fn elements_dropped_in_one_holder_are_forgotten_when_it_closes() {
    let limit = 16;
    // The dropped paragraphs are never closed. After the holder, text and end
    // tags behave as usual.
    let source = format!(
        "<datalist>{}<p><p>{}</datalist><p>shown</p><input name=after>",
        "<div>".repeat(limit),
        "</div>".repeat(limit)
    );
    let found = found(&source, limit);
    assert_eq!(found.live, ["after"]);
    assert!(found.text.contains("shown"), "{}", found.text);
}

#[test]
fn a_holder_pushed_past_the_limit_by_reconstruction_loses_its_elements() {
    // Reopened formatting elements add levels that the open-stack bound does
    // not see; the final flattening drops rather than hoists.
    for limit in [8, 9, 10, 11, 12] {
        for divs in 0..8 {
            let source = format!(
                "<p><b><i><u><s></p>{}<template><input name=secret></template><input name=after>",
                "<div>".repeat(divs)
            );
            assert_eq!(found(&source, limit).live, ["after"], "{source}");
        }
    }
}

#[test]
fn an_end_tag_that_a_dropped_element_would_have_stopped_is_ignored() {
    let limit = 16;
    // `div`s above the list, then enough inside it that the `object` is
    // dropped. The stray `</div>`s must not close the list from outside.
    for inside in [limit - 6, limit] {
        let source = format!(
            "<form><div><datalist>{}<object>{}<input name=secret></object></datalist><input name=after>",
            "<span>".repeat(inside),
            "</div>".repeat(2),
        );
        assert!(
            !found(&source, limit).live.contains(&"secret".to_string()),
            "{source}"
        );
    }
}

#[test]
fn a_dropped_element_still_keeps_the_list_from_closing_early() {
    // Below the limit an open `div` makes the parser ignore `</datalist>`.
    // Dropping the `div` must not change that, while a dropped `span`, which
    // would not have stopped it, lets the list close.
    let limit = 16;
    for (inner, live) in [("<div>", vec![]), ("<span>", vec!["next"])] {
        let source = format!(
            "<datalist>{}{inner}</datalist><input name=next>",
            "<b></b><s>".repeat(limit)
        );
        assert_eq!(found(&source, 512).live.is_empty(), inner == "<div>");
        assert_eq!(found(&source, limit).live, live, "{source}");
    }
}

#[test]
fn the_drop_is_reported() {
    let source = format!("<template>{}", "<div>".repeat(40));
    let output = parse(&source, 16);
    let reports = output
        .parser_diagnostics
        .iter()
        .filter(|diagnostic| diagnostic.code == "tree-depth-limit")
        .count();
    assert_eq!(reports, 1);
}

#[test]
fn a_tree_the_caller_built_past_the_limit_keeps_holder_contents_out() {
    // The projections flatten a deep tree before reading it, and must not
    // lift a control out of a holder while doing so.
    for holder in ["template", "datalist", "div"] {
        let element = |name: &str, children| {
            Node::Element(Element {
                namespace: None,
                name: name.to_string(),
                attributes: Vec::new(),
                children,
            })
        };
        let mut node = element(holder, vec![element("input", Vec::new())]);
        for _ in 1..MAX_TREE_DEPTH {
            node = element("div", vec![node]);
        }
        let form = element("form", vec![node]);
        let summary = BrowserDocument::from_document(&Document {
            children: vec![form],
        });
        let controls: usize = summary.forms.iter().map(|form| form.controls.len()).sum();
        assert_eq!(controls, usize::from(holder == "div"), "{holder}");
    }
}

#[test]
fn a_style_dropped_inside_foreign_content_is_not_read_as_text() {
    // With the `svg` kept and its `style` dropped, what is inside is markup as
    // usual, so the input is an element that gets dropped, not text.
    let limit = 16;
    for spans in 0..limit {
        let source = format!(
            "<template>{}<svg><style></template><input name=after>",
            "<span>".repeat(spans)
        );
        assert_eq!(found(&source, limit).live, ["after"], "{source}");
    }
}
