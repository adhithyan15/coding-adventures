//! Properties of the token stream, checked on seeded random input, small and
//! large. A fixed seed makes every run check the same inputs.
//!
//! The central one is about **token boundaries**: every token is found in the
//! source where it says it starts, what lies between two tokens is only
//! whitespace and comments, and the `TOKEN_PRECEDED_BY_SPACE` flag is set
//! exactly when that gap is not empty. The CSS parser relies on the flag to
//! tell `.a .b` from `.a.b`.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing, clippy::string_slice)]
#![allow(clippy::arithmetic_side_effects, clippy::as_conversions, clippy::cast_possible_truncation, clippy::cast_sign_loss)]
#![allow(clippy::let_underscore_must_use, clippy::integer_division_remainder_used)]

use coding_adventures_css_lexer::{try_tokenize_css, MAX_CSS_TOKENS};
use lexer::token::{Token, TokenType, TOKEN_PRECEDED_BY_SPACE};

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

/// Whole tokens. Each lexes as exactly one token when a gap separates it from
/// its neighbours.
const TOKENS: &[&str] = &[
    "a", "é", "md\\:flex", "-webkit-x", "--x", "10px", "50%", "1.5e3", "2E-4px", "1e2%", "#fff", "@media", "rgb(",
    "url(a.png)", "\"s t\"", "'q'", "U+0025-00FF", "<!--", "-->", "::", "~=", "|=", "^=", "$=",
    "*=", "{", "}", "(", ")", "[", "]", ";", ":", ",", ".", "+", ">", "~", "*", "|", "!", "/",
    "=", "&",
];

/// Things the lexer skips. A lone `/` can follow one, so none ends in `*`.
const GAPS: &[&str] = &[" ", "  ", "\t", "\n", "\r\n", "\u{c}", " /* c */ ", " /*\n*/ "];

/// The part of `value` that appears verbatim at the token's start: a STRING
/// value has its quotes removed.
fn written_at(rest: &str, token: &Token) -> Option<usize> {
    if rest.starts_with(token.value.as_str()) {
        return Some(token.value.len());
    }
    let quote = rest.chars().next().filter(|c| matches!(c, '"' | '\''))?;
    let inner = &rest[1..];
    (inner.starts_with(token.value.as_str()) && inner[token.value.len()..].starts_with(quote))
        .then_some(token.value.len() + 2)
}

/// The byte offset of each character position, by (line, column).
fn offset_of(source: &str, line: usize, column: usize) -> usize {
    let line_start: usize = source
        .split_inclusive('\n')
        .take(line - 1)
        .map(str::len)
        .sum();
    source[line_start..]
        .char_indices()
        .nth(column - 1)
        .map_or(source.len(), |(index, _)| line_start + index)
}

fn check_boundaries(source: &str, tokens: &[Token]) {
    assert_eq!(tokens.last().map(|t| t.type_), Some(TokenType::Eof));
    let mut end = 0;
    for token in &tokens[..tokens.len() - 1] {
        let start = offset_of(source, token.line, token.column);
        assert!(start >= end, "{source:?}: {token:?} overlaps");
        let gap = &source[end..start];
        let spaced = token.flags.unwrap_or(0) & TOKEN_PRECEDED_BY_SPACE != 0;
        assert_eq!(spaced, !gap.is_empty(), "{source:?}: {token:?} {gap:?}");
        assert!(
            try_tokenize_css(gap).is_ok_and(|skipped| skipped.len() == 1),
            "{source:?}: {gap:?} was dropped"
        );
        let length = written_at(&source[start..], token)
            .unwrap_or_else(|| panic!("{source:?}: {token:?} is not at its position"));
        end = start + length;
    }
    assert!(try_tokenize_css(&source[end..]).is_ok_and(|skipped| skipped.len() == 1));
}

#[test]
fn property_tokens_round_trip_through_their_positions() {
    let mut random = Seeded(23_091);
    for _ in 0..200 {
        let count = random.below(12);
        let mut source = String::new();
        let mut expected = Vec::new();
        for _ in 0..count {
            source.push_str(random.pick(GAPS));
            let token = random.pick(TOKENS);
            source.push_str(token);
            expected.push(token.trim_matches(|c| c == '"' || c == '\''));
        }
        let tokens = try_tokenize_css(&source).unwrap_or_else(|e| panic!("{source:?}: {e}"));
        let values: Vec<&str> = tokens[..tokens.len() - 1]
            .iter()
            .map(|t| t.value.as_str())
            .collect();
        assert_eq!(values, expected, "{source:?}");
        check_boundaries(&source, &tokens);
    }
}

#[test]
fn property_boundaries_hold_for_any_accepted_input() {
    let pieces: Vec<&str> = TOKENS.iter().chain(GAPS).copied().collect();
    let mut random = Seeded(31);
    for _ in 0..600 {
        let source: String = (0..random.below(10)).map(|_| random.pick(&pieces)).collect();
        if let Ok(tokens) = try_tokenize_css(&source) {
            check_boundaries(&source, &tokens);
        }
    }
}

/// Seeded fuzz with large inputs: tens of thousands of tokens, with and
/// without hostile fragments. Every call must return, and the tokens of an
/// accepted input stay within the limit.
#[test]
fn fuzz_large_inputs_return() {
    const HOSTILE: &[&str] = &[
        "\\", "\"", "'", "/*", "*/", "url(", "\\aaaaaa ", "\u{0}", "$", "`", "?", "\u{feff}",
        "\u{2028}", "\u{1f600}", "9999999999999999999999", "e+",
    ];
    let mut random = Seeded(1_333);
    let mut accepted = 0;
    for round in 0..8 {
        let mut source = String::new();
        for _ in 0..20_000 {
            source.push_str(random.pick(TOKENS));
            source.push_str(random.pick(GAPS));
        }
        // Half the rounds get one hostile fragment somewhere in the middle.
        if round % 2 == 1 {
            let mut at = random.below(source.len());
            while !source.is_char_boundary(at) {
                at -= 1;
            }
            source.insert_str(at, random.pick(HOSTILE));
        }
        if let Ok(tokens) = try_tokenize_css(&source) {
            accepted += 1;
            assert!(tokens.len() <= MAX_CSS_TOKENS + 1);
        }
    }
    assert!(accepted >= 4, "the clean rounds must lex: {accepted}");
    // Long single constructs: one huge identifier, string, comment and escape run.
    for source in [
        "a".repeat(500_000),
        format!("\"{}\"", "a".repeat(500_000)),
        format!("/*{}*/", "*".repeat(500_000)),
        "\\31 ".repeat(100_000),
        format!("url({})", "a".repeat(500_000)),
    ] {
        assert!(try_tokenize_css(&source).is_ok());
        assert!(try_tokenize_css(&format!("{source}$")).is_err());
    }
}
