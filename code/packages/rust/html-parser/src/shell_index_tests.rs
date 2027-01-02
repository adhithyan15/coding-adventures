//! [`crate::shell_index`] answers from flags and cursors what used to be
//! answered by searching the tree. A wrong cursor would not fail loudly: a
//! comment would quietly land in the wrong place. So after every token of a
//! large corpus of random tag soup, each answer is compared with the search.

use coding_adventures_html_lexer::{create_html_lexer, Token};
use dom_core::{Document, Element, Node};

use crate::*;

const NAMES: &[&str] = &[
    "html", "head", "body", "frameset", "frame", "noframes", "noscript", "table", "tbody", "tr",
    "td", "th", "caption", "colgroup", "col", "template", "select", "option", "a", "b", "i", "em",
    "nobr", "font", "p", "div", "li", "br", "input", "form", "svg", "math", "mi", "title", "style",
    "meta", "button", "h1",
];

/// An xorshift generator, so that a failing seed can be replayed.
fn next(state: &mut u64) -> usize {
    *state ^= *state << 13;
    *state ^= *state >> 7;
    *state ^= *state << 17;
    (*state >> 11) as usize
}

fn soup(seed: u64) -> String {
    let mut state = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1;
    let length = 2 + next(&mut state) % 40;
    // A few names per page, so that tags actually pair up and repeat.
    let pool: Vec<&str> = (0..6)
        .map(|_| NAMES[next(&mut state) % NAMES.len()])
        .collect();
    let mut source = String::new();
    for _ in 0..length {
        let name = if next(&mut state).is_multiple_of(3) {
            NAMES[next(&mut state) % NAMES.len()]
        } else {
            pool[next(&mut state) % pool.len()]
        };
        match next(&mut state) % 16 {
            0..=6 => source += &format!("<{name}>"),
            7..=10 => source += &format!("</{name}>"),
            11 => source += "<!---->",
            12 => source += " ",
            13 => source += "x",
            14 => {
                source +=
                    ["<!DOCTYPE html>", "<noscript>", "<?a?>", "&nbsp;", "\n"][next(&mut state) % 5]
            }
            _ => source += "\u{a0}",
        }
    }
    source
}

fn visible(node: &Node) -> bool {
    !matches!(node, Node::Text(text) if is_html_whitespace_text(&text.data))
}

fn assert_answers(parser: &HtmlParser, source: &str) {
    let children = &parser.document.children;
    let is_html = |node: &Node| matches!(node, Node::Element(element) if element.name == "html");
    assert_eq!(
        parser.document_has_body_element(),
        children
            .iter()
            .any(|node| node_contains_element_named(node, "body")),
        "body in {source:?}"
    );
    assert_eq!(
        parser.has_document_element(),
        children.iter().any(is_html),
        "html in {source:?}"
    );
    assert_eq!(
        parser.has_document_type(),
        children
            .iter()
            .any(|node| matches!(node, Node::DocumentType(_))),
        "doctype in {source:?}"
    );
    assert_eq!(
        parser.has_non_comment_document_content(),
        children
            .iter()
            .any(|node| !matches!(node, Node::Comment(_) | Node::ProcessingInstruction(_))),
        "content in {source:?}"
    );
    let holds = |body: &Element| body.name == "body" && body.children.iter().any(visible);
    let expected = children.iter().any(|node| match node {
        Node::Text(_) => visible(node),
        Node::Element(element) if element.name == "html" => {
            element.children.iter().any(|child| match child {
                Node::Text(_) => visible(child),
                Node::Element(body) => holds(body),
                _ => false,
            })
        }
        Node::Element(body) => holds(body),
        _ => false,
    });
    assert_eq!(
        parser.body_has_non_whitespace_child(),
        expected,
        "body text in {source:?}"
    );
    let open_frameset = parser
        .open_elements
        .resolve(&parser.document)
        .iter()
        .any(|path| path.name() == Some("frameset"));
    let expected = parser.frameset_inserted.get()
        && !open_frameset
        && children
            .iter()
            .any(|node| node_contains_html_element_named(node, "frameset"));
    assert_eq!(
        parser.document_has_closed_frameset(),
        expected,
        "frameset in {source:?}"
    );
}

/// Drive the parser token by token, with no tokenizer feedback: the answers
/// must match the tree whatever tokens arrive.
fn check(source: &str, mut parser: HtmlParser) {
    let mut lexer = create_html_lexer().expect("the lexer builds");
    lexer.push(source).expect("lexes");
    lexer.finish().expect("lexes");
    for token in lexer.drain_tokens() {
        if token == Token::Eof {
            break;
        }
        parser.process_token(token);
        assert_answers(&parser, source);
    }
}

#[test]
fn the_shell_index_agrees_with_a_search_after_every_token() {
    let contexts = [
        "html", "head", "body", "frameset", "table", "tr", "td", "template", "select", "div",
    ];
    for seed in 0..2000 {
        let source = soup(seed);
        check(&source, HtmlParser::new());
        let context = contexts[seed as usize % contexts.len()];
        check(
            &source,
            HtmlParser::with_fragment_context_options(HtmlParseOptions::default(), context),
        );
    }
}

/// An empty document answers "no" to everything.
#[test]
fn an_empty_document_has_no_shell() {
    let parser = HtmlParser::new();
    assert_eq!(parser.document, Document::new());
    assert_answers(&parser, "");
}
