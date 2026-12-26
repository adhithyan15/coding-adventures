//! CSS lexer backed by compiled token grammar.
//!
//! Stylesheets and `style` attributes arrive from the network, so **nothing in
//! this crate panics on its input** (CWE-248, issue #23118). Text that no token
//! matches is returned as a [`LexerError`]; the caller decides what to drop.
//! There is deliberately no `unwrap`-style convenience wrapper: a panicking
//! shortcut is how one stray `$` in a stylesheet used to take a page down.
//!
//! Size is bounded too: by default, more than [`MAX_CSS_SOURCE_BYTES`] bytes or
//! [`MAX_CSS_TOKENS`] tokens is an error, never a truncated token list.
//! [`CssLexerOptions`] changes the limits.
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

#![forbid(unsafe_code)]

use std::borrow::Cow;

use grammar_tools::token_grammar::{TokenDefinition, TokenGrammar};
use lexer::grammar_lexer::GrammarLexer;
use lexer::token::{LexerError, Token};

mod _grammar;

/// The longest source [`try_tokenize_css`] accepts, in bytes (2 MiB). Large
/// production stylesheets are a few hundred kilobytes. This also bounds the
/// lexer's memory, since a token is at least one byte.
pub const MAX_CSS_SOURCE_BYTES: usize = 2 * 1024 * 1024;

/// The most tokens (not counting EOF) [`try_tokenize_css`] returns. A parser
/// needs about 1.6 KB per token at its peak, so this is what bounds the cost
/// of parsing one stylesheet, and the number of rules in it.
pub const MAX_CSS_TOKENS: usize = 256 * 1024;

/// The `message` of the [`LexerError`] for a source over the byte limit.
pub const SOURCE_TOO_LARGE_MESSAGE: &str = "CSS source is larger than the supported limit";

/// The `message` of the [`LexerError`] for a source over the token limit.
pub const TOO_MANY_TOKENS_MESSAGE: &str = "CSS source has more tokens than the supported limit";

/// The message of the error for a comment with no `*/`.
pub const UNTERMINATED_COMMENT_MESSAGE: &str = "CSS comment is not terminated";

/// How much input [`try_tokenize_css_with_options`] accepts. The default is
/// [`MAX_CSS_SOURCE_BYTES`] and [`MAX_CSS_TOKENS`].
///
/// A consumer with larger stylesheets may raise either limit. It takes on the
/// memory cost: a parser needs about 1.6 KB per token at its peak.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CssLexerOptions {
    /// The longest source accepted, in bytes.
    pub max_source_bytes: usize,
    /// The most tokens returned, not counting EOF.
    pub max_tokens: usize,
}

impl Default for CssLexerOptions {
    fn default() -> Self {
        Self {
            max_source_bytes: MAX_CSS_SOURCE_BYTES,
            max_tokens: MAX_CSS_TOKENS,
        }
    }
}

/// A refusal of the whole input, so it points at its start.
fn limit_error(message: &str) -> LexerError {
    LexerError {
        message: message.to_string(),
        line: 1,
        column: 1,
    }
}

/// The UTF-8 byte order mark, once decoded.
const BYTE_ORDER_MARK: char = '\u{feff}';

/// A lexer over `source` with one leading byte order mark removed.
///
/// The mark is an encoding signature, not stylesheet text, but
/// `String::from_utf8_lossy` keeps it. Left in place it would become part of
/// the first identifier. Only the first one is a signature: a second is an
/// ordinary non-ASCII code point.
///
/// This gives the raw lexer, which applies no size limits. Untrusted input
/// goes through [`try_tokenize_css`].
pub fn create_css_lexer(source: &str) -> GrammarLexer<'_> {
    let source = source.strip_prefix(BYTE_ORDER_MARK).unwrap_or(source);
    GrammarLexer::new(source, &grammar_for(source))
}

/// The two alternatives in `css.tokens` that widen identifiers: one only ever
/// matches a non-ASCII code point, the other only a backslash.
const NON_ASCII_BRANCH: &str = r"|[^\x00-\x7F]";
const ESCAPE_BRANCH: &str = r"|\\(?:[0-9a-fA-F](?:(?:[0-9a-fA-F](?:[0-9a-fA-F](?:[0-9a-fA-F](?:[0-9a-fA-F](?:[0-9a-fA-F])?)?)?)?)?(?:\r\n|[ \t\r\n\f]))?|[^0-9a-fA-F\n\r\f])";
/// The same, as written in a DIMENSION unit, which cannot hold a bare digit.
const UNIT_ESCAPE_BRANCH: &str = r"|\\(?:[0-9a-fA-F](?:[0-9a-fA-F](?:[0-9a-fA-F](?:[0-9a-fA-F](?:[0-9a-fA-F](?:[0-9a-fA-F])?)?)?)?)?(?:\r\n|[ \t\r\n\f])?|[^0-9a-fA-F\n\r\f])";

/// The token grammar, without the branches that cannot match `source`.
///
/// Those branches are expensive to compile (each needs a Unicode automaton, in
/// seven patterns), and every lexer compiles its patterns anew. A `style`
/// attribute is lexed once per styled element, and almost all of them are plain
/// ASCII with no backslash, where removing the branches cannot change a single
/// token.
fn grammar_for(source: &str) -> TokenGrammar {
    let mut grammar = _grammar::token_grammar();
    bound_rescans(&mut grammar);
    if source.is_ascii() && !source.contains('\\') {
        narrow_to_ascii(&mut grammar);
    }
    grammar
}

/// The name of the token that stands for a comment with no `*/`.
const UNTERMINATED_COMMENT: &str = "UNTERMINATED_COMMENT";

/// An unquoted URL may not hold an unescaped `(` (CSS Syntax 4.3.6).
const URL_PATTERN: &str = r#"url\((?:[^)'"(\\]|\\[\s\S])*\)"#;

/// Make every failed match cheap (CWE-1333, CWE-407).
///
/// The engine never backtracks, but the lexer tries each pattern again at
/// every position, so a pattern that scans far and then fails is quadratic:
///
/// ```text
/// /*a/*a/*a ...        each `/*` searched the rest of the sheet for `*/`
/// url(a url(a ...      each `url(` searched the rest of the sheet for `)`
/// ```
///
/// An unterminated comment is therefore matched once, to the end of the
/// input, and refused. The comment pattern that is skipped is tried first, so
/// this one only ever matches a comment that is not closed. A URL stops at
/// the next `(`, which every later `url(` brings with it.
fn bound_rescans(grammar: &mut TokenGrammar) {
    for definition in &mut grammar.definitions {
        if definition.name == "URL_TOKEN" {
            definition.pattern = URL_PATTERN.to_string();
        }
    }
    grammar.definitions.insert(
        0,
        TokenDefinition {
            name: UNTERMINATED_COMMENT.to_string(),
            pattern: r"/\*[\s\S]*".to_string(),
            is_regex: true,
            line_number: 0,
            alias: None,
            guard: Default::default(),
        },
    );
}

fn narrow_to_ascii(grammar: &mut TokenGrammar) {
    for definition in &mut grammar.definitions {
        definition.pattern = definition
            .pattern
            .replace(NON_ASCII_BRANCH, "")
            .replace(ESCAPE_BRANCH, "")
            .replace(UNIT_ESCAPE_BRANCH, "");
    }
}

/// Tokenize `source`, ending with an EOF token, within the default limits.
///
/// # Errors
///
/// As [`try_tokenize_css_with_options`], with [`CssLexerOptions::default`].
pub fn try_tokenize_css(source: &str) -> Result<Vec<Token>, LexerError> {
    try_tokenize_css_with_options(source, &CssLexerOptions::default())
}

/// Tokenize `source`, ending with an EOF token, within the given limits.
///
/// # Errors
///
/// Returns the position of the first text that is not a CSS token, such as an
/// unterminated string. A source over `options.max_source_bytes` or
/// `options.max_tokens` is an error with [`SOURCE_TOO_LARGE_MESSAGE`] or
/// [`TOO_MANY_TOKENS_MESSAGE`], at line 1, column 1.
pub fn try_tokenize_css_with_options(
    source: &str,
    options: &CssLexerOptions,
) -> Result<Vec<Token>, LexerError> {
    if source.len() > options.max_source_bytes {
        return Err(limit_error(SOURCE_TOO_LARGE_MESSAGE));
    }
    let tokens = create_css_lexer(source).tokenize()?;
    if let Some(open) = tokens
        .iter()
        .find(|token| token.type_name.as_deref() == Some(UNTERMINATED_COMMENT))
    {
        return Err(LexerError {
            message: UNTERMINATED_COMMENT_MESSAGE.to_string(),
            line: open.line,
            column: open.column,
        });
    }
    // The lexer always ends with EOF, which is not counted. Subtracting it
    // cannot overflow, whatever the limit.
    if tokens.len().saturating_sub(1) > options.max_tokens {
        return Err(limit_error(TOO_MANY_TOKENS_MESSAGE));
    }
    Ok(tokens)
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
/// | `\` then NUL   | U+FFFD     | a raw NUL is replaced too                |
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
                    value = value.saturating_mul(16).saturating_add(digit);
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
                // Input preprocessing turns a NUL into U+FFFD.
                decoded.push(if next == '\0' {
                    char::REPLACEMENT_CHARACTER
                } else {
                    next
                });
                chars.next();
            }
        }
    }
    Cow::Owned(decoded)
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
    const PATTERNS: &[&str] = &[
        "UNTERMINATED_COMMENT",
        "STRING_DQ",
        "STRING_SQ",
        "SCIENTIFIC_DIMENSION",
        "SCIENTIFIC_PERCENTAGE",
        "SCIENTIFIC_NUMBER",
        "DIMENSION",
        "PERCENTAGE",
        "NUMBER",
        "HASH",
        "AT_KEYWORD",
        "URL_TOKEN",
        "FUNCTION",
        "CDO",
        "CDC",
        "UNICODE_RANGE",
        "CUSTOM_PROPERTY",
        "IDENT",
        "COLON_COLON",
        "TILDE_EQUALS",
        "PIPE_EQUALS",
        "CARET_EQUALS",
        "DOLLAR_EQUALS",
        "STAR_EQUALS",
        "LBRACE",
        "RBRACE",
        "LPAREN",
        "RPAREN",
        "LBRACKET",
        "RBRACKET",
        "SEMICOLON",
        "COLON",
        "COMMA",
        "DOT",
        "PLUS",
        "GREATER",
        "TILDE",
        "STAR",
        "PIPE",
        "BANG",
        "SLASH",
        "EQUALS",
        "AMPERSAND",
        "MINUS",
    ];
    use lexer::token::TokenType;

    /// Tokenize input that the test knows is valid.
    fn tokenize_css(source: &str) -> Vec<Token> {
        try_tokenize_css(source).expect("valid CSS tokenizes")
    }

    /// Guards the text the narrowing removes: if `css.tokens` rewords a branch,
    /// this fails instead of the narrowing silently doing nothing.
    /// Every token pattern, so that a new one is looked at for rescans and
    /// empty matches before it ships.
    #[test]
    fn cwe_1333_every_token_pattern_is_listed_and_consumes_input() {
        let grammar = grammar_for("\u{e9}");
        let names: Vec<&str> = grammar
            .definitions
            .iter()
            .map(|definition| definition.name.as_str())
            .collect();
        assert_eq!(names.len(), PATTERNS.len(), "{names:?}");
        assert_eq!(names, PATTERNS);
        for definition in grammar.definitions.iter().filter(|d| d.is_regex) {
            // The engine is an automaton (no backtracking, no lookaround), and
            // no pattern can stand still.
            let pattern = regex::Regex::new(&format!("^(?:{})$", definition.pattern))
                .expect("the pattern compiles");
            assert!(!pattern.is_match(""), "{}", definition.name);
        }
    }

    /// The control for the two rescans: the grammar as written reads an
    /// unclosed comment as three tokens, having searched to the end for each.
    #[test]
    fn cwe_1333_control_the_unbounded_grammar_rescans() {
        let unguarded = _grammar::token_grammar();
        let tokens = GrammarLexer::new("/*a/*a/*a", &unguarded)
            .tokenize()
            .expect("the unguarded grammar accepts it");
        assert_eq!(tokens.len(), 10);
        assert!(try_tokenize_css("/*a/*a/*a").is_err());
    }

    #[test]
    fn narrowing_removes_every_wide_branch() {
        let full = _grammar::token_grammar();
        let mut narrow = _grammar::token_grammar();
        narrow_to_ascii(&mut narrow);
        let changed = full
            .definitions
            .iter()
            .zip(&narrow.definitions)
            .filter(|(a, b)| a.pattern != b.pattern)
            .count();
        assert_eq!(changed, 7);
        for definition in &narrow.definitions {
            assert!(!definition.pattern.contains(r"\x7F"), "{}", definition.name);
            assert!(!definition.pattern.contains(r"(?:\r\n"), "{}", definition.name);
        }
    }

    /// For ASCII input without a backslash, both grammars give the same tokens
    /// and the same errors.
    #[test]
    fn cwe_436_narrowed_and_full_grammars_agree_on_plain_ascii() {
        const PIECES: &[&str] = &[
            "a", "Z", "e", "0", "9", "-", "--", "_", ".", "#", "@", "(", ")", "{", "}", ":", ";",
            " ", "\x0c", "\n", "\"", "'", "%", "+", "U+", "url(", "/*", "*/", "<!--", "-->", "$",
            "!", "1e3", "px",
        ];
        let mut full = _grammar::token_grammar();
        bound_rescans(&mut full);
        let mut state = 23_118u64;
        let mut below = |bound: usize| {
            state = state.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
            ((state >> 33) as usize) % bound
        };
        for _ in 0..300 {
            let source: String = (0..below(10)).map(|_| PIECES[below(PIECES.len())]).collect();
            assert_eq!(
                grammar_for(&source).definitions.len(),
                full.definitions.len()
            );
            assert_eq!(
                GrammarLexer::new(&source, &grammar_for(&source)).tokenize(),
                GrammarLexer::new(&source, &full).tokenize(),
                "{source:?}"
            );
        }
    }

    /// Exhaustive, not sampled: every source of up to two characters over one
    /// representative of each plain-ASCII character class (no backslash, which
    /// selects the full grammar) lexes the same under both grammars.
    #[test]
    fn every_short_plain_ascii_source_lexes_the_same_narrowed_or_not() {
        let mut full = _grammar::token_grammar();
        bound_rescans(&mut full);
        let narrow = grammar_for("");
        let alphabet = [
            'a', 'U', '1', '-', '_', '.', '#', '@', '(', '"', '%', '+', '/', '*', ' ', '\n', '$',
            '\0', '\u{7f}',
        ];
        let sources = std::iter::once(String::new())
            .chain(alphabet.iter().map(|a| a.to_string()))
            .chain(
                alphabet
                    .iter()
                    .flat_map(|a| alphabet.iter().map(move |b| format!("{a}{b}"))),
            );
        let mut checked = 0;
        for source in sources {
            assert_eq!(
                GrammarLexer::new(&source, &narrow).tokenize(),
                GrammarLexer::new(&source, &full).tokenize(),
                "{source:?}"
            );
            checked += 1;
        }
        assert_eq!(checked, 1 + 19 + 19 * 19);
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

