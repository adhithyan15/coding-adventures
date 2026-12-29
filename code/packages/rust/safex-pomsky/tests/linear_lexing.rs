//! Lexing must stay linear on hostile quotes (issue #24194).
//!
//! An unclosed `"` used to make `COOKED_TEXT` scan to the end of the source,
//! fail, and leave `OTHER` to take one byte, so every later `"` scanned again.
//! These tests count tokens and pieces, never time: with one token for the
//! whole unclosed tail there is exactly one failing scan.
use lexer::grammar_lexer::GrammarLexer;
use safex_pomsky::{
    compile, parse, parse_choices, translate, Category, ChoiceOptions, CompileError, Diagnostic,
    Options, SourceLimits,
};

const SIZES: [usize; 4] = [1, 64, 4096, 1 << 15];

/// A quote and a backslash, repeated: every later quote is escaped, so the
/// first one never closes.
fn unclosed(repeats: usize) -> String {
    "\"\\".repeat(repeats)
}

fn tokens_stay_constant(text: &str) {
    let grammar = grammar_tools::token_grammar::parse_token_grammar(text).unwrap();
    for repeats in SIZES {
        let source = unclosed(repeats);
        let tokens = GrammarLexer::new(&source, &grammar).tokenize().unwrap();
        // The unclosed tail and the end marker.
        assert_eq!(tokens.len(), 2, "{repeats}");
        assert_eq!(tokens[0].value.len(), source.len());
    }
}

/// `check` must reach the parser inside `pieces` lexical pieces and report a
/// syntax error at the first quote of the unclosed tail.
fn syntax_within_pieces(check: fn(&str, SourceLimits) -> Diagnostic) {
    for (prefix, pieces) in [("", 2), ("'a' ", 4)] {
        for repeats in SIZES {
            let source = format!("{prefix}{}", unclosed(repeats));
            let limits = SourceLimits {
                max_source_bytes: source.len(),
                max_pieces: pieces,
                ..SourceLimits::default()
            };
            let error = check(&source, limits);
            assert_eq!(error.category, Category::Syntax, "{prefix:?} {repeats}");
            assert_eq!(error.code, "SFX-POM-005");
            assert_eq!(error.span, prefix.len()..prefix.len() + 1);
        }
    }
}

/// An unclosed single quote is the same syntax error. It never rescanned, but
/// it takes the tail too, so no later quote is tried.
fn unterminated_quotes_are_syntax(check: fn(&str, SourceLimits) -> Diagnostic) {
    for source in ["'", "\"", "'a", "\"a", "'\\ \"\\\"\\"] {
        let error = check(source, SourceLimits::default());
        assert_eq!(error.category, Category::Syntax, "{source:?}");
        assert_eq!(error.span, 0..1, "{source:?}");
    }
}

fn literal_profile(source: &str, limits: SourceLimits) -> Diagnostic {
    parse(source, &limits).unwrap_err()
}

fn ascii_set_profile(source: &str, limits: SourceLimits) -> Diagnostic {
    let options = Options {
        source: limits,
        ..Options::default()
    };
    let error = translate(source, &options).unwrap_err();
    assert_eq!(compile(source, &options).unwrap_err(), error);
    match error {
        CompileError::Frontend(diagnostic) => diagnostic,
        other => panic!("expected a frontend refusal: {other:?}"),
    }
}

fn choice_profile(source: &str, limits: SourceLimits) -> Diagnostic {
    let mut options = ChoiceOptions::default();
    options.cpu.source = limits;
    parse_choices(source, &options).unwrap_err()
}

#[test]
fn literal_profile_lexes_unclosed_quotes_once() {
    tokens_stay_constant(include_str!("../../../../grammars/pomsky/pomsky.tokens"));
    syntax_within_pieces(literal_profile);
    unterminated_quotes_are_syntax(literal_profile);
}

#[test]
fn ascii_set_profile_lexes_unclosed_quotes_once() {
    tokens_stay_constant(include_str!(
        "../../../../grammars/pomsky/pomsky-cpu.tokens"
    ));
    syntax_within_pieces(ascii_set_profile);
    unterminated_quotes_are_syntax(ascii_set_profile);
}

#[test]
fn choice_profile_lexes_unclosed_quotes_once() {
    tokens_stay_constant(include_str!(
        "../../../../grammars/pomsky/pomsky-choice.tokens"
    ));
    syntax_within_pieces(choice_profile);
    unterminated_quotes_are_syntax(choice_profile);
}
