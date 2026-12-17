//! A token regex the engine cannot compile must be an `Err`, not a panic
//! (issue #21872, slice LP-3 of the hostile-input epic #21869).
//!
//! `parse_token_grammar` accepts any pattern text, because the `.tokens`
//! format is shared with engines that support look-around.  The Rust `regex`
//! crate does not, so the *lexer* is where an uncompilable pattern is
//! discovered.  `GrammarLexer::new` keeps its historical behaviour (panic,
//! for grammars that are compile-time constants); `GrammarLexer::try_new`
//! reports the same failure as a `LexerError` whose `line` is the line of
//! the offending definition in the `.tokens` file.

use grammar_tools::token_grammar::parse_token_grammar;
use lexer::grammar_lexer::GrammarLexer;

/// Patterns the `regex` crate refuses, one per attack shape.
const BAD: &[&str] = &[
    "[abc",             // unclosed class
    "(abc",             // unclosed group
    "(?=a)b",           // look-ahead
    "(?<!a)b",          // look-behind
    "\\1(a)",           // backreference
    "a{2,1}",           // reversed repetition range
    "[z-a]",            // reversed class range
    "(?P<n>a)(?P<n>b)", // duplicate group name
    "a{1000000}",       // compiled-size limit
];

#[test]
fn try_new_reports_a_bad_default_pattern_with_its_line() {
    for (i, bad) in BAD.iter().enumerate() {
        let src = format!("OK = /ok/\nBAD{i} = /{bad}/\n");
        let grammar = parse_token_grammar(&src).expect("the parser accepts the text");
        let err = GrammarLexer::try_new("ok", &grammar)
            .err()
            .unwrap_or_else(|| panic!("{bad:?} must be rejected"));
        assert_eq!(err.line, 2, "{bad:?}");
        assert!(err.message.contains(&format!("BAD{i}")), "{err}");
    }
}

#[test]
fn try_new_checks_skip_and_group_patterns_too() {
    for section in ["skip:\n  X = /(/", "group g:\n  X = /[/"] {
        let src = format!("A = /a/\n{section}\n");
        let grammar = parse_token_grammar(&src).unwrap();
        let err = GrammarLexer::try_new("a", &grammar).err().expect("must be rejected");
        assert_eq!(err.line, 3, "{section:?}");
    }
}

#[test]
fn try_new_accepts_a_good_grammar_and_tokenizes() {
    let grammar = parse_token_grammar("NAME = /[a-z]+/\nskip:\n  WS = /[ ]+/\n").unwrap();
    let mut lexer = GrammarLexer::try_new("ab cd", &grammar).expect("valid grammar");
    let tokens = lexer.tokenize().expect("tokenizes");
    assert_eq!(tokens.len(), 3, "two NAMEs and EOF");
}

#[test]
#[should_panic(expected = "Failed to compile pattern for token BAD")]
fn new_still_panics_for_compile_time_constant_grammars() {
    let grammar = parse_token_grammar("BAD = /(/\n").unwrap();
    let _ = GrammarLexer::new("x", &grammar);
}
