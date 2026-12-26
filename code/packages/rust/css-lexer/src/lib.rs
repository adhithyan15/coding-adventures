//! CSS lexer backed by compiled token grammar.
//!
//! Stylesheets and `style` attributes arrive from the network, so **nothing in
//! this crate panics on its input** (CWE-248, issue #23118). Text that no token
//! matches is returned as a [`LexerError`]; the caller decides what to drop.
//! There is deliberately no `unwrap`-style convenience wrapper: a panicking
//! shortcut is how one stray `$` in a stylesheet used to take a page down.
//!
//! ```
//! use coding_adventures_css_lexer::{decode_css_escapes, try_tokenize_css};
//!
//! let tokens = try_tokenize_css(".md\\:flex {}").expect("valid CSS");
//! assert_eq!(tokens[1].value, "md\\:flex"); // kept as written ...
//! assert_eq!(decode_css_escapes(&tokens[1].value), "md:flex"); // ... then decoded
//!
//! assert!(try_tokenize_css("a { b: ` }").is_err()); // an error, not a panic
//! ```

use std::borrow::Cow;

use lexer::grammar_lexer::GrammarLexer;
use lexer::token::{LexerError, Token};

mod _grammar;

/// The UTF-8 byte order mark, once decoded.
const BYTE_ORDER_MARK: char = '\u{feff}';

/// A lexer over `source` with one leading byte order mark removed.
///
/// The mark is an encoding signature, not stylesheet text, but
/// `String::from_utf8_lossy` keeps it. Left in place it would become part of
/// the first identifier. Only the first one is a signature: a second is an
/// ordinary non-ASCII code point.
pub fn create_css_lexer(source: &str) -> GrammarLexer<'_> {
    let source = source.strip_prefix(BYTE_ORDER_MARK).unwrap_or(source);
    let grammar = _grammar::token_grammar();
    GrammarLexer::new(source, &grammar)
}

/// Tokenize `source`, ending with an EOF token.
///
/// # Errors
///
/// Returns the position of the first text that is not a CSS token, such as an
/// unterminated string.
pub fn try_tokenize_css(source: &str) -> Result<Vec<Token>, LexerError> {
    create_css_lexer(source).tokenize()
}

/// Replace CSS escapes in an identifier with the code points they stand for
/// (CSS Syntax Level 3, "consume an escaped code point").
///
/// | written        | decoded    | rule                                     |
/// |----------------|------------|------------------------------------------|
/// | `md\:flex`     | `md:flex`  | any non-hex character stands for itself  |
/// | `\31 23`       | `123`      | hex digits, then one space ends them     |
/// | `\0000e9x`     | `éx`       | at most six hex digits                   |
/// | `\0`, `\d800`  | U+FFFD     | zero, surrogates and values > U+10FFFF   |
///
/// Text without a backslash is borrowed unchanged. A backslash before a
/// newline, or at the end, is not an escape and is kept.
///
/// This is for identifiers (selector and property names). Decoding a
/// declaration *value* would turn the `\9` browser hack into a tab.
pub fn decode_css_escapes(text: &str) -> Cow<'_, str> {
    if !text.contains('\\') {
        return Cow::Borrowed(text);
    }
    let mut decoded = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(character) = chars.next() {
        if character != '\\' {
            decoded.push(character);
            continue;
        }
        match chars.peek().copied() {
            None | Some('\n' | '\r' | '\u{c}') => decoded.push('\\'),
            Some(next) if next.is_ascii_hexdigit() => {
                // At most six digits, so the value is below 2^24 and cannot
                // overflow `u32`.
                let mut value = 0u32;
                for _ in 0..6 {
                    let Some(digit) = chars.peek().and_then(|c| c.to_digit(16)) else {
                        break;
                    };
                    value = value * 16 + digit;
                    chars.next();
                }
                // One whitespace character ends the digits; CR LF counts as one.
                let space = chars.next_if(|c| matches!(c, ' ' | '\t' | '\r' | '\n' | '\u{c}'));
                if space == Some('\r') {
                    chars.next_if_eq(&'\n');
                }
                decoded.push(
                    char::from_u32(value)
                        .filter(|c| *c != '\0')
                        .unwrap_or(char::REPLACEMENT_CHARACTER),
                );
            }
            Some(next) => {
                decoded.push(next);
                chars.next();
            }
        }
    }
    Cow::Owned(decoded)
}

#[cfg(test)]
mod tests {
    use super::*;
    use lexer::token::TokenType;

    /// Tokenize input that the test knows is valid.
    fn tokenize_css(source: &str) -> Vec<Token> {
        try_tokenize_css(source).expect("valid CSS tokenizes")
    }

    // -----------------------------------------------------------------------
    // Helper: collect token (type_, value) pairs excluding EOF.
    // -----------------------------------------------------------------------

    fn token_pairs(tokens: &[Token]) -> Vec<(TokenType, &str)> {
        tokens
            .iter()
            .filter(|t| t.type_ != TokenType::Eof)
            .map(|t| (t.type_, t.value.as_str()))
            .collect()
    }

    // -----------------------------------------------------------------------
    // Test 1: Simple selector and property
    // -----------------------------------------------------------------------

    /// A basic CSS rule with a type selector and a single property.
    #[test]
    fn test_tokenize_simple_rule() {
        let tokens = tokenize_css("body { color: red; }");
        let pairs = token_pairs(&tokens);

        // Should produce tokens for: body, {, color, :, red, ;, }
        assert!(pairs.len() >= 7, "Expected at least 7 tokens, got {}", pairs.len());
    }

    // -----------------------------------------------------------------------
    // Test 2: Numeric values with units (DIMENSION tokens)
    // -----------------------------------------------------------------------

    /// CSS dimension tokens like `16px`, `1.5em`, `100%` should be tokenized
    /// as single tokens, not split into number + identifier.
    #[test]
    fn test_tokenize_dimensions() {
        let tokens = tokenize_css("h1 { font-size: 16px; }");
        let pairs = token_pairs(&tokens);

        // Look for a token containing "16px" — it should be a single token.
        let has_dimension = pairs.iter().any(|(_, v)| *v == "16px");
        assert!(has_dimension, "Expected a single '16px' dimension token");
    }

    // -----------------------------------------------------------------------
    // Test 3: Hash tokens (colors and IDs)
    // -----------------------------------------------------------------------

    /// The `#` character introduces HASH tokens in CSS, used for both
    /// hex colors (#ff0000) and ID selectors (#main).
    #[test]
    fn test_tokenize_hash() {
        let tokens = tokenize_css("#main { color: #ff0000; }");
        let pairs = token_pairs(&tokens);

        // Should find hash tokens for #main and #ff0000.
        let hash_count = pairs.iter().filter(|(_, v)| v.starts_with('#')).count();
        assert!(hash_count >= 2, "Expected at least 2 hash tokens, got {}", hash_count);
    }

    // -----------------------------------------------------------------------
    // Test 4: String literals
    // -----------------------------------------------------------------------

    /// CSS supports both single-quoted and double-quoted strings, commonly
    /// used in `content` properties and `url()` functions.
    #[test]
    fn test_tokenize_strings() {
        let tokens = tokenize_css("a::after { content: \"hello\"; }");
        let pairs = token_pairs(&tokens);

        let has_string = pairs.iter().any(|(t, _)| *t == TokenType::String);
        assert!(has_string, "Expected a STRING token");
    }

    // -----------------------------------------------------------------------
    // Test 5: At-keywords
    // -----------------------------------------------------------------------

    /// CSS at-rules like @media, @import, @keyframes begin with an
    /// AT_KEYWORD token.
    #[test]
    fn test_tokenize_at_keyword() {
        let tokens = tokenize_css("@media screen { }");
        let pairs = token_pairs(&tokens);

        let has_at = pairs.iter().any(|(_, v)| v.starts_with('@'));
        assert!(has_at, "Expected an at-keyword token");
    }

    // -----------------------------------------------------------------------
    // Test 6: Whitespace is skipped
    // -----------------------------------------------------------------------

    /// Whitespace between tokens should be consumed without producing tokens.
    #[test]
    fn test_whitespace_skipped() {
        let compact = tokenize_css("a{b:c}");
        let spaced = tokenize_css("a  {  b  :  c  }");

        let pairs_compact = token_pairs(&compact);
        let pairs_spaced = token_pairs(&spaced);

        assert_eq!(
            pairs_compact.len(), pairs_spaced.len(),
            "Whitespace should not affect token count"
        );
    }

    // -----------------------------------------------------------------------
    // Test 7: Comments are skipped
    // -----------------------------------------------------------------------

    /// CSS comments (/* ... */) should be consumed without producing tokens.
    #[test]
    fn test_comments_skipped() {
        let tokens = tokenize_css("a /* comment */ { color: red; }");
        let pairs = token_pairs(&tokens);

        let has_comment = pairs.iter().any(|(_, v)| v.contains("comment"));
        assert!(!has_comment, "Comments should not produce tokens");
    }

    // -----------------------------------------------------------------------
    // Test 8: Braces and delimiters
    // -----------------------------------------------------------------------

    /// CSS structural delimiters: { } ( ) [ ] : ; ,
    #[test]
    fn test_tokenize_delimiters() {
        let tokens = tokenize_css("a { b: c; }");
        let pairs = token_pairs(&tokens);

        let values: Vec<&str> = pairs.iter().map(|(_, v)| *v).collect();
        assert!(values.contains(&"{"));
        assert!(values.contains(&"}"));
        assert!(values.contains(&":"));
        assert!(values.contains(&";"));
    }

    // -----------------------------------------------------------------------
    // Test 9: Multiple selectors
    // -----------------------------------------------------------------------

    /// CSS selectors can be separated by commas, and compound selectors
    /// can include class selectors (.) and combinators.
    #[test]
    fn test_tokenize_multiple_selectors() {
        let tokens = tokenize_css("h1, h2, h3 { margin: 0; }");
        let pairs = token_pairs(&tokens);

        // Should have comma tokens separating selectors.
        let comma_count = pairs.iter().filter(|(_, v)| *v == ",").count();
        assert_eq!(comma_count, 2, "Expected 2 commas separating 3 selectors");
    }

    // -----------------------------------------------------------------------
    // Test 10: Factory function returns a working lexer
    // -----------------------------------------------------------------------

    /// The `create_css_lexer` factory function should return a `GrammarLexer`
    /// that can successfully tokenize source code.
    #[test]
    fn test_create_lexer() {
        let mut lexer = create_css_lexer("a { }");
        let tokens = lexer.tokenize().expect("Lexer should tokenize successfully");

        assert!(tokens.len() >= 2);
        assert_eq!(tokens.last().unwrap().type_, TokenType::Eof);
    }
}

