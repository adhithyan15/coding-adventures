//! Input limits (CWE-400 / CWE-770): a stylesheet is network input, so its size
//! and token count are bounded. Each limit is tested at limit-1, limit and
//! limit+1, and a refusal is an error, never a truncated token list.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing, clippy::string_slice)]
#![allow(clippy::arithmetic_side_effects, clippy::as_conversions, clippy::cast_possible_truncation, clippy::cast_sign_loss)]
#![allow(clippy::let_underscore_must_use, clippy::integer_division_remainder_used)]

use coding_adventures_css_lexer::{
    try_tokenize_css, try_tokenize_css_with_options, CssLexerOptions, MAX_CSS_SOURCE_BYTES,
    MAX_CSS_TOKENS, SOURCE_TOO_LARGE_MESSAGE,
    TOO_MANY_TOKENS_MESSAGE,
};
use lexer::token::TokenType;

#[test]
fn the_limits_are_the_documented_numbers() {
    assert_eq!(MAX_CSS_SOURCE_BYTES, 2_097_152);
    assert_eq!(MAX_CSS_TOKENS, 262_144);
}

/// Whitespace makes a long source with no tokens, so only the byte limit acts.
#[test]
fn cwe_400_the_byte_limit_is_exact() {
    for length in [MAX_CSS_SOURCE_BYTES - 1, MAX_CSS_SOURCE_BYTES] {
        let tokens = try_tokenize_css(&" ".repeat(length)).expect("within the limit");
        assert_eq!(tokens.len(), 1);
    }
    let error = try_tokenize_css(&" ".repeat(MAX_CSS_SOURCE_BYTES + 1)).unwrap_err();
    assert_eq!(error.message, SOURCE_TOO_LARGE_MESSAGE);
    assert_eq!((error.line, error.column), (1, 1));
}

/// The byte order mark counts: the limit is on what arrived.
#[test]
fn cwe_131_the_byte_limit_counts_bytes_not_characters() {
    let source = format!("\u{feff}{}", " ".repeat(MAX_CSS_SOURCE_BYTES - 2));
    assert_eq!(source.len(), MAX_CSS_SOURCE_BYTES + 1);
    let error = try_tokenize_css(&source).unwrap_err();
    assert_eq!(error.message, SOURCE_TOO_LARGE_MESSAGE);
}

#[test]
fn cwe_400_the_token_limit_is_exact() {
    for count in [MAX_CSS_TOKENS - 1, MAX_CSS_TOKENS] {
        let tokens = try_tokenize_css(&";".repeat(count)).expect("within the limit");
        assert_eq!(tokens.len(), count + 1, "every token and EOF");
        assert_eq!(tokens[count].type_, TokenType::Eof);
    }
    let error = try_tokenize_css(&";".repeat(MAX_CSS_TOKENS + 1)).unwrap_err();
    assert_eq!(error.message, TOO_MANY_TOKENS_MESSAGE);
    assert_eq!((error.line, error.column), (1, 1));
}

/// The defaults are the constants, and every limit can be moved. Each moved
/// limit is exact too.
#[test]
fn options_move_both_limits() {
    let defaults = CssLexerOptions::default();
    assert_eq!(defaults.max_source_bytes, MAX_CSS_SOURCE_BYTES);
    assert_eq!(defaults.max_tokens, MAX_CSS_TOKENS);

    let bytes = CssLexerOptions { max_source_bytes: 8, ..defaults };
    for length in [7, 8] {
        assert!(try_tokenize_css_with_options(&" ".repeat(length), &bytes).is_ok());
    }
    let error = try_tokenize_css_with_options(&" ".repeat(9), &bytes).unwrap_err();
    assert_eq!(error.message, SOURCE_TOO_LARGE_MESSAGE);

    let tokens = CssLexerOptions { max_tokens: 3, ..defaults };
    for count in [2, 3] {
        assert!(try_tokenize_css_with_options(&";".repeat(count), &tokens).is_ok());
    }
    let error = try_tokenize_css_with_options(";;;;", &tokens).unwrap_err();
    assert_eq!(error.message, TOO_MANY_TOKENS_MESSAGE);
}

/// A consumer with a large sheet raises the limits past the defaults.
#[test]
fn options_can_raise_the_limits_past_the_defaults() {
    let raised = CssLexerOptions {
        max_source_bytes: usize::MAX,
        max_tokens: usize::MAX,
    };
    let long = " ".repeat(MAX_CSS_SOURCE_BYTES + 1);
    assert!(try_tokenize_css_with_options(&long, &raised).is_ok());
    let many = ";".repeat(MAX_CSS_TOKENS + 1);
    let tokens = try_tokenize_css_with_options(&many, &raised).unwrap();
    assert_eq!(tokens.len(), MAX_CSS_TOKENS + 2);
}
