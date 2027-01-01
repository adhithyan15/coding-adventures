//! F12: `GrammarParser` never consumes a `LEX_ERROR` token.
//!
//! The one-token-at-a-time lexer (`GrammarLexer::next_token_in_mode`) turns
//! text it cannot lex into a `LEX_ERROR` token instead of failing, so that
//! a parse fails only if it needs that token. That only holds if no grammar
//! element accepts one. A `LEX_ERROR` is a `Name`-typed token whose value is
//! the raw text, so a `Literal` element, which matches by value, would take
//! `enum` in `x.enum` (with `enum` reserved) as the keyword `"enum"`.

// The helper returns the library's own `GrammarParseError` unboxed.
#![allow(clippy::result_large_err)]

use grammar_tools::parser_grammar::parse_parser_grammar;
use grammar_tools::token_grammar::{parse_token_grammar, TokenGrammar};
use lexer::grammar_lexer::{GrammarLexer, LEX_ERROR};
use lexer::token::{Token, TokenType};
use parser::grammar_parser::{GrammarASTNode, GrammarParseError, GrammarParser};

const TOKENS: &str = "NAME = /[a-z]+/\nDOT = \".\"\nskip:\n  WS = /[ ]+/\n";

fn token_grammar(reserved: bool) -> TokenGrammar {
    let reserved = if reserved { "reserved:\n  enum\n" } else { "" };
    parse_token_grammar(&format!("{TOKENS}{reserved}")).unwrap()
}

/// Pull tokens one at a time, as F12's token source will, until EOF.
fn pull(source: &str, g: &TokenGrammar) -> Vec<Token> {
    let mut lexer = GrammarLexer::new(source, g);
    let mut out = Vec::new();
    loop {
        let token = lexer.next_token_in_mode(None).unwrap();
        let eof = token.type_ == TokenType::Eof;
        out.push(token);
        if eof {
            return out;
        }
    }
}

fn parse(grammar: &str, tokens: Vec<Token>) -> Result<GrammarASTNode, GrammarParseError> {
    GrammarParser::new(tokens, parse_parser_grammar(grammar).unwrap()).parse()
}

const MEMBER: &str = "prog = NAME DOT ( \"enum\" | NAME ) ;";

#[test]
fn a_literal_matches_a_real_token_with_that_value() {
    // Control: without `enum` reserved, `enum` is a NAME and the literal
    // (first alternative) takes it.
    let tokens = pull("x.enum", &token_grammar(false));
    assert!(parse(MEMBER, tokens).is_ok());
}

#[test]
fn a_literal_never_matches_a_lex_error_with_that_value() {
    let tokens = pull("x.enum", &token_grammar(true));
    let error = &tokens[2];
    assert_eq!(
        (error.type_name.as_deref(), error.value.as_str()),
        (Some(LEX_ERROR), "enum")
    );
    assert!(parse(MEMBER, tokens).is_err());
}

#[test]
fn no_token_reference_matches_a_lex_error() {
    // Not even a reference spelled `LEX_ERROR`.
    for grammar in ["prog = NAME DOT LEX_ERROR ;", "prog = NAME DOT NAME ;"] {
        let tokens = pull("x.enum", &token_grammar(true));
        assert!(parse(grammar, tokens).is_err(), "{grammar}");
    }
}
