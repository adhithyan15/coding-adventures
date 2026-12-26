//! What `css.grammar` accepts, rejects and builds (issue #23091).
//!
//! The helpers turn a parse tree into two small shapes that are easy to read
//! in an assertion: the declarations (`property:value`) and the selectors
//! (`.a .b`, one space for a descendant).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing, clippy::string_slice)]
#![allow(clippy::arithmetic_side_effects, clippy::as_conversions, clippy::cast_possible_truncation, clippy::cast_sign_loss)]
#![allow(clippy::let_underscore_must_use, clippy::integer_division_remainder_used)]

use coding_adventures_css_parser::try_create_css_parser;
use parser::grammar_parser::{ASTNodeOrToken, GrammarASTNode};

fn parse(source: &str) -> Result<GrammarASTNode, String> {
    try_create_css_parser(source)
        .map_err(|error| error.to_string())?
        .parse()
        .map_err(|error| error.to_string())
}

fn text(node: &GrammarASTNode) -> String {
    node.children
        .iter()
        .map(|child| match child {
            ASTNodeOrToken::Node(node) => text(node),
            ASTNodeOrToken::Token(token) => token.value.clone(),
        })
        .collect()
}

fn find<'a>(node: &'a GrammarASTNode, rule: &str, out: &mut Vec<&'a GrammarASTNode>) {
    if node.rule_name == rule {
        out.push(node);
    }
    for child in &node.children {
        if let ASTNodeOrToken::Node(child) = child {
            find(child, rule, out);
        }
    }
}

fn declarations(source: &str) -> Vec<String> {
    let ast = parse(source).unwrap_or_else(|error| panic!("{source:?}: {error}"));
    let mut found = Vec::new();
    find(&ast, "declaration", &mut found);
    found
        .into_iter()
        .map(|declaration| {
            let mut property = Vec::new();
            find(declaration, "property", &mut property);
            let mut value = Vec::new();
            find(declaration, "value", &mut value);
            let value: Vec<String> = value.into_iter().map(text).collect();
            format!("{}:{}", text(property[0]), value.join(" "))
        })
        .collect()
}

/// Every selector, with compounds separated by the combinator that joins them.
fn selectors(source: &str) -> Vec<String> {
    let ast = parse(source).unwrap_or_else(|error| panic!("{source:?}: {error}"));
    let mut found = Vec::new();
    find(&ast, "complex_selector", &mut found);
    found
        .into_iter()
        .map(|selector| {
            let parts: Vec<String> = selector
                .children
                .iter()
                .filter_map(|child| match child {
                    ASTNodeOrToken::Node(node) => Some(text(node)),
                    ASTNodeOrToken::Token(_) => None,
                })
                .collect();
            parts.join(" ")
        })
        .collect()
}

#[test]
fn the_last_semicolon_of_a_block_is_optional() {
    for (source, expected) in [
        ("p{color:red}", vec!["color:red"]),
        ("p { color: red }", vec!["color:red"]),
        ("a{margin:0}", vec!["margin:0"]),
        ("a{margin:0;color:red}", vec!["margin:0", "color:red"]),
        ("a{color:red!important}", vec!["color:red"]),
        ("a{color:red}b{color:blue}", vec!["color:red", "color:blue"]),
        ("@media screen{a{b:c}}", vec!["b:c"]),
        ("a{& b{c:d}}", vec!["c:d"]),
        ("@font-face{font-family:x}", vec!["font-family:x"]),
        ("a{b:url(x.png) no-repeat}", vec!["b:url(x.png) no-repeat"]),
    ] {
        assert_eq!(declarations(source), expected, "{source:?}");
    }
}

#[test]
fn stray_semicolons_in_a_block_are_empty_declarations() {
    for source in [
        "a{;}",
        "a{;;}",
        "a{margin:0;;}",
        "a{;margin:0}",
        "a{margin:0;;;}",
    ] {
        let found = declarations(source);
        assert!(found.len() <= 1, "{source:?}: {found:?}");
    }
    assert_eq!(declarations("a{b:c;;d:e}"), ["b:c", "d:e"]);
}

#[test]
fn a_nested_rule_with_a_pseudo_class_is_still_a_rule() {
    let source = "a{b:c; d:hover{e:f} g:h}";
    assert_eq!(declarations(source), ["b:c", "e:f", "g:h"]);
    assert_eq!(selectors(source), ["a", "d:hover"]);
}

#[test]
fn malformed_blocks_are_still_errors() {
    for source in [
        "a{b:c d:e}",
        "a{b:c",
        "a{b:c}}",
        "a{color:}",
        "a{color}",
        "a{:red}",
        "a{b:c !important d}",
        ";a{b:c}",
        "a{b:c};",
        "a{width:(1px)}",
    ] {
        assert!(parse(source).is_err(), "{source:?} parsed");
    }
}

/// `.a .b` is a descendant selector; `.a.b` is one element with two classes.
#[test]
fn whitespace_between_compound_selectors_is_a_descendant() {
    for (source, expected) in [
        (".a.b{}", ".a.b"),
        (".a .b{}", ".a .b"),
        (".a/**/.b{}", ".a.b"),
        (".a /**/.b{}", ".a .b"),
        (".a\n.b .c.d{}", ".a .b .c.d"),
        ("div .a{}", "div .a"),
        ("div.a{}", "div.a"),
        ("div #a{}", "div #a"),
        ("a :hover{}", "a :hover"),
        ("a:hover{}", "a:hover"),
        ("a ::before{}", "a ::before"),
        ("a [x=y]{}", "a [x=y]"),
        ("a[x=y] b{}", "a[x=y] b"),
        (".a > .b .c{}", ".a > .b .c"),
        (".a ~ .b + .c{}", ".a ~ .b + .c"),
        ("& .b{}", "& .b"),
    ] {
        assert_eq!(selectors(source), [expected], "{source:?}");
    }
    assert_eq!(selectors(".a .b, .c.d{}"), [".a .b", ".c.d"]);
    assert_eq!(selectors("@media screen{.a .b{}}"), [".a .b"]);
    assert_eq!(selectors(".x{.a .b{c:d}}"), [".x", ".a .b"]);
}

/// A split compound keeps the positions of its own first and last token.
#[test]
fn split_compounds_report_their_own_positions() {
    let ast = parse(".a .bb{}").unwrap();
    let mut found = Vec::new();
    find(&ast, "compound_selector", &mut found);
    let spans: Vec<_> = found
        .iter()
        .map(|node| (node.start_column, node.end_column))
        .collect();
    assert_eq!(spans, [(Some(1), Some(2)), (Some(4), Some(5))]);
}

/// Issue #23119: `html-to-layout` wraps a style attribute as `* {<attr>;}`, so
/// an attribute that ends in `;` reaches the parser as `;;`.
#[test]
fn a_doubled_semicolon_is_accepted() {
    for source in ["p{color:red;;}", "* {color:red;;}", "* {color:red; ;}"] {
        assert_eq!(declarations(source), ["color:red"], "{source:?}");
    }
}

// ---------------------------------------------------------------------------
// Constructs that real frameworks write (issue #23270). Each used to refuse
// the whole stylesheet; a following rule must parse with it.
// ---------------------------------------------------------------------------

fn accepted(source: &str) {
    let source = format!("{source}p{{color:red}}");
    let found = declarations(&source);
    assert_eq!(found.last().map(String::as_str), Some("color:red"), "{source:?}");
}

#[test]
fn attribute_matchers_and_combinators_in_pseudo_class_arguments() {
    for source in [
        "p:not([type=date]){}",
        ".s[size]:not([size=\"1\"]){}",
        "a:not([a~=b]):not([a|=b]):not([a^=b]):not([a$=b]):not([a*=b]){}",
        "a:has(>b){}",
        "a:has(~b){}",
        "a:not(ns|b){}",
    ] {
        accepted(source);
    }
}

#[test]
fn functional_pseudo_elements() {
    for source in ["a::part(x){}", "a::slotted(.b){}", "select::picker(select){}"] {
        accepted(source);
    }
}

#[test]
fn percentage_keyframe_selectors_stand_alone() {
    for source in [
        "@keyframes k{0%{c:d}100%{c:d}}",
        "@keyframes k{from,50.5%,to{c:d}}",
        "@-webkit-keyframes k{0%,100%{c:d}}",
    ] {
        accepted(source);
    }
    for source in ["a 50%{}", "50% a{}", "50%.b{}", "a>50%{}"] {
        assert!(parse(source).is_err(), "{source:?} parsed");
    }
}

#[test]
fn parentheses_and_url_inside_a_function() {
    for source in [
        "a{w:calc((100% - 2px) / 2)}",
        "a{w:calc(-1 * (var(--x)))}",
        "a{w:calc((1px + (2px)) * 2)}",
        "a{m:image-set(url(a.png) 1x)}",
        "a{r:attr(width type(<number>))}",
    ] {
        accepted(source);
    }
}

#[test]
fn custom_properties_may_be_empty_or_numbered() {
    for source in [
        "a{--x:;}",
        "a{--x: ;}",
        "a{--x:}",
        "a{--x:!important}",
        "a{--00-l:var(--y);c:hsl(var(--00-l))}",
        "a{-->x:1}",
    ] {
        let source = source.replace("-->x", "---x");
        accepted(&source);
    }
    for source in ["a{x:;}", "a{x:}", "a{x:!important}"] {
        assert!(parse(source).is_err(), "{source:?} parsed");
    }
}

#[test]
fn preludes_hold_urls_and_ranges() {
    for source in [
        "@import url(a.css);",
        "@import url(https://fonts.example/css?family=A:400,700&display=swap);",
        "@media (width<48rem){}",
        "@media (0px<=width<240px){}",
    ] {
        accepted(source);
    }
}
