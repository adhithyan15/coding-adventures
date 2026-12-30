//! Attacks on the parser's public API, named for the weakness each attempts
//! (BR10). See `code/specs/html-parser.hardening.json`.

use coding_adventures_html_parser::{
    parse_browser_render_tree, parse_html, parse_html_fragment_with_diagnostics_and_options,
    parse_html_with_diagnostics_and_options, BrowserContentNode, BrowserContentTree,
    BrowserDocument, BrowserRenderNode, BrowserRenderTree, HtmlParseOptions, HtmlParser,
    HtmlParserLimits, ParseError, MAX_TREE_DEPTH,
};
use dom_core::{Document, Node};

/// Run `attack` with far less stack than a browser thread has. An overflow
/// aborts the whole test process, which is the failure being looked for.
fn on_a_small_stack(attack: impl FnOnce() + Send + 'static) {
    std::thread::Builder::new()
        .stack_size(1 << 20)
        .spawn(attack)
        .expect("a thread starts")
        .join()
        .expect("the attack must not panic");
}

/// The deepest element level and the number of elements, without recursing.
fn shape(nodes: &[Node]) -> (usize, usize) {
    let (mut deepest, mut elements) = (0, 0);
    let mut stack: Vec<(&Node, usize)> = nodes.iter().map(|node| (node, 1)).collect();
    while let Some((node, depth)) = stack.pop() {
        if let Node::Element(element) = node {
            deepest = deepest.max(depth);
            elements += 1;
            stack.extend(element.children.iter().map(|child| (child, depth + 1)));
        }
    }
    (deepest, elements)
}

#[test]
fn cwe_674_a_hundred_thousand_nested_elements_do_not_overflow_the_stack() {
    on_a_small_stack(|| {
        let source = "<div>".repeat(100_000) + "x" + &"</div>".repeat(100_000);
        let tree = parse_browser_render_tree(&source).expect("parses");
        let mut deepest = 0;
        let mut stack: Vec<(&BrowserRenderNode, usize)> =
            tree.children.iter().map(|node| (node, 1)).collect();
        while let Some((node, depth)) = stack.pop() {
            deepest = deepest.max(depth);
            stack.extend(node.children.iter().map(|child| (child, depth + 1)));
        }
        assert!(deepest > 500 && deepest <= MAX_TREE_DEPTH, "{deepest}");
    });
}

/// Other routes to depth: implied table sections, templates, foreign content,
/// formatting reconstruction and the adoption agency.
#[test]
fn cwe_674_every_way_of_nesting_stays_within_the_depth_limit() {
    on_a_small_stack(|| {
        for tags in [
            "<span>",
            "<b>",
            "<ul>",
            "<table><td>",
            "<template>",
            "<svg>",
            "<em><div>",
            "<frameset>",
            "<h1><ruby><rt>",
            "<svg><foreignObject><div>",
            "<math><mi><p>",
            "<b><p></b>",
        ] {
            let source = tags.repeat(800);
            let document = parse_html(&source).expect("parses");
            let (deepest, _) = shape(&document.children);
            assert!(deepest <= MAX_TREE_DEPTH, "{tags}: {deepest}");
            BrowserDocument::from_document(&document);
            BrowserRenderTree::from_document(&document);
        }
    });
}

#[test]
fn cwe_674_a_caller_built_deep_document_is_safe_to_summarize() {
    on_a_small_stack(|| {
        let mut node = Node::text("x");
        for _ in 0..100_000 {
            let mut parent = Node::element("div", Vec::new());
            parent.children_mut().expect("an element").push(node);
            node = parent;
        }
        let mut document = Document::new();
        document.push_child(node);
        BrowserDocument::from_document(&document);
        BrowserRenderTree::from_document(&document);
        BrowserRenderTree::from_document_with_document_url(&document, "https://example.test/");
        BrowserContentTree::from_nodes(&document.children);
    });
}

#[test]
fn cwe_674_a_caller_built_deep_content_tree_converts_without_recursion() {
    on_a_small_stack(|| {
        let leaf = parse_browser_content("x");
        let mut node = leaf.clone();
        for _ in 0..3000 {
            let mut parent = leaf.clone();
            parent.children.push(node);
            node = parent;
        }
        let converted = BrowserRenderNode::from_content_node(&node);
        assert_eq!(converted.children.len(), 1);
    });
}

fn parse_browser_content(source: &str) -> BrowserContentNode {
    let document = parse_html(source).expect("parses");
    BrowserContentTree::from_document(&document)
        .children
        .remove(0)
}

fn with_limits(limits: HtmlParserLimits) -> HtmlParseOptions {
    HtmlParseOptions {
        limits,
        ..HtmlParseOptions::default()
    }
}

#[test]
fn the_depth_limit_ends_the_document_there() {
    let options = with_limits(HtmlParserLimits {
        max_tree_depth: 10,
        ..HtmlParserLimits::default()
    });
    let source = "<div>".repeat(40) + "<script>alert(1)</script><input name=after>";
    let output = parse_html_with_diagnostics_and_options(&source, options).expect("parses");
    let (deepest, elements) = shape(&output.document.children);
    assert_eq!(deepest, 10);
    // html, head, body and the eight divs that fit. Nothing after the ninth.
    assert_eq!(elements, 11);
    assert_eq!(
        output.document,
        parse_html(&"<div>".repeat(8)).expect("parses")
    );
    let depth_reports: Vec<_> = output
        .parser_diagnostics
        .iter()
        .filter(|diagnostic| diagnostic.code == "tree-depth-limit")
        .collect();
    assert_eq!(depth_reports.len(), 1);
    // The position is that of the `>` closing the tag the document ended at.
    let position = depth_reports[0].position.expect("a position");
    assert_eq!(position.byte_offset, "<div>".len() * 9 - 1);
}

#[test]
fn a_caller_cannot_raise_the_depth_limit_past_what_is_safe() {
    let options = with_limits(HtmlParserLimits {
        max_tree_depth: usize::MAX,
        ..HtmlParserLimits::default()
    });
    let output =
        parse_html_with_diagnostics_and_options(&"<div>".repeat(1000), options).expect("parses");
    assert!(shape(&output.document.children).0 <= MAX_TREE_DEPTH);
}

#[test]
fn cwe_400_a_page_of_nul_bytes_stores_a_bounded_number_of_diagnostics() {
    let source = "<body>".to_string() + &"\0".repeat(100_000);
    let output = parse_html_with_diagnostics_and_options(&source, HtmlParseOptions::default())
        .expect("parses");
    assert_eq!(output.parser_diagnostics.len(), 4096);
    assert!(output.diagnostics_dropped >= 100_000 - 4096);
    assert_eq!(output.lexer_diagnostics.len(), 4096);
    assert!(output.lexer_diagnostics_dropped >= 100_000 - 4096);
}

#[test]
fn cwe_770_the_diagnostic_limit_is_the_callers_to_set() {
    let options = with_limits(HtmlParserLimits {
        max_diagnostics: 3,
        ..HtmlParserLimits::default()
    });
    let source = "</p>".repeat(10);
    let output =
        parse_html_fragment_with_diagnostics_and_options(&source, options).expect("parses");
    assert_eq!(output.parser_diagnostics.len(), 3);
    assert!(output.diagnostics_dropped >= 7);

    let mut parser = HtmlParser::with_options(options);
    for _ in 0..10 {
        parser.parse_tokens([coding_adventures_html_lexer::Token::EndTag { name: "i".into() }]);
    }
    assert_eq!(parser.diagnostics().len(), 3);
    assert!(parser.diagnostics_dropped() >= 7);
}

/// A full diagnostic list must not hide that the document was cut: the stray
/// end tags fill it long before the depth limit is reached.
#[test]
fn cwe_770_a_full_diagnostic_list_still_reports_the_cut() {
    let source = "</x>".repeat(5000) + &"<div>".repeat(600);
    let whole = parse_html_with_diagnostics_and_options(&source, HtmlParseOptions::default())
        .expect("parses");
    let fragment =
        parse_html_fragment_with_diagnostics_and_options(&source, HtmlParseOptions::default())
            .expect("parses");
    for (stored, dropped) in [
        (whole.parser_diagnostics, whole.diagnostics_dropped),
        (fragment.parser_diagnostics, fragment.diagnostics_dropped),
    ] {
        // The limit's worth of the others, and the one report on top.
        assert_eq!(stored.len(), 4097);
        assert!(dropped > 0);
        let cuts = stored
            .iter()
            .filter(|diagnostic| diagnostic.code == "tree-depth-limit")
            .count();
        assert_eq!(cuts, 1);
        let last = stored.last().expect("a diagnostic");
        assert_eq!(last.code, "tree-depth-limit");
        assert!(last.position.is_some());
    }
}

#[test]
fn cwe_20_an_over_long_source_is_refused_before_it_is_parsed() {
    let options = with_limits(HtmlParserLimits {
        max_input_bytes: 8,
        ..HtmlParserLimits::default()
    });
    assert!(parse_html_with_diagnostics_and_options("12345678", options).is_ok());
    for result in [
        parse_html_with_diagnostics_and_options("123456789", options).map(drop),
        parse_html_fragment_with_diagnostics_and_options("123456789", options).map(drop),
        coding_adventures_html_parser::parse_html_fragment_for_context_with_diagnostics_and_options(
            "123456789",
            "div",
            options,
        )
        .map(drop),
    ] {
        let error = result.expect_err("over the limit");
        assert!(matches!(
            error,
            ParseError::InputTooLarge {
                bytes: 9,
                max_input_bytes: 8
            }
        ));
        assert_eq!(
            error.to_string(),
            "HTML source of 9 bytes exceeds the limit of 8"
        );
    }
}

/// The limit counts decoded bytes: a lossy decode triples invalid input.
#[test]
fn cwe_131_the_input_limit_counts_decoded_bytes() {
    let options = with_limits(HtmlParserLimits {
        max_input_bytes: 8,
        ..HtmlParserLimits::default()
    });
    let decoded = String::from_utf8_lossy(&[0xff; 3]).into_owned();
    assert!(matches!(
        parse_html_with_diagnostics_and_options(&decoded, options),
        Err(ParseError::InputTooLarge { bytes: 9, .. })
    ));
}

/// Many different formatting elements, then many blocks that each reconstruct
/// them: elements would grow with the product of the two counts.
#[test]
fn cwe_776_formatting_reconstruction_does_not_multiply_elements() {
    let mut source = String::from("<p>");
    for index in 0..300 {
        source += &format!("<b id={index}>");
    }
    source += &"</p><p>x".repeat(50);
    let document = parse_html(&source).expect("parses");
    let (_, elements) = shape(&document.children);
    assert!(elements <= 300 + 51 * 65 + 3, "{elements}");
}

/// The budget for copying formatting elements is the caller's to set. Past it
/// nothing more is copied, the page's own elements and text are all kept, and
/// the parser says so once.
#[test]
fn cwe_770_the_copy_budget_is_the_callers_to_set() {
    let options = with_limits(HtmlParserLimits {
        max_copy_bytes: 0,
        ..HtmlParserLimits::default()
    });
    let source = "<!DOCTYPE html><p><b class=x>one</p><p>two</p><p>three";
    let output = parse_html_with_diagnostics_and_options(source, options).expect("parses");
    // html, head, body, three paragraphs and the one `<b>` the page wrote.
    assert_eq!(shape(&output.document.children).1, 7);
    let summary = BrowserDocument::from_document(&output.document);
    assert!(summary.body_text.contains("three"), "{}", summary.body_text);
    let reports = output
        .parser_diagnostics
        .iter()
        .filter(|diagnostic| diagnostic.code == "copy-limit")
        .count();
    assert_eq!(reports, 1);

    // With room, the same page reopens the `<b>` twice and reports nothing.
    let output = parse_html_with_diagnostics_and_options(source, HtmlParseOptions::default())
        .expect("parses");
    assert_eq!(shape(&output.document.children).1, 9);
    assert!(output
        .parser_diagnostics
        .iter()
        .all(|diagnostic| diagnostic.code != "copy-limit"));
}

/// Every repair that copies an element also has to cope with being refused one,
/// by any amount of budget.
#[test]
fn cwe_776_every_repair_survives_a_spent_budget() {
    let pages = [
        "<p><b a=1><i></p><p>x",
        "<b a=1><p></b>x",
        "<a a=1><div><div></a>x",
        "<b a=1><em><foo><p></b>x",
        "<b a=1><cite><div></b>x",
        "<b a=1><i><div><p></b>x",
        "<a a=1><ul><li></a>x",
        "<b a=1><section><article></b>x",
        "<font a=1><b><em><div></font>x",
        "<table><b a=1><i>x<tr></tr>y",
        "<table><i a=1><nobr>x",
        "<a a=1><table><a b=2>x",
        "<nobr a=1><div><b><nobr>x",
        "<b a=1><nobr><div>x",
        "<h1><b a=1></h1>x",
        "<p><a a=1>x<p><a b=2>y",
        "<select><option><b a=1></option>x",
    ];
    for budget in [0, 100, 300, 600, usize::MAX] {
        let options = with_limits(HtmlParserLimits {
            max_copy_bytes: budget,
            ..HtmlParserLimits::default()
        });
        for page in pages {
            let output = parse_html_with_diagnostics_and_options(page, options).expect("parses");
            let summary = BrowserDocument::from_document(&output.document);
            assert!(
                summary.body_text.contains('x') || !page.contains('x'),
                "{page} at {budget}: {}",
                summary.body_text
            );
        }
    }
}

/// Merging keeps the first value of each name, in order, however many tags
/// repeat them, on both `html` and `body`.
#[test]
fn repeated_shell_tags_keep_the_first_value_of_each_attribute() {
    let source =
        "<html a=1><body a=1><div></div><body a=2 b=2><html a=2 b=2><body b=3 c=3><html c=3>";
    let document = parse_html(source).expect("parses");
    let Node::Element(html) = &document.children[0] else {
        panic!("an html element: {document:?}");
    };
    let Some(Node::Element(body)) = html.children.get(1) else {
        panic!("a body element: {document:?}");
    };
    for element in [html, body] {
        let attributes: Vec<String> = element
            .attributes
            .iter()
            .map(|attribute| format!("{}={}", attribute.name, attribute.value))
            .collect();
        assert_eq!(attributes, ["a=1", "b=2", "c=3"], "{}", element.name);
    }
}
