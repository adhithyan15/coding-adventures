//! Input limits (CWE-400 / CWE-770): a stylesheet is network input, so its size
//! and token count are bounded. Each limit is tested at limit-1, limit and
//! limit+1, and a refusal is an error, never a truncated token list.

use coding_adventures_css_lexer::{
    try_tokenize_css, MAX_CSS_SOURCE_BYTES, MAX_CSS_TOKENS, SOURCE_TOO_LARGE_MESSAGE,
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
fn the_byte_limit_is_exact() {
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
fn the_byte_limit_counts_the_byte_order_mark() {
    let source = format!("\u{feff}{}", " ".repeat(MAX_CSS_SOURCE_BYTES - 2));
    assert_eq!(source.len(), MAX_CSS_SOURCE_BYTES + 1);
    let error = try_tokenize_css(&source).unwrap_err();
    assert_eq!(error.message, SOURCE_TOO_LARGE_MESSAGE);
}

#[test]
fn the_token_limit_is_exact() {
    for count in [MAX_CSS_TOKENS - 1, MAX_CSS_TOKENS] {
        let tokens = try_tokenize_css(&";".repeat(count)).expect("within the limit");
        assert_eq!(tokens.len(), count + 1, "every token and EOF");
        assert_eq!(tokens[count].type_, TokenType::Eof);
    }
    let error = try_tokenize_css(&";".repeat(MAX_CSS_TOKENS + 1)).unwrap_err();
    assert_eq!(error.message, TOO_MANY_TOKENS_MESSAGE);
    assert_eq!((error.line, error.column), (1, 1));
}
