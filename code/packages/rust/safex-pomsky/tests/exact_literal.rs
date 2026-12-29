//! Test-first SPEC36 contract. Not executed while local build admission is held.
use safex_pomsky::{
    compile, compile_choices, compile_exact_literal, parse, parse_exact_literal,
    translate_exact_literal, Category, ChoiceOptions, ExactLiteralCompileError,
    ExactLiteralOptions, Options, Scope, SourceLimits, EXACT_LITERAL_PROFILE,
};
use safex_vm::{ir::CaseMode, CheckedPattern, NodeKind};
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
                        NodeKind::Literal { text, case: CaseMode::Exact } if text == "ab"));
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

fn fixture_span(value: &serde_json::Value, text: &str) -> Option<Range<usize>> {
    if value.is_null() {
        return None;
    }
    let pair = value
        .as_array()
        .expect("span must be null or exact two-integer array");
    assert_eq!(pair.len(), 2);
    let start = usize::try_from(pair[0].as_u64().expect("unsigned start")).unwrap();
    let end = usize::try_from(pair[1].as_u64().expect("unsigned end")).unwrap();
    assert!(start < end && end <= text.len());
    assert!(text.is_char_boundary(start) && text.is_char_boundary(end));
    Some(start..end)
}
fn fields(value: &serde_json::Value, expected: &[&str]) {
    let actual: std::collections::BTreeSet<_> = value
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .collect();
    assert_eq!(actual, expected.iter().copied().collect());
}
#[test]
fn official_finite_observations_are_not_frontend_translation() {
    let fixture: serde_json::Value =
        serde_json::from_str(include_str!("../fixtures/exact-count-observations.json")).unwrap();
    fields(
        &fixture,
        &[
            "schema_version",
            "profile",
            "upstream_commit",
            "rust_regex_version",
            "regex_automata_version",
            "source_count",
            "eligible_count",
            "excluded_count",
            "text_observations",
            "scope_cells",
            "cases",
            "limits",
        ],
    );
    assert_eq!(fixture["schema_version"], 1);
    assert_eq!(fixture["source_count"], 48);
    assert_eq!(fixture["eligible_count"], 36);
    assert_eq!(fixture["excluded_count"], 12);
    assert_eq!(fixture["text_observations"], 282);
    assert_eq!(fixture["scope_cells"], 846);
    assert_eq!(fixture["profile"], EXACT_LITERAL_PROFILE);
    assert_eq!(fixture["upstream_commit"], safex_pomsky::UPSTREAM_COMMIT);
    let cases = fixture.get("cases").unwrap().as_array().unwrap();
    assert_eq!(cases.len(), 48);
    let (
        mut cells,
        mut texts,
        mut eligible,
        mut excluded,
        mut successes,
        mut refusals,
        mut excluded_success,
    ) = (0, 0, 0, 0, 0, 0, 0);
    let mut ids = std::collections::BTreeSet::new();
    for (index, case) in cases.iter().enumerate() {
        assert_eq!(case["id"], format!("case-{:03}", index + 1));
        assert!(ids.insert(case["id"].as_str().unwrap()));
        let source = case.get("source").unwrap().as_str().unwrap();
        let yes = case.get("profile_eligible").unwrap().as_bool().unwrap();
        let success = case
            .get("official_compiler_success")
            .unwrap()
            .as_bool()
            .unwrap();
        assert_eq!(
            case.get("official_status").unwrap().as_i64().unwrap(),
            if success { 0 } else { 1 }
        );
        let mut keys = vec![
            "id",
            "source",
            "profile_eligible",
            "official_compiler_success",
            "official_status",
        ];
        keys.push(if success {
            "official_rust_regex"
        } else {
            "official_error_codes"
        });
        if success {
            successes += 1;
            assert!(!case["official_rust_regex"].as_str().unwrap().is_empty() || !yes);
        } else {
            refusals += 1;
            assert!(!case["official_error_codes"].as_array().unwrap().is_empty());
        }
        if !yes {
            excluded += 1;
            excluded_success += usize::from(success);
            keys.push("exclusion");
            fields(case, &keys);
            assert!(case["exclusion"].as_str().is_some());
            assert!(compile_exact_literal(source, &ExactLiteralOptions::default()).is_err());
            continue;
        }
        eligible += 1;
        assert!(success);
        keys.extend(["decoded_body", "count", "quoting", "observations"]);
        fields(case, &keys);
        let body = case["decoded_body"].as_str().unwrap();
        let count = usize::try_from(case["count"].as_u64().unwrap()).unwrap();
        assert!((1..=256).contains(&count));
        assert!(!body.is_empty());
        let literal = match case["quoting"].as_str().unwrap() {
            "raw" => format!("'{body}'"),
            "cooked" => format!("\"{}\"", body.replace('\\', "\\\\").replace('"', "\\\"")),
            _ => panic!("unknown quoting"),
        };
        assert_eq!(source, format!("{literal}{{{count}}}"));
        let observations = case["observations"].as_array().unwrap();
        assert!((1..=16).contains(&observations.len()));
        texts += observations.len();
        for scope in [Scope::AtStart, Scope::WholeText, Scope::Search] {
            let options = ExactLiteralOptions {
                scope,
                ..ExactLiteralOptions::default()
            };
            let syntax = parse_exact_literal(source, &options).unwrap();
            assert_eq!(syntax.body(), body);
            assert_eq!(syntax.count() as usize, count);
            let pattern = compile_exact_literal(source, &options).unwrap();
            let name = match scope {
                Scope::AtStart => "at_start",
                Scope::WholeText => "whole_text",
                Scope::Search => "search",
            };
            for observation in observations {
                fields(observation, &["text", "spans"]);
                let text = observation["text"].as_str().unwrap();
                fields(&observation["spans"], &["at_start", "whole_text", "search"]);
                let span = fixture_span(
                    observation
                        .get("spans")
                        .unwrap()
                        .get(name)
                        .expect("required scope"),
                    text,
                );
                assert_eq!(model(body.as_bytes(), count, text.as_bytes(), scope), span);
                assert_eq!(pattern.find(text).unwrap(), span);
                assert_eq!(pattern.is_match(text).unwrap(), span.is_some());
                cells += 1;
            }
        }
    }
    assert_eq!(
        (
            eligible,
            excluded,
            successes,
            refusals,
            excluded_success,
            texts,
            cells
        ),
        (36, 12, 43, 5, 7, 282, 846)
    );
}
#[test]
fn malformed_owned_fixture_spans_cannot_become_misses() {
    for value in [
        serde_json::json!({}),
        serde_json::json!(false),
        serde_json::json!([0]),
        serde_json::json!([0, 1, 2]),
        serde_json::json!([-1, 1]),
        serde_json::json!([0, 9]),
    ] {
        assert!(std::panic::catch_unwind(|| fixture_span(&value, "a")).is_err());
    }
}
#[test]
fn count_scan_and_later_cst_correlation_are_both_prepaid() {
    let mut options = ExactLiteralOptions::default();
    options.limits.max_preparse_work = 7;
    assert!(parse_exact_literal("'a'{1}", &options).is_ok());
    options.limits.max_preparse_work = 6;
    assert!(parse_exact_literal("'a'{1}", &options).is_err());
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

#[test]
fn malformed_written_input_keeps_typed_source_diagnostics() {
    for (source, category, phase, span) in [
        (
            r#""\n"{2}"#,
            Category::Syntax,
            safex_pomsky::Phase::Decoding,
            0..4,
        ),
        (
            "'a'{2",
            Category::Syntax,
            safex_pomsky::Phase::Parsing,
            0..5,
        ),
        (
            "'a'1 2",
            Category::NotImplemented,
            safex_pomsky::Phase::Parsing,
            5..6,
        ),
    ] {
        let error = parse_exact_literal(source, &ExactLiteralOptions::default()).unwrap_err();
        assert_eq!(error.category, category);
        assert_eq!(error.phase, phase);
        assert_eq!(error.span, span);
        assert!(
            source.is_char_boundary(error.span.start) && source.is_char_boundary(error.span.end)
        );
    }
}

#[test]
fn exact_grammar_projections_regenerate_byte_identically() {
    use grammar_tools::compiler::{compile_parser_grammar, compile_token_grammar};
    let tokens = grammar_tools::token_grammar::parse_token_grammar(include_str!(
        "../../../../grammars/pomsky/pomsky-exact.tokens"
    ))
    .unwrap();
    let grammar = grammar_tools::parser_grammar::parse_parser_grammar(include_str!(
        "../../../../grammars/pomsky/pomsky-exact.grammar"
    ))
    .unwrap();
    // No trimming: the checked-in files are the compiler's bytes.
    assert_eq!(
        compile_token_grammar(&tokens, "pomsky-exact.tokens"),
        include_str!("../src/_exact_tokens.rs")
    );
    assert_eq!(
        compile_parser_grammar(&grammar, "pomsky-exact.grammar"),
        include_str!("../src/_exact_grammar.rs")
    );
}
