use grammar_tools::token_grammar::TokenGrammar;
use lexer::grammar_lexer::GrammarLexer;
use lexer::token::Token;

mod _grammar;

fn grammar() -> TokenGrammar {
    _grammar::token_grammar()
}

pub fn create_nib_lexer(source: &str) -> GrammarLexer<'_> {
    let grammar = grammar();
    GrammarLexer::new(source, &grammar)
}

/// Tokenize `source`, returning the lexer's error instead of panicking.
///
/// NIB00 N15 says every lexical error (a stray character, a bad byte) is
/// `nib.E26-syntax`, "never a panic".  A frontend that must refuse hostile
/// input cleanly (the type checker's `check_source`) uses this entry point;
/// [`tokenize_nib`] keeps its historical panic for callers that have already
/// validated the text.
pub fn try_tokenize_nib(source: &str) -> Result<Vec<Token>, lexer::token::LexerError> {
    let grammar = grammar();
    let mut lexer = GrammarLexer::new(source, &grammar);
    let mut tokens = lexer.tokenize()?;

    for token in &mut tokens {
        if token.type_name.as_deref() == Some("KEYWORD") {
            token.type_name = Some(token.value.clone());
        }
    }

    Ok(tokens)
}

pub fn tokenize_nib(source: &str) -> Vec<Token> {
    try_tokenize_nib(source).unwrap_or_else(|err| panic!("Nib tokenization failed: {err}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tokenizes_simple_function() {
        let tokens = tokenize_nib("fn main() { let x: u4 = 7; }");
        assert!(tokens.iter().any(|token| token.value == "fn"));
        assert!(tokens.iter().any(|token| token.value == "main"));
        assert!(tokens.iter().any(|token| token.value == "7"));
    }

    #[test]
    fn try_tokenize_reports_a_lexical_error_without_panicking() {
        let err = try_tokenize_nib("fn main() { return $; }").unwrap_err();
        assert_eq!(err.line, 1);
        assert!(try_tokenize_nib("fn main() {}").is_ok());
    }

    #[test]
    fn keyword_type_names_are_promoted_to_literal_keyword_values() {
        let tokens = tokenize_nib("fn main() {}");
        let fn_token = tokens.iter().find(|token| token.value == "fn").unwrap();
        assert_eq!(fn_token.type_name.as_deref(), Some("fn"));
    }

    #[test]
    fn tokenizes_shift_operators_before_comparisons() {
        let tokens = tokenize_nib("fn main() { let x: u8 = 1 << 2 >> 1; }");
        let kinds: Vec<_> = tokens
            .iter()
            .filter_map(|token| token.type_name.as_deref())
            .collect();
        assert!(kinds.contains(&"SHL"));
        assert!(kinds.contains(&"SHR"));
    }

    #[test]
    fn tokenizes_remainder_operator() {
        let tokens = tokenize_nib("fn main() { let x: u8 = 86 % 7; }");
        assert!(tokens
            .iter()
            .any(|token| token.type_name.as_deref() == Some("PERCENT")));
    }
}
