// AUTO-GENERATED FILE — DO NOT EDIT
// Source: safex.grammar
// Regenerate with: grammar-tools compile-grammar safex.grammar
//
// This file embeds a ParserGrammar as native Rust data structures.
// Call `parser_grammar()` instead of reading and parsing the .grammar file.

use grammar_tools::parser_grammar::{GrammarElement, GrammarRule, ParserGrammar};

pub fn parser_grammar() -> ParserGrammar {
    ParserGrammar {
        rules: vec![
        GrammarRule {
            name: r#"file"#.to_string(),
            body: GrammarElement::Sequence { elements: vec![
                GrammarElement::Repetition { element: Box::new(GrammarElement::TokenReference { name: r#"NEWLINE"#.to_string() }) },
                GrammarElement::Optional { element: Box::new(GrammarElement::Sequence { elements: vec![
                        GrammarElement::RuleReference { name: r#"version_line"#.to_string() },
                        GrammarElement::Repetition { element: Box::new(GrammarElement::TokenReference { name: r#"NEWLINE"#.to_string() }) },
                    ] }) },
                GrammarElement::Repetition { element: Box::new(GrammarElement::Sequence { elements: vec![
                        GrammarElement::RuleReference { name: r#"declaration"#.to_string() },
                        GrammarElement::Repetition { element: Box::new(GrammarElement::TokenReference { name: r#"NEWLINE"#.to_string() }) },
                    ] }) },
            ] },
            line_number: 12,
        },
        GrammarRule {
            name: r#"version_line"#.to_string(),
            body: GrammarElement::Sequence { elements: vec![
                GrammarElement::Literal { value: r#"safex"#.to_string() },
                GrammarElement::TokenReference { name: r#"NUMBER"#.to_string() },
                GrammarElement::TokenReference { name: r#"NEWLINE"#.to_string() },
            ] },
            line_number: 13,
        },
        GrammarRule {
            name: r#"declaration"#.to_string(),
            body: GrammarElement::Alternation { choices: vec![
                GrammarElement::RuleReference { name: r#"import"#.to_string() },
                GrammarElement::RuleReference { name: r#"parameter_decl"#.to_string() },
                GrammarElement::RuleReference { name: r#"snippet_decl"#.to_string() },
                GrammarElement::RuleReference { name: r#"pattern_decl"#.to_string() },
            ] },
            line_number: 14,
        },
        GrammarRule {
            name: r#"import"#.to_string(),
            body: GrammarElement::Sequence { elements: vec![
                GrammarElement::Literal { value: r#"use"#.to_string() },
                GrammarElement::Group { element: Box::new(GrammarElement::Alternation { choices: vec![
                        GrammarElement::Sequence { elements: vec![
                            GrammarElement::RuleReference { name: r#"import_names"#.to_string() },
                            GrammarElement::Literal { value: r#"from"#.to_string() },
                            GrammarElement::TokenReference { name: r#"TEXT"#.to_string() },
                        ] },
                        GrammarElement::Sequence { elements: vec![
                            GrammarElement::TokenReference { name: r#"TEXT"#.to_string() },
                            GrammarElement::Literal { value: r#"as"#.to_string() },
                            GrammarElement::RuleReference { name: r#"name"#.to_string() },
                        ] },
                    ] }) },
                GrammarElement::TokenReference { name: r#"NEWLINE"#.to_string() },
            ] },
            line_number: 15,
        },
        GrammarRule {
            name: r#"import_names"#.to_string(),
            body: GrammarElement::Sequence { elements: vec![
                GrammarElement::RuleReference { name: r#"import_name"#.to_string() },
                GrammarElement::Repetition { element: Box::new(GrammarElement::Sequence { elements: vec![
                        GrammarElement::TokenReference { name: r#"COMMA"#.to_string() },
                        GrammarElement::RuleReference { name: r#"import_name"#.to_string() },
                    ] }) },
            ] },
            line_number: 16,
        },
        GrammarRule {
            name: r#"import_name"#.to_string(),
            body: GrammarElement::Sequence { elements: vec![
                GrammarElement::RuleReference { name: r#"name"#.to_string() },
                GrammarElement::Optional { element: Box::new(GrammarElement::Sequence { elements: vec![
                        GrammarElement::Literal { value: r#"as"#.to_string() },
                        GrammarElement::RuleReference { name: r#"name"#.to_string() },
                    ] }) },
            ] },
            line_number: 17,
        },
        GrammarRule {
            name: r#"snippet_decl"#.to_string(),
            body: GrammarElement::Sequence { elements: vec![
                GrammarElement::Optional { element: Box::new(GrammarElement::Literal { value: r#"private"#.to_string() }) },
                GrammarElement::Literal { value: r#"snippet"#.to_string() },
                GrammarElement::RuleReference { name: r#"name"#.to_string() },
                GrammarElement::Optional { element: Box::new(GrammarElement::RuleReference { name: r#"formals"#.to_string() }) },
                GrammarElement::TokenReference { name: r#"COLON"#.to_string() },
                GrammarElement::TokenReference { name: r#"NEWLINE"#.to_string() },
                GrammarElement::TokenReference { name: r#"INDENT"#.to_string() },
                GrammarElement::RuleReference { name: r#"steps"#.to_string() },
                GrammarElement::TokenReference { name: r#"DEDENT"#.to_string() },
            ] },
            line_number: 18,
        },
        GrammarRule {
            name: r#"formals"#.to_string(),
            body: GrammarElement::Sequence { elements: vec![
                GrammarElement::TokenReference { name: r#"LPAREN"#.to_string() },
                GrammarElement::RuleReference { name: r#"name"#.to_string() },
                GrammarElement::Repetition { element: Box::new(GrammarElement::Sequence { elements: vec![
                        GrammarElement::TokenReference { name: r#"COMMA"#.to_string() },
                        GrammarElement::RuleReference { name: r#"name"#.to_string() },
                    ] }) },
                GrammarElement::TokenReference { name: r#"RPAREN"#.to_string() },
            ] },
            line_number: 19,
        },
        GrammarRule {
            name: r#"parameter_decl"#.to_string(),
            body: GrammarElement::Sequence { elements: vec![
                GrammarElement::Literal { value: r#"parameter"#.to_string() },
                GrammarElement::RuleReference { name: r#"name"#.to_string() },
                GrammarElement::TokenReference { name: r#"NEWLINE"#.to_string() },
            ] },
            line_number: 20,
        },
        GrammarRule {
            name: r#"pattern_decl"#.to_string(),
            body: GrammarElement::Sequence { elements: vec![
                GrammarElement::Literal { value: r#"pattern"#.to_string() },
                GrammarElement::RuleReference { name: r#"name"#.to_string() },
                GrammarElement::TokenReference { name: r#"COLON"#.to_string() },
                GrammarElement::TokenReference { name: r#"NEWLINE"#.to_string() },
                GrammarElement::TokenReference { name: r#"INDENT"#.to_string() },
                GrammarElement::RuleReference { name: r#"pattern_body"#.to_string() },
                GrammarElement::TokenReference { name: r#"DEDENT"#.to_string() },
            ] },
            line_number: 21,
        },
        GrammarRule {
            name: r#"name"#.to_string(),
            body: GrammarElement::TokenReference { name: r#"NAME"#.to_string() },
            line_number: 22,
        },
        GrammarRule {
            name: r#"pattern_body"#.to_string(),
            body: GrammarElement::Sequence { elements: vec![
                GrammarElement::Optional { element: Box::new(GrammarElement::Sequence { elements: vec![
                        GrammarElement::RuleReference { name: r#"scope"#.to_string() },
                        GrammarElement::TokenReference { name: r#"NEWLINE"#.to_string() },
                    ] }) },
                GrammarElement::RuleReference { name: r#"steps"#.to_string() },
            ] },
            line_number: 26,
        },
        GrammarRule {
            name: r#"scope"#.to_string(),
            body: GrammarElement::Alternation { choices: vec![
                GrammarElement::Sequence { elements: vec![
                    GrammarElement::Literal { value: r#"whole"#.to_string() },
                    GrammarElement::Literal { value: r#"text"#.to_string() },
                ] },
                GrammarElement::Sequence { elements: vec![
                    GrammarElement::Literal { value: r#"anywhere"#.to_string() },
                    GrammarElement::Literal { value: r#"in"#.to_string() },
                    GrammarElement::Literal { value: r#"the"#.to_string() },
                    GrammarElement::Literal { value: r#"text"#.to_string() },
                ] },
                GrammarElement::Sequence { elements: vec![
                    GrammarElement::Literal { value: r#"at"#.to_string() },
                    GrammarElement::Literal { value: r#"the"#.to_string() },
                    GrammarElement::Literal { value: r#"start"#.to_string() },
                    GrammarElement::Literal { value: r#"of"#.to_string() },
                    GrammarElement::Literal { value: r#"the"#.to_string() },
                    GrammarElement::Literal { value: r#"text"#.to_string() },
                ] },
                GrammarElement::Sequence { elements: vec![
                    GrammarElement::Literal { value: r#"each"#.to_string() },
                    GrammarElement::Literal { value: r#"line"#.to_string() },
                    GrammarElement::Optional { element: Box::new(GrammarElement::Sequence { elements: vec![
                            GrammarElement::TokenReference { name: r#"LPAREN"#.to_string() },
                            GrammarElement::Literal { value: r#"Unicode"#.to_string() },
                            GrammarElement::Literal { value: r#"line"#.to_string() },
                            GrammarElement::Literal { value: r#"breaks"#.to_string() },
                            GrammarElement::TokenReference { name: r#"RPAREN"#.to_string() },
                        ] }) },
                ] },
            ] },
            line_number: 27,
        },
        GrammarRule {
            name: r#"steps"#.to_string(),
            body: GrammarElement::Sequence { elements: vec![
                GrammarElement::RuleReference { name: r#"step_item"#.to_string() },
                GrammarElement::Repetition { element: Box::new(GrammarElement::RuleReference { name: r#"step_item"#.to_string() }) },
            ] },
            line_number: 30,
        },
        GrammarRule {
            name: r#"step_item"#.to_string(),
            body: GrammarElement::Alternation { choices: vec![
                GrammarElement::RuleReference { name: r#"either_block"#.to_string() },
                GrammarElement::RuleReference { name: r#"all_block"#.to_string() },
                GrammarElement::Sequence { elements: vec![
                    GrammarElement::RuleReference { name: r#"step"#.to_string() },
                    GrammarElement::Group { element: Box::new(GrammarElement::Alternation { choices: vec![
                            GrammarElement::TokenReference { name: r#"COMMA"#.to_string() },
                            GrammarElement::TokenReference { name: r#"NEWLINE"#.to_string() },
                        ] }) },
                ] },
            ] },
            line_number: 31,
        },
        GrammarRule {
            name: r#"either_block"#.to_string(),
            body: GrammarElement::Sequence { elements: vec![
                GrammarElement::Literal { value: r#"either"#.to_string() },
                GrammarElement::TokenReference { name: r#"COLON"#.to_string() },
                GrammarElement::TokenReference { name: r#"NEWLINE"#.to_string() },
                GrammarElement::TokenReference { name: r#"INDENT"#.to_string() },
                GrammarElement::RuleReference { name: r#"steps"#.to_string() },
                GrammarElement::TokenReference { name: r#"DEDENT"#.to_string() },
                GrammarElement::RuleReference { name: r#"or_block"#.to_string() },
                GrammarElement::Repetition { element: Box::new(GrammarElement::RuleReference { name: r#"or_block"#.to_string() }) },
            ] },
            line_number: 32,
        },
        GrammarRule {
            name: r#"or_block"#.to_string(),
            body: GrammarElement::Sequence { elements: vec![
                GrammarElement::Literal { value: r#"or"#.to_string() },
                GrammarElement::TokenReference { name: r#"COLON"#.to_string() },
                GrammarElement::TokenReference { name: r#"NEWLINE"#.to_string() },
                GrammarElement::TokenReference { name: r#"INDENT"#.to_string() },
                GrammarElement::RuleReference { name: r#"steps"#.to_string() },
                GrammarElement::TokenReference { name: r#"DEDENT"#.to_string() },
            ] },
            line_number: 33,
        },
        GrammarRule {
            name: r#"all_block"#.to_string(),
            body: GrammarElement::Sequence { elements: vec![
                GrammarElement::Literal { value: r#"all"#.to_string() },
                GrammarElement::Literal { value: r#"of"#.to_string() },
                GrammarElement::TokenReference { name: r#"COLON"#.to_string() },
                GrammarElement::TokenReference { name: r#"NEWLINE"#.to_string() },
                GrammarElement::TokenReference { name: r#"INDENT"#.to_string() },
                GrammarElement::RuleReference { name: r#"steps"#.to_string() },
                GrammarElement::TokenReference { name: r#"DEDENT"#.to_string() },
            ] },
            line_number: 34,
        },
        GrammarRule {
            name: r#"step"#.to_string(),
            body: GrammarElement::Alternation { choices: vec![
                GrammarElement::RuleReference { name: r#"inline_either"#.to_string() },
                GrammarElement::RuleReference { name: r#"suffixed"#.to_string() },
            ] },
            line_number: 36,
        },
        GrammarRule {
            name: r#"inline_either"#.to_string(),
            body: GrammarElement::Sequence { elements: vec![
                GrammarElement::Literal { value: r#"either"#.to_string() },
                GrammarElement::RuleReference { name: r#"branch"#.to_string() },
                GrammarElement::Literal { value: r#"or"#.to_string() },
                GrammarElement::RuleReference { name: r#"branch"#.to_string() },
                GrammarElement::Repetition { element: Box::new(GrammarElement::Sequence { elements: vec![
                        GrammarElement::Literal { value: r#"or"#.to_string() },
                        GrammarElement::RuleReference { name: r#"branch"#.to_string() },
                    ] }) },
            ] },
            line_number: 39,
        },
        GrammarRule {
            name: r#"branch"#.to_string(),
            body: GrammarElement::Sequence { elements: vec![
                GrammarElement::Repetition { element: Box::new(GrammarElement::RuleReference { name: r#"branch_prefix"#.to_string() }) },
                GrammarElement::RuleReference { name: r#"branch_atom"#.to_string() },
            ] },
            line_number: 40,
        },
        GrammarRule {
            name: r#"branch_prefix"#.to_string(),
            body: GrammarElement::Alternation { choices: vec![
                GrammarElement::Literal { value: r#"optional"#.to_string() },
                GrammarElement::Sequence { elements: vec![
                    GrammarElement::RuleReference { name: r#"count"#.to_string() },
                    GrammarElement::Literal { value: r#"of"#.to_string() },
                ] },
            ] },
            line_number: 41,
        },
        GrammarRule {
            name: r#"branch_atom"#.to_string(),
            body: GrammarElement::Alternation { choices: vec![
                GrammarElement::RuleReference { name: r#"group"#.to_string() },
                GrammarElement::RuleReference { name: r#"param_text"#.to_string() },
                GrammarElement::RuleReference { name: r#"position"#.to_string() },
                GrammarElement::RuleReference { name: r#"line_break"#.to_string() },
                GrammarElement::RuleReference { name: r#"rest"#.to_string() },
                GrammarElement::RuleReference { name: r#"plural"#.to_string() },
                GrammarElement::RuleReference { name: r#"set_atom"#.to_string() },
                GrammarElement::RuleReference { name: r#"use_step"#.to_string() },
            ] },
            line_number: 42,
        },
        GrammarRule {
            name: r#"suffixed"#.to_string(),
            body: GrammarElement::Sequence { elements: vec![
                GrammarElement::RuleReference { name: r#"core"#.to_string() },
                GrammarElement::Optional { element: Box::new(GrammarElement::RuleReference { name: r#"whole_word"#.to_string() }) },
                GrammarElement::Optional { element: Box::new(GrammarElement::RuleReference { name: r#"except_suffix"#.to_string() }) },
                GrammarElement::Optional { element: Box::new(GrammarElement::RuleReference { name: r#"separated_suffix"#.to_string() }) },
            ] },
            line_number: 44,
        },
        GrammarRule {
            name: r#"whole_word"#.to_string(),
            body: GrammarElement::Sequence { elements: vec![
                GrammarElement::Literal { value: r#"as"#.to_string() },
                GrammarElement::Literal { value: r#"a"#.to_string() },
                GrammarElement::Literal { value: r#"whole"#.to_string() },
                GrammarElement::Literal { value: r#"word"#.to_string() },
                GrammarElement::Optional { element: Box::new(GrammarElement::Sequence { elements: vec![
                        GrammarElement::TokenReference { name: r#"COMMA"#.to_string() },
                        GrammarElement::Literal { value: r#"where"#.to_string() },
                        GrammarElement::Literal { value: r#"word"#.to_string() },
                        GrammarElement::Literal { value: r#"characters"#.to_string() },
                        GrammarElement::Literal { value: r#"are"#.to_string() },
                        GrammarElement::RuleReference { name: r#"set"#.to_string() },
                    ] }) },
            ] },
            line_number: 45,
        },
        GrammarRule {
            name: r#"except_suffix"#.to_string(),
            body: GrammarElement::Sequence { elements: vec![
                GrammarElement::TokenReference { name: r#"COMMA"#.to_string() },
                GrammarElement::Literal { value: r#"except"#.to_string() },
                GrammarElement::RuleReference { name: r#"core"#.to_string() },
            ] },
            line_number: 46,
        },
        GrammarRule {
            name: r#"separated_suffix"#.to_string(),
            body: GrammarElement::Sequence { elements: vec![
                GrammarElement::TokenReference { name: r#"COMMA"#.to_string() },
                GrammarElement::Literal { value: r#"repeated"#.to_string() },
                GrammarElement::TokenReference { name: r#"COMMA"#.to_string() },
                GrammarElement::Literal { value: r#"separated"#.to_string() },
                GrammarElement::Literal { value: r#"by"#.to_string() },
                GrammarElement::RuleReference { name: r#"core"#.to_string() },
            ] },
            line_number: 47,
        },
        GrammarRule {
            name: r#"core"#.to_string(),
            body: GrammarElement::Alternation { choices: vec![
                GrammarElement::RuleReference { name: r#"capture"#.to_string() },
                GrammarElement::RuleReference { name: r#"context"#.to_string() },
                GrammarElement::RuleReference { name: r#"run_same"#.to_string() },
                GrammarElement::RuleReference { name: r#"wrapped"#.to_string() },
                GrammarElement::RuleReference { name: r#"optional"#.to_string() },
                GrammarElement::RuleReference { name: r#"same_count"#.to_string() },
                GrammarElement::RuleReference { name: r#"at_least_as_many"#.to_string() },
                GrammarElement::RuleReference { name: r#"same_text"#.to_string() },
                GrammarElement::RuleReference { name: r#"same_name"#.to_string() },
                GrammarElement::RuleReference { name: r#"repeat"#.to_string() },
                GrammarElement::RuleReference { name: r#"nested"#.to_string() },
                GrammarElement::RuleReference { name: r#"text_up_to"#.to_string() },
                GrammarElement::RuleReference { name: r#"group"#.to_string() },
                GrammarElement::RuleReference { name: r#"param_text"#.to_string() },
                GrammarElement::RuleReference { name: r#"position"#.to_string() },
                GrammarElement::RuleReference { name: r#"line_break"#.to_string() },
                GrammarElement::RuleReference { name: r#"rest"#.to_string() },
                GrammarElement::RuleReference { name: r#"plural"#.to_string() },
                GrammarElement::RuleReference { name: r#"set"#.to_string() },
                GrammarElement::RuleReference { name: r#"use_step"#.to_string() },
            ] },
            line_number: 49,
        },
        GrammarRule {
            name: r#"capture"#.to_string(),
            body: GrammarElement::Sequence { elements: vec![
                GrammarElement::Literal { value: r#"capture"#.to_string() },
                GrammarElement::RuleReference { name: r#"name"#.to_string() },
                GrammarElement::TokenReference { name: r#"COLON"#.to_string() },
                GrammarElement::RuleReference { name: r#"capture_body"#.to_string() },
                GrammarElement::Optional { element: Box::new(GrammarElement::Sequence { elements: vec![
                        GrammarElement::TokenReference { name: r#"COMMA"#.to_string() },
                        GrammarElement::Literal { value: r#"trimmed"#.to_string() },
                    ] }) },
            ] },
            line_number: 51,
        },
        GrammarRule {
            name: r#"capture_body"#.to_string(),
            body: GrammarElement::Alternation { choices: vec![
                GrammarElement::RuleReference { name: r#"count_capture"#.to_string() },
                GrammarElement::RuleReference { name: r#"inline_either"#.to_string() },
                GrammarElement::RuleReference { name: r#"suffixed"#.to_string() },
            ] },
            line_number: 52,
        },
        GrammarRule {
            name: r#"count_capture"#.to_string(),
            body: GrammarElement::Sequence { elements: vec![
                GrammarElement::Literal { value: r#"count"#.to_string() },
                GrammarElement::Literal { value: r#"of"#.to_string() },
                GrammarElement::RuleReference { name: r#"core"#.to_string() },
            ] },
            line_number: 53,
        },
        GrammarRule {
            name: r#"context"#.to_string(),
            body: GrammarElement::Sequence { elements: vec![
                GrammarElement::Optional { element: Box::new(GrammarElement::Literal { value: r#"not"#.to_string() }) },
                GrammarElement::Group { element: Box::new(GrammarElement::Alternation { choices: vec![
                        GrammarElement::Literal { value: r#"after"#.to_string() },
                        GrammarElement::Literal { value: r#"before"#.to_string() },
                    ] }) },
                GrammarElement::RuleReference { name: r#"core"#.to_string() },
            ] },
            line_number: 54,
        },
        GrammarRule {
            name: r#"run_same"#.to_string(),
            body: GrammarElement::Sequence { elements: vec![
                GrammarElement::Literal { value: r#"a"#.to_string() },
                GrammarElement::Literal { value: r#"run"#.to_string() },
                GrammarElement::Literal { value: r#"of"#.to_string() },
                GrammarElement::Literal { value: r#"the"#.to_string() },
                GrammarElement::Literal { value: r#"same"#.to_string() },
                GrammarElement::Literal { value: r#"character"#.to_string() },
                GrammarElement::TokenReference { name: r#"COMMA"#.to_string() },
                GrammarElement::Literal { value: r#"at"#.to_string() },
                GrammarElement::Literal { value: r#"least"#.to_string() },
                GrammarElement::TokenReference { name: r#"NUMBER"#.to_string() },
                GrammarElement::Literal { value: r#"long"#.to_string() },
            ] },
            line_number: 55,
        },
        GrammarRule {
            name: r#"wrapped"#.to_string(),
            body: GrammarElement::Sequence { elements: vec![
                GrammarElement::Literal { value: r#"optionally"#.to_string() },
                GrammarElement::Literal { value: r#"wrapped"#.to_string() },
                GrammarElement::Literal { value: r#"in"#.to_string() },
                GrammarElement::TokenReference { name: r#"TEXT"#.to_string() },
                GrammarElement::Literal { value: r#"and"#.to_string() },
                GrammarElement::TokenReference { name: r#"TEXT"#.to_string() },
                GrammarElement::TokenReference { name: r#"COLON"#.to_string() },
                GrammarElement::RuleReference { name: r#"core"#.to_string() },
            ] },
            line_number: 56,
        },
        GrammarRule {
            name: r#"optional"#.to_string(),
            body: GrammarElement::Sequence { elements: vec![
                GrammarElement::Literal { value: r#"optional"#.to_string() },
                GrammarElement::RuleReference { name: r#"core"#.to_string() },
            ] },
            line_number: 57,
        },
        GrammarRule {
            name: r#"same_count"#.to_string(),
            body: GrammarElement::Sequence { elements: vec![
                GrammarElement::Literal { value: r#"the"#.to_string() },
                GrammarElement::Literal { value: r#"same"#.to_string() },
                GrammarElement::Literal { value: r#"count"#.to_string() },
                GrammarElement::Literal { value: r#"of"#.to_string() },
                GrammarElement::RuleReference { name: r#"core"#.to_string() },
                GrammarElement::Literal { value: r#"as"#.to_string() },
                GrammarElement::RuleReference { name: r#"ref"#.to_string() },
            ] },
            line_number: 58,
        },
        GrammarRule {
            name: r#"at_least_as_many"#.to_string(),
            body: GrammarElement::Sequence { elements: vec![
                GrammarElement::Literal { value: r#"at"#.to_string() },
                GrammarElement::Literal { value: r#"least"#.to_string() },
                GrammarElement::Literal { value: r#"as"#.to_string() },
                GrammarElement::Literal { value: r#"many"#.to_string() },
                GrammarElement::RuleReference { name: r#"core"#.to_string() },
                GrammarElement::Literal { value: r#"as"#.to_string() },
                GrammarElement::RuleReference { name: r#"ref"#.to_string() },
            ] },
            line_number: 59,
        },
        GrammarRule {
            name: r#"same_text"#.to_string(),
            body: GrammarElement::Sequence { elements: vec![
                GrammarElement::Literal { value: r#"the"#.to_string() },
                GrammarElement::Literal { value: r#"same"#.to_string() },
                GrammarElement::Literal { value: r#"text"#.to_string() },
                GrammarElement::Literal { value: r#"as"#.to_string() },
                GrammarElement::RuleReference { name: r#"ref"#.to_string() },
            ] },
            line_number: 60,
        },
        GrammarRule {
            name: r#"same_name"#.to_string(),
            body: GrammarElement::Sequence { elements: vec![
                GrammarElement::Literal { value: r#"the"#.to_string() },
                GrammarElement::Literal { value: r#"same"#.to_string() },
                GrammarElement::RuleReference { name: r#"ref"#.to_string() },
            ] },
            line_number: 61,
        },
        GrammarRule {
            name: r#"ref"#.to_string(),
            body: GrammarElement::Sequence { elements: vec![
                GrammarElement::RuleReference { name: r#"name"#.to_string() },
                GrammarElement::Repetition { element: Box::new(GrammarElement::Sequence { elements: vec![
                        GrammarElement::TokenReference { name: r#"DOT"#.to_string() },
                        GrammarElement::RuleReference { name: r#"name"#.to_string() },
                    ] }) },
            ] },
            line_number: 63,
        },
        GrammarRule {
            name: r#"use_step"#.to_string(),
            body: GrammarElement::Sequence { elements: vec![
                GrammarElement::RuleReference { name: r#"ref"#.to_string() },
                GrammarElement::Optional { element: Box::new(GrammarElement::Sequence { elements: vec![
                        GrammarElement::TokenReference { name: r#"LPAREN"#.to_string() },
                        GrammarElement::RuleReference { name: r#"step"#.to_string() },
                        GrammarElement::Repetition { element: Box::new(GrammarElement::Sequence { elements: vec![
                                GrammarElement::TokenReference { name: r#"COMMA"#.to_string() },
                                GrammarElement::RuleReference { name: r#"step"#.to_string() },
                            ] }) },
                        GrammarElement::TokenReference { name: r#"RPAREN"#.to_string() },
                    ] }) },
            ] },
            line_number: 65,
        },
        GrammarRule {
            name: r#"param_text"#.to_string(),
            body: GrammarElement::Sequence { elements: vec![
                GrammarElement::Literal { value: r#"the"#.to_string() },
                GrammarElement::Literal { value: r#"text"#.to_string() },
                GrammarElement::Literal { value: r#"of"#.to_string() },
                GrammarElement::RuleReference { name: r#"name"#.to_string() },
            ] },
            line_number: 66,
        },
        GrammarRule {
            name: r#"repeat"#.to_string(),
            body: GrammarElement::Sequence { elements: vec![
                GrammarElement::RuleReference { name: r#"count"#.to_string() },
                GrammarElement::Literal { value: r#"of"#.to_string() },
                GrammarElement::RuleReference { name: r#"core"#.to_string() },
                GrammarElement::Optional { element: Box::new(GrammarElement::Sequence { elements: vec![
                        GrammarElement::TokenReference { name: r#"COMMA"#.to_string() },
                        GrammarElement::Literal { value: r#"separated"#.to_string() },
                        GrammarElement::Literal { value: r#"by"#.to_string() },
                        GrammarElement::RuleReference { name: r#"core"#.to_string() },
                    ] }) },
            ] },
            line_number: 67,
        },
        GrammarRule {
            name: r#"count"#.to_string(),
            body: GrammarElement::Alternation { choices: vec![
                GrammarElement::Sequence { elements: vec![
                    GrammarElement::Literal { value: r#"exactly"#.to_string() },
                    GrammarElement::TokenReference { name: r#"NUMBER"#.to_string() },
                ] },
                GrammarElement::Sequence { elements: vec![
                    GrammarElement::Literal { value: r#"between"#.to_string() },
                    GrammarElement::TokenReference { name: r#"NUMBER"#.to_string() },
                    GrammarElement::Literal { value: r#"and"#.to_string() },
                    GrammarElement::TokenReference { name: r#"NUMBER"#.to_string() },
                ] },
                GrammarElement::Sequence { elements: vec![
                    GrammarElement::Literal { value: r#"at"#.to_string() },
                    GrammarElement::Literal { value: r#"least"#.to_string() },
                    GrammarElement::TokenReference { name: r#"NUMBER"#.to_string() },
                ] },
                GrammarElement::Sequence { elements: vec![
                    GrammarElement::Literal { value: r#"at"#.to_string() },
                    GrammarElement::Literal { value: r#"most"#.to_string() },
                    GrammarElement::TokenReference { name: r#"NUMBER"#.to_string() },
                ] },
                GrammarElement::Sequence { elements: vec![
                    GrammarElement::Literal { value: r#"any"#.to_string() },
                    GrammarElement::Literal { value: r#"number"#.to_string() },
                ] },
            ] },
            line_number: 68,
        },
        GrammarRule {
            name: r#"nested"#.to_string(),
            body: GrammarElement::Sequence { elements: vec![
                GrammarElement::Literal { value: r#"nested"#.to_string() },
                GrammarElement::TokenReference { name: r#"TEXT"#.to_string() },
                GrammarElement::Literal { value: r#"and"#.to_string() },
                GrammarElement::TokenReference { name: r#"TEXT"#.to_string() },
                GrammarElement::TokenReference { name: r#"COMMA"#.to_string() },
                GrammarElement::Literal { value: r#"at"#.to_string() },
                GrammarElement::Literal { value: r#"most"#.to_string() },
                GrammarElement::TokenReference { name: r#"NUMBER"#.to_string() },
                GrammarElement::Literal { value: r#"deep"#.to_string() },
                GrammarElement::TokenReference { name: r#"COMMA"#.to_string() },
                GrammarElement::Literal { value: r#"containing"#.to_string() },
                GrammarElement::RuleReference { name: r#"core"#.to_string() },
            ] },
            line_number: 69,
        },
        GrammarRule {
            name: r#"text_up_to"#.to_string(),
            body: GrammarElement::Sequence { elements: vec![
                GrammarElement::Literal { value: r#"text"#.to_string() },
                GrammarElement::Literal { value: r#"up"#.to_string() },
                GrammarElement::Literal { value: r#"to"#.to_string() },
                GrammarElement::Optional { element: Box::new(GrammarElement::Sequence { elements: vec![
                        GrammarElement::Literal { value: r#"and"#.to_string() },
                        GrammarElement::Literal { value: r#"including"#.to_string() },
                    ] }) },
                GrammarElement::RuleReference { name: r#"stops"#.to_string() },
            ] },
            line_number: 70,
        },
        GrammarRule {
            name: r#"stops"#.to_string(),
            body: GrammarElement::Alternation { choices: vec![
                GrammarElement::RuleReference { name: r#"anchored_stop"#.to_string() },
                GrammarElement::RuleReference { name: r#"one_of"#.to_string() },
                GrammarElement::TokenReference { name: r#"TEXT"#.to_string() },
            ] },
            line_number: 71,
        },
        GrammarRule {
            name: r#"anchored_stop"#.to_string(),
            body: GrammarElement::Sequence { elements: vec![
                GrammarElement::Literal { value: r#"a"#.to_string() },
                GrammarElement::Literal { value: r#"line"#.to_string() },
                GrammarElement::Literal { value: r#"starting"#.to_string() },
                GrammarElement::Literal { value: r#"with"#.to_string() },
                GrammarElement::TokenReference { name: r#"TEXT"#.to_string() },
            ] },
            line_number: 72,
        },
        GrammarRule {
            name: r#"group"#.to_string(),
            body: GrammarElement::Sequence { elements: vec![
                GrammarElement::TokenReference { name: r#"LPAREN"#.to_string() },
                GrammarElement::RuleReference { name: r#"step"#.to_string() },
                GrammarElement::Repetition { element: Box::new(GrammarElement::Sequence { elements: vec![
                        GrammarElement::TokenReference { name: r#"COMMA"#.to_string() },
                        GrammarElement::RuleReference { name: r#"step"#.to_string() },
                    ] }) },
                GrammarElement::TokenReference { name: r#"RPAREN"#.to_string() },
            ] },
            line_number: 73,
        },
        GrammarRule {
            name: r#"position"#.to_string(),
            body: GrammarElement::Alternation { choices: vec![
                GrammarElement::Sequence { elements: vec![
                    GrammarElement::Literal { value: r#"start"#.to_string() },
                    GrammarElement::Literal { value: r#"of"#.to_string() },
                    GrammarElement::Literal { value: r#"line"#.to_string() },
                ] },
                GrammarElement::Sequence { elements: vec![
                    GrammarElement::Literal { value: r#"end"#.to_string() },
                    GrammarElement::Literal { value: r#"of"#.to_string() },
                    GrammarElement::Literal { value: r#"line"#.to_string() },
                ] },
                GrammarElement::Sequence { elements: vec![
                    GrammarElement::Literal { value: r#"start"#.to_string() },
                    GrammarElement::Literal { value: r#"of"#.to_string() },
                    GrammarElement::Literal { value: r#"text"#.to_string() },
                ] },
                GrammarElement::Sequence { elements: vec![
                    GrammarElement::Literal { value: r#"end"#.to_string() },
                    GrammarElement::Literal { value: r#"of"#.to_string() },
                    GrammarElement::Literal { value: r#"text"#.to_string() },
                ] },
            ] },
            line_number: 74,
        },
        GrammarRule {
            name: r#"line_break"#.to_string(),
            body: GrammarElement::Alternation { choices: vec![
                GrammarElement::Sequence { elements: vec![
                    GrammarElement::Literal { value: r#"line"#.to_string() },
                    GrammarElement::Literal { value: r#"break"#.to_string() },
                ] },
                GrammarElement::Sequence { elements: vec![
                    GrammarElement::Literal { value: r#"unicode"#.to_string() },
                    GrammarElement::Literal { value: r#"line"#.to_string() },
                    GrammarElement::Literal { value: r#"break"#.to_string() },
                ] },
            ] },
            line_number: 75,
        },
        GrammarRule {
            name: r#"rest"#.to_string(),
            body: GrammarElement::Alternation { choices: vec![
                GrammarElement::Sequence { elements: vec![
                    GrammarElement::Literal { value: r#"rest"#.to_string() },
                    GrammarElement::Literal { value: r#"of"#.to_string() },
                    GrammarElement::Literal { value: r#"line"#.to_string() },
                ] },
                GrammarElement::Sequence { elements: vec![
                    GrammarElement::Literal { value: r#"rest"#.to_string() },
                    GrammarElement::Literal { value: r#"of"#.to_string() },
                    GrammarElement::Literal { value: r#"text"#.to_string() },
                ] },
            ] },
            line_number: 76,
        },
        GrammarRule {
            name: r#"plural"#.to_string(),
            body: GrammarElement::Alternation { choices: vec![
                GrammarElement::Literal { value: r#"digits"#.to_string() },
                GrammarElement::Literal { value: r#"letters"#.to_string() },
                GrammarElement::Sequence { elements: vec![
                    GrammarElement::Literal { value: r#"ascii"#.to_string() },
                    GrammarElement::Literal { value: r#"letters"#.to_string() },
                ] },
                GrammarElement::Literal { value: r#"spaces"#.to_string() },
                GrammarElement::Sequence { elements: vec![
                    GrammarElement::Literal { value: r#"whitespace"#.to_string() },
                    GrammarElement::Literal { value: r#"run"#.to_string() },
                ] },
            ] },
            line_number: 77,
        },
        GrammarRule {
            name: r#"set"#.to_string(),
            body: GrammarElement::Sequence { elements: vec![
                GrammarElement::RuleReference { name: r#"set_atom"#.to_string() },
                GrammarElement::Repetition { element: Box::new(GrammarElement::Sequence { elements: vec![
                        GrammarElement::RuleReference { name: r#"set_op"#.to_string() },
                        GrammarElement::RuleReference { name: r#"set_atom"#.to_string() },
                    ] }) },
            ] },
            line_number: 80,
        },
        GrammarRule {
            name: r#"set_op"#.to_string(),
            body: GrammarElement::Alternation { choices: vec![
                GrammarElement::Literal { value: r#"or"#.to_string() },
                GrammarElement::Literal { value: r#"except"#.to_string() },
            ] },
            line_number: 81,
        },
        GrammarRule {
            name: r#"set_atom"#.to_string(),
            body: GrammarElement::Alternation { choices: vec![
                GrammarElement::RuleReference { name: r#"literal"#.to_string() },
                GrammarElement::RuleReference { name: r#"one_of"#.to_string() },
                GrammarElement::RuleReference { name: r#"range"#.to_string() },
                GrammarElement::RuleReference { name: r#"named_set"#.to_string() },
            ] },
            line_number: 82,
        },
        GrammarRule {
            name: r#"literal"#.to_string(),
            body: GrammarElement::Sequence { elements: vec![
                GrammarElement::TokenReference { name: r#"TEXT"#.to_string() },
                GrammarElement::Optional { element: Box::new(GrammarElement::Sequence { elements: vec![
                        GrammarElement::Literal { value: r#"ignoring"#.to_string() },
                        GrammarElement::Literal { value: r#"case"#.to_string() },
                        GrammarElement::Optional { element: Box::new(GrammarElement::Sequence { elements: vec![
                                GrammarElement::TokenReference { name: r#"LPAREN"#.to_string() },
                                GrammarElement::Literal { value: r#"Unicode"#.to_string() },
                                GrammarElement::TokenReference { name: r#"RPAREN"#.to_string() },
                            ] }) },
                    ] }) },
            ] },
            line_number: 83,
        },
        GrammarRule {
            name: r#"one_of"#.to_string(),
            body: GrammarElement::Sequence { elements: vec![
                GrammarElement::Literal { value: r#"one"#.to_string() },
                GrammarElement::Literal { value: r#"of"#.to_string() },
                GrammarElement::TokenReference { name: r#"TEXT"#.to_string() },
                GrammarElement::Repetition { element: Box::new(GrammarElement::Sequence { elements: vec![
                        GrammarElement::TokenReference { name: r#"COMMA"#.to_string() },
                        GrammarElement::TokenReference { name: r#"TEXT"#.to_string() },
                    ] }) },
            ] },
            line_number: 85,
        },
        GrammarRule {
            name: r#"range"#.to_string(),
            body: GrammarElement::Sequence { elements: vec![
                GrammarElement::Literal { value: r#"from"#.to_string() },
                GrammarElement::TokenReference { name: r#"TEXT"#.to_string() },
                GrammarElement::Literal { value: r#"to"#.to_string() },
                GrammarElement::TokenReference { name: r#"TEXT"#.to_string() },
            ] },
            line_number: 86,
        },
        GrammarRule {
            name: r#"named_set"#.to_string(),
            body: GrammarElement::Alternation { choices: vec![
                GrammarElement::Literal { value: r#"digit"#.to_string() },
                GrammarElement::Sequence { elements: vec![
                    GrammarElement::Literal { value: r#"ascii"#.to_string() },
                    GrammarElement::Literal { value: r#"letter"#.to_string() },
                ] },
                GrammarElement::Sequence { elements: vec![
                    GrammarElement::Literal { value: r#"uppercase"#.to_string() },
                    GrammarElement::Literal { value: r#"ascii"#.to_string() },
                    GrammarElement::Literal { value: r#"letter"#.to_string() },
                ] },
                GrammarElement::Sequence { elements: vec![
                    GrammarElement::Literal { value: r#"lowercase"#.to_string() },
                    GrammarElement::Literal { value: r#"ascii"#.to_string() },
                    GrammarElement::Literal { value: r#"letter"#.to_string() },
                ] },
                GrammarElement::Literal { value: r#"letter"#.to_string() },
                GrammarElement::Sequence { elements: vec![
                    GrammarElement::Literal { value: r#"uppercase"#.to_string() },
                    GrammarElement::Literal { value: r#"letter"#.to_string() },
                ] },
                GrammarElement::Sequence { elements: vec![
                    GrammarElement::Literal { value: r#"lowercase"#.to_string() },
                    GrammarElement::Literal { value: r#"letter"#.to_string() },
                ] },
                GrammarElement::Literal { value: r#"space"#.to_string() },
                GrammarElement::Literal { value: r#"tab"#.to_string() },
                GrammarElement::Literal { value: r#"whitespace"#.to_string() },
                GrammarElement::Sequence { elements: vec![
                    GrammarElement::Literal { value: r#"unicode"#.to_string() },
                    GrammarElement::Literal { value: r#"whitespace"#.to_string() },
                ] },
                GrammarElement::Sequence { elements: vec![
                    GrammarElement::Literal { value: r#"hex"#.to_string() },
                    GrammarElement::Literal { value: r#"digit"#.to_string() },
                ] },
                GrammarElement::Sequence { elements: vec![
                    GrammarElement::Literal { value: r#"any"#.to_string() },
                    GrammarElement::Literal { value: r#"character"#.to_string() },
                    GrammarElement::Literal { value: r#"except"#.to_string() },
                    GrammarElement::Literal { value: r#"a"#.to_string() },
                    GrammarElement::Literal { value: r#"line"#.to_string() },
                    GrammarElement::Literal { value: r#"break"#.to_string() },
                ] },
                GrammarElement::Sequence { elements: vec![
                    GrammarElement::Literal { value: r#"any"#.to_string() },
                    GrammarElement::Literal { value: r#"character"#.to_string() },
                ] },
            ] },
            line_number: 87,
        },
    ],
        version: 1,
    }
}
