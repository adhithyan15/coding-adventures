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
