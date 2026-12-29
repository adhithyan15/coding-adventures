// AUTO-GENERATED FILE — DO NOT EDIT
// Source: rosie-choice.tokens
// Regenerate with: grammar-tools compile-tokens rosie-choice.tokens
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
                name: r#"TEXT"#.to_string(),
                pattern: r#""([^"\\]|\\[\s\S])*""#.to_string(),
                is_regex: true,
                line_number: 8,
                alias: None,
                guard: Default::default(),
            },
            TokenDefinition {
                name: r#"UNTERMINATED"#.to_string(),
                pattern: r#""[\s\S]*"#.to_string(),
                is_regex: true,
                line_number: 12,
                alias: None,
                guard: Default::default(),
            },
            TokenDefinition {
                name: r#"CLASS"#.to_string(),
                pattern: r#"\[[^\]\r\n]*\]"#.to_string(),
                is_regex: true,
                line_number: 14,
                alias: None,
                guard: Default::default(),
            },
            TokenDefinition {
                name: r#"UNTERMINATED_CLASS"#.to_string(),
                pattern: r#"\[[^\]\r\n]*"#.to_string(),
                is_regex: true,
                line_number: 15,
                alias: None,
                guard: Default::default(),
            },
            TokenDefinition {
                name: r#"LBRACE"#.to_string(),
                pattern: r#"{"#.to_string(),
                is_regex: false,
                line_number: 16,
                alias: None,
                guard: Default::default(),
            },
            TokenDefinition {
                name: r#"RBRACE"#.to_string(),
                pattern: r#"}"#.to_string(),
                is_regex: false,
                line_number: 17,
                alias: None,
                guard: Default::default(),
            },
            TokenDefinition {
                name: r#"SLASH"#.to_string(),
                pattern: r#"/"#.to_string(),
                is_regex: false,
                line_number: 18,
                alias: None,
                guard: Default::default(),
            },
            TokenDefinition {
                name: r#"OTHER"#.to_string(),
                pattern: r#"[\s\S]"#.to_string(),
                is_regex: true,
                line_number: 20,
                alias: None,
                guard: Default::default(),
            },
        ],
        keywords: vec![],
        mode: None,
        skip_definitions: vec![
            TokenDefinition {
                name: r#"SPACE"#.to_string(),
                pattern: r#"[ \t\r\n]+"#.to_string(),
                is_regex: true,
                line_number: 6,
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
