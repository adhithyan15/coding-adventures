//! The building blocks of tree construction, driven directly: requests about
//! nodes and entries that are not there, and tokens after the end.

use coding_adventures_html_lexer::{HtmlScriptingMode, SourcePosition, Token};
use coding_adventures_html_tree_builder::active_formatting::{
    ActiveFormatting, Entry, FormattingToken,
};
use coding_adventures_html_tree_builder::arena::{Arena, Namespace, NodeKind};
use coding_adventures_html_tree_builder::html5lib;
use coding_adventures_html_tree_builder::open_elements::{OpenElements, Scope};
use coding_adventures_html_tree_builder::tree_builder::TreeBuilder;

fn stack_of(arena: &mut Arena, names: &[&str]) -> OpenElements {
    let mut stack = OpenElements::default();
    for name in names {
        let node = arena.create_element(Namespace::Html, *name, Vec::new());
        stack.push(arena, node);
    }
    stack
}

fn token(name: &str) -> FormattingToken {
    FormattingToken {
        name: name.to_string(),
        attributes: Vec::new(),
    }
}

/// Callers may hold an index or a node the list has since dropped. Every
/// such request leaves the list as it was.
#[test]
fn requests_about_absent_entries_change_nothing() {
    let mut arena = Arena::new();
    let listed = arena.create_element(Namespace::Html, "b", Vec::new());
    let absent = arena.create_element(Namespace::Html, "i", Vec::new());
    let mut list = ActiveFormatting::default();
    list.clear_to_last_marker();
    let _ = list.push(listed, token("b"));
    let before = list.entries().to_vec();

    list.set_node(7, absent);
    list.replace_node(absent, listed);
    list.remove(absent);
    list.remove(listed);
    assert!(list.is_empty());
    list.insert(0, before[0].clone());
    list.push_marker();
    // Index 1 is the marker: it has no node to replace.
    list.set_node(1, absent);
    list.insert(9, Entry::Marker);
    list.clear_to_last_marker();
    assert!(!list.contains(absent));
    assert!(list.len() <= 2);
}

#[test]
fn requests_about_absent_nodes_change_nothing() {
    let mut arena = Arena::new();
    let mut stack = stack_of(&mut arena, &["html", "body", "p"]);
    let absent = arena.create_element(Namespace::Html, "p", Vec::new());
    let fresh = arena.create_element(Namespace::Html, "div", Vec::new());
    let before = stack.as_slice().to_vec();

    stack.replace(&arena, absent, fresh);
    stack.pop_until_node(&arena, absent);
    stack.pop_until_html(&arena, "table");
    assert_eq!(stack.as_slice(), before);
    assert!(!stack.has_node_in_scope(&arena, absent, Scope::Default));
}

/// Text nodes never bound a scope, and popping past the bottom ends.
#[test]
fn a_node_that_is_not_an_element_is_passed_over() {
    let mut arena = Arena::new();
    let mut stack = stack_of(&mut arena, &["html"]);
    let text = arena.create(NodeKind::Text("x".into()));
    stack.push(&arena, text);
    assert!(stack.has_any_in_scope(&arena, &["html"], Scope::Default));
    assert!(stack.has_node_in_scope(&arena, stack.as_slice()[0], Scope::Default));
}

/// Only HTML elements bound list item, button and table scope, whatever a
/// foreign element happens to be called.
#[test]
fn a_foreign_element_does_not_bound_html_scopes() {
    for (scope, name) in [
        (Scope::ListItem, "ol"),
        (Scope::Button, "button"),
        (Scope::Table, "table"),
    ] {
        let mut arena = Arena::new();
        let mut stack = stack_of(&mut arena, &["html", "li"]);
        let foreign = arena.create_element(Namespace::Svg, name, Vec::new());
        stack.push(&arena, foreign);
        assert!(stack.has_in_scope(&arena, "li", scope), "{name}");
    }
}

#[test]
fn a_reference_in_another_parent_has_no_child_before_it() {
    let mut arena = Arena::new();
    let one = arena.create_element(Namespace::Html, "div", Vec::new());
    let two = arena.create_element(Namespace::Html, "div", Vec::new());
    let child = arena.create(NodeKind::Text("x".into()));
    arena.append(one, child);
    assert_eq!(arena.child_before(two, Some(child)), None);
    assert_eq!(arena.child_before(one, Some(child)), None);
    assert_eq!(arena.child_before(one, None), Some(child));
    assert!(arena.is_inclusive_ancestor(one, child));
    assert!(!arena.is_inclusive_ancestor(two, child));
}

/// End of file stops the builder: later tokens change nothing.
#[test]
fn nothing_is_processed_after_the_end_of_file() {
    let mut builder = TreeBuilder::new(HtmlScriptingMode::Disabled);
    builder.process(Token::Eof, SourcePosition::default());
    let (arena, _) = builder.finish();
    let before = arena.to_document();

    let mut builder = TreeBuilder::new(HtmlScriptingMode::Disabled);
    builder.process(Token::Eof, SourcePosition::default());
    builder.process(Token::Text("late".into()), SourcePosition::default());
    builder.process(Token::Comment("late".into()), SourcePosition::default());
    let (arena, _) = builder.finish();
    assert_eq!(arena.to_document(), before);
}

/// The CDATA mark is only honoured by a comment that begins as one.
#[test]
fn a_cdata_mark_on_an_ordinary_comment_leaves_it_a_comment() {
    let mut builder = TreeBuilder::new(HtmlScriptingMode::Disabled);
    let svg = Token::StartTag {
        name: "svg".into(),
        attributes: Vec::new(),
        self_closing: false,
    };
    builder.process(svg, SourcePosition::default());
    builder.next_comment_is_cdata();
    builder.process(Token::Comment("plain".into()), SourcePosition::default());
    let (arena, _) = builder.finish();
    let lines = html5lib::document_lines(&arena.to_document());
    assert!(
        lines.iter().any(|line| line.ends_with("<!-- plain -->")),
        "{lines:?}"
    );
}
