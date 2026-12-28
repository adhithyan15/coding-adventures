// AUTO-GENERATED FILE — DO NOT EDIT
// Source: safex.tokens
// Regenerate with: grammar-tools compile-tokens safex.tokens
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
                pattern: r#""([^"\\\r\n]|\\[^\r\n])*""#.to_string(),
                is_regex: true,
                line_number: 22,
                alias: None,
                guard: Default::default(),
            },
            TokenDefinition {
                name: r#"NUMBER"#.to_string(),
                pattern: r#"[0-9]+"#.to_string(),
                is_regex: true,
                line_number: 23,
                alias: None,
                guard: Default::default(),
            },
            TokenDefinition {
                name: r#"UNICODE"#.to_string(),
                pattern: r#"Unicode"#.to_string(),
                is_regex: false,
                line_number: 25,
                alias: None,
                guard: Default::default(),
            },
            TokenDefinition {
                name: r#"NAME"#.to_string(),
                pattern: r#"[a-z][a-z0-9_]*"#.to_string(),
                is_regex: true,
                line_number: 26,
                alias: None,
                guard: Default::default(),
            },
            TokenDefinition {
                name: r#"COLON"#.to_string(),
                pattern: r#":"#.to_string(),
                is_regex: false,
                line_number: 27,
                alias: None,
                guard: Default::default(),
            },
            TokenDefinition {
                name: r#"COMMA"#.to_string(),
                pattern: r#","#.to_string(),
                is_regex: false,
                line_number: 28,
                alias: None,
                guard: Default::default(),
            },
            TokenDefinition {
                name: r#"DOT"#.to_string(),
                pattern: r#"."#.to_string(),
                is_regex: false,
                line_number: 29,
                alias: None,
                guard: Default::default(),
            },
            TokenDefinition {
                name: r#"LPAREN"#.to_string(),
                pattern: r#"("#.to_string(),
                is_regex: false,
                line_number: 30,
                alias: None,
                guard: Default::default(),
            },
            TokenDefinition {
                name: r#"RPAREN"#.to_string(),
                pattern: r#")"#.to_string(),
                is_regex: false,
                line_number: 31,
                alias: None,
                guard: Default::default(),
            },
        ],
        keywords: vec![r#"a"#.to_string(), r#"after"#.to_string(), r#"all"#.to_string(), r#"and"#.to_string(), r#"any"#.to_string(), r#"anywhere"#.to_string(), r#"are"#.to_string(), r#"as"#.to_string(), r#"ascii"#.to_string(), r#"at"#.to_string(), r#"before"#.to_string(), r#"between"#.to_string(), r#"break"#.to_string(), r#"breaks"#.to_string(), r#"by"#.to_string(), r#"capture"#.to_string(), r#"case"#.to_string(), r#"character"#.to_string(), r#"characters"#.to_string(), r#"containing"#.to_string(), r#"count"#.to_string(), r#"deep"#.to_string(), r#"digit"#.to_string(), r#"digits"#.to_string(), r#"each"#.to_string(), r#"either"#.to_string(), r#"end"#.to_string(), r#"exactly"#.to_string(), r#"except"#.to_string(), r#"from"#.to_string(), r#"hex"#.to_string(), r#"ignoring"#.to_string(), r#"in"#.to_string(), r#"including"#.to_string(), r#"least"#.to_string(), r#"letter"#.to_string(), r#"letters"#.to_string(), r#"line"#.to_string(), r#"long"#.to_string(), r#"lowercase"#.to_string(), r#"many"#.to_string(), r#"most"#.to_string(), r#"nested"#.to_string(), r#"not"#.to_string(), r#"number"#.to_string(), r#"of"#.to_string(), r#"one"#.to_string(), r#"optional"#.to_string(), r#"optionally"#.to_string(), r#"or"#.to_string(), r#"parameter"#.to_string(), r#"pattern"#.to_string(), r#"private"#.to_string(), r#"repeated"#.to_string(), r#"rest"#.to_string(), r#"run"#.to_string(), r#"safex"#.to_string(), r#"same"#.to_string(), r#"separated"#.to_string(), r#"snippet"#.to_string(), r#"space"#.to_string(), r#"spaces"#.to_string(), r#"start"#.to_string(), r#"starting"#.to_string(), r#"tab"#.to_string(), r#"text"#.to_string(), r#"the"#.to_string(), r#"to"#.to_string(), r#"trimmed"#.to_string(), r#"unicode"#.to_string(), r#"up"#.to_string(), r#"uppercase"#.to_string(), r#"use"#.to_string(), r#"where"#.to_string(), r#"whitespace"#.to_string(), r#"whole"#.to_string(), r#"with"#.to_string(), r#"word"#.to_string(), r#"wrapped"#.to_string()],
        mode: Some(r#"indentation"#.to_string()),
        skip_definitions: vec![
            TokenDefinition {
                name: r#"COMMENT"#.to_string(),
                pattern: r#"#[^\n]*"#.to_string(),
                is_regex: true,
                line_number: 19,
                alias: None,
                guard: Default::default(),
            },
            TokenDefinition {
                name: r#"WHITESPACE"#.to_string(),
                pattern: r#"[ \t]+"#.to_string(),
                is_regex: true,
                line_number: 20,
                alias: None,
                guard: Default::default(),
            },
        ],
        reserved_keywords: vec![],
        escapes: Some(r#"none"#.to_string()),
        error_definitions: vec![],
        groups: HashMap::new(),
        case_sensitive: true,
        version: 1,
        case_insensitive: false,
        context_keywords: vec![],
        soft_keywords: vec![],
        layout_keywords: vec![],
        start_mode: None,
        transitions: vec![],
    }
}
