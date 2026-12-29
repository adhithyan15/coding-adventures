// AUTO-GENERATED FILE — DO NOT EDIT
// Source: pomsky-exact.tokens
// Regenerate with: grammar-tools compile-tokens pomsky-exact.tokens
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
                line_number: 5,
                alias: None,
                guard: Default::default(),
            },
            TokenDefinition {
                name: r#"COOKED_TEXT"#.to_string(),
                pattern: r#""([^"\\]|\\[\s\S])*""#.to_string(),
                is_regex: true,
                line_number: 6,
                alias: None,
                guard: Default::default(),
            },
            TokenDefinition {
                name: r#"UNTERMINATED"#.to_string(),
                pattern: r#"["'][\s\S]*"#.to_string(),
                is_regex: true,
                line_number: 9,
                alias: None,
                guard: Default::default(),
            },
            TokenDefinition {
                name: r#"LBRACE"#.to_string(),
                pattern: r#"{"#.to_string(),
                is_regex: false,
                line_number: 10,
                alias: None,
                guard: Default::default(),
            },
            TokenDefinition {
                name: r#"RBRACE"#.to_string(),
                pattern: r#"}"#.to_string(),
                is_regex: false,
                line_number: 11,
                alias: None,
                guard: Default::default(),
            },
            TokenDefinition {
                name: r#"COUNT"#.to_string(),
                pattern: r#"[0-9]+"#.to_string(),
                is_regex: true,
                line_number: 12,
                alias: None,
                guard: Default::default(),
            },
            TokenDefinition {
                name: r#"OTHER"#.to_string(),
                pattern: r#"[\s\S]"#.to_string(),
                is_regex: true,
                line_number: 13,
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
                line_number: 4,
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
