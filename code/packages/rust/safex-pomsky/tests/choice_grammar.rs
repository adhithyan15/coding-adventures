//! The new grammar is an independent opt-in projection, not an edited P0c table.
use grammar_tools::compiler::{compile_parser_grammar, compile_token_grammar};
use grammar_tools::cross_validator::cross_validate;
use grammar_tools::parser_grammar::{parse_parser_grammar, validate_parser_grammar};
use grammar_tools::token_grammar::{parse_token_grammar, validate_token_grammar};

#[test]
fn choice_grammar_projections_regenerate_byte_identically() {
    let tokens = parse_token_grammar(include_str!(
        "../../../../grammars/pomsky/pomsky-choice.tokens"
    ))
    .unwrap();
    let grammar = parse_parser_grammar(include_str!(
        "../../../../grammars/pomsky/pomsky-choice.grammar"
    ))
    .unwrap();
    assert!(validate_token_grammar(&tokens).is_empty());
    assert!(validate_parser_grammar(&grammar, None).is_empty());
    assert!(cross_validate(&tokens, &grammar)
        .iter()
        .all(|issue| issue.contains("Warning") && issue.contains("OTHER")));
    assert_eq!(
        compile_token_grammar(&tokens, "pomsky-choice.tokens").trim_end(),
        include_str!("../src/_choice_tokens.rs").trim_end()
    );
    assert_eq!(
        compile_parser_grammar(&grammar, "pomsky-choice.grammar").trim_end(),
        include_str!("../src/_choice_grammar.rs").trim_end()
    );
}
