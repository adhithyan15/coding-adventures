// AUTO-GENERATED FILE — DO NOT EDIT
// Source: rosie-choice.grammar
// Regenerate with: grammar-tools compile-grammar rosie-choice.grammar
//
// This file embeds a ParserGrammar as native Rust data structures.
// Call `parser_grammar()` instead of reading and parsing the .grammar file.

use grammar_tools::parser_grammar::{GrammarElement, GrammarRule, ParserGrammar};

pub fn parser_grammar() -> ParserGrammar {
    ParserGrammar {
        rules: vec![
        GrammarRule {
            name: r#"source"#.to_string(),
            body: GrammarElement::RuleReference { name: r#"item"#.to_string() },
            line_number: 2,
        },
        GrammarRule {
            name: r#"item"#.to_string(),
            body: GrammarElement::Alternation { choices: vec![
                GrammarElement::RuleReference { name: r#"literal"#.to_string() },
                GrammarElement::RuleReference { name: r#"ascii_class"#.to_string() },
                GrammarElement::RuleReference { name: r#"raw_group"#.to_string() },
            ] },
            line_number: 3,
        },
        GrammarRule {
            name: r#"literal"#.to_string(),
            body: GrammarElement::TokenReference { name: r#"TEXT"#.to_string() },
            line_number: 4,
        },
        GrammarRule {
            name: r#"ascii_class"#.to_string(),
            body: GrammarElement::TokenReference { name: r#"CLASS"#.to_string() },
            line_number: 5,
        },
        GrammarRule {
            name: r#"raw_group"#.to_string(),
            body: GrammarElement::Sequence { elements: vec![
                GrammarElement::TokenReference { name: r#"LBRACE"#.to_string() },
                GrammarElement::RuleReference { name: r#"item"#.to_string() },
                GrammarElement::RuleReference { name: r#"raw_tail"#.to_string() },
                GrammarElement::TokenReference { name: r#"RBRACE"#.to_string() },
            ] },
            line_number: 6,
        },
        GrammarRule {
            name: r#"raw_tail"#.to_string(),
            body: GrammarElement::Alternation { choices: vec![
                GrammarElement::Sequence { elements: vec![
                    GrammarElement::TokenReference { name: r#"SLASH"#.to_string() },
                    GrammarElement::RuleReference { name: r#"item"#.to_string() },
                    GrammarElement::Repetition { element: Box::new(GrammarElement::Sequence { elements: vec![
                            GrammarElement::TokenReference { name: r#"SLASH"#.to_string() },
                            GrammarElement::RuleReference { name: r#"item"#.to_string() },
                        ] }) },
                ] },
                GrammarElement::Repetition { element: Box::new(GrammarElement::RuleReference { name: r#"item"#.to_string() }) },
            ] },
            line_number: 7,
        },
    ],
        version: 0,
    }
}
