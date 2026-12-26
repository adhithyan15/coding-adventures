//! Properties of the parser, checked on seeded random input. A fixed seed
//! makes every run check the same inputs.
//!
//! * **Round trip.** A stylesheet generated from a small model, written with
//!   random whitespace, comments and optional semicolons, parses back to the
//!   same selectors and declarations.
//! * **Token conservation.** An accepted tree holds exactly the lexer's tokens,
//!   in order: nothing is dropped or invented, including by the step that
//!   splits descendant selectors.
//! * **Totality.** Any input, small or large, returns a tree or an error.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing, clippy::string_slice)]
#![allow(clippy::arithmetic_side_effects, clippy::as_conversions, clippy::cast_possible_truncation, clippy::cast_sign_loss)]
#![allow(clippy::let_underscore_must_use, clippy::integer_division_remainder_used)]

use coding_adventures_css_lexer::{
    try_tokenize_css, MAX_CSS_SOURCE_BYTES, MAX_CSS_TOKENS, SOURCE_TOO_LARGE_MESSAGE,
    TOO_MANY_TOKENS_MESSAGE,
};
use coding_adventures_css_parser::{
    try_create_css_parser, try_create_css_parser_with_options, CssParserOptions,
};
use lexer::token::TokenType;
use parser::grammar_parser::{ASTNodeOrToken, GrammarASTNode};

/// SplitMix64: a small, seeded, portable generator.
struct Seeded(u64);

impl Seeded {
    fn below(&mut self, bound: usize) -> usize {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        ((z ^ (z >> 31)) % bound as u64) as usize
    }

    fn pick<'a>(&mut self, items: &[&'a str]) -> &'a str {
        items[self.below(items.len())]
    }
}

fn parse(source: &str) -> Result<GrammarASTNode, String> {
    try_create_css_parser(source)
        .map_err(|error| error.message)?
        .parse()
        .map_err(|error| error.message)
}

fn tokens_of(node: &GrammarASTNode, out: &mut Vec<String>) {
    for child in &node.children {
        match child {
            ASTNodeOrToken::Node(node) => tokens_of(node, out),
            ASTNodeOrToken::Token(token) if token.type_ != TokenType::Eof => {
                out.push(token.value.clone())
            }
            ASTNodeOrToken::Token(_) => {}
        }
    }
}

fn joined(node: &GrammarASTNode) -> String {
    let mut tokens = Vec::new();
    tokens_of(node, &mut tokens);
    tokens.concat()
}

/// The selectors and declarations in the tree, in order.
fn summary(node: &GrammarASTNode, out: &mut Vec<String>) {
    match node.rule_name.as_str() {
        "complex_selector" => {
            let parts: Vec<String> = node
                .children
                .iter()
                .filter_map(|child| match child {
                    ASTNodeOrToken::Node(node) => Some(joined(node)),
                    ASTNodeOrToken::Token(_) => None,
                })
                .collect();
            out.push(format!("S {}", parts.join(" ")));
        }
        "declaration" => {
            let text = joined(node);
            out.push(format!("D {}", text.strip_suffix(';').unwrap_or(&text)));
        }
        _ => {
            for child in &node.children {
                if let ASTNodeOrToken::Node(child) = child {
                    summary(child, out);
                }
            }
        }
    }
}

/// Optional space: whitespace, a comment, or nothing.
fn padding(random: &mut Seeded) -> &'static str {
    random.pick(&["", "", " ", "\n  ", "/* c */", " /* d */ "])
}

fn required_space(random: &mut Seeded) -> &'static str {
    random.pick(&[" ", "\n", "\t ", " /* c */", "/* c */\n"])
}

fn compound(random: &mut Seeded) -> String {
    let mut text = random.pick(&["", "a", "div", "*", "&"]).to_string();
    let parts = random.below(3) + usize::from(text.is_empty());
    for _ in 0..parts {
        text.push_str(random.pick(&[".b", "#c", "[d]", "[e=f]", ":hover", "::before"]));
    }
    text
}

/// One rule, with its expected summary appended to `expected`.
fn rule(random: &mut Seeded, depth: usize, source: &mut String, expected: &mut Vec<String>) {
    let mut selector = compound(random);
    source.push_str(&selector);
    for _ in 0..random.below(4) {
        let next = compound(random);
        if random.below(3) == 0 {
            let combinator = random.pick(&[">", "+", "~"]);
            source.push_str(padding(random));
            source.push_str(combinator);
            source.push_str(padding(random));
            selector.push_str(&format!(" {combinator} {next}"));
        } else {
            source.push_str(required_space(random));
            selector.push_str(&format!(" {next}"));
        }
        source.push_str(&next);
    }
    expected.push(format!("S {selector}"));
    source.push_str(padding(random));
    source.push('{');
    let items = random.below(4);
    for index in 0..items {
        source.push_str(padding(random));
        if depth < 2 && random.below(4) == 0 {
            rule(random, depth + 1, source, expected);
            continue;
        }
        for _ in 0..random.below(3) {
            source.push(';');
            source.push_str(padding(random));
        }
        let property = random.pick(&["color", "--x", "margin-top"]);
        let value = random.pick(&["red", "1px", "0", "50%", "#fff", "rgb(1,2,3)", "\"s\""]);
        let important = random.pick(&["", "", "!important"]);
        source.push_str(property);
        source.push_str(padding(random));
        source.push(':');
        source.push_str(padding(random));
        source.push_str(value);
        source.push_str(padding(random));
        source.push_str(important);
        let bare = value.trim_matches('"');
        expected.push(format!("D {property}:{bare}{important}"));
        // The final semicolon is optional; the others are not.
        if index + 1 < items || random.below(2) == 0 {
            source.push(';');
        }
    }
    source.push_str(padding(random));
    source.push('}');
}

#[test]
fn property_generated_stylesheets_round_trip() {
    let mut random = Seeded(23_119);
    for _ in 0..150 {
        let mut source = String::new();
        let mut expected = Vec::new();
        for _ in 0..random.below(4) {
            source.push_str(padding(&mut random));
            rule(&mut random, 0, &mut source, &mut expected);
        }
        let tree = parse(&source).unwrap_or_else(|error| panic!("{source:?}: {error}"));
        let mut found = Vec::new();
        summary(&tree, &mut found);
        assert_eq!(found, expected, "{source:?}");
        check_conservation(&source, &tree);
    }
}

fn check_conservation(source: &str, tree: &GrammarASTNode) {
    let lexed: Vec<String> = try_tokenize_css(source)
        .expect("a parsed source lexes")
        .into_iter()
        .filter(|token| token.type_ != TokenType::Eof)
        .map(|token| token.value)
        .collect();
    let mut kept = Vec::new();
    tokens_of(tree, &mut kept);
    assert_eq!(kept, lexed, "{source:?}");
}

const PIECES: &[&str] = &[
    "a", ".b", "#c", " ", " ", "{", "}", ":", ";", "(", ")", "[", "]", ",", ">", "!", "important",
    "@media", "@import", "\"s\"", "1px", "calc(", "url(x)", "&", "*", "::", "=", "/*", "*/", "$",
    "\\", "é", "--v",
];

#[test]
fn cwe_248_any_input_returns_and_conserves_tokens() {
    let mut random = Seeded(5);
    let mut accepted = 0;
    for _ in 0..600 {
        let source: String = (0..random.below(14))
            .map(|_| random.pick(PIECES))
            .collect();
        if let Ok(tree) = parse(&source) {
            accepted += 1;
            check_conservation(&source, &tree);
        }
    }
    assert!(accepted > 20, "the corpus must reach accepted inputs: {accepted}");
}

/// Seeded fuzz with large inputs: a few thousand rules, clean or damaged.
#[test]
fn fuzz_large_stylesheets_return() {
    let mut random = Seeded(400);
    for round in 0..4 {
        let mut source = String::new();
        let mut expected = Vec::new();
        while source.len() < 40_000 {
            rule(&mut random, 0, &mut source, &mut expected);
        }
        if round == 0 {
            let tree = parse(&source).expect("a clean large sheet parses");
            let mut found = Vec::new();
            summary(&tree, &mut found);
            assert_eq!(found, expected);
            continue;
        }
        // Damage: splice hostile pieces at random character boundaries.
        for _ in 0..round * 3 {
            let mut at = random.below(source.len());
            while !source.is_char_boundary(at) {
                at -= 1;
            }
            source.insert_str(at, random.pick(PIECES));
        }
        if let Ok(tree) = parse(&source) {
            check_conservation(&source, &tree);
        }
    }
    // Wide and flat shapes that are not nesting.
    for source in [
        format!("{}a{{}}", "a,".repeat(20_000)),
        format!("a{{{}}}", ";".repeat(20_000)),
        format!("a{{b:{}c}}", "c ".repeat(20_000)),
        format!("{}a{{}}", ".a ".repeat(10_000)),
        format!("{}{{}}", ".a".repeat(10_000)),
        "a{".repeat(20_000),
        "(".repeat(20_000),
    ] {
        let _ = parse(&source);
    }
}

/// The limits reach the parser's caller as errors. (Exact boundaries are
/// tested in the lexer.)
#[test]
fn cwe_400_over_limit_stylesheets_are_refused_whole() {
    let big = format!("a{{b:c}}{}", " ".repeat(MAX_CSS_SOURCE_BYTES));
    assert_eq!(parse(&big).unwrap_err(), SOURCE_TOO_LARGE_MESSAGE);
    let many = ";".repeat(MAX_CSS_TOKENS + 1);
    assert_eq!(parse(&many).unwrap_err(), TOO_MANY_TOKENS_MESSAGE);
}

/// The nesting limit, at limit and limit+1 for each recursive shape. The cap
/// counts grammar rules, so each shape gets its own number of levels.
#[test]
fn cwe_674_the_depth_limit_is_exact_for_every_shape() {
    let shapes: [(&str, &str, &str, &str, usize); 6] = [
        ("", ".a{", "color:red", "}", 24),
        ("", "@media{", "a{color:red}", "}", 29),
        ("@supports ", "(", "a:1", ")", 41),
        ("a{width:", "calc(", "1", ")", 58),
        ("", ":not(", "a", ")", 60),
        ("a{width:calc(", "(", "1", ")", 57),
    ];
    for (prefix, open, middle, close, limit) in shapes {
        for levels in [limit - 1, limit, limit + 1] {
            let suffix = match prefix {
                "a{width:" => "}",
                "a{width:calc(" => ")}",
                "@supports " => "{a{color:red}}",
                _ if open == ":not(" => "{color:red}",
                _ => "",
            };
            let source = format!(
                "{prefix}{}{middle}{}{suffix}",
                open.repeat(levels),
                close.repeat(levels)
            );
            let result = parse(&source);
            if levels <= limit {
                assert!(result.is_ok(), "{open} x{levels}: {result:?}");
            } else {
                let error = result.expect_err("over the depth limit");
                assert!(error.contains("nests deeper"), "{open} x{levels}: {error}");
            }
        }
    }
}

/// The parser's options move the same two limits, and the defaults are the
/// lexer's.
#[test]
fn parser_options_move_the_limits() {
    let defaults = CssParserOptions::default();
    assert_eq!(defaults.max_source_bytes, MAX_CSS_SOURCE_BYTES);
    assert_eq!(defaults.max_tokens, MAX_CSS_TOKENS);

    let refused = |source: &str, options: CssParserOptions| {
        try_create_css_parser_with_options(source, &options)
            .err()
            .map(|error| error.message)
    };
    // "a{b:c}" is 6 bytes and 6 tokens.
    for (max_source_bytes, expected) in [(5, Some(SOURCE_TOO_LARGE_MESSAGE)), (6, None)] {
        let options = CssParserOptions { max_source_bytes, ..defaults };
        assert_eq!(refused("a{b:c}", options).as_deref(), expected);
    }
    for (max_tokens, expected) in [(5, Some(TOO_MANY_TOKENS_MESSAGE)), (6, None)] {
        let options = CssParserOptions { max_tokens, ..defaults };
        assert_eq!(refused("a{b:c}", options).as_deref(), expected);
    }

    // Raised past the default, the sheet parses, descendant split included.
    let big = format!(".a .b{{c:d}}{}", " ".repeat(MAX_CSS_SOURCE_BYTES));
    assert!(try_create_css_parser(&big).is_err());
    let raised = CssParserOptions {
        max_source_bytes: big.len(),
        ..defaults
    };
    let tree = try_create_css_parser_with_options(&big, &raised)
        .expect("within the raised limit")
        .parse()
        .expect("parses");
    let mut found = Vec::new();
    summary(&tree, &mut found);
    assert_eq!(found, ["S .a .b", "D c:d"]);
}
