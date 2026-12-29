//! CSS parser backed by compiled parser grammar.

#![forbid(unsafe_code)]

use coding_adventures_css_lexer::{try_tokenize_css_with_options, CssLexerOptions};
use lexer::token::{LexerError, Token, TOKEN_PRECEDED_BY_SPACE};
use parser::grammar_parser::{GrammarParseError, ASTNodeOrToken, GrammarASTNode, GrammarParser};

mod _grammar;

/// Recursion-depth cap for the CSS [`GrammarParser`] — see
/// [`GrammarParser::with_max_depth`] and
/// [`parser::grammar_parser::DEFAULT_MAX_RULE_DEPTH`] for why the underlying
/// guard exists at all (deep recursion through `parse_rule` can overflow the
/// *native* thread stack — an uncatchable process abort — before this
/// crate's own callers ever get a chance to report anything). Before this
/// constant was added, the parser constructor never called `with_max_depth` at
/// all, leaving every caller (including this crate's own tests)
/// exposed to a native-stack-overflow DoS from adversarial input.
///
/// # Five recursion shapes, measured independently
///
/// `css.grammar` has five distinct self-referential productions (each one
/// a genuine cycle of rule calls, not an EBNF `{ x }` repetition — those
/// cost zero native stack regardless of width, confirmed in
/// `reduce-parser`'s own `MAX_RULE_DEPTH` doc comment via a throwaway
/// probe grammar). Each was measured with the same methodology every
/// sibling `*-parser` crate uses: binary search directly over candidate
/// `with_max_depth` values against a fixed 5000-level/link adversarial
/// input of that shape (deep enough that the *cap itself*, not the input's
/// finite length, is what triggers first) on a default-~2MiB-stack worker
/// thread in a debug build — this single measurement directly yields the
/// rule-frame floor `MAX_RULE_DEPTH` needs to respect, without a separate
/// nesting-count-to-frame-count conversion step.
///
/// 1. **Nested qualified-rule blocks** (CSS Nesting), `.a{.a{.a{...}}}` —
///    `block -> block_contents -> block_item -> declaration_or_nested ->
///    qualified_rule -> block -> …`. Safe at **289**, crashes at **290**.
/// 2. **Nested `@supports`/`@media` parenthesised conditions**,
///    `@supports (((...)))` — `at_prelude_token -> paren_block ->
///    at_prelude_tokens -> at_prelude_token -> …`. Safe at **289**, crashes
///    at **290**.
/// 3. **Nested `calc()`/function calls in a value**, `calc(calc(calc(...)))`
///    — `function_args -> function_arg -> FUNCTION function_args RPAREN ->
///    …`. Safe at **248**, crashes at **249**.
/// 4. **Nested `:not()` pseudo-class arguments**, `:not(:not(:not(...)))`
///    — `pseudo_class_args -> pseudo_class_arg -> FUNCTION
///    pseudo_class_args RPAREN -> …`. Safe at **248**, crashes at **249**.
/// 5. **Nested `@media` at-rule blocks**, `@media{@media{@media{...}}}` —
///    `at_rule -> block -> block_contents -> block_item -> at_rule -> …`
///    — the **binding** shape. Safe at **247**, crashes at **248**.
///
/// # The cap: 1 MiB of stack, in debug and release
///
/// The floors above are for a 2 MiB thread. A `wasm32` build and many worker
/// threads have 1 MiB, so the cap is chosen for that. Stack needed to reach
/// the cap, over every shape above (x86-64, default profiles):
///
/// ```text
///   cap   debug     release
///   170   1179 KiB  235 KiB     debug overflows 1 MiB
///   128    891 KiB  179 KiB     about 6.9 KiB per rule level in debug
/// ```
///
/// `MAX_RULE_DEPTH` is **128**, leaving about 13% of 1 MiB spare in the
/// larger profile. The `cwe_674` test runs on exactly 1 MiB in both.
///
/// What that accepts: nested qualified rules to 24 levels, nested `@media`
/// to 29, `@supports` parentheses to 41, `calc()` to 58 and `:not()` to 60,
/// all far beyond hand-written stylesheets. One level more is a parse error.
const MAX_RULE_DEPTH: usize = 128;

// ---------------------------------------------------------------------------
// The descendant combinator
// ---------------------------------------------------------------------------
//
// In CSS the space in `.a .b` is an operator, but the lexer skips whitespace,
// so the grammar sees the same tokens for `.a .b` and `.a.b` and builds one
// compound selector for both:
//
//   source    grammar tree                      after the split
//   ------    -------------------------------   ----------------------------
//   .a.b      compound(.a .b)                   compound(.a .b)
//   .a .b     compound(.a .b)                   compound(.a)  compound(.b)
//   div .a    compound(div .a)                  compound(div) compound(.a)
//
// The lexer does remember the gap, as a flag on the token that follows it, so
// after parsing we cut each compound wherever a part begins with that flag.
// The lexer sets the flag for comments too, but CSS gives a comment no token,
// so `.a/**/.b` is `.a.b`: before parsing, the flag is cleared where the gap
// holds only comments.
// Two adjacent compounds with no combinator between them already mean
// "descendant", so nothing else in the tree has to change.

/// Clear [`TOKEN_PRECEDED_BY_SPACE`] on each token separated from the one
/// before it only by comments.
///
/// Tokens carry a line and a column (counted in characters, after the byte
/// order mark the lexer drops), so one pass indexes every position. A token
/// that is not written in the source as its value reads (a string, whose
/// quotes are gone) leaves its successor's flag alone; no compound selector
/// part ends in one.
fn ignore_comment_only_gaps(source: &str, tokens: &mut [Token]) -> Result<(), LexerError> {
    if !source.contains("/*") {
        return Ok(());
    }
    let text = source.strip_prefix('\u{feff}').unwrap_or(source);
    // Both tables are sized by the input, so their space is asked for first
    // and a refusal is an error, not an abort (CWE-789).
    let mut characters = Vec::new();
    let mut lines = Vec::new();
    let line_count = text.matches('\n').count().saturating_add(1);
    characters
        .try_reserve_exact(text.len().saturating_add(1))
        .and_then(|()| lines.try_reserve_exact(line_count))
        .map_err(|_| LexerError {
            message: OUT_OF_MEMORY_MESSAGE.to_string(),
            line: 1,
            column: 1,
        })?;
    lines.push(0);
    for (offset, character) in text.char_indices() {
        characters.push(offset);
        if character == '\n' {
            lines.push(characters.len());
        }
    }
    characters.push(text.len());
    let offset = |token: &Token| {
        let line = lines.get(token.line.checked_sub(1)?)?;
        characters
            .get(line.checked_add(token.column.checked_sub(1)?)?)
            .copied()
    };
    let mut previous_end = None;
    for token in tokens {
        let start = offset(token);
        let gap = previous_end
            .zip(start)
            .and_then(|(end, start)| text.get(end..start));
        if gap.is_some_and(is_only_comments) {
            token.flags = token.flags.map(|flags| flags & !TOKEN_PRECEDED_BY_SPACE);
        }
        previous_end = start
            .filter(|&start| {
                text.get(start..)
                    .is_some_and(|rest| rest.starts_with(token.value.as_str()))
            })
            .map(|start| start.saturating_add(token.value.len()));
    }
    Ok(())
}

/// Whether `gap` is empty or a run of `/* ... */` comments.
fn is_only_comments(mut gap: &str) -> bool {
    while !gap.is_empty() {
        let Some((_, rest)) = gap
            .strip_prefix("/*")
            .and_then(|comment| comment.split_once("*/"))
        else {
            return false;
        };
        gap = rest;
    }
    true
}

/// The first and last token under `node`, if it has any.
fn first_token(node: &ASTNodeOrToken) -> Option<&Token> {
    match node {
        ASTNodeOrToken::Token(token) => Some(token),
        ASTNodeOrToken::Node(node) => node.children.iter().find_map(first_token),
    }
}

fn last_token(node: &ASTNodeOrToken) -> Option<&Token> {
    match node {
        ASTNodeOrToken::Token(token) => Some(token),
        ASTNodeOrToken::Node(node) => node.children.iter().rev().find_map(last_token),
    }
}

/// A `compound_selector` holding `parts`, with the positions they span.
fn compound_of(parts: Vec<ASTNodeOrToken>) -> ASTNodeOrToken {
    let start = parts.first().and_then(first_token);
    let end = parts.last().and_then(last_token);
    ASTNodeOrToken::Node(GrammarASTNode {
        rule_name: "compound_selector".to_string(),
        start_line: start.map(|token| token.line),
        start_column: start.map(|token| token.column),
        end_line: end.map(|token| token.line),
        end_column: end.map(|token| token.column),
        children: parts,
    })
}

/// One `compound_selector` cut into the compounds the source wrote.
fn split_at_gaps(compound: GrammarASTNode) -> Vec<ASTNodeOrToken> {
    let mut compounds = Vec::new();
    let mut parts: Vec<ASTNodeOrToken> = Vec::new();
    for part in compound.children {
        let spaced = first_token(&part)
            .is_some_and(|token| token.flags.unwrap_or(0) & TOKEN_PRECEDED_BY_SPACE != 0);
        if spaced && !parts.is_empty() {
            compounds.push(compound_of(std::mem::take(&mut parts)));
        }
        parts.push(part);
    }
    compounds.push(compound_of(parts));
    compounds
}

/// Apply [`split_at_gaps`] to every selector in the tree. The recursion is as
/// deep as the tree, which [`MAX_RULE_DEPTH`] already bounds.
fn split_descendant_compounds(mut node: GrammarASTNode) -> GrammarASTNode {
    let mut children = Vec::with_capacity(node.children.len());
    for child in node.children {
        match child {
            ASTNodeOrToken::Node(child) if child.rule_name == "compound_selector" => {
                children.extend(split_at_gaps(child));
            }
            ASTNodeOrToken::Node(child) => {
                children.push(ASTNodeOrToken::Node(split_descendant_compounds(child)));
            }
            token => children.push(token),
        }
    }
    node.children = children;
    node
}

/// The message of the error for a source whose tables do not fit in memory.
pub const OUT_OF_MEMORY_MESSAGE: &str = "CSS source is too large for the memory available";

/// Say where and why a parse failed without quoting the stylesheet.
///
/// The text of a [`GrammarParseError`] quotes the token it stopped at, and a
/// stylesheet may hold credentials (`url(https://user:password@host/)`).
/// Anything that logs or shows a failure should use this instead (CWE-209).
pub fn describe_parse_error(error: &GrammarParseError) -> String {
    let reason = if error.depth_exceeded {
        "the stylesheet nests deeper than supported"
    } else {
        "syntax error"
    };
    format!("{reason} at {}:{}", error.token.line, error.token.column)
}

/// How much input [`try_create_css_parser_with_options`] accepts: the lexer's
/// byte and token limits, with the same defaults (2 MiB and 262144 tokens).
///
/// The nesting limit is not here. It protects the native stack, and no caller
/// can make that safe by asking.
pub type CssParserOptions = CssLexerOptions;

/// Lex `source` and build a depth-capped parser over its tokens, within the
/// default size limits.
///
/// The tree the parser returns has one `compound_selector` per compound the
/// source wrote: `.a .b` has two, `.a.b` has one.
///
/// The last declaration of a block may omit its `;`. There is no per-rule
/// error recovery: any grammar error rejects the whole stylesheet.
///
/// There is no panicking variant: stylesheets are network input, and failing to
/// lex is an ordinary outcome for them (CWE-248, issue #23118).
///
/// # Errors
///
/// Returns the lexer's error for text that is not a CSS token, or for a source
/// over a size limit. Grammar errors come later, from [`GrammarParser::parse`].
pub fn try_create_css_parser(source: &str) -> Result<GrammarParser, LexerError> {
    try_create_css_parser_with_options(source, &CssParserOptions::default())
}

/// [`try_create_css_parser`] with the caller's size limits.
///
/// # Errors
///
/// As [`try_create_css_parser`], with the limits taken from `options`.
pub fn try_create_css_parser_with_options(
    source: &str,
    options: &CssParserOptions,
) -> Result<GrammarParser, LexerError> {
    let mut tokens = try_tokenize_css_with_options(source, options)?;
    ignore_comment_only_gaps(source, &mut tokens)?;
    let grammar = _grammar::parser_grammar();
    let mut parser = GrammarParser::new(tokens, grammar).with_max_depth(MAX_RULE_DEPTH);
    parser.add_post_parse(Box::new(split_descendant_compounds));
    Ok(parser)
}

/// Lex and parse `source` in one call, within the default limits, returning
/// every failure (lexical, size, syntax or the nesting cap) as `Err(String)`.
///
/// This is [`try_create_css_parser`] followed by [`GrammarParser::parse`]. A
/// grammar error is worded by [`describe_parse_error`], so it names a reason
/// and a position without quoting the stylesheet (CWE-209). Added for the
/// LP-4b hostile-input sweep (issue #21902).
///
/// # Errors
///
/// Returns the lexer's or the parser's failure as a message.
pub fn try_parse_css(source: &str) -> Result<GrammarASTNode, String> {
    try_create_css_parser(source)
        .map_err(|e| format!("CSS tokenization failed: {e}"))?
        .parse()
        .map_err(|e| format!("CSS parse failed: {}", describe_parse_error(&e)))
}

#[cfg(test)]
#[allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::string_slice,
    clippy::arithmetic_side_effects,
    clippy::as_conversions,
    clippy::cast_possible_truncation,
    clippy::cast_possible_wrap,
    clippy::cast_sign_loss,
    clippy::cast_precision_loss,
    clippy::float_cmp,
    clippy::integer_division_remainder_used,
    clippy::let_underscore_must_use,
    clippy::get_unwrap
)]
mod tests {
    use super::*;
    /// A parser for input that the test knows lexes.
    fn create_css_parser(source: &str) -> GrammarParser {
        try_create_css_parser(source).expect("test CSS lexes")
    }

    /// Parse input that the test knows is a valid stylesheet.
    fn parse_css(source: &str) -> GrammarASTNode {
        create_css_parser(source)
            .parse()
            .unwrap_or_else(|e| panic!("CSS parse failed: {e}"))
    }

    #[test]
    fn unlexable_input_is_an_error_not_a_panic() {
        let error = match try_create_css_parser("p{color:red;} $") {
            Ok(_) => panic!("a stray dollar sign is not a token"),
            Err(error) => error,
        };
        assert_eq!((error.line, error.column), (1, 15));
    }

    // -----------------------------------------------------------------------
    // Helpers
    // -----------------------------------------------------------------------

    fn assert_stylesheet_root(ast: &GrammarASTNode) {
        assert_eq!(
            ast.rule_name, "stylesheet",
            "Expected root rule 'stylesheet', got '{}'",
            ast.rule_name
        );
    }

    fn find_rule(node: &GrammarASTNode, target_rule: &str) -> bool {
        if node.rule_name == target_rule {
            return true;
        }
        for child in &node.children {
            if let ASTNodeOrToken::Node(child_node) = child {
                if find_rule(child_node, target_rule) {
                    return true;
                }
            }
        }
        false
    }

    // -----------------------------------------------------------------------
    // Test 1: Simple rule
    // -----------------------------------------------------------------------

    /// A basic CSS rule with a type selector and one declaration.
    #[test]
    fn test_parse_simple_rule() {
        let ast = parse_css("body { color: red; }");
        assert_stylesheet_root(&ast);
        assert!(!ast.children.is_empty(), "AST should have children");
    }

    // -----------------------------------------------------------------------
    // Test 2: Multiple declarations
    // -----------------------------------------------------------------------

    /// A rule with multiple declarations separated by semicolons.
    #[test]
    fn test_parse_multiple_declarations() {
        let ast = parse_css("h1 { color: blue; font-size: 24px; }");
        assert_stylesheet_root(&ast);
        assert!(!ast.children.is_empty());
    }

    // -----------------------------------------------------------------------
    // Test 3: Multiple rules
    // -----------------------------------------------------------------------

    /// A stylesheet with multiple rules.
    #[test]
    fn test_parse_multiple_rules() {
        let source = "h1 { color: red; } p { margin: 0; }";
        let ast = parse_css(source);
        assert_stylesheet_root(&ast);

        let has_rule = find_rule(&ast, "rule");
        assert!(has_rule, "Expected 'rule' nodes in the AST");
    }

    // -----------------------------------------------------------------------
    // Test 4: Class selector
    // -----------------------------------------------------------------------

    /// CSS class selectors begin with a dot (.) followed by an identifier.
    #[test]
    fn test_parse_class_selector() {
        let ast = parse_css(".highlight { background: yellow; }");
        assert_stylesheet_root(&ast);
        assert!(!ast.children.is_empty());
    }

    // -----------------------------------------------------------------------
    // Test 5: ID selector
    // -----------------------------------------------------------------------

    /// CSS ID selectors use a hash (#) followed by an identifier.
    #[test]
    fn test_parse_id_selector() {
        let ast = parse_css("#main { width: 960px; }");
        assert_stylesheet_root(&ast);
        assert!(!ast.children.is_empty());
    }

    // -----------------------------------------------------------------------
    // Test 6: At-rule
    // -----------------------------------------------------------------------

    /// At-rules like @media introduce conditional blocks.
    #[test]
    fn test_parse_at_rule() {
        let ast = parse_css("@media screen { body { color: black; } }");
        assert_stylesheet_root(&ast);

        let has_at_rule = find_rule(&ast, "at_rule");
        assert!(has_at_rule, "Expected 'at_rule' in the AST");
    }

    // -----------------------------------------------------------------------
    // Test 7: Empty stylesheet
    // -----------------------------------------------------------------------

    /// An empty stylesheet should parse to a stylesheet node with no children.
    #[test]
    fn test_parse_empty_stylesheet() {
        let ast = parse_css("");
        assert_stylesheet_root(&ast);
    }

    // -----------------------------------------------------------------------
    // Test 8: Factory function
    // -----------------------------------------------------------------------

    /// The `create_css_parser` factory function should return a working
    /// `GrammarParser` that can successfully parse CSS.
    #[test]
    fn test_create_parser() {
        let mut parser = create_css_parser("a { }");
        let result = parser.parse();
        assert!(result.is_ok(), "Parser should succeed: {:?}", result.err());

        let ast = result.unwrap();
        assert_eq!(ast.rule_name, "stylesheet");
    }

    // -----------------------------------------------------------------------
    // Test 9: Selector with combinators
    // -----------------------------------------------------------------------

    /// Descendant combinator (space) between selectors.
    #[test]
    fn test_parse_descendant_selector() {
        let ast = parse_css("div p { color: green; }");
        assert_stylesheet_root(&ast);
        assert!(!ast.children.is_empty());
    }

    // -----------------------------------------------------------------------
    // Test 10: Whitespace handling
    // -----------------------------------------------------------------------

    /// CSS allows arbitrary whitespace between tokens. The parser should
    /// handle prettified and minified CSS identically.
    #[test]
    fn test_parse_with_whitespace() {
        let prettified = "body {\n  color: red;\n  margin: 0;\n}";
        let ast = parse_css(prettified);
        assert_stylesheet_root(&ast);
        assert!(!ast.children.is_empty());
    }

    // -----------------------------------------------------------------------
    // Recursion-depth guard (DoS hardening) -- exercises all five
    // independently-measured shapes documented on `MAX_RULE_DEPTH`.
    // -----------------------------------------------------------------------

    fn nested_qualified_rule_source(n: usize) -> String {
        let mut s = String::new();
        for _ in 0..n {
            s.push_str(".a{");
        }
        s.push_str("color:red;");
        for _ in 0..n {
            s.push('}');
        }
        s
    }

    fn nested_at_rule_source(n: usize) -> String {
        let mut s = String::new();
        for _ in 0..n {
            s.push_str("@media{");
        }
        s.push_str("a{color:red;}");
        for _ in 0..n {
            s.push('}');
        }
        s
    }

    fn nested_calc_source(n: usize) -> String {
        let mut s = String::from("a{width:");
        for _ in 0..n {
            s.push_str("calc(");
        }
        s.push('1');
        for _ in 0..n {
            s.push(')');
        }
        s.push_str(";}");
        s
    }

    fn nested_not_source(n: usize) -> String {
        let mut s = String::new();
        for _ in 0..n {
            s.push_str(":not(");
        }
        s.push('a');
        for _ in 0..n {
            s.push(')');
        }
        s.push_str("{color:red;}");
        s
    }

    fn nested_supports_paren_source(n: usize) -> String {
        let mut s = String::from("@supports ");
        for _ in 0..n {
            s.push('(');
        }
        s.push_str("a:1");
        for _ in 0..n {
            s.push(')');
        }
        s.push_str("{a{color:red;}}");
        s
    }

    fn try_parse(src: &str) -> Result<GrammarASTNode, String> {
        create_css_parser(src).parse().map_err(|e| e.to_string())
    }

    /// Deeply-nested input, for every measured shape, must produce a
    /// recoverable error, not overflow the native stack. Parses 5000
    /// levels/links -- far past `MAX_RULE_DEPTH` -- on a worker thread
    /// with a generous 32 MiB stack, so the *guard* is what stops the
    /// recursion, not the stack running out.
    #[test]
    fn test_deeply_nested_input_returns_error_not_overflow_for_every_shape() {
        let sources = vec![
            nested_qualified_rule_source(5000),
            nested_at_rule_source(5000),
            nested_calc_source(5000),
            nested_not_source(5000),
            nested_supports_paren_source(5000),
        ];
        let handle = std::thread::Builder::new()
            .name("css-parser-depth-guard-regression".to_string())
            .stack_size(32 * 1024 * 1024)
            .spawn(move || {
                for src in sources {
                    assert!(
                        try_parse(&src).is_err(),
                        "deeply-nested input must fail with an error, not parse or crash"
                    );
                }
            })
            .expect("failed to spawn worker thread");
        handle
            .join()
            .expect("depth guard must keep the worker thread from crashing");
    }

    /// A caller relying on `MAX_RULE_DEPTH` must have the guard trip
    /// *before* the native stack overflows on a default-stack thread --
    /// otherwise a production caller (or `cargo test`'s own per-test
    /// thread) would still crash. Parses far-too-deep input, for every
    /// shape, on a worker thread with **no** `stack_size` override (the
    /// same ~2 MiB a default thread gets).
    #[test]
    fn test_cap_trips_before_overflow_on_default_stack_for_every_shape() {
        let sources = vec![
            nested_qualified_rule_source(5000),
            nested_at_rule_source(5000),
            nested_calc_source(5000),
            nested_not_source(5000),
            nested_supports_paren_source(5000),
        ];
        let handle = std::thread::spawn(move || {
            for src in sources {
                assert!(try_parse(&src).is_err(), "deeply-nested input must error, not crash");
            }
        });
        handle
            .join()
            .expect("MAX_RULE_DEPTH must trip BEFORE native overflow on the default stack");
    }

    /// Reasonable, hand-writable nesting for every shape stays well under
    /// the cap.
    #[test]
    fn test_reasonable_nesting_stays_under_the_cap_for_every_shape() {
        assert!(try_parse(&nested_qualified_rule_source(10)).is_ok());
        assert!(try_parse(&nested_at_rule_source(10)).is_ok());
        assert!(try_parse(&nested_calc_source(10)).is_ok());
        assert!(try_parse(&nested_not_source(10)).is_ok());
        assert!(try_parse(&nested_supports_paren_source(10)).is_ok());
    }

    // -----------------------------------------------------------------------
    // try_parse_css: the one-call form (LP-4b hostile-input sweep)
    // -----------------------------------------------------------------------

    /// Valid CSS parses to the stylesheet root.
    #[test]
    fn try_parse_css_accepts_valid_input() {
        let ast = try_parse_css("a { b: c; }").expect("valid CSS");
        assert_eq!(ast.rule_name, "stylesheet");
    }

    /// A lexical error (unterminated string) and a syntax error are both `Err`
    /// values rather than panics.
    #[test]
    fn try_parse_css_reports_lexical_and_syntax_errors() {
        let lexical = try_parse_css("\"x").unwrap_err();
        assert!(lexical.contains("tokenization failed"), "{lexical}");
        let syntax = try_parse_css("a { b: ").unwrap_err();
        assert!(syntax.contains("parse failed"), "{syntax}");
    }

    /// Over-deep nesting is refused through the depth guard, not a stack overflow.
    #[test]
    fn try_parse_css_refuses_deep_nesting() {
        let src = format!("{}{}", "a {".repeat(3000), "}".repeat(3000));
        let err = std::thread::Builder::new()
            .stack_size(2 * 1024 * 1024)
            .spawn(move || try_parse_css(&src).unwrap_err())
            .expect("spawn")
            .join()
            .expect("must not overflow");
        assert!(err.contains("nests deeper than supported"), "{err}");
    }
}


#[cfg(test)]
#[allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::string_slice,
    clippy::arithmetic_side_effects,
    clippy::as_conversions,
    clippy::cast_possible_truncation,
    clippy::cast_possible_wrap,
    clippy::cast_sign_loss,
    clippy::cast_precision_loss,
    clippy::float_cmp,
    clippy::integer_division_remainder_used,
    clippy::let_underscore_must_use,
    clippy::get_unwrap
)]
mod comment_gap_tests {
    use super::*;

    fn compounds(source: &str) -> usize {
        fn count(node: &GrammarASTNode) -> usize {
            usize::from(node.rule_name == "compound_selector")
                + node
                    .children
                    .iter()
                    .map(|child| match child {
                        ASTNodeOrToken::Node(node) => count(node),
                        ASTNodeOrToken::Token(_) => 0,
                    })
                    .sum::<usize>()
        }
        count(&try_create_css_parser(source).unwrap().parse().unwrap())
    }

    /// CSS Syntax: a comment produces no token at all, so only whitespace
    /// outside it separates compounds.
    #[test]
    fn a_comment_alone_is_not_a_descendant_combinator() {
        for one in [
            ".a/**/.b{}",
            ".a/* x y */.b{}",
            ".a/**//* */.b{}",
            ".a/* /* */.b{}",
            "p/*\n*/.b{}",
            "\u{feff}.a/**/.b{}",
            "@media screen{\r\n.é/**/.b{}}",
        ] {
            assert_eq!(compounds(one), 1, "{one:?}");
        }
        for two in [
            ".a /**/.b{}",
            ".a/**/ .b{}",
            ".a/**/\n/**/.b{}",
            ".a\r\n.b{}",
            "[x='y'] .b{}",
            "[x='y']/**/ .b{}",
        ] {
            assert_eq!(compounds(two), 2, "{two:?}");
        }
    }
}
