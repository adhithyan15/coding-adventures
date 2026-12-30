//! Lexing must stay linear on hostile quotes and brackets (issue #24194).
//!
//! An unclosed `"` made `TEXT` scan to the end of the source, and an unclosed
//! `[` made `CLASS` scan to the end of the line, before `OTHER` took one byte
//! and the next one scanned again. These tests count tokens and pieces, never
//! time.
use lexer::grammar_lexer::GrammarLexer;
use safex_rosie::{parse, parse_choices, Category, ChoiceLimits, Diagnostic, SourceLimits};

const SIZES: [usize; 4] = [1, 64, 4096, 1 << 15];

type Check = fn(&str, SourceLimits) -> Diagnostic;

fn literal_profile(source: &str, limits: SourceLimits) -> Diagnostic {
    parse(source, &limits).unwrap_err()
}

fn choice_profile(source: &str, limits: SourceLimits) -> Diagnostic {
    parse_choices(source, &limits, &ChoiceLimits::default()).unwrap_err()
}

fn token_count(grammar: &str, source: &str) -> usize {
    let grammar = grammar_tools::token_grammar::parse_token_grammar(grammar).unwrap();
    GrammarLexer::new(source, &grammar)
        .tokenize()
        .unwrap()
        .len()
}

/// Every hostile source must reach the parser with two pieces (the unclosed
/// tail and the end marker) and keep the profile's category.
fn linear(grammar: &str, check: Check) {
    for (unit, category, code) in [
        ("\"\\", Category::Syntax, "SFX-ROS-005"),
        ("[", Category::UnsupportedProfile, "SFX-ROS-003"),
    ] {
        for repeats in SIZES {
            let source = unit.repeat(repeats);
            assert_eq!(token_count(grammar, &source), 2, "{unit:?} {repeats}");
            let limits = SourceLimits {
                max_source_bytes: source.len(),
                max_pieces: 2,
                ..SourceLimits::default()
            };
            let error = check(&source, limits);
            assert_eq!(error.category, category, "{unit:?} {repeats}");
            assert_eq!(error.code, code);
            assert_eq!(error.span.start, 0);
        }
    }
    // A class cannot cross a line, so an unclosed one stops there: one token a
    // line, and the next line is lexed normally.
    for lines in [1, 64, 4096] {
        let source = format!("{}\n", "[".repeat(8)).repeat(lines);
        assert_eq!(token_count(grammar, &source), lines + 1);
    }
    assert_eq!(token_count(grammar, "[[a\n\"b\""), 3);
    for source in ["\"", "\"a", "\"a\\\""] {
        let error = check(source, SourceLimits::default());
        assert_eq!(error.category, Category::Syntax, "{source:?}");
    }
}

#[test]
fn literal_profile_lexes_unclosed_delimiters_once() {
    linear(
        include_str!("../../../../grammars/rosie/rosie.tokens"),
        literal_profile,
    );
}

#[test]
fn choice_profile_lexes_unclosed_delimiters_once() {
    linear(
        include_str!("../../../../grammars/rosie/rosie-choice.tokens"),
        choice_profile,
    );
}
