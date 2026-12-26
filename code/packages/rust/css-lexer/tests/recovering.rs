//! The recovering tokenizer: every source is a token sequence (CSS Syntax
//! Level 3), so that one stray character cannot cost a page its stylesheet.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing, clippy::string_slice)]
#![allow(clippy::arithmetic_side_effects, clippy::as_conversions, clippy::cast_possible_truncation, clippy::cast_sign_loss)]
#![allow(clippy::let_underscore_must_use, clippy::integer_division_remainder_used)]

use coding_adventures_css_lexer::{
    try_tokenize_css, try_tokenize_css_recovering_with_options, CssLexerOptions, BAD_STRING,
    BAD_URL, DELIM, SOURCE_TOO_LARGE_MESSAGE, TOO_MANY_TOKENS_MESSAGE,
};
use lexer::token::{Token, TokenType};
use std::time::Instant;

fn lex(source: &str) -> Vec<Token> {
    try_tokenize_css_recovering_with_options(source, &CssLexerOptions::default()).unwrap()
}

/// `(type name, value)` of each token but EOF, for the added token types.
fn odd(source: &str) -> Vec<(String, String)> {
    lex(source)
        .into_iter()
        .filter_map(|token| {
            let name = token.type_name?;
            [DELIM, BAD_STRING, BAD_URL]
                .contains(&name.as_str())
                .then_some((name, token.value))
        })
        .collect()
}

#[test]
fn a_code_point_no_token_matches_is_a_delim() {
    for stray in ["$", "`", "%", "?", "^", "#", "@", "\u{0}", "\u{7f}"] {
        let source = format!("a{stray} b");
        assert_eq!(odd(&source), [(DELIM.into(), stray.into())], "{stray:?}");
        assert!(try_tokenize_css(&source).is_err(), "{stray:?}");
    }
    // A backslash before a newline is not an escape.
    assert_eq!(odd("\\\na"), [(DELIM.into(), "\\".into())]);
}

/// `<` in a media range is what stopped uikit and daisyui (#23270).
#[test]
fn a_media_range_less_than_lexes() {
    let values: Vec<String> = lex("@media (width<48rem){}")
        .into_iter()
        .map(|token| token.value)
        .collect();
    assert_eq!(values, ["@media", "(", "width", "<", "48rem", ")", "{", "}", ""]);
}

#[test]
fn an_unterminated_string_ends_at_its_line() {
    for (source, bad) in [
        ("a\"b;}\nc", "\"b;}"),
        ("'b\nc", "'b"),
        ("\"b\\", "\"b\\"),
        // A line continuation is valid CSS that `STRING` cannot read.
        ("\"a\\\nb\" c", "\"a\\\nb\""),
    ] {
        let found = odd(source);
        assert_eq!(found.len(), 1, "{source:?}: {found:?}");
        assert_eq!(found[0].0, BAD_STRING, "{source:?}");
        assert!(found[0].1.contains('b'), "{source:?}: {found:?}");
        assert!(!found[0].1.contains('c'), "{source:?}: {bad:?} {found:?}");
    }
    assert_eq!(lex("'b\nc").len(), 3);
}

#[test]
fn a_bad_url_is_one_token_through_its_parenthesis() {
    for source in ["url(a(b) c", "url(a'b) c", "url( a\"(b\\)) c", "url(a(b"] {
        let found = odd(source);
        assert_eq!(found.len(), 1, "{source:?}: {found:?}");
        assert_eq!(found[0].0, BAD_URL, "{source:?}");
    }
    // A quoted URL is a function and a string, as before.
    for source in ["url(\"a(b)\")", "url(  'a' )", "url(a.png)", "url( )"] {
        assert!(odd(source).is_empty(), "{source:?}: {:?}", odd(source));
    }
}

/// On what the strict lexer accepts, both give the same tokens.
#[test]
fn accepted_sources_lex_the_same() {
    const PIECES: &[&str] = &[
        "a", "é", "\\3a ", "{", "}", "(", ")", "[", "]", ";", ":", " ", "\n", "/*", "*/", "\"s\"",
        "'s'", "url(x)", "url(\"y\")", "1e3px", "--v", "<!--", "-->", "@m", "#h", ".", "!", "%",
    ];
    let mut state = 23_270u64;
    let mut below = |bound: usize| {
        state = state.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
        ((state >> 33) as usize) % bound
    };
    let mut accepted = 0;
    for _ in 0..3_000 {
        let source: String = (0..below(10)).map(|_| PIECES[below(PIECES.len())]).collect();
        if let Ok(strict) = try_tokenize_css(&source) {
            assert_eq!(lex(&source), strict, "{source:?}");
            accepted += 1;
        }
    }
    assert!(accepted > 1_000, "{accepted}");
}

/// Seeded: any input within the limits lexes.
#[test]
fn cwe_248_every_source_is_a_token_sequence() {
    const PIECES: &[&str] = &[
        "a", " ", "\n", "\r", "\"", "'", "\\", "url(", "(", ")", "/", "*", "<", "$", "-", "0",
        "e", ".", "#", "@", "é", "\u{0}", "\u{feff}", "U+", "?",
    ];
    let mut state = 248u64;
    let mut below = |bound: usize| {
        state = state.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
        ((state >> 33) as usize) % bound
    };
    for _ in 0..3_000 {
        let source: String = (0..below(16)).map(|_| PIECES[below(PIECES.len())]).collect();
        let tokens = lex(&source);
        assert_eq!(tokens.last().unwrap().type_, TokenType::Eof, "{source:?}");
    }
}

#[test]
fn cwe_400_the_limits_apply_to_the_recovering_tokenizer() {
    let options = CssLexerOptions {
        max_source_bytes: 4,
        max_tokens: 3,
    };
    let lex = |source| try_tokenize_css_recovering_with_options(source, &options);
    assert_eq!(lex("$$$").unwrap().len(), 4);
    assert_eq!(lex("$$$$").unwrap_err().message, TOO_MANY_TOKENS_MESSAGE);
    assert_eq!(lex("$$$$$").unwrap_err().message, SOURCE_TOO_LARGE_MESSAGE);
}

/// Each shape makes some pattern scan far and fail. In a tokenizer that goes
/// on after a failure, each such scan must be followed by a token that takes
/// what was read; an unclosed comment read as `/` `*` would be rescanned at
/// every `/*`, and a quadratic lexer needs minutes here.
#[test]
fn cwe_407_failed_scans_are_not_repeated() {
    let shapes = [
        format!("\"a{}", "\\\"".repeat(100_000)),
        "\"\\\n".repeat(60_000),
        "url(a(".repeat(30_000),
        "url(' ".repeat(30_000),
        "'\r".repeat(100_000),
        "$".repeat(200_000),
        "/*a".repeat(100_000),
    ];
    for source in shapes {
        let start = Instant::now();
        let _ = try_tokenize_css_recovering_with_options(&source, &CssLexerOptions::default());
        assert!(start.elapsed().as_secs() < 60, "{:?}", &source[..12]);
    }
}

/// The `tokenize_css_recovering` examples of `code/specs/css-lexer.warrant`.
#[test]
fn the_warrant_examples_hold() {
    for source in ["$", "\"a", "\\", "url(a(b)"] {
        assert_eq!(lex(source).len(), 2, "{source:?}");
    }
}
