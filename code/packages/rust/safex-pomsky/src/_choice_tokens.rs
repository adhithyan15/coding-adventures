// AUTO-GENERATED FILE — DO NOT EDIT
// Source: pomsky-choice.tokens
// Regenerate with: grammar-tools compile-tokens pomsky-choice.tokens
//
// This file embeds a TokenGrammar as native Rust data structures.
// Call `token_grammar()` instead of reading and parsing the .tokens file.

#[allow(unused_imports)]
use grammar_tools::token_grammar::{ModeTransition, PatternGroup, TokenDefinition, TokenGrammar, TransitionAction};
#[allow(unused_imports)]
use std::collections::HashMap;

pub fn token_grammar() -> TokenGrammar {
    TokenGrammar {
        definitions: vec![
            TokenDefinition {
                name: r#"RAW_TEXT"#.to_string(),
                pattern: r#"'[^']*'"#.to_string(),
                is_regex: true,
                line_number: 11,
                alias: None,
                guard: Default::default(),
            },
            TokenDefinition {
                name: r#"COOKED_TEXT"#.to_string(),
                pattern: r#""([^"\\]|\\[\s\S])*""#.to_string(),
                is_regex: true,
                line_number: 12,
                alias: None,
                guard: Default::default(),
            },
            TokenDefinition {
                name: r#"UNTERMINATED"#.to_string(),
                pattern: r#"["'][\s\S]*"#.to_string(),
                is_regex: true,
                line_number: 15,
                alias: None,
                guard: Default::default(),
            },
            TokenDefinition {
                name: r#"LBRACKET"#.to_string(),
                pattern: r#"["#.to_string(),
                is_regex: false,
                line_number: 16,
                alias: None,
                guard: Default::default(),
            },
            TokenDefinition {
                name: r#"RBRACKET"#.to_string(),
                pattern: r#"]"#.to_string(),
                is_regex: false,
                line_number: 17,
                alias: None,
                guard: Default::default(),
            },
            TokenDefinition {
                name: r#"MINUS"#.to_string(),
                pattern: r#"-"#.to_string(),
                is_regex: false,
                line_number: 18,
                alias: None,
                guard: Default::default(),
            },
            TokenDefinition {
                name: r#"LPAREN"#.to_string(),
                pattern: r#"("#.to_string(),
                is_regex: false,
                line_number: 19,
                alias: None,
                guard: Default::default(),
            },
            TokenDefinition {
                name: r#"RPAREN"#.to_string(),
                pattern: r#")"#.to_string(),
                is_regex: false,
                line_number: 20,
                alias: None,
                guard: Default::default(),
            },
            TokenDefinition {
                name: r#"PIPE"#.to_string(),
                pattern: r#"|"#.to_string(),
                is_regex: false,
                line_number: 21,
                alias: None,
                guard: Default::default(),
            },
            TokenDefinition {
                name: r#"OTHER"#.to_string(),
                pattern: r#"[\s\S]"#.to_string(),
                is_regex: true,
                line_number: 23,
                alias: None,
                guard: Default::default(),
            },
        ],
        keywords: vec![],
        mode: None,
        skip_definitions: vec![
            TokenDefinition {
                name: r#"COMMENT"#.to_string(),
                pattern: r#"#[^\n]*"#.to_string(),
                is_regex: true,
                line_number: 8,
                alias: None,
                guard: Default::default(),
            },
            TokenDefinition {
                name: r#"SPACE"#.to_string(),
                pattern: r#"[\t-\r \u{0085}\u{00A0}\u{1680}\u{2000}-\u{200A}\u{2028}\u{2029}\u{202F}\u{205F}\u{3000}]+"#.to_string(),
                is_regex: true,
                line_number: 9,
                alias: None,
                guard: Default::default(),
            },
        ],
        reserved_keywords: vec![],
        escapes: Some(r#"none"#.to_string()),
        error_definitions: vec![],
        groups: HashMap::new(),
        case_sensitive: true,
        version: 0,
        case_insensitive: false,
        context_keywords: vec![],
        soft_keywords: vec![],
        layout_keywords: vec![],
        start_mode: None,
        transitions: vec![],
    }
}
