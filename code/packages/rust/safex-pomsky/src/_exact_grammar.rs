// AUTO-GENERATED FILE — DO NOT EDIT
// Source: pomsky-exact.grammar
// Regenerate with: grammar-tools compile-grammar pomsky-exact.grammar
//
// This file embeds a ParserGrammar as native Rust data structures.
// Call `parser_grammar()` instead of reading and parsing the .grammar file.

use grammar_tools::parser_grammar::{GrammarElement, GrammarRule, ParserGrammar};

pub fn parser_grammar() -> ParserGrammar {
    ParserGrammar {
        rules: vec![
        GrammarRule {
            name: r#"source"#.to_string(),
            body: GrammarElement::Sequence { elements: vec![
                GrammarElement::RuleReference { name: r#"literal"#.to_string() },
                GrammarElement::RuleReference { name: r#"count_suffix"#.to_string() },
            ] },
            line_number: 2,
        },
        GrammarRule {
            name: r#"literal"#.to_string(),
            body: GrammarElement::Alternation { choices: vec![
                GrammarElement::TokenReference { name: r#"RAW_TEXT"#.to_string() },
                GrammarElement::TokenReference { name: r#"COOKED_TEXT"#.to_string() },
            ] },
            line_number: 3,
        },
        GrammarRule {
            name: r#"count_suffix"#.to_string(),
            body: GrammarElement::Sequence { elements: vec![
                GrammarElement::TokenReference { name: r#"LBRACE"#.to_string() },
                GrammarElement::TokenReference { name: r#"COUNT"#.to_string() },
                GrammarElement::TokenReference { name: r#"RBRACE"#.to_string() },
            ] },
            line_number: 4,
        },
    ],
        version: 0,
    }
}
