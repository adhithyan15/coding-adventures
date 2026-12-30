// AUTO-GENERATED FILE — DO NOT EDIT
// Source: warrant.grammar
// Regenerate with: grammar-tools compile-grammar warrant.grammar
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
                GrammarElement::Literal { value: r#"warrant"#.to_string() },
                GrammarElement::TokenReference { name: r#"NAME"#.to_string() },
                GrammarElement::Group { element: Box::new(GrammarElement::Alternation { choices: vec![
                        GrammarElement::RuleReference { name: r#"interface_document"#.to_string() },
                        GrammarElement::Sequence { elements: vec![
                            GrammarElement::NegativeLookahead { element: Box::new(GrammarElement::Literal { value: r#"v2"#.to_string() }) },
                            GrammarElement::Optional { element: Box::new(GrammarElement::TokenReference { name: r#"NAME"#.to_string() }) },
                            GrammarElement::Optional { element: Box::new(GrammarElement::RuleReference { name: r#"profile_clause"#.to_string() }) },
                            GrammarElement::TokenReference { name: r#"NEWLINE"#.to_string() },
                            GrammarElement::TokenReference { name: r#"INDENT"#.to_string() },
                            GrammarElement::Repetition { element: Box::new(GrammarElement::Alternation { choices: vec![
                                    GrammarElement::RuleReference { name: r#"declaration"#.to_string() },
                                    GrammarElement::TokenReference { name: r#"NEWLINE"#.to_string() },
                                ] }) },
                            GrammarElement::TokenReference { name: r#"DEDENT"#.to_string() },
                        ] },
                    ] }) },
            ] },
            line_number: 10,
        },
        GrammarRule {
            name: r#"interface_document"#.to_string(),
            body: GrammarElement::Sequence { elements: vec![
                GrammarElement::Literal { value: r#"v2"#.to_string() },
                GrammarElement::Literal { value: r#"profile"#.to_string() },
                GrammarElement::Literal { value: r#"interface"#.to_string() },
                GrammarElement::TokenReference { name: r#"NEWLINE"#.to_string() },
                GrammarElement::Repetition { element: Box::new(GrammarElement::TokenReference { name: r#"NEWLINE"#.to_string() }) },
                GrammarElement::RuleReference { name: r#"interface_declaration"#.to_string() },
                GrammarElement::Repetition { element: Box::new(GrammarElement::Alternation { choices: vec![
                        GrammarElement::RuleReference { name: r#"interface_declaration"#.to_string() },
                        GrammarElement::TokenReference { name: r#"NEWLINE"#.to_string() },
                    ] }) },
            ] },
            line_number: 16,
        },
        GrammarRule {
            name: r#"interface_declaration"#.to_string(),
            body: GrammarElement::Alternation { choices: vec![
                GrammarElement::RuleReference { name: r#"interface_port"#.to_string() },
                GrammarElement::RuleReference { name: r#"interface_error_declaration"#.to_string() },
                GrammarElement::RuleReference { name: r#"interface_record"#.to_string() },
                GrammarElement::RuleReference { name: r#"interface_variant"#.to_string() },
                GrammarElement::RuleReference { name: r#"interface_refinement_declaration"#.to_string() },
                GrammarElement::RuleReference { name: r#"example"#.to_string() },
                GrammarElement::RuleReference { name: r#"claim"#.to_string() },
            ] },
            line_number: 17,
        },
        GrammarRule {
            name: r#"interface_port"#.to_string(),
            body: GrammarElement::Sequence { elements: vec![
                GrammarElement::Literal { value: r#"port"#.to_string() },
                GrammarElement::TokenReference { name: r#"NAME"#.to_string() },
                GrammarElement::TokenReference { name: r#"NEWLINE"#.to_string() },
                GrammarElement::TokenReference { name: r#"INDENT"#.to_string() },
                GrammarElement::Repetition { element: Box::new(GrammarElement::Alternation { choices: vec![
                        GrammarElement::RuleReference { name: r#"interface_promise"#.to_string() },
                        GrammarElement::TokenReference { name: r#"NEWLINE"#.to_string() },
                    ] }) },
                GrammarElement::RuleReference { name: r#"interface_operation"#.to_string() },
                GrammarElement::Repetition { element: Box::new(GrammarElement::Alternation { choices: vec![
                        GrammarElement::RuleReference { name: r#"interface_operation"#.to_string() },
                        GrammarElement::RuleReference { name: r#"interface_promise"#.to_string() },
                        GrammarElement::TokenReference { name: r#"NEWLINE"#.to_string() },
                    ] }) },
                GrammarElement::TokenReference { name: r#"DEDENT"#.to_string() },
            ] },
            line_number: 20,
        },
        GrammarRule {
            name: r#"interface_operation"#.to_string(),
            body: GrammarElement::Sequence { elements: vec![
                GrammarElement::Literal { value: r#"op"#.to_string() },
                GrammarElement::TokenReference { name: r#"NAME"#.to_string() },
                GrammarElement::TokenReference { name: r#"LPAREN"#.to_string() },
                GrammarElement::Optional { element: Box::new(GrammarElement::RuleReference { name: r#"interface_parameters"#.to_string() }) },
                GrammarElement::TokenReference { name: r#"RPAREN"#.to_string() },
                GrammarElement::TokenReference { name: r#"ARROW"#.to_string() },
                GrammarElement::RuleReference { name: r#"interface_type"#.to_string() },
                GrammarElement::Optional { element: Box::new(GrammarElement::Literal { value: r#"async"#.to_string() }) },
                GrammarElement::TokenReference { name: r#"NEWLINE"#.to_string() },
                GrammarElement::Optional { element: Box::new(GrammarElement::Sequence { elements: vec![
                        GrammarElement::TokenReference { name: r#"INDENT"#.to_string() },
                        GrammarElement::RuleReference { name: r#"interface_operation_rows"#.to_string() },
                        GrammarElement::TokenReference { name: r#"DEDENT"#.to_string() },
                    ] }) },
            ] },
            line_number: 22,
        },
        GrammarRule {
            name: r#"interface_parameters"#.to_string(),
            body: GrammarElement::Sequence { elements: vec![
                GrammarElement::RuleReference { name: r#"interface_parameter"#.to_string() },
                GrammarElement::Repetition { element: Box::new(GrammarElement::Sequence { elements: vec![
                        GrammarElement::TokenReference { name: r#"COMMA"#.to_string() },
                        GrammarElement::RuleReference { name: r#"interface_parameter"#.to_string() },
                    ] }) },
            ] },
            line_number: 24,
        },
        GrammarRule {
            name: r#"interface_parameter"#.to_string(),
            body: GrammarElement::Sequence { elements: vec![
                GrammarElement::RuleReference { name: r#"interface_typed_field"#.to_string() },
                GrammarElement::Optional { element: Box::new(GrammarElement::Sequence { elements: vec![
                        GrammarElement::TokenReference { name: r#"PIPE"#.to_string() },
                        GrammarElement::RuleReference { name: r#"expression"#.to_string() },
                    ] }) },
            ] },
            line_number: 25,
        },
        GrammarRule {
            name: r#"interface_operation_rows"#.to_string(),
            body: GrammarElement::Alternation { choices: vec![
                GrammarElement::Sequence { elements: vec![
                    GrammarElement::RuleReference { name: r#"interface_operation_errors"#.to_string() },
                    GrammarElement::Repetition { element: Box::new(GrammarElement::Alternation { choices: vec![
                            GrammarElement::RuleReference { name: r#"interface_promise"#.to_string() },
                            GrammarElement::TokenReference { name: r#"NEWLINE"#.to_string() },
                        ] }) },
                ] },
                GrammarElement::Sequence { elements: vec![
                    GrammarElement::RuleReference { name: r#"interface_promise"#.to_string() },
                    GrammarElement::Repetition { element: Box::new(GrammarElement::Alternation { choices: vec![
                            GrammarElement::RuleReference { name: r#"interface_promise"#.to_string() },
                            GrammarElement::TokenReference { name: r#"NEWLINE"#.to_string() },
                        ] }) },
                    GrammarElement::Optional { element: Box::new(GrammarElement::Sequence { elements: vec![
                            GrammarElement::RuleReference { name: r#"interface_operation_errors"#.to_string() },
                            GrammarElement::Repetition { element: Box::new(GrammarElement::Alternation { choices: vec![
                                    GrammarElement::RuleReference { name: r#"interface_promise"#.to_string() },
                                    GrammarElement::TokenReference { name: r#"NEWLINE"#.to_string() },
                                ] }) },
                        ] }) },
                ] },
            ] },
            line_number: 29,
        },
        GrammarRule {
            name: r#"interface_operation_errors"#.to_string(),
            body: GrammarElement::Sequence { elements: vec![
                GrammarElement::Literal { value: r#"errors"#.to_string() },
                GrammarElement::TokenReference { name: r#"NAME"#.to_string() },
                GrammarElement::Repetition { element: Box::new(GrammarElement::Sequence { elements: vec![
                        GrammarElement::TokenReference { name: r#"COMMA"#.to_string() },
                        GrammarElement::TokenReference { name: r#"NAME"#.to_string() },
                    ] }) },
                GrammarElement::TokenReference { name: r#"NEWLINE"#.to_string() },
            ] },
            line_number: 31,
        },
        GrammarRule {
            name: r#"interface_promise"#.to_string(),
            body: GrammarElement::Sequence { elements: vec![
                GrammarElement::Literal { value: r#"promise"#.to_string() },
                GrammarElement::RuleReference { name: r#"interface_promise_form"#.to_string() },
                GrammarElement::TokenReference { name: r#"NEWLINE"#.to_string() },
            ] },
            line_number: 35,
        },
        GrammarRule {
            name: r#"interface_promise_form"#.to_string(),
            body: GrammarElement::Alternation { choices: vec![
                GrammarElement::Sequence { elements: vec![
                    GrammarElement::Literal { value: r#"order"#.to_string() },
                    GrammarElement::TokenReference { name: r#"COLON"#.to_string() },
                    GrammarElement::Group { element: Box::new(GrammarElement::Alternation { choices: vec![
                            GrammarElement::Sequence { elements: vec![
                                GrammarElement::Literal { value: r#"ordered_by"#.to_string() },
                                GrammarElement::TokenReference { name: r#"NAME"#.to_string() },
                            ] },
                            GrammarElement::Literal { value: r#"insertion"#.to_string() },
                            GrammarElement::Literal { value: r#"stable"#.to_string() },
                        ] }) },
                ] },
                GrammarElement::Sequence { elements: vec![
                    GrammarElement::Literal { value: r#"timing"#.to_string() },
                    GrammarElement::TokenReference { name: r#"COLON"#.to_string() },
                    GrammarElement::Group { element: Box::new(GrammarElement::Alternation { choices: vec![
                            GrammarElement::Literal { value: r#"completes_in_call_order"#.to_string() },
                            GrammarElement::Literal { value: r#"resolves_before_next_call"#.to_string() },
                        ] }) },
                ] },
                GrammarElement::Sequence { elements: vec![
                    GrammarElement::Literal { value: r#"concurrency"#.to_string() },
                    GrammarElement::TokenReference { name: r#"COLON"#.to_string() },
                    GrammarElement::Group { element: Box::new(GrammarElement::Alternation { choices: vec![
                            GrammarElement::Literal { value: r#"linearizable"#.to_string() },
                            GrammarElement::Literal { value: r#"serialised"#.to_string() },
                            GrammarElement::Literal { value: r#"single_caller"#.to_string() },
                        ] }) },
                ] },
                GrammarElement::Sequence { elements: vec![
                    GrammarElement::Literal { value: r#"result"#.to_string() },
                    GrammarElement::TokenReference { name: r#"COLON"#.to_string() },
                    GrammarElement::Group { element: Box::new(GrammarElement::Alternation { choices: vec![
                            GrammarElement::Literal { value: r#"fresh"#.to_string() },
                            GrammarElement::Literal { value: r#"shared_readonly"#.to_string() },
                        ] }) },
                ] },
                GrammarElement::Sequence { elements: vec![
                    GrammarElement::Literal { value: r#"input"#.to_string() },
                    GrammarElement::TokenReference { name: r#"NAME"#.to_string() },
                    GrammarElement::TokenReference { name: r#"COLON"#.to_string() },
                    GrammarElement::Group { element: Box::new(GrammarElement::Alternation { choices: vec![
                            GrammarElement::Literal { value: r#"copied_at_call"#.to_string() },
                            GrammarElement::Literal { value: r#"borrowed_until_settled"#.to_string() },
                        ] }) },
                ] },
                GrammarElement::Sequence { elements: vec![
                    GrammarElement::Literal { value: r#"errors"#.to_string() },
                    GrammarElement::TokenReference { name: r#"COLON"#.to_string() },
                    GrammarElement::Literal { value: r#"first_in_listed_order"#.to_string() },
                ] },
                GrammarElement::Sequence { elements: vec![
                    GrammarElement::Literal { value: r#"partial"#.to_string() },
                    GrammarElement::TokenReference { name: r#"COLON"#.to_string() },
                    GrammarElement::Group { element: Box::new(GrammarElement::Alternation { choices: vec![
                            GrammarElement::Literal { value: r#"all_or_nothing"#.to_string() },
                            GrammarElement::Literal { value: r#"prefix"#.to_string() },
                        ] }) },
                ] },
                GrammarElement::Sequence { elements: vec![
                    GrammarElement::Literal { value: r#"tolerance"#.to_string() },
                    GrammarElement::TokenReference { name: r#"COLON"#.to_string() },
                    GrammarElement::Literal { value: r#"exact"#.to_string() },
                ] },
                GrammarElement::Literal { value: r#"deterministic"#.to_string() },
                GrammarElement::Sequence { elements: vec![
                    GrammarElement::Literal { value: r#"extensibility"#.to_string() },
                    GrammarElement::TokenReference { name: r#"COLON"#.to_string() },
                    GrammarElement::Literal { value: r#"closed"#.to_string() },
                ] },
                GrammarElement::Literal { value: r#"display"#.to_string() },
            ] },
            line_number: 36,
        },
        GrammarRule {
            name: r#"interface_error_declaration"#.to_string(),
            body: GrammarElement::Sequence { elements: vec![
                GrammarElement::Literal { value: r#"error"#.to_string() },
                GrammarElement::TokenReference { name: r#"NAME"#.to_string() },
                GrammarElement::TokenReference { name: r#"NEWLINE"#.to_string() },
                GrammarElement::TokenReference { name: r#"INDENT"#.to_string() },
                GrammarElement::RuleReference { name: r#"interface_error_row"#.to_string() },
                GrammarElement::Repetition { element: Box::new(GrammarElement::Alternation { choices: vec![
                        GrammarElement::RuleReference { name: r#"interface_error_row"#.to_string() },
                        GrammarElement::TokenReference { name: r#"NEWLINE"#.to_string() },
                    ] }) },
                GrammarElement::TokenReference { name: r#"DEDENT"#.to_string() },
            ] },
            line_number: 50,
        },
        GrammarRule {
            name: r#"interface_error_row"#.to_string(),
            body: GrammarElement::Sequence { elements: vec![
                GrammarElement::RuleReference { name: r#"interface_numbered_error"#.to_string() },
                GrammarElement::Repetition { element: Box::new(GrammarElement::RuleReference { name: r#"interface_numbered_error"#.to_string() }) },
                GrammarElement::TokenReference { name: r#"NEWLINE"#.to_string() },
            ] },
            line_number: 51,
        },
        GrammarRule {
            name: r#"interface_numbered_error"#.to_string(),
            body: GrammarElement::Sequence { elements: vec![
                GrammarElement::TokenReference { name: r#"NAME"#.to_string() },
                GrammarElement::TokenReference { name: r#"EQUALS"#.to_string() },
                GrammarElement::TokenReference { name: r#"INT"#.to_string() },
                GrammarElement::Optional { element: Box::new(GrammarElement::Sequence { elements: vec![
                        GrammarElement::TokenReference { name: r#"LPAREN"#.to_string() },
                        GrammarElement::RuleReference { name: r#"interface_error_field"#.to_string() },
                        GrammarElement::Repetition { element: Box::new(GrammarElement::Sequence { elements: vec![
                                GrammarElement::TokenReference { name: r#"COMMA"#.to_string() },
                                GrammarElement::RuleReference { name: r#"interface_error_field"#.to_string() },
                            ] }) },
                        GrammarElement::TokenReference { name: r#"RPAREN"#.to_string() },
                    ] }) },
            ] },
            line_number: 52,
        },
        GrammarRule {
            name: r#"interface_error_field"#.to_string(),
            body: GrammarElement::RuleReference { name: r#"interface_typed_field"#.to_string() },
            line_number: 53,
        },
        GrammarRule {
            name: r#"interface_record"#.to_string(),
            body: GrammarElement::Sequence { elements: vec![
                GrammarElement::Literal { value: r#"record"#.to_string() },
                GrammarElement::TokenReference { name: r#"NAME"#.to_string() },
                GrammarElement::TokenReference { name: r#"NEWLINE"#.to_string() },
                GrammarElement::TokenReference { name: r#"INDENT"#.to_string() },
                GrammarElement::RuleReference { name: r#"interface_record_field"#.to_string() },
                GrammarElement::Repetition { element: Box::new(GrammarElement::Alternation { choices: vec![
                        GrammarElement::RuleReference { name: r#"interface_record_field"#.to_string() },
                        GrammarElement::TokenReference { name: r#"NEWLINE"#.to_string() },
                    ] }) },
                GrammarElement::TokenReference { name: r#"DEDENT"#.to_string() },
            ] },
            line_number: 57,
        },
        GrammarRule {
            name: r#"interface_record_field"#.to_string(),
            body: GrammarElement::Sequence { elements: vec![
                GrammarElement::RuleReference { name: r#"interface_typed_field"#.to_string() },
                GrammarElement::TokenReference { name: r#"NEWLINE"#.to_string() },
            ] },
            line_number: 58,
        },
        GrammarRule {
            name: r#"interface_variant"#.to_string(),
            body: GrammarElement::Sequence { elements: vec![
                GrammarElement::Literal { value: r#"variant"#.to_string() },
                GrammarElement::TokenReference { name: r#"NAME"#.to_string() },
                GrammarElement::TokenReference { name: r#"EQUALS"#.to_string() },
                GrammarElement::RuleReference { name: r#"interface_variant_case"#.to_string() },
                GrammarElement::TokenReference { name: r#"PIPE"#.to_string() },
                GrammarElement::RuleReference { name: r#"interface_variant_case"#.to_string() },
                GrammarElement::Repetition { element: Box::new(GrammarElement::Sequence { elements: vec![
                        GrammarElement::TokenReference { name: r#"PIPE"#.to_string() },
                        GrammarElement::RuleReference { name: r#"interface_variant_case"#.to_string() },
                    ] }) },
                GrammarElement::TokenReference { name: r#"NEWLINE"#.to_string() },
            ] },
            line_number: 59,
        },
        GrammarRule {
            name: r#"interface_variant_case"#.to_string(),
            body: GrammarElement::Sequence { elements: vec![
                GrammarElement::TokenReference { name: r#"NAME"#.to_string() },
                GrammarElement::Optional { element: Box::new(GrammarElement::Sequence { elements: vec![
                        GrammarElement::TokenReference { name: r#"LPAREN"#.to_string() },
                        GrammarElement::RuleReference { name: r#"interface_typed_field"#.to_string() },
                        GrammarElement::Repetition { element: Box::new(GrammarElement::Sequence { elements: vec![
                                GrammarElement::TokenReference { name: r#"COMMA"#.to_string() },
                                GrammarElement::RuleReference { name: r#"interface_typed_field"#.to_string() },
                            ] }) },
                        GrammarElement::TokenReference { name: r#"RPAREN"#.to_string() },
                    ] }) },
            ] },
            line_number: 60,
        },
        GrammarRule {
            name: r#"interface_typed_field"#.to_string(),
            body: GrammarElement::Sequence { elements: vec![
                GrammarElement::TokenReference { name: r#"NAME"#.to_string() },
                GrammarElement::TokenReference { name: r#"COLON"#.to_string() },
                GrammarElement::RuleReference { name: r#"interface_type"#.to_string() },
            ] },
            line_number: 61,
        },
        GrammarRule {
            name: r#"interface_refinement_declaration"#.to_string(),
            body: GrammarElement::Sequence { elements: vec![
                GrammarElement::Literal { value: r#"refine"#.to_string() },
                GrammarElement::TokenReference { name: r#"NAME"#.to_string() },
                GrammarElement::TokenReference { name: r#"EQUALS"#.to_string() },
                GrammarElement::Group { element: Box::new(GrammarElement::Alternation { choices: vec![
                        GrammarElement::Sequence { elements: vec![
                            GrammarElement::Group { element: Box::new(GrammarElement::Alternation { choices: vec![
                                    GrammarElement::RuleReference { name: r#"interface_integer_range"#.to_string() },
                                    GrammarElement::RuleReference { name: r#"interface_membership"#.to_string() },
                                ] }) },
                            GrammarElement::TokenReference { name: r#"NEWLINE"#.to_string() },
                        ] },
                        GrammarElement::RuleReference { name: r#"interface_text_refinement"#.to_string() },
                    ] }) },
            ] },
            line_number: 65,
        },
        GrammarRule {
            name: r#"interface_integer_range"#.to_string(),
            body: GrammarElement::Sequence { elements: vec![
                GrammarElement::Literal { value: r#"Int"#.to_string() },
                GrammarElement::RuleReference { name: r#"interface_range_bound"#.to_string() },
                GrammarElement::RuleReference { name: r#"interface_range_bound"#.to_string() },
            ] },
            line_number: 66,
        },
        GrammarRule {
            name: r#"interface_range_bound"#.to_string(),
            body: GrammarElement::Alternation { choices: vec![
                GrammarElement::Sequence { elements: vec![
                    GrammarElement::Optional { element: Box::new(GrammarElement::TokenReference { name: r#"MINUS"#.to_string() }) },
                    GrammarElement::TokenReference { name: r#"INT"#.to_string() },
                ] },
                GrammarElement::Literal { value: r#"_"#.to_string() },
            ] },
            line_number: 67,
        },
        GrammarRule {
            name: r#"interface_membership"#.to_string(),
            body: GrammarElement::Sequence { elements: vec![
                GrammarElement::Literal { value: r#"Member"#.to_string() },
                GrammarElement::TokenReference { name: r#"NAME"#.to_string() },
                GrammarElement::TokenReference { name: r#"NAME"#.to_string() },
                GrammarElement::Repetition { element: Box::new(GrammarElement::TokenReference { name: r#"NAME"#.to_string() }) },
            ] },
            line_number: 68,
        },
        GrammarRule {
            name: r#"interface_type"#.to_string(),
            body: GrammarElement::Alternation { choices: vec![
                GrammarElement::RuleReference { name: r#"interface_integer_range"#.to_string() },
                GrammarElement::Sequence { elements: vec![
                    GrammarElement::Literal { value: r#"Bytes"#.to_string() },
                    GrammarElement::Optional { element: Box::new(GrammarElement::Sequence { elements: vec![
                            GrammarElement::TokenReference { name: r#"LT"#.to_string() },
                            GrammarElement::RuleReference { name: r#"width"#.to_string() },
                            GrammarElement::TokenReference { name: r#"GT"#.to_string() },
                        ] }) },
                ] },
                GrammarElement::Sequence { elements: vec![
                    GrammarElement::Group { element: Box::new(GrammarElement::Alternation { choices: vec![
                            GrammarElement::Literal { value: r#"List"#.to_string() },
                            GrammarElement::Literal { value: r#"Option"#.to_string() },
                        ] }) },
                    GrammarElement::TokenReference { name: r#"LT"#.to_string() },
                    GrammarElement::RuleReference { name: r#"interface_type"#.to_string() },
                    GrammarElement::TokenReference { name: r#"GT"#.to_string() },
                ] },
                GrammarElement::Sequence { elements: vec![
                    GrammarElement::Literal { value: r#"Result"#.to_string() },
                    GrammarElement::TokenReference { name: r#"LT"#.to_string() },
                    GrammarElement::RuleReference { name: r#"interface_type"#.to_string() },
                    GrammarElement::TokenReference { name: r#"COMMA"#.to_string() },
                    GrammarElement::TokenReference { name: r#"NAME"#.to_string() },
                    GrammarElement::TokenReference { name: r#"GT"#.to_string() },
                ] },
                GrammarElement::TokenReference { name: r#"NAME"#.to_string() },
            ] },
            line_number: 69,
        },
        GrammarRule {
            name: r#"interface_text_refinement"#.to_string(),
            body: GrammarElement::Sequence { elements: vec![
                GrammarElement::Literal { value: r#"Text"#.to_string() },
                GrammarElement::Literal { value: r#"where"#.to_string() },
                GrammarElement::RuleReference { name: r#"refinement_expression"#.to_string() },
                GrammarElement::TokenReference { name: r#"NEWLINE"#.to_string() },
                GrammarElement::Optional { element: Box::new(GrammarElement::Sequence { elements: vec![
                        GrammarElement::TokenReference { name: r#"INDENT"#.to_string() },
                        GrammarElement::RuleReference { name: r#"refinement_continuation"#.to_string() },
                        GrammarElement::Repetition { element: Box::new(GrammarElement::Alternation { choices: vec![
                                GrammarElement::RuleReference { name: r#"refinement_continuation"#.to_string() },
                                GrammarElement::TokenReference { name: r#"NEWLINE"#.to_string() },
                            ] }) },
                        GrammarElement::TokenReference { name: r#"DEDENT"#.to_string() },
                    ] }) },
            ] },
            line_number: 75,
        },
        GrammarRule {
            name: r#"refinement_continuation"#.to_string(),
            body: GrammarElement::Sequence { elements: vec![
                GrammarElement::Group { element: Box::new(GrammarElement::Alternation { choices: vec![
                        GrammarElement::Literal { value: r#"and"#.to_string() },
                        GrammarElement::Literal { value: r#"or"#.to_string() },
                    ] }) },
                GrammarElement::RuleReference { name: r#"refinement_expression"#.to_string() },
                GrammarElement::TokenReference { name: r#"NEWLINE"#.to_string() },
            ] },
            line_number: 77,
        },
        GrammarRule {
            name: r#"refinement_expression"#.to_string(),
            body: GrammarElement::Alternation { choices: vec![
                GrammarElement::RuleReference { name: r#"refinement_quantified"#.to_string() },
                GrammarElement::RuleReference { name: r#"refinement_conditional"#.to_string() },
                GrammarElement::RuleReference { name: r#"refinement_match"#.to_string() },
                GrammarElement::RuleReference { name: r#"refinement_implication"#.to_string() },
            ] },
            line_number: 82,
        },
        GrammarRule {
            name: r#"refinement_quantified"#.to_string(),
            body: GrammarElement::Sequence { elements: vec![
                GrammarElement::Group { element: Box::new(GrammarElement::Alternation { choices: vec![
                        GrammarElement::Literal { value: r#"forall"#.to_string() },
                        GrammarElement::Literal { value: r#"exists"#.to_string() },
                    ] }) },
                GrammarElement::RuleReference { name: r#"refinement_binder"#.to_string() },
                GrammarElement::Repetition { element: Box::new(GrammarElement::Sequence { elements: vec![
                        GrammarElement::TokenReference { name: r#"COMMA"#.to_string() },
                        GrammarElement::RuleReference { name: r#"refinement_binder"#.to_string() },
                    ] }) },
                GrammarElement::AdjacencyPredicate { predicate: grammar_tools::parser_grammar::AdjacencyPredicate::SpaceAfterNext },
                GrammarElement::TokenReference { name: r#"DOT"#.to_string() },
                GrammarElement::RuleReference { name: r#"refinement_expression"#.to_string() },
            ] },
            line_number: 83,
        },
        GrammarRule {
            name: r#"refinement_binder"#.to_string(),
            body: GrammarElement::Sequence { elements: vec![
                GrammarElement::RuleReference { name: r#"interface_typed_field"#.to_string() },
                GrammarElement::Optional { element: Box::new(GrammarElement::Sequence { elements: vec![
                        GrammarElement::TokenReference { name: r#"PIPE"#.to_string() },
                        GrammarElement::RuleReference { name: r#"refinement_expression"#.to_string() },
                    ] }) },
            ] },
            line_number: 84,
        },
        GrammarRule {
            name: r#"refinement_conditional"#.to_string(),
            body: GrammarElement::Sequence { elements: vec![
                GrammarElement::Literal { value: r#"if"#.to_string() },
                GrammarElement::RuleReference { name: r#"refinement_expression"#.to_string() },
                GrammarElement::Literal { value: r#"then"#.to_string() },
                GrammarElement::RuleReference { name: r#"refinement_expression"#.to_string() },
                GrammarElement::Literal { value: r#"else"#.to_string() },
                GrammarElement::RuleReference { name: r#"refinement_expression"#.to_string() },
            ] },
            line_number: 85,
        },
        GrammarRule {
            name: r#"refinement_match"#.to_string(),
            body: GrammarElement::Sequence { elements: vec![
                GrammarElement::Literal { value: r#"match"#.to_string() },
                GrammarElement::RuleReference { name: r#"refinement_expression"#.to_string() },
                GrammarElement::Literal { value: r#"with"#.to_string() },
                GrammarElement::RuleReference { name: r#"refinement_match_arm"#.to_string() },
                GrammarElement::Repetition { element: Box::new(GrammarElement::Sequence { elements: vec![
                        GrammarElement::TokenReference { name: r#"PIPE"#.to_string() },
                        GrammarElement::RuleReference { name: r#"refinement_match_arm"#.to_string() },
                    ] }) },
            ] },
            line_number: 86,
        },
        GrammarRule {
            name: r#"refinement_match_arm"#.to_string(),
            body: GrammarElement::Sequence { elements: vec![
                GrammarElement::RuleReference { name: r#"pattern"#.to_string() },
                GrammarElement::TokenReference { name: r#"ARROW"#.to_string() },
                GrammarElement::RuleReference { name: r#"refinement_expression"#.to_string() },
            ] },
            line_number: 87,
        },
        GrammarRule {
            name: r#"refinement_implication"#.to_string(),
            body: GrammarElement::Sequence { elements: vec![
                GrammarElement::RuleReference { name: r#"refinement_disjunction"#.to_string() },
                GrammarElement::Optional { element: Box::new(GrammarElement::Sequence { elements: vec![
                        GrammarElement::TokenReference { name: r#"IMPLIES"#.to_string() },
                        GrammarElement::RuleReference { name: r#"refinement_expression"#.to_string() },
                    ] }) },
            ] },
            line_number: 88,
        },
        GrammarRule {
            name: r#"refinement_disjunction"#.to_string(),
            body: GrammarElement::Sequence { elements: vec![
                GrammarElement::RuleReference { name: r#"refinement_conjunction"#.to_string() },
                GrammarElement::Repetition { element: Box::new(GrammarElement::Sequence { elements: vec![
                        GrammarElement::Literal { value: r#"or"#.to_string() },
                        GrammarElement::RuleReference { name: r#"refinement_conjunction"#.to_string() },
                    ] }) },
            ] },
            line_number: 89,
        },
        GrammarRule {
            name: r#"refinement_conjunction"#.to_string(),
            body: GrammarElement::Sequence { elements: vec![
                GrammarElement::RuleReference { name: r#"refinement_comparison"#.to_string() },
                GrammarElement::Repetition { element: Box::new(GrammarElement::Sequence { elements: vec![
                        GrammarElement::Literal { value: r#"and"#.to_string() },
                        GrammarElement::RuleReference { name: r#"refinement_comparison"#.to_string() },
                    ] }) },
            ] },
            line_number: 90,
        },
        GrammarRule {
            name: r#"refinement_comparison"#.to_string(),
            body: GrammarElement::Sequence { elements: vec![
                GrammarElement::RuleReference { name: r#"refinement_sum"#.to_string() },
                GrammarElement::Optional { element: Box::new(GrammarElement::Alternation { choices: vec![
                        GrammarElement::Sequence { elements: vec![
                            GrammarElement::Group { element: Box::new(GrammarElement::Alternation { choices: vec![
                                    GrammarElement::TokenReference { name: r#"EQEQ"#.to_string() },
                                    GrammarElement::TokenReference { name: r#"NOTEQ"#.to_string() },
                                ] }) },
                            GrammarElement::RuleReference { name: r#"refinement_sum"#.to_string() },
                        ] },
                        GrammarElement::Sequence { elements: vec![
                            GrammarElement::RuleReference { name: r#"refinement_order_operator"#.to_string() },
                            GrammarElement::RuleReference { name: r#"refinement_sum"#.to_string() },
                            GrammarElement::Repetition { element: Box::new(GrammarElement::Sequence { elements: vec![
                                    GrammarElement::RuleReference { name: r#"refinement_order_operator"#.to_string() },
                                    GrammarElement::RuleReference { name: r#"refinement_sum"#.to_string() },
                                ] }) },
                        ] },
                    ] }) },
            ] },
            line_number: 91,
        },
        GrammarRule {
            name: r#"refinement_order_operator"#.to_string(),
            body: GrammarElement::Alternation { choices: vec![
                GrammarElement::TokenReference { name: r#"LT"#.to_string() },
                GrammarElement::TokenReference { name: r#"GT"#.to_string() },
                GrammarElement::TokenReference { name: r#"LE"#.to_string() },
                GrammarElement::TokenReference { name: r#"GE"#.to_string() },
            ] },
            line_number: 93,
        },
        GrammarRule {
            name: r#"refinement_sum"#.to_string(),
            body: GrammarElement::Sequence { elements: vec![
                GrammarElement::RuleReference { name: r#"refinement_product"#.to_string() },
                GrammarElement::Repetition { element: Box::new(GrammarElement::Sequence { elements: vec![
                        GrammarElement::Group { element: Box::new(GrammarElement::Alternation { choices: vec![
                                GrammarElement::TokenReference { name: r#"PLUS"#.to_string() },
                                GrammarElement::TokenReference { name: r#"MINUS"#.to_string() },
                            ] }) },
                        GrammarElement::RuleReference { name: r#"refinement_product"#.to_string() },
                    ] }) },
            ] },
            line_number: 94,
        },
        GrammarRule {
            name: r#"refinement_product"#.to_string(),
            body: GrammarElement::Sequence { elements: vec![
                GrammarElement::RuleReference { name: r#"refinement_unary"#.to_string() },
                GrammarElement::Repetition { element: Box::new(GrammarElement::Sequence { elements: vec![
                        GrammarElement::TokenReference { name: r#"STAR"#.to_string() },
                        GrammarElement::RuleReference { name: r#"refinement_unary"#.to_string() },
                    ] }) },
            ] },
            line_number: 95,
        },
        GrammarRule {
            name: r#"refinement_unary"#.to_string(),
            body: GrammarElement::Alternation { choices: vec![
                GrammarElement::Sequence { elements: vec![
                    GrammarElement::Group { element: Box::new(GrammarElement::Alternation { choices: vec![
                            GrammarElement::Literal { value: r#"not"#.to_string() },
                            GrammarElement::TokenReference { name: r#"MINUS"#.to_string() },
                        ] }) },
                    GrammarElement::RuleReference { name: r#"refinement_unary"#.to_string() },
                ] },
                GrammarElement::RuleReference { name: r#"refinement_primary"#.to_string() },
            ] },
            line_number: 96,
        },
        GrammarRule {
            name: r#"refinement_primary"#.to_string(),
            body: GrammarElement::Alternation { choices: vec![
                GrammarElement::RuleReference { name: r#"literal"#.to_string() },
                GrammarElement::TokenReference { name: r#"TEXT_LITERAL"#.to_string() },
                GrammarElement::RuleReference { name: r#"refinement_list"#.to_string() },
                GrammarElement::RuleReference { name: r#"refinement_reference"#.to_string() },
                GrammarElement::Sequence { elements: vec![
                    GrammarElement::TokenReference { name: r#"LPAREN"#.to_string() },
                    GrammarElement::RuleReference { name: r#"refinement_expression"#.to_string() },
                    GrammarElement::TokenReference { name: r#"RPAREN"#.to_string() },
                ] },
            ] },
            line_number: 97,
        },
        GrammarRule {
            name: r#"refinement_list"#.to_string(),
            body: GrammarElement::Sequence { elements: vec![
                GrammarElement::TokenReference { name: r#"LBRACKET"#.to_string() },
                GrammarElement::Optional { element: Box::new(GrammarElement::RuleReference { name: r#"refinement_arguments"#.to_string() }) },
                GrammarElement::TokenReference { name: r#"RBRACKET"#.to_string() },
            ] },
            line_number: 98,
        },
        GrammarRule {
            name: r#"refinement_reference"#.to_string(),
            body: GrammarElement::Sequence { elements: vec![
                GrammarElement::RuleReference { name: r#"qualified_name"#.to_string() },
                GrammarElement::Optional { element: Box::new(GrammarElement::Sequence { elements: vec![
                        GrammarElement::Optional { element: Box::new(GrammarElement::Sequence { elements: vec![
                                GrammarElement::TokenReference { name: r#"LT"#.to_string() },
                                GrammarElement::RuleReference { name: r#"widths"#.to_string() },
                                GrammarElement::TokenReference { name: r#"GT"#.to_string() },
                            ] }) },
                        GrammarElement::TokenReference { name: r#"LPAREN"#.to_string() },
                        GrammarElement::Optional { element: Box::new(GrammarElement::RuleReference { name: r#"refinement_arguments"#.to_string() }) },
                        GrammarElement::TokenReference { name: r#"RPAREN"#.to_string() },
                    ] }) },
            ] },
            line_number: 99,
        },
        GrammarRule {
            name: r#"refinement_arguments"#.to_string(),
            body: GrammarElement::Sequence { elements: vec![
                GrammarElement::RuleReference { name: r#"refinement_expression"#.to_string() },
                GrammarElement::Repetition { element: Box::new(GrammarElement::Sequence { elements: vec![
                        GrammarElement::TokenReference { name: r#"COMMA"#.to_string() },
                        GrammarElement::RuleReference { name: r#"refinement_expression"#.to_string() },
                    ] }) },
            ] },
            line_number: 100,
        },
        GrammarRule {
            name: r#"profile_clause"#.to_string(),
            body: GrammarElement::Sequence { elements: vec![
                GrammarElement::Literal { value: r#"profile"#.to_string() },
                GrammarElement::TokenReference { name: r#"NAME"#.to_string() },
            ] },
            line_number: 102,
        },
        GrammarRule {
            name: r#"declaration"#.to_string(),
            body: GrammarElement::Alternation { choices: vec![
                GrammarElement::RuleReference { name: r#"model_declaration"#.to_string() },
                GrammarElement::RuleReference { name: r#"error_declaration"#.to_string() },
                GrammarElement::RuleReference { name: r#"operation"#.to_string() },
                GrammarElement::RuleReference { name: r#"example"#.to_string() },
                GrammarElement::RuleReference { name: r#"claim"#.to_string() },
                GrammarElement::RuleReference { name: r#"assumptions"#.to_string() },
                GrammarElement::RuleReference { name: r#"labels"#.to_string() },
                GrammarElement::RuleReference { name: r#"input"#.to_string() },
                GrammarElement::RuleReference { name: r#"bound"#.to_string() },
            ] },
            line_number: 103,
        },
        GrammarRule {
            name: r#"model_declaration"#.to_string(),
            body: GrammarElement::Sequence { elements: vec![
                GrammarElement::Literal { value: r#"model"#.to_string() },
                GrammarElement::TokenReference { name: r#"NAME"#.to_string() },
                GrammarElement::Group { element: Box::new(GrammarElement::Alternation { choices: vec![
                        GrammarElement::Sequence { elements: vec![
                            GrammarElement::TokenReference { name: r#"EQUALS"#.to_string() },
                            GrammarElement::RuleReference { name: r#"type"#.to_string() },
                            GrammarElement::TokenReference { name: r#"NEWLINE"#.to_string() },
                        ] },
                        GrammarElement::Sequence { elements: vec![
                            GrammarElement::TokenReference { name: r#"LPAREN"#.to_string() },
                            GrammarElement::Optional { element: Box::new(GrammarElement::RuleReference { name: r#"parameters"#.to_string() }) },
                            GrammarElement::TokenReference { name: r#"RPAREN"#.to_string() },
                            GrammarElement::TokenReference { name: r#"ARROW"#.to_string() },
                            GrammarElement::RuleReference { name: r#"type"#.to_string() },
                            GrammarElement::TokenReference { name: r#"EQUALS"#.to_string() },
                            GrammarElement::RuleReference { name: r#"expression"#.to_string() },
                            GrammarElement::TokenReference { name: r#"NEWLINE"#.to_string() },
                        ] },
                    ] }) },
            ] },
            line_number: 105,
        },
        GrammarRule {
            name: r#"error_declaration"#.to_string(),
            body: GrammarElement::Sequence { elements: vec![
                GrammarElement::Literal { value: r#"error"#.to_string() },
                GrammarElement::TokenReference { name: r#"NAME"#.to_string() },
                GrammarElement::TokenReference { name: r#"EQUALS"#.to_string() },
                GrammarElement::TokenReference { name: r#"NAME"#.to_string() },
                GrammarElement::Repetition { element: Box::new(GrammarElement::Sequence { elements: vec![
                        GrammarElement::TokenReference { name: r#"PIPE"#.to_string() },
                        GrammarElement::TokenReference { name: r#"NAME"#.to_string() },
                    ] }) },
                GrammarElement::TokenReference { name: r#"NEWLINE"#.to_string() },
            ] },
            line_number: 106,
        },
        GrammarRule {
            name: r#"operation"#.to_string(),
            body: GrammarElement::Sequence { elements: vec![
                GrammarElement::Literal { value: r#"op"#.to_string() },
                GrammarElement::TokenReference { name: r#"NAME"#.to_string() },
                GrammarElement::Optional { element: Box::new(GrammarElement::Sequence { elements: vec![
                        GrammarElement::TokenReference { name: r#"LT"#.to_string() },
                        GrammarElement::RuleReference { name: r#"static_parameters"#.to_string() },
                        GrammarElement::TokenReference { name: r#"GT"#.to_string() },
                    ] }) },
                GrammarElement::TokenReference { name: r#"LPAREN"#.to_string() },
                GrammarElement::Optional { element: Box::new(GrammarElement::RuleReference { name: r#"parameters"#.to_string() }) },
                GrammarElement::TokenReference { name: r#"RPAREN"#.to_string() },
                GrammarElement::TokenReference { name: r#"ARROW"#.to_string() },
                GrammarElement::RuleReference { name: r#"type"#.to_string() },
                GrammarElement::Optional { element: Box::new(GrammarElement::Literal { value: r#"fresh"#.to_string() }) },
                GrammarElement::TokenReference { name: r#"NEWLINE"#.to_string() },
            ] },
            line_number: 107,
        },
        GrammarRule {
            name: r#"static_parameters"#.to_string(),
            body: GrammarElement::Sequence { elements: vec![
                GrammarElement::TokenReference { name: r#"NAME"#.to_string() },
                GrammarElement::TokenReference { name: r#"COLON"#.to_string() },
                GrammarElement::Literal { value: r#"Nat"#.to_string() },
                GrammarElement::Repetition { element: Box::new(GrammarElement::Sequence { elements: vec![
                        GrammarElement::TokenReference { name: r#"COMMA"#.to_string() },
                        GrammarElement::TokenReference { name: r#"NAME"#.to_string() },
                        GrammarElement::TokenReference { name: r#"COLON"#.to_string() },
                        GrammarElement::Literal { value: r#"Nat"#.to_string() },
                    ] }) },
            ] },
            line_number: 108,
        },
        GrammarRule {
            name: r#"parameters"#.to_string(),
            body: GrammarElement::Sequence { elements: vec![
                GrammarElement::RuleReference { name: r#"parameter"#.to_string() },
                GrammarElement::Repetition { element: Box::new(GrammarElement::Sequence { elements: vec![
                        GrammarElement::TokenReference { name: r#"COMMA"#.to_string() },
                        GrammarElement::RuleReference { name: r#"parameter"#.to_string() },
                    ] }) },
            ] },
            line_number: 109,
        },
        GrammarRule {
            name: r#"parameter"#.to_string(),
            body: GrammarElement::Sequence { elements: vec![
                GrammarElement::TokenReference { name: r#"NAME"#.to_string() },
                GrammarElement::TokenReference { name: r#"COLON"#.to_string() },
                GrammarElement::RuleReference { name: r#"type"#.to_string() },
                GrammarElement::Optional { element: Box::new(GrammarElement::Sequence { elements: vec![
                        GrammarElement::TokenReference { name: r#"PIPE"#.to_string() },
                        GrammarElement::RuleReference { name: r#"expression"#.to_string() },
                    ] }) },
            ] },
            line_number: 110,
        },
        GrammarRule {
            name: r#"type"#.to_string(),
            body: GrammarElement::Alternation { choices: vec![
                GrammarElement::Sequence { elements: vec![
                    GrammarElement::Literal { value: r#"Bytes"#.to_string() },
                    GrammarElement::Optional { element: Box::new(GrammarElement::Sequence { elements: vec![
                            GrammarElement::TokenReference { name: r#"LT"#.to_string() },
                            GrammarElement::RuleReference { name: r#"width"#.to_string() },
                            GrammarElement::TokenReference { name: r#"GT"#.to_string() },
                        ] }) },
                ] },
                GrammarElement::Sequence { elements: vec![
                    GrammarElement::Literal { value: r#"List"#.to_string() },
                    GrammarElement::TokenReference { name: r#"LT"#.to_string() },
                    GrammarElement::RuleReference { name: r#"type"#.to_string() },
                    GrammarElement::TokenReference { name: r#"GT"#.to_string() },
                ] },
                GrammarElement::Sequence { elements: vec![
                    GrammarElement::Literal { value: r#"Option"#.to_string() },
                    GrammarElement::TokenReference { name: r#"LT"#.to_string() },
                    GrammarElement::RuleReference { name: r#"type"#.to_string() },
                    GrammarElement::TokenReference { name: r#"GT"#.to_string() },
                ] },
                GrammarElement::Sequence { elements: vec![
                    GrammarElement::Literal { value: r#"Result"#.to_string() },
                    GrammarElement::TokenReference { name: r#"LT"#.to_string() },
                    GrammarElement::RuleReference { name: r#"type"#.to_string() },
                    GrammarElement::TokenReference { name: r#"COMMA"#.to_string() },
                    GrammarElement::TokenReference { name: r#"NAME"#.to_string() },
                    GrammarElement::TokenReference { name: r#"GT"#.to_string() },
                ] },
                GrammarElement::TokenReference { name: r#"NAME"#.to_string() },
            ] },
            line_number: 111,
        },
        GrammarRule {
            name: r#"width"#.to_string(),
            body: GrammarElement::Alternation { choices: vec![
                GrammarElement::TokenReference { name: r#"INT"#.to_string() },
                GrammarElement::TokenReference { name: r#"NAME"#.to_string() },
            ] },
            line_number: 112,
        },
        GrammarRule {
            name: r#"example"#.to_string(),
            body: GrammarElement::Sequence { elements: vec![
                GrammarElement::Literal { value: r#"example"#.to_string() },
                GrammarElement::TokenReference { name: r#"NAME"#.to_string() },
                GrammarElement::TokenReference { name: r#"COLON"#.to_string() },
                GrammarElement::TokenReference { name: r#"NEWLINE"#.to_string() },
                GrammarElement::TokenReference { name: r#"INDENT"#.to_string() },
                GrammarElement::RuleReference { name: r#"expression"#.to_string() },
                GrammarElement::TokenReference { name: r#"NEWLINE"#.to_string() },
                GrammarElement::TokenReference { name: r#"DEDENT"#.to_string() },
            ] },
            line_number: 114,
        },
        GrammarRule {
            name: r#"claim"#.to_string(),
            body: GrammarElement::Sequence { elements: vec![
                GrammarElement::Literal { value: r#"claim"#.to_string() },
                GrammarElement::TokenReference { name: r#"NAME"#.to_string() },
                GrammarElement::TokenReference { name: r#"COLON"#.to_string() },
                GrammarElement::TokenReference { name: r#"NEWLINE"#.to_string() },
                GrammarElement::TokenReference { name: r#"INDENT"#.to_string() },
                GrammarElement::RuleReference { name: r#"expression"#.to_string() },
                GrammarElement::TokenReference { name: r#"NEWLINE"#.to_string() },
                GrammarElement::TokenReference { name: r#"DEDENT"#.to_string() },
            ] },
            line_number: 115,
        },
        GrammarRule {
            name: r#"assumptions"#.to_string(),
            body: GrammarElement::Sequence { elements: vec![
                GrammarElement::Literal { value: r#"assume"#.to_string() },
                GrammarElement::Group { element: Box::new(GrammarElement::Alternation { choices: vec![
                        GrammarElement::Sequence { elements: vec![
                            GrammarElement::Literal { value: r#"platform"#.to_string() },
                            GrammarElement::TokenReference { name: r#"COLON"#.to_string() },
                            GrammarElement::TokenReference { name: r#"NEWLINE"#.to_string() },
                            GrammarElement::TokenReference { name: r#"INDENT"#.to_string() },
                            GrammarElement::RuleReference { name: r#"platform_rows"#.to_string() },
                            GrammarElement::TokenReference { name: r#"DEDENT"#.to_string() },
                        ] },
                        GrammarElement::Sequence { elements: vec![
                            GrammarElement::Literal { value: r#"environment"#.to_string() },
                            GrammarElement::TokenReference { name: r#"COLON"#.to_string() },
                            GrammarElement::TokenReference { name: r#"NEWLINE"#.to_string() },
                            GrammarElement::TokenReference { name: r#"INDENT"#.to_string() },
                            GrammarElement::RuleReference { name: r#"environment_rows"#.to_string() },
                            GrammarElement::TokenReference { name: r#"DEDENT"#.to_string() },
                        ] },
                    ] }) },
            ] },
            line_number: 116,
        },
        GrammarRule {
            name: r#"platform_rows"#.to_string(),
            body: GrammarElement::Alternation { choices: vec![
                GrammarElement::Sequence { elements: vec![
                    GrammarElement::Literal { value: r#"none"#.to_string() },
                    GrammarElement::TokenReference { name: r#"NEWLINE"#.to_string() },
                ] },
                GrammarElement::Sequence { elements: vec![
                    GrammarElement::RuleReference { name: r#"platform_row"#.to_string() },
                    GrammarElement::Repetition { element: Box::new(GrammarElement::RuleReference { name: r#"platform_row"#.to_string() }) },
                ] },
            ] },
            line_number: 117,
        },
        GrammarRule {
            name: r#"platform_row"#.to_string(),
            body: GrammarElement::Sequence { elements: vec![
                GrammarElement::RuleReference { name: r#"qualified_name"#.to_string() },
                GrammarElement::TokenReference { name: r#"NEWLINE"#.to_string() },
            ] },
            line_number: 118,
        },
        GrammarRule {
            name: r#"environment_rows"#.to_string(),
            body: GrammarElement::Alternation { choices: vec![
                GrammarElement::Sequence { elements: vec![
                    GrammarElement::Literal { value: r#"none"#.to_string() },
                    GrammarElement::TokenReference { name: r#"NEWLINE"#.to_string() },
                ] },
                GrammarElement::Sequence { elements: vec![
                    GrammarElement::RuleReference { name: r#"environment_row"#.to_string() },
                    GrammarElement::Repetition { element: Box::new(GrammarElement::RuleReference { name: r#"environment_row"#.to_string() }) },
                ] },
            ] },
            line_number: 119,
        },
        GrammarRule {
            name: r#"environment_row"#.to_string(),
            body: GrammarElement::Sequence { elements: vec![
                GrammarElement::TokenReference { name: r#"NAME"#.to_string() },
                GrammarElement::TokenReference { name: r#"COLON"#.to_string() },
                GrammarElement::RuleReference { name: r#"expression"#.to_string() },
                GrammarElement::TokenReference { name: r#"NEWLINE"#.to_string() },
            ] },
            line_number: 120,
        },
        GrammarRule {
            name: r#"labels"#.to_string(),
            body: GrammarElement::Sequence { elements: vec![
                GrammarElement::Literal { value: r#"labels"#.to_string() },
                GrammarElement::TokenReference { name: r#"NAME"#.to_string() },
                GrammarElement::TokenReference { name: r#"COLON"#.to_string() },
                GrammarElement::TokenReference { name: r#"NEWLINE"#.to_string() },
                GrammarElement::TokenReference { name: r#"INDENT"#.to_string() },
                GrammarElement::RuleReference { name: r#"label_row"#.to_string() },
                GrammarElement::Repetition { element: Box::new(GrammarElement::RuleReference { name: r#"label_row"#.to_string() }) },
                GrammarElement::TokenReference { name: r#"DEDENT"#.to_string() },
            ] },
            line_number: 121,
        },
        GrammarRule {
            name: r#"label_row"#.to_string(),
            body: GrammarElement::Sequence { elements: vec![
                GrammarElement::RuleReference { name: r#"qualified_name"#.to_string() },
                GrammarElement::Group { element: Box::new(GrammarElement::Alternation { choices: vec![
                        GrammarElement::Literal { value: r#"public"#.to_string() },
                        GrammarElement::Literal { value: r#"secret"#.to_string() },
                    ] }) },
                GrammarElement::TokenReference { name: r#"NEWLINE"#.to_string() },
            ] },
            line_number: 122,
        },
        GrammarRule {
            name: r#"input"#.to_string(),
            body: GrammarElement::Sequence { elements: vec![
                GrammarElement::Literal { value: r#"input"#.to_string() },
                GrammarElement::TokenReference { name: r#"QNAME"#.to_string() },
                GrammarElement::TokenReference { name: r#"COLON"#.to_string() },
                GrammarElement::TokenReference { name: r#"NEWLINE"#.to_string() },
                GrammarElement::TokenReference { name: r#"INDENT"#.to_string() },
                GrammarElement::Literal { value: r#"hostile"#.to_string() },
                GrammarElement::TokenReference { name: r#"NEWLINE"#.to_string() },
                GrammarElement::Repetition { element: Box::new(GrammarElement::RuleReference { name: r#"rejection"#.to_string() }) },
                GrammarElement::Literal { value: r#"ensures"#.to_string() },
                GrammarElement::TokenReference { name: r#"NAME"#.to_string() },
                GrammarElement::Repetition { element: Box::new(GrammarElement::Sequence { elements: vec![
                        GrammarElement::TokenReference { name: r#"COMMA"#.to_string() },
                        GrammarElement::TokenReference { name: r#"NAME"#.to_string() },
                    ] }) },
                GrammarElement::TokenReference { name: r#"NEWLINE"#.to_string() },
                GrammarElement::TokenReference { name: r#"DEDENT"#.to_string() },
            ] },
            line_number: 123,
        },
        GrammarRule {
            name: r#"rejection"#.to_string(),
            body: GrammarElement::Sequence { elements: vec![
                GrammarElement::Literal { value: r#"rejects"#.to_string() },
                GrammarElement::RuleReference { name: r#"expression"#.to_string() },
                GrammarElement::Literal { value: r#"with"#.to_string() },
                GrammarElement::TokenReference { name: r#"QNAME"#.to_string() },
                GrammarElement::TokenReference { name: r#"NEWLINE"#.to_string() },
            ] },
            line_number: 124,
        },
        GrammarRule {
            name: r#"bound"#.to_string(),
            body: GrammarElement::Sequence { elements: vec![
                GrammarElement::Literal { value: r#"bound"#.to_string() },
                GrammarElement::TokenReference { name: r#"NAME"#.to_string() },
                GrammarElement::TokenReference { name: r#"COLON"#.to_string() },
                GrammarElement::TokenReference { name: r#"NEWLINE"#.to_string() },
                GrammarElement::TokenReference { name: r#"INDENT"#.to_string() },
                GrammarElement::RuleReference { name: r#"bound_row"#.to_string() },
                GrammarElement::Repetition { element: Box::new(GrammarElement::RuleReference { name: r#"bound_row"#.to_string() }) },
                GrammarElement::TokenReference { name: r#"DEDENT"#.to_string() },
            ] },
            line_number: 125,
        },
        GrammarRule {
            name: r#"bound_row"#.to_string(),
            body: GrammarElement::Sequence { elements: vec![
                GrammarElement::TokenReference { name: r#"NAME"#.to_string() },
                GrammarElement::TokenReference { name: r#"LE"#.to_string() },
                GrammarElement::RuleReference { name: r#"expression"#.to_string() },
                GrammarElement::TokenReference { name: r#"NEWLINE"#.to_string() },
            ] },
            line_number: 126,
        },
        GrammarRule {
            name: r#"expression"#.to_string(),
            body: GrammarElement::Alternation { choices: vec![
                GrammarElement::RuleReference { name: r#"quantified"#.to_string() },
                GrammarElement::RuleReference { name: r#"conditional"#.to_string() },
                GrammarElement::RuleReference { name: r#"match_expression"#.to_string() },
                GrammarElement::RuleReference { name: r#"implication"#.to_string() },
            ] },
            line_number: 128,
        },
        GrammarRule {
            name: r#"quantified"#.to_string(),
            body: GrammarElement::Sequence { elements: vec![
                GrammarElement::Group { element: Box::new(GrammarElement::Alternation { choices: vec![
                        GrammarElement::Literal { value: r#"forall"#.to_string() },
                        GrammarElement::Literal { value: r#"exists"#.to_string() },
                    ] }) },
                GrammarElement::RuleReference { name: r#"binders"#.to_string() },
                GrammarElement::AdjacencyPredicate { predicate: grammar_tools::parser_grammar::AdjacencyPredicate::SpaceAfterNext },
                GrammarElement::TokenReference { name: r#"DOT"#.to_string() },
                GrammarElement::RuleReference { name: r#"expression"#.to_string() },
            ] },
            line_number: 129,
        },
        GrammarRule {
            name: r#"binders"#.to_string(),
            body: GrammarElement::Sequence { elements: vec![
                GrammarElement::RuleReference { name: r#"parameter"#.to_string() },
                GrammarElement::Repetition { element: Box::new(GrammarElement::Sequence { elements: vec![
                        GrammarElement::TokenReference { name: r#"COMMA"#.to_string() },
                        GrammarElement::RuleReference { name: r#"parameter"#.to_string() },
                    ] }) },
            ] },
            line_number: 130,
        },
        GrammarRule {
            name: r#"conditional"#.to_string(),
            body: GrammarElement::Sequence { elements: vec![
                GrammarElement::Literal { value: r#"if"#.to_string() },
                GrammarElement::RuleReference { name: r#"expression"#.to_string() },
                GrammarElement::Literal { value: r#"then"#.to_string() },
                GrammarElement::RuleReference { name: r#"expression"#.to_string() },
                GrammarElement::Literal { value: r#"else"#.to_string() },
                GrammarElement::RuleReference { name: r#"expression"#.to_string() },
            ] },
            line_number: 131,
        },
        GrammarRule {
            name: r#"match_expression"#.to_string(),
            body: GrammarElement::Sequence { elements: vec![
                GrammarElement::Literal { value: r#"match"#.to_string() },
                GrammarElement::RuleReference { name: r#"expression"#.to_string() },
                GrammarElement::Literal { value: r#"with"#.to_string() },
                GrammarElement::RuleReference { name: r#"match_arm"#.to_string() },
                GrammarElement::Repetition { element: Box::new(GrammarElement::Sequence { elements: vec![
                        GrammarElement::TokenReference { name: r#"PIPE"#.to_string() },
                        GrammarElement::RuleReference { name: r#"match_arm"#.to_string() },
                    ] }) },
            ] },
            line_number: 132,
        },
        GrammarRule {
            name: r#"match_arm"#.to_string(),
            body: GrammarElement::Sequence { elements: vec![
                GrammarElement::RuleReference { name: r#"pattern"#.to_string() },
                GrammarElement::TokenReference { name: r#"ARROW"#.to_string() },
                GrammarElement::RuleReference { name: r#"expression"#.to_string() },
            ] },
            line_number: 133,
        },
        GrammarRule {
            name: r#"pattern"#.to_string(),
            body: GrammarElement::Alternation { choices: vec![
                GrammarElement::Literal { value: r#"None"#.to_string() },
                GrammarElement::Sequence { elements: vec![
                    GrammarElement::Literal { value: r#"Some"#.to_string() },
                    GrammarElement::TokenReference { name: r#"LPAREN"#.to_string() },
                    GrammarElement::TokenReference { name: r#"NAME"#.to_string() },
                    GrammarElement::TokenReference { name: r#"RPAREN"#.to_string() },
                ] },
                GrammarElement::Sequence { elements: vec![
                    GrammarElement::Literal { value: r#"Ok"#.to_string() },
                    GrammarElement::TokenReference { name: r#"LPAREN"#.to_string() },
                    GrammarElement::TokenReference { name: r#"NAME"#.to_string() },
                    GrammarElement::TokenReference { name: r#"RPAREN"#.to_string() },
                ] },
                GrammarElement::Sequence { elements: vec![
                    GrammarElement::Literal { value: r#"Err"#.to_string() },
                    GrammarElement::TokenReference { name: r#"LPAREN"#.to_string() },
                    GrammarElement::TokenReference { name: r#"NAME"#.to_string() },
                    GrammarElement::TokenReference { name: r#"RPAREN"#.to_string() },
                ] },
            ] },
            line_number: 134,
        },
        GrammarRule {
            name: r#"implication"#.to_string(),
            body: GrammarElement::Sequence { elements: vec![
                GrammarElement::RuleReference { name: r#"disjunction"#.to_string() },
                GrammarElement::Optional { element: Box::new(GrammarElement::Sequence { elements: vec![
                        GrammarElement::TokenReference { name: r#"IMPLIES"#.to_string() },
                        GrammarElement::RuleReference { name: r#"expression"#.to_string() },
                    ] }) },
            ] },
            line_number: 135,
        },
        GrammarRule {
            name: r#"disjunction"#.to_string(),
            body: GrammarElement::Sequence { elements: vec![
                GrammarElement::RuleReference { name: r#"conjunction"#.to_string() },
                GrammarElement::Repetition { element: Box::new(GrammarElement::Sequence { elements: vec![
                        GrammarElement::Literal { value: r#"or"#.to_string() },
                        GrammarElement::RuleReference { name: r#"conjunction"#.to_string() },
                    ] }) },
            ] },
            line_number: 136,
        },
        GrammarRule {
            name: r#"conjunction"#.to_string(),
            body: GrammarElement::Sequence { elements: vec![
                GrammarElement::RuleReference { name: r#"comparison"#.to_string() },
                GrammarElement::Repetition { element: Box::new(GrammarElement::Sequence { elements: vec![
                        GrammarElement::Literal { value: r#"and"#.to_string() },
                        GrammarElement::RuleReference { name: r#"comparison"#.to_string() },
                    ] }) },
            ] },
            line_number: 137,
        },
        GrammarRule {
            name: r#"comparison"#.to_string(),
            body: GrammarElement::Sequence { elements: vec![
                GrammarElement::RuleReference { name: r#"sum"#.to_string() },
                GrammarElement::Optional { element: Box::new(GrammarElement::Sequence { elements: vec![
                        GrammarElement::RuleReference { name: r#"comparison_operator"#.to_string() },
                        GrammarElement::RuleReference { name: r#"sum"#.to_string() },
                    ] }) },
            ] },
            line_number: 138,
        },
        GrammarRule {
            name: r#"comparison_operator"#.to_string(),
            body: GrammarElement::Alternation { choices: vec![
                GrammarElement::TokenReference { name: r#"EQEQ"#.to_string() },
                GrammarElement::TokenReference { name: r#"NOTEQ"#.to_string() },
                GrammarElement::TokenReference { name: r#"LT"#.to_string() },
                GrammarElement::TokenReference { name: r#"GT"#.to_string() },
                GrammarElement::TokenReference { name: r#"LE"#.to_string() },
                GrammarElement::TokenReference { name: r#"GE"#.to_string() },
            ] },
            line_number: 139,
        },
        GrammarRule {
            name: r#"sum"#.to_string(),
            body: GrammarElement::Sequence { elements: vec![
                GrammarElement::RuleReference { name: r#"product"#.to_string() },
                GrammarElement::Repetition { element: Box::new(GrammarElement::Sequence { elements: vec![
                        GrammarElement::Group { element: Box::new(GrammarElement::Alternation { choices: vec![
                                GrammarElement::TokenReference { name: r#"PLUS"#.to_string() },
                                GrammarElement::TokenReference { name: r#"MINUS"#.to_string() },
                            ] }) },
                        GrammarElement::RuleReference { name: r#"product"#.to_string() },
                    ] }) },
            ] },
            line_number: 140,
        },
        GrammarRule {
            name: r#"product"#.to_string(),
            body: GrammarElement::Sequence { elements: vec![
                GrammarElement::RuleReference { name: r#"unary"#.to_string() },
                GrammarElement::Repetition { element: Box::new(GrammarElement::Sequence { elements: vec![
                        GrammarElement::TokenReference { name: r#"STAR"#.to_string() },
                        GrammarElement::RuleReference { name: r#"unary"#.to_string() },
                    ] }) },
            ] },
            line_number: 141,
        },
        GrammarRule {
            name: r#"unary"#.to_string(),
            body: GrammarElement::Alternation { choices: vec![
                GrammarElement::Sequence { elements: vec![
                    GrammarElement::Group { element: Box::new(GrammarElement::Alternation { choices: vec![
                            GrammarElement::Literal { value: r#"not"#.to_string() },
                            GrammarElement::TokenReference { name: r#"MINUS"#.to_string() },
                        ] }) },
                    GrammarElement::RuleReference { name: r#"unary"#.to_string() },
                ] },
                GrammarElement::RuleReference { name: r#"primary"#.to_string() },
            ] },
            line_number: 142,
        },
        GrammarRule {
            name: r#"primary"#.to_string(),
            body: GrammarElement::Alternation { choices: vec![
                GrammarElement::RuleReference { name: r#"literal"#.to_string() },
                GrammarElement::RuleReference { name: r#"list_literal"#.to_string() },
                GrammarElement::RuleReference { name: r#"reference"#.to_string() },
                GrammarElement::Sequence { elements: vec![
                    GrammarElement::TokenReference { name: r#"LPAREN"#.to_string() },
                    GrammarElement::RuleReference { name: r#"expression"#.to_string() },
                    GrammarElement::TokenReference { name: r#"RPAREN"#.to_string() },
                ] },
            ] },
            line_number: 143,
        },
        GrammarRule {
            name: r#"literal"#.to_string(),
            body: GrammarElement::Alternation { choices: vec![
                GrammarElement::Literal { value: r#"true"#.to_string() },
                GrammarElement::Literal { value: r#"false"#.to_string() },
                GrammarElement::TokenReference { name: r#"U64_LITERAL"#.to_string() },
                GrammarElement::TokenReference { name: r#"U8_LITERAL"#.to_string() },
                GrammarElement::TokenReference { name: r#"U16_LITERAL"#.to_string() },
                GrammarElement::TokenReference { name: r#"U32_LITERAL"#.to_string() },
                GrammarElement::TokenReference { name: r#"I8_LITERAL"#.to_string() },
                GrammarElement::TokenReference { name: r#"I16_LITERAL"#.to_string() },
                GrammarElement::TokenReference { name: r#"I32_LITERAL"#.to_string() },
                GrammarElement::TokenReference { name: r#"I64_LITERAL"#.to_string() },
                GrammarElement::TokenReference { name: r#"HEX_LITERAL"#.to_string() },
                GrammarElement::TokenReference { name: r#"BYTES_LITERAL"#.to_string() },
                GrammarElement::TokenReference { name: r#"INT"#.to_string() },
            ] },
            line_number: 144,
        },
        GrammarRule {
            name: r#"list_literal"#.to_string(),
            body: GrammarElement::Sequence { elements: vec![
                GrammarElement::TokenReference { name: r#"LBRACKET"#.to_string() },
                GrammarElement::Optional { element: Box::new(GrammarElement::Sequence { elements: vec![
                        GrammarElement::RuleReference { name: r#"expression"#.to_string() },
                        GrammarElement::Repetition { element: Box::new(GrammarElement::Sequence { elements: vec![
                                GrammarElement::TokenReference { name: r#"COMMA"#.to_string() },
                                GrammarElement::RuleReference { name: r#"expression"#.to_string() },
                            ] }) },
                    ] }) },
                GrammarElement::TokenReference { name: r#"RBRACKET"#.to_string() },
            ] },
            line_number: 145,
        },
        GrammarRule {
            name: r#"reference"#.to_string(),
            body: GrammarElement::Sequence { elements: vec![
                GrammarElement::RuleReference { name: r#"qualified_name"#.to_string() },
                GrammarElement::Optional { element: Box::new(GrammarElement::Sequence { elements: vec![
                        GrammarElement::TokenReference { name: r#"LT"#.to_string() },
                        GrammarElement::RuleReference { name: r#"widths"#.to_string() },
                        GrammarElement::TokenReference { name: r#"GT"#.to_string() },
                    ] }) },
                GrammarElement::Optional { element: Box::new(GrammarElement::Sequence { elements: vec![
                        GrammarElement::TokenReference { name: r#"LPAREN"#.to_string() },
                        GrammarElement::Optional { element: Box::new(GrammarElement::Sequence { elements: vec![
                                GrammarElement::RuleReference { name: r#"expression"#.to_string() },
                                GrammarElement::Repetition { element: Box::new(GrammarElement::Sequence { elements: vec![
                                        GrammarElement::TokenReference { name: r#"COMMA"#.to_string() },
                                        GrammarElement::RuleReference { name: r#"expression"#.to_string() },
                                    ] }) },
                            ] }) },
                        GrammarElement::TokenReference { name: r#"RPAREN"#.to_string() },
                    ] }) },
            ] },
            line_number: 146,
        },
        GrammarRule {
            name: r#"qualified_name"#.to_string(),
            body: GrammarElement::Alternation { choices: vec![
                GrammarElement::TokenReference { name: r#"QNAME"#.to_string() },
                GrammarElement::TokenReference { name: r#"NAME"#.to_string() },
            ] },
            line_number: 147,
        },
        GrammarRule {
            name: r#"widths"#.to_string(),
            body: GrammarElement::Sequence { elements: vec![
                GrammarElement::RuleReference { name: r#"width"#.to_string() },
                GrammarElement::Repetition { element: Box::new(GrammarElement::Sequence { elements: vec![
                        GrammarElement::TokenReference { name: r#"COMMA"#.to_string() },
                        GrammarElement::RuleReference { name: r#"width"#.to_string() },
                    ] }) },
            ] },
            line_number: 148,
        },
    ],
        version: 0,
    }
}
