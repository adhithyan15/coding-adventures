//! Attacks on the tree builder's public API, named for the weakness each
//! attempts (BR10). See `code/specs/html-tree-builder.hardening.json`.

use coding_adventures_html_tree_builder::{
    arena::MAX_TREE_DEPTH, parse_document, parse_fragment, FragmentContext, ParseError,
    TreeBuilderLimits, TreeBuilderOptions,
};
use dom_core::Node;

fn with_limits(limits: TreeBuilderLimits) -> TreeBuilderOptions {
    TreeBuilderOptions {
        limits,
        ..TreeBuilderOptions::default()
    }
}

#[test]
fn cwe_674_a_hundred_thousand_nested_elements_stay_within_a_small_stack() {
    std::thread::Builder::new()
        .stack_size(1 << 20)
        .spawn(|| {
            let source = "<div>".repeat(100_000);
            let output = parse_document(&source, TreeBuilderOptions::default()).expect("parses");
            let mut deepest = 0;
            let mut stack: Vec<(&Node, usize)> = output
                .document
                .children
                .iter()
                .map(|node| (node, 1))
                .collect();
            while let Some((node, depth)) = stack.pop() {
                if let Node::Element(element) = node {
                    deepest = deepest.max(depth);
                    stack.extend(element.children.iter().map(|child| (child, depth + 1)));
                }
            }
            assert!(deepest <= MAX_TREE_DEPTH, "{deepest}");
        })
        .expect("a thread starts")
        .join()
        .expect("the attack must not panic");
}

#[test]
fn cwe_400_parse_errors_past_the_ceiling_are_counted_not_stored() {
    let source = "</p>".repeat(20_000);
    let output = parse_document(&source, TreeBuilderOptions::default()).expect("parses");
    assert_eq!(output.tree_diagnostics.len(), 4096);
    assert!(output.tree_diagnostics_dropped >= 20_000 - 4096);

    let nul = "\0".repeat(20_000);
    let output = parse_document(&nul, TreeBuilderOptions::default()).expect("parses");
    assert_eq!(output.lexer_diagnostics.len(), 4096);
    assert!(output.lexer_diagnostics_dropped >= 20_000 - 4096);
}

#[test]
fn cwe_770_the_diagnostic_ceiling_applies_to_fragments_too() {
    let options = with_limits(TreeBuilderLimits {
        max_diagnostics: 3,
        ..TreeBuilderLimits::default()
    });
    let output =
        parse_fragment(&"</i>".repeat(10), &FragmentContext::html("div"), options).expect("parses");
    assert_eq!(output.tree_diagnostics.len(), 3);
    assert!(output.tree_diagnostics_dropped >= 7);
}

#[test]
fn cwe_20_an_over_long_source_is_refused_before_it_is_parsed() {
    let options = with_limits(TreeBuilderLimits {
        max_input_bytes: 8,
        ..TreeBuilderLimits::default()
    });
    assert!(parse_document("12345678", options).is_ok());
    let context = FragmentContext::html("div");
    for result in [
        parse_document("123456789", options).map(drop),
        parse_fragment("123456789", &context, options).map(drop),
    ] {
        let error = result.expect_err("over the limit");
        assert_eq!(
            error,
            ParseError::InputTooLarge {
                bytes: 9,
                max_input_bytes: 8
            }
        );
        assert_eq!(
            error.to_string(),
            "HTML source of 9 bytes exceeds the limit of 8"
        );
    }
}

/// Elements in a document, counted without recursing.
fn element_count(nodes: &[Node]) -> usize {
    let mut count = 0;
    let mut stack: Vec<&Node> = nodes.iter().collect();
    while let Some(node) = stack.pop() {
        if let Node::Element(element) = node {
            count += 1;
            stack.extend(element.children.iter());
        }
    }
    count
}

/// Bytes of attribute values in a document, which is what a copy multiplies.
fn attribute_bytes(nodes: &[Node]) -> usize {
    let mut bytes = 0;
    let mut stack: Vec<&Node> = nodes.iter().collect();
    while let Some(node) = stack.pop() {
        if let Node::Element(element) = node {
            bytes += element
                .attributes
                .iter()
                .map(|attribute| attribute.value.len())
                .sum::<usize>();
            stack.extend(element.children.iter());
        }
    }
    bytes
}

/// Large formatting elements, then many blocks that each reopen them.
#[test]
fn cwe_776_reopened_formatting_does_not_multiply_attribute_bytes() {
    let mut source = String::from("<p>");
    for index in 0..32 {
        source += &format!("<b id={index}{}>", "a".repeat(8_000));
    }
    source += &"</p><p>x".repeat(200);

    let output = parse_document(&source, TreeBuilderOptions::default()).expect("parses");
    // The page wrote 256 KB of values; the budget allows 8 MiB of copies.
    let bytes = attribute_bytes(&output.document.children);
    assert!(bytes <= 9 << 20, "{bytes}");
    let reports = output
        .tree_diagnostics
        .iter()
        .filter(|diagnostic| diagnostic.code == "tree-builder-copy-limit")
        .count();
    assert_eq!(reports, 1);

    // The control: the same parse with the budget lifted.
    let unbounded = with_limits(TreeBuilderLimits {
        max_copy_bytes: usize::MAX,
        ..TreeBuilderLimits::default()
    });
    let output = parse_document(&source, unbounded).expect("parses");
    assert!(attribute_bytes(&output.document.children) >= 40 << 20);
}

/// The budget is the caller's. With none, nothing is reopened, the adoption
/// agency makes bare copies, and every character still arrives.
#[test]
fn cwe_770_the_copy_budget_is_the_callers_to_set() {
    let options = with_limits(TreeBuilderLimits {
        max_copy_bytes: 0,
        ..TreeBuilderLimits::default()
    });
    let reopened = "<p><b class=x>one</p><p>two";
    let output = parse_document(reopened, options).expect("parses");
    // html, head, body, two paragraphs and the one `<b>` the page wrote.
    assert_eq!(element_count(&output.document.children), 6);

    let adopted = "<b class=x><i class=y><p></b>x";
    let output = parse_document(adopted, options).expect("parses");
    assert_eq!(attribute_bytes(&output.document.children), 2);
    let with_room = parse_document(adopted, TreeBuilderOptions::default()).expect("parses");
    assert!(attribute_bytes(&with_room.document.children) > 2);
}

/// Repeated `<html>` and `<body>` tags give each element the first value of
/// each name.
#[test]
fn repeated_shell_tags_merge_each_name_once() {
    let source = "<html a=1><body a=1><body a=2 b=2><html a=2 b=2><body b=3 c=3><html c=3>";
    let output = parse_document(source, TreeBuilderOptions::default()).expect("parses");
    let Node::Element(html) = &output.document.children[0] else {
        panic!("an html element");
    };
    let Some(Node::Element(body)) = html.children.get(1) else {
        panic!("a body element");
    };
    for element in [html, body] {
        let values: Vec<&str> = element
            .attributes
            .iter()
            .map(|attribute| attribute.value.as_str())
            .collect();
        assert_eq!(values, ["1", "2", "3"], "{}", element.name);
    }
}
