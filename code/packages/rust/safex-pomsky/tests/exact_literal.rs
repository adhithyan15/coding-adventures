//! Test-first SPEC36 contract. Not executed while local build admission is held.
use safex_pomsky::{
    compile, compile_choices, compile_exact_literal, parse, parse_exact_literal,
    translate_exact_literal, Category, ChoiceOptions, ExactLiteralCompileError,
    ExactLiteralOptions, Options, Scope, SourceLimits, EXACT_LITERAL_PROFILE,
};
use safex_vm::{CheckedPattern, NodeKind};
use std::ops::Range;

// Independent byte repetition model: no frontend tree, lowered IR or regex.
fn model(body: &[u8], count: usize, text: &[u8], scope: Scope) -> Option<Range<usize>> {
    assert!(!body.is_empty() && count > 0 && count <= 256);
    let width = body.len().checked_mul(count).unwrap();
    let equal = |at: usize| {
        at.checked_add(width).is_some_and(|end| end <= text.len())
            && (0..width).all(|j| text[at + j] == body[j % body.len()])
    };
    match scope {
        Scope::WholeText => (width == text.len() && equal(0)).then_some(0..width),
        Scope::AtStart => equal(0).then_some(0..width),
        Scope::Search => (0..=text.len())
            .find(|&at| equal(at))
            .map(|at| at..at + width),
    }
}

#[test]
fn new_profile_keeps_original_body_count_and_spans() {
    let syntax = parse_exact_literal("'ab'{2}", &ExactLiteralOptions::default()).unwrap();
    assert_eq!(syntax.profile(), EXACT_LITERAL_PROFILE);
    assert_eq!(syntax.body(), "ab");
    assert_eq!(syntax.count(), 2);
    assert_eq!(syntax.literal_span(), 0..4);
    assert_eq!(syntax.count_span(), 5..6);
    assert_eq!(syntax.span(), 0..7);
    assert_eq!(
        parse_exact_literal(" \t'ab'\r\n{2} ", &ExactLiteralOptions::default())
            .unwrap()
            .body(),
        "ab"
    );
    assert_eq!(
        parse_exact_literal(r#""a\"b"{2}"#, &ExactLiteralOptions::default())
            .unwrap()
            .body(),
        "a\"b"
    );
}

#[test]
fn literal_child_and_exact_repeat_survive_translation_even_at_one() {
    for count in [1, 2, 256] {
        let candidate =
            translate_exact_literal(&format!("'ab'{{{count}}}"), &ExactLiteralOptions::default())
                .unwrap();
        assert_eq!(candidate.profile, EXACT_LITERAL_PROFILE);
        assert_eq!(candidate.pattern.nodes.len(), 2);
        let root = &candidate.pattern.nodes[candidate.pattern.root.0];
        let child = match root.kind {
            NodeKind::Repeat {
                child,
                min,
                max,
                lazy,
            } => {
                assert_eq!(min, count);
                assert_eq!(max, Some(count));
                assert!(!lazy);
                child
            }
            ref other => panic!("repeat erased or rewritten: {other:?}"),
        };
        assert!(matches!(&candidate.pattern.nodes[child.0].kind,
                        NodeKind::Literal { text } if text == "ab"));
        CheckedPattern::compile(&candidate.pattern, safex_vm::Limits::default()).unwrap();
    }
}

#[test]
fn whole_literal_binding_and_selected_scope_match_independent_model() {
    for scope in [Scope::WholeText, Scope::AtStart, Scope::Search] {
        let options = ExactLiteralOptions {
            scope,
            ..ExactLiteralOptions::default()
        };
        for (body, count) in [("a", 1), ("ab", 2), ("a b", 3), ("abcd", 8)] {
            let source = format!("'{body}'{{{count}}}");
            let compiled = compile_exact_literal(&source, &options).unwrap();
            for text in ["", "a", "abb", "abab", "xabab", "ababx", "abcdabcd"] {
                let expected = model(body.as_bytes(), count, text.as_bytes(), scope);
                assert_eq!(
                    compiled.find(text).unwrap(),
                    expected,
                    "{source} {scope:?} {text:?}"
                );
                assert_eq!(compiled.is_match(text).unwrap(), expected.is_some());
                let direct =
                    CheckedPattern::compile(&compiled.translation().pattern, options.vm).unwrap();
                assert_eq!(
                    compiled.checked().find_with_usage(text),
                    direct.find_with_usage(text)
                );
                assert_eq!(
                    compiled.checked().is_match_with_usage(text),
                    direct.is_match_with_usage(text)
                );
            }
        }
    }
}

#[test]
fn excluded_counts_bodies_trivia_and_structure_are_never_silently_accepted() {
    for source in [
        "'a'{0}",
        "'a'{257}",
        "'a'{02}",
        "'a'{+2}",
        "'a'{٢}",
        "'a'{2,2}",
        "'a'{2}{2}",
        "'a'{2} lazy",
        "''{2}",
        "'é'{2}",
        "'a\0'{2}",
        "'a\n'{2}",
        "'a'{2} #comment",
        "\u{85}'a'{2}",
        "('a'){2}",
        "['a']{2}",
        "'a' | 'b'{2}",
        "'ab'{2} 'x'",
        "'a'{65535}",
        "'a'{65536}",
        "'a'{2",
        "'a'{2}}",
        "'a'{2}X",
    ] {
        assert!(
            parse_exact_literal(source, &ExactLiteralOptions::default()).is_err(),
            "{source:?}"
        );
        assert!(compile_exact_literal(source, &ExactLiteralOptions::default()).is_err());
    }
}

#[test]
fn whole_candidate_translation_work_and_logical_storage_have_exact_boundaries() {
    // L=2: two walks at L+3 each =10 work; logical IR storage L+136=138.
    let mut options = ExactLiteralOptions::default();
    options.limits.max_lowering_work = 10;
    options.limits.max_ir_storage_bytes = 138;
    assert!(translate_exact_literal("'ab'{2}", &options).is_ok());
    options.limits.max_lowering_work = 9;
    assert!(translate_exact_literal("'ab'{2}", &options).is_err());
    options.limits.max_lowering_work = 10;
    options.limits.max_ir_storage_bytes = 137;
    assert!(translate_exact_literal("'ab'{2}", &options).is_err());
}

#[test]
fn independent_count_product_source_and_core_limits_remain_mandatory() {
    let mut options = ExactLiteralOptions::default();
    options.limits.max_count = 1;
    assert_eq!(
        parse_exact_literal("'ab'{2}", &options)
            .unwrap_err()
            .category,
        Category::AnalysisLimit
    );
    options.limits.max_count = 2;
    options.limits.max_expanded_match_bytes = 3;
    assert!(parse_exact_literal("'ab'{2}", &options).is_err());
    options.limits.max_expanded_match_bytes = 4;
    assert!(parse_exact_literal("'ab'{2}", &options).is_ok());
    options.source.max_source_bytes = 6;
    assert!(parse_exact_literal("'ab'{2}", &options).is_err());
    options.source.max_source_bytes = 7;
    options.vm.max_repeat = 1;
    assert!(matches!(
        compile_exact_literal("'ab'{2}", &options),
        Err(ExactLiteralCompileError::Core(_))
    ));
}

#[test]
fn decoding_work_is_separate_from_literal_bytes_and_lowering() {
    let mut options = ExactLiteralOptions::default();
    options.limits.max_decoding_work = 4;
    assert!(parse_exact_literal("'ab'{2}", &options).is_ok());
    options.limits.max_decoding_work = 3;
    assert!(parse_exact_literal("'ab'{2}", &options).is_err());
    options.limits.max_decoding_work = 0;
    assert!(parse_exact_literal("'a'{1}", &options).is_err());
    options.limits.max_decoding_work = 7;
    assert!(parse_exact_literal(r#""a\\b"{2}"#, &options).is_ok());
    options.limits.max_decoding_work = 6;
    assert!(parse_exact_literal(r#""a\\b"{2}"#, &options).is_err());
}

#[test]
fn escaped_source_width_does_not_overcharge_exact_decoded_ast_storage() {
    // Cooked a-backslash-b: R4,L3. AST storage139, decoding7.
    let mut options = ExactLiteralOptions::default();
    options.limits.max_decoding_work = 7;
    options.limits.max_ast_storage_bytes = 139;
    assert!(parse_exact_literal(r#""a\\b"{2}"#, &options).is_ok());
    options.limits.max_ast_storage_bytes = 138;
    assert!(parse_exact_literal(r#""a\\b"{2}"#, &options).is_err());
    options.limits.max_ast_storage_bytes = 139;
    options.limits.max_decoding_work = 6;
    assert!(parse_exact_literal(r#""a\\b"{2}"#, &options).is_err());
    // Raw has identical decoded storage but R=L3, so decode6 suffices.
    assert!(parse_exact_literal(r"'a\b'{2}", &options).is_ok());
}

#[test]
fn nonascii_refusal_diagnostics_never_split_utf8_source() {
    for source in ["'é'{2}", "'🙂'{2}"] {
        let error = parse_exact_literal(source, &ExactLiteralOptions::default()).unwrap_err();
        assert!(error.span.start <= error.span.end && error.span.end <= source.len());
        assert!(source.is_char_boundary(error.span.start));
        assert!(source.is_char_boundary(error.span.end));
    }
}

#[test]
fn existing_profiles_do_not_gain_repeat_syntax() {
    assert!(parse("'ab'{2}", &SourceLimits::default()).is_err());
    assert!(compile("'ab'{2}", &Options::default()).is_err());
    assert!(compile_choices("'ab'{2}", &ChoiceOptions::default()).is_err());
}

#[test]
fn official_finite_observations_are_not_frontend_translation() {
    let fixture: serde_json::Value =
        serde_json::from_str(include_str!("../fixtures/exact-count-observations.json")).unwrap();
    assert_eq!(fixture["source_count"], 48);
    assert_eq!(fixture["scope_cells"], 846);
    let mut cells = 0;
    for case in fixture["cases"].as_array().unwrap() {
        let source = case["source"].as_str().unwrap();
        if !case["profile_eligible"].as_bool().unwrap() {
            assert!(compile_exact_literal(source, &ExactLiteralOptions::default()).is_err());
            continue;
        }
        for scope in [Scope::AtStart, Scope::WholeText, Scope::Search] {
            let options = ExactLiteralOptions {
                scope,
                ..ExactLiteralOptions::default()
            };
            let pattern = compile_exact_literal(source, &options).unwrap();
            let name = match scope {
                Scope::AtStart => "at_start",
                Scope::WholeText => "whole_text",
                Scope::Search => "search",
            };
            for observation in case["observations"].as_array().unwrap() {
                let text = observation["text"].as_str().unwrap();
                let expected = model(
                    case["decoded_body"].as_str().unwrap().as_bytes(),
                    case["count"].as_u64().unwrap() as usize,
                    text.as_bytes(),
                    scope,
                );
                let observed = &observation["spans"][name];
                let span = observed.as_array().map(|pair| {
                    pair[0].as_u64().unwrap() as usize..pair[1].as_u64().unwrap() as usize
                });
                assert_eq!(expected, span);
                assert_eq!(pattern.find(text).unwrap(), span);
                cells += 1;
            }
        }
    }
    assert_eq!(cells, 846);
}

#[test]
fn exact_canonical_grammar_pair_is_valid_and_unknown_tokens_stay_visible() {
    let tokens = grammar_tools::token_grammar::parse_token_grammar(include_str!(
        "../../../../grammars/pomsky/pomsky-exact.tokens"
    ))
    .unwrap();
    let grammar = grammar_tools::parser_grammar::parse_parser_grammar(include_str!(
        "../../../../grammars/pomsky/pomsky-exact.grammar"
    ))
    .unwrap();
    assert!(grammar_tools::token_grammar::validate_token_grammar(&tokens).is_empty());
    assert!(grammar_tools::parser_grammar::validate_parser_grammar(&grammar, None).is_empty());
    let issues = grammar_tools::cross_validator::cross_validate(&tokens, &grammar);
    assert!(
        issues
            .iter()
            .all(|s| s.contains("Warning") && s.contains("OTHER")),
        "{issues:?}"
    );
}
