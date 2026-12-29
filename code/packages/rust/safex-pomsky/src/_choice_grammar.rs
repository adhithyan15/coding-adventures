// AUTO-GENERATED FILE — DO NOT EDIT
// Source: pomsky-choice.grammar
// Regenerate with: grammar-tools compile-grammar pomsky-choice.grammar
//
// This file embeds a ParserGrammar as native Rust data structures.
// Call `parser_grammar()` instead of reading and parsing the .grammar file.

use grammar_tools::parser_grammar::{GrammarElement, GrammarRule, ParserGrammar};

pub fn parser_grammar() -> ParserGrammar {
    ParserGrammar {
        rules: vec![
        GrammarRule {
            name: r#"source"#.to_string(),
            body: GrammarElement::RuleReference { name: r#"sequence"#.to_string() },
            line_number: 2,
        },
        GrammarRule {
            name: r#"sequence"#.to_string(),
            body: GrammarElement::Sequence { elements: vec![
                GrammarElement::RuleReference { name: r#"term"#.to_string() },
                GrammarElement::Repetition { element: Box::new(GrammarElement::RuleReference { name: r#"term"#.to_string() }) },
            ] },
            line_number: 3,
        },
        GrammarRule {
            name: r#"term"#.to_string(),
            body: GrammarElement::Alternation { choices: vec![
                GrammarElement::RuleReference { name: r#"literal"#.to_string() },
                GrammarElement::RuleReference { name: r#"ascii_set"#.to_string() },
                GrammarElement::RuleReference { name: r#"group"#.to_string() },
            ] },
            line_number: 4,
        },
        GrammarRule {
            name: r#"group"#.to_string(),
            body: GrammarElement::Sequence { elements: vec![
                GrammarElement::TokenReference { name: r#"LPAREN"#.to_string() },
                GrammarElement::RuleReference { name: r#"sequence"#.to_string() },
                GrammarElement::Optional { element: Box::new(GrammarElement::Sequence { elements: vec![
                        GrammarElement::TokenReference { name: r#"PIPE"#.to_string() },
                        GrammarElement::RuleReference { name: r#"sequence"#.to_string() },
                        GrammarElement::Repetition { element: Box::new(GrammarElement::Sequence { elements: vec![
                                GrammarElement::TokenReference { name: r#"PIPE"#.to_string() },
                                GrammarElement::RuleReference { name: r#"sequence"#.to_string() },
                            ] }) },
                    ] }) },
                GrammarElement::TokenReference { name: r#"RPAREN"#.to_string() },
            ] },
            line_number: 5,
        },
        GrammarRule {
            name: r#"literal"#.to_string(),
            body: GrammarElement::Alternation { choices: vec![
                GrammarElement::TokenReference { name: r#"RAW_TEXT"#.to_string() },
                GrammarElement::TokenReference { name: r#"COOKED_TEXT"#.to_string() },
            ] },
            line_number: 6,
        },
        GrammarRule {
            name: r#"ascii_set"#.to_string(),
            body: GrammarElement::Sequence { elements: vec![
                GrammarElement::TokenReference { name: r#"LBRACKET"#.to_string() },
                GrammarElement::RuleReference { name: r#"set_item"#.to_string() },
                GrammarElement::Repetition { element: Box::new(GrammarElement::RuleReference { name: r#"set_item"#.to_string() }) },
                GrammarElement::TokenReference { name: r#"RBRACKET"#.to_string() },
            ] },
            line_number: 7,
        },
        GrammarRule {
            name: r#"set_item"#.to_string(),
            body: GrammarElement::Sequence { elements: vec![
                GrammarElement::RuleReference { name: r#"literal"#.to_string() },
                GrammarElement::Optional { element: Box::new(GrammarElement::Sequence { elements: vec![
                        GrammarElement::TokenReference { name: r#"MINUS"#.to_string() },
                        GrammarElement::RuleReference { name: r#"literal"#.to_string() },
                    ] }) },
            ] },
            line_number: 8,
        },
    ],
        version: 0,
    }
}
