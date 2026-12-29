//! SPEC36 contract, written before the implementation was first run.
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
    use Category::{AnalysisLimit, NotImplemented, Syntax, UnsupportedSemantics};
    for (source, category) in [
        ("'a'{0}", UnsupportedSemantics),
        ("'a'{257}", AnalysisLimit),
        ("'a'{02}", Syntax),
        ("'a'{+2}", NotImplemented),
        ("'a'{٢}", NotImplemented),
        ("'a'{2,2}", NotImplemented),
        ("'a'{2}{2}", NotImplemented),
        ("'a'{2} lazy", NotImplemented),
        ("''{2}", UnsupportedSemantics),
        ("'é'{2}", UnsupportedSemantics),
        ("'a\0'{2}", UnsupportedSemantics),
        ("'a\n'{2}", UnsupportedSemantics),
        ("'a'{2} #comment", NotImplemented),
        ("\u{85}'a'{2}", NotImplemented),
        ("('a'){2}", NotImplemented),
        ("['a']{2}", NotImplemented),
        ("'a' | 'b'{2}", NotImplemented),
        ("'ab'{2} 'x'", NotImplemented),
        ("'a'{65535}", AnalysisLimit),
        ("'a'{65536}", AnalysisLimit),
        ("'a'{2", Syntax),
        ("'a'{2}}", NotImplemented),
        ("'a'{2}X", NotImplemented),
    ] {
        let options = ExactLiteralOptions::default();
        assert_eq!(refusal(source, &options).category, category, "{source:?}");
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
            .all(|s| s.contains("Warning") && (s.contains("OTHER") || s.contains("UNTERMINATED"))),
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

fn refusal(source: &str, options: &ExactLiteralOptions) -> safex_pomsky::Diagnostic {
    let error = parse_exact_literal(source, options).unwrap_err();
    assert_eq!(error.profile, EXACT_LITERAL_PROFILE);
    assert!(error.span.start <= error.span.end && error.span.end <= source.len());
    assert!(source.is_char_boundary(error.span.start) && source.is_char_boundary(error.span.end));
    assert!(matches!(
        compile_exact_literal(source, options),
        Err(ExactLiteralCompileError::Frontend(ref other)) if *other == error
    ));
    assert!(error.to_string().starts_with(error.code));
    assert_eq!(
        ExactLiteralCompileError::Frontend(error.clone()).to_string(),
        error.to_string()
    );
    error
}

#[test]
fn counts_outside_the_canonical_range_have_truthful_categories() {
    let options = ExactLiteralOptions::default();
    for (source, category) in [
        ("'a'{0}", Category::UnsupportedSemantics),
        ("'a'{00}", Category::Syntax),
        ("'a'{02}", Category::Syntax),
        ("'a'{03}", Category::Syntax),
        ("'a'{257}", Category::AnalysisLimit),
        ("'a'{999}", Category::AnalysisLimit),
        ("'a'{1000}", Category::AnalysisLimit),
        ("'a'{0001}", Category::AnalysisLimit),
        ("'a'{1 0}", Category::NotImplemented),
        ("'a'{}", Category::NotImplemented),
        ("'a'{,2}", Category::NotImplemented),
        ("'a'{ -1 }", Category::NotImplemented),
    ] {
        assert_eq!(refusal(source, &options).category, category, "{source:?}");
    }
    assert_eq!(
        parse_exact_literal("'a'{256}", &options).unwrap().count(),
        256
    );
}

/// SAFEX36 section 0 allows SPACE, TAB, CR and LF around every token, so
/// spacing inside the braces is the same program; other space-like scalars are
/// not trivia here.
#[test]
fn only_the_four_trivia_bytes_may_surround_tokens() {
    let options = ExactLiteralOptions::default();
    let spaced = parse_exact_literal("'a' {\t3\r\n} ", &options).unwrap();
    assert_eq!((spaced.body(), spaced.count()), ("a", 3));
    assert_eq!(spaced.count_span(), 6..7);
    for space in ['\u{b}', '\u{c}', '\u{85}', '\u{a0}', '\u{2028}', '\u{feff}'] {
        for source in [
            format!("{space}'a'{{3}}"),
            format!("'a'{space}{{3}}"),
            format!("'a'{{{space}3}}"),
            format!("'a'{{3}}{space}"),
        ] {
            refusal(&source, &options);
        }
    }
}

#[test]
fn every_ascii_byte_is_either_a_printable_body_or_refused() {
    let options = ExactLiteralOptions::default();
    for byte in 0..=127u8 {
        let c = char::from(byte);
        let printable = (32..=126).contains(&byte);
        let cooked = match c {
            '"' | '\\' => format!("\"\\{c}\"{{2}}"),
            _ => format!("\"{c}\"{{2}}"),
        };
        for (raw, source) in [(false, cooked), (true, format!("'{c}'{{2}}"))] {
            // A raw literal cannot hold its own quote: that spells three tokens.
            if printable && !(raw && c == '\'') {
                let syntax = parse_exact_literal(&source, &options).unwrap();
                assert_eq!(syntax.body(), c.to_string(), "{source:?}");
            } else {
                refusal(&source, &options);
            }
        }
    }
    for source in ["''{1}", "\"\"{1}", "'é'{1}", "\"é\"{1}", "'a\u{7f}'{1}"] {
        assert_eq!(
            refusal(source, &options).category,
            Category::UnsupportedSemantics,
            "{source:?}"
        );
    }
}

#[test]
fn malformed_source_is_never_reported_as_an_internal_stage_refusal() {
    let options = ExactLiteralOptions::default();
    for source in [
        "",
        " ",
        "'a'",
        "{2}",
        "'a' 'b' 'c' 'd' 'e' 'f'",
        "'a'{2}{2}",
        "'a'{{2}}",
    ] {
        assert_eq!(
            refusal(source, &options).category,
            Category::NotImplemented,
            "{source:?}"
        );
    }
    // A second count is refused where it is met, before the brace balance is
    // known, just as the token ceiling is.
    for source in ["{1 2", "1 2}"] {
        assert_eq!(
            refusal(source, &options).category,
            Category::NotImplemented,
            "{source:?}"
        );
    }
    // Unbalanced or nested braces. No caller limit could admit these.
    for source in [
        "'a'{2", "'a'}2{", "'a'2}", "'a'{{2", "'a'{{{", "{{", "{{}}", "'a'{257",
    ] {
        assert_eq!(
            refusal(source, &options).category,
            Category::Syntax,
            "{source:?}"
        );
    }
}

#[test]
fn an_unterminated_quote_is_a_syntax_error_at_the_quote() {
    let options = ExactLiteralOptions::default();
    for (source, start) in [
        ("'", 0),
        ("\"", 0),
        ("'a", 0),
        ("'a{2}", 0),
        ("\"abc{2}", 0),
        ("\"abc\\\"{2}", 0),
        ("'a'{2} 'x", 7),
        ("'a' 'b' 'c' 'd' 'e' \"f", 20),
    ] {
        let error = refusal(source, &options);
        assert_eq!(error.category, Category::Syntax, "{source:?}");
        assert_eq!(error.phase, safex_pomsky::Phase::Lexing, "{source:?}");
        assert_eq!(error.span, start..source.len(), "{source:?}");
    }
}

/// `"\` repeated once made the lexer retry a failing scan at every quote. With
/// room for only the unterminated token and the end marker, any second scan
/// position would exhaust the piece budget, so this bounds the work without a
/// clock.
#[test]
fn repeated_unclosed_quotes_are_scanned_once() {
    // Every `"` after the first is escaped, so no cooked literal ever closes.
    for (prefix, pieces) in [("", 2), ("a", 3)] {
        for repeats in [1, 64, 4096, 1 << 15] {
            let source = format!("{prefix}{}", "\"\\".repeat(repeats));
            let mut options = ExactLiteralOptions::default();
            options.source.max_source_bytes = source.len();
            options.source.max_pieces = pieces;
            let error = refusal(&source, &options);
            assert_eq!(error.category, Category::Syntax, "{prefix:?} {repeats}");
            assert_eq!(error.span, prefix.len()..source.len());
        }
    }
}

/// Lexical structure of the canonical grammar over hostile inputs: the number
/// of pieces stays constant as the input grows, and the piece ceiling still
/// applies to sources that really do hold many tokens.
#[test]
fn hostile_quotes_cannot_multiply_tokens_or_pass_the_token_ceiling() {
    let grammar = grammar_tools::token_grammar::parse_token_grammar(include_str!(
        "../../../../grammars/pomsky/pomsky-exact.tokens"
    ))
    .unwrap();
    for repeats in [16, 1024, 16384] {
        let source = "\"\\".repeat(repeats);
        let tokens = lexer::grammar_lexer::GrammarLexer::new(&source, &grammar)
            .tokenize()
            .unwrap();
        assert_eq!(tokens.len(), 2);
        assert_eq!(tokens[0].value.len(), source.len());
    }
    let many = "'a'".repeat(64);
    let mut options = ExactLiteralOptions::default();
    assert_eq!(refusal(&many, &options).category, Category::NotImplemented);
    options.source.max_pieces = 64;
    assert_eq!(refusal(&many, &options).category, Category::AnalysisLimit);
}

#[test]
fn a_count_is_classified_only_inside_a_well_formed_source() {
    let options = ExactLiteralOptions::default();
    for source in [
        "0",
        "257",
        "1000",
        "02",
        "'a' 0",
        "'a' 257",
        "{0}",
        "0{'a'}",
        "'a'0{",
        "'a'{257}x",
        "'a'{0} 'b'",
        "x{1000}",
    ] {
        let category = refusal(source, &options).category;
        // Sources over the token ceiling never reach the count at all.
        assert!(
            matches!(category, Category::Syntax | Category::NotImplemented),
            "{source:?}: {category:?}"
        );
    }
    // A botched repeat count follows a `{` that opens the source or a literal.
    for source in ["{0}", "{257}", "{02}", "'a'{257"] {
        assert_eq!(
            refusal(source, &options).category,
            Category::Syntax,
            "{source:?}"
        );
    }
    for source in ["0", "257", "1000", "02", "'a' 0", "'a' 257", "0{'a'}"] {
        assert_eq!(
            refusal(source, &options).category,
            Category::NotImplemented,
            "{source:?}"
        );
    }
    // A long refused count is reported at its own span.
    let long = format!("'a'{{{}}}", "9".repeat(4096));
    let error = refusal(&long, &options);
    assert_eq!(error.category, Category::AnalysisLimit);
    assert_eq!(error.span, 4..4100);
}

/// Pomsky code points and group references hold numbers that are not repeat
/// counts. Zero-led or large spellings must be refused in the same category as
/// small ones: the difference between them is not a syntax error.
#[test]
fn a_number_outside_a_brace_does_not_change_the_category() {
    let options = ExactLiteralOptions::default();
    for source in [
        "U+41", "U+0041", "U+300", "U+12345", "::0", "::1", "::257", "::02",
    ] {
        assert_eq!(
            refusal(source, &options).category,
            Category::NotImplemented,
            "{source:?}"
        );
    }
}

/// Repeating a built-in or a variable is ordinary Pomsky outside this profile,
/// whatever the count's spelling.
#[test]
fn repeating_something_other_than_a_literal_is_unimplemented_for_any_count() {
    let options = ExactLiteralOptions::default();
    for source in [
        ".{2}", ".{0}", ".{02}", ".{300}", ".{1000}", "C{300}", "x{2}", "x{1000}",
    ] {
        assert_eq!(
            refusal(source, &options).category,
            Category::NotImplemented,
            "{source:?}"
        );
    }
}

/// The smallest value of one ledger that admits `source`; one less must be an
/// admission refusal, and the ledger must not be free.
fn threshold(source: &str, set: fn(&mut ExactLiteralOptions, usize)) -> usize {
    let at = |value| {
        let mut options = ExactLiteralOptions::default();
        set(&mut options, value);
        compile_exact_literal(source, &options)
    };
    let exact = (0..1 << 16)
        .find(|&value| at(value).is_ok())
        .expect("ledger never admitted the source");
    assert!(exact > 0, "ledger is not charged");
    match at(exact - 1) {
        Err(ExactLiteralCompileError::Frontend(error)) => {
            assert_eq!(error.category, Category::AnalysisLimit, "{error:?}")
        }
        other => panic!("expected a frontend admission refusal: {other:?}"),
    }
    exact
}

#[test]
fn every_frontend_stage_has_its_own_exact_boundary() {
    let source = "'ab'{10}";
    assert_eq!(threshold(source, |o, n| o.source.max_source_bytes = n), 8);
    // Five pieces: literal, brace, count, brace, end.
    assert_eq!(threshold(source, |o, n| o.source.max_pieces = n), 5);
    assert!(threshold(source, |o, n| o.source.max_descriptor_bytes = n) > 5);
    assert!(threshold(source, |o, n| o.source.max_coordinate_work = n) >= source.len());
    // One per piece, then each of two digits once to scan and once prepaid.
    assert_eq!(threshold(source, |o, n| o.limits.max_preparse_work = n), 9);
    assert_eq!(threshold(source, |o, n| o.limits.max_count_digits = n), 2);
    assert_eq!(threshold(source, |o, n| o.limits.max_count = n), 10);
    assert!(threshold(source, |o, n| o.source.max_parser_depth = n) <= 8);
    // Root, two edges, two rules, four edges, four tokens.
    assert_eq!(threshold(source, |o, n| o.limits.max_cst_visits = n), 13);
    assert_eq!(threshold(source, |o, n| o.limits.max_decoding_work = n), 4);
    assert_eq!(threshold(source, |o, n| o.source.max_literal_bytes = n), 2);
    assert_eq!(threshold(source, |o, n| o.limits.max_ast_nodes = n), 2);
    assert_eq!(
        threshold(source, |o, n| o.limits.max_ast_storage_bytes = n),
        138
    );
    assert_eq!(
        threshold(source, |o, n| o.limits.max_expanded_match_bytes = n),
        20
    );
    assert_eq!(threshold(source, |o, n| o.limits.max_lowering_work = n), 10);
    assert_eq!(threshold(source, |o, n| o.limits.max_ir_nodes = n), 2);
    assert_eq!(
        threshold(source, |o, n| o.limits.max_ir_storage_bytes = n),
        138
    );
}

#[test]
fn raised_limits_cannot_pass_the_hard_ceilings() {
    let mut options = ExactLiteralOptions::default();
    options.limits.max_count = usize::MAX;
    options.limits.max_count_digits = usize::MAX;
    options.limits.max_expanded_match_bytes = usize::MAX;
    options.source.max_literal_bytes = usize::MAX;
    options.source.max_source_bytes = usize::MAX;
    for source in ["'a'{257}", "'a'{0001}"] {
        assert_eq!(refusal(source, &options).category, Category::AnalysisLimit);
    }
    // 257 bytes repeated 256 times passes the 64 KiB expanded ceiling.
    let over = format!("'{}'{{256}}", "a".repeat(257));
    assert_eq!(refusal(&over, &options).category, Category::AnalysisLimit);
    let at = format!("'{}'{{256}}", "a".repeat(256));
    assert!(parse_exact_literal(&at, &options).is_ok());
}

/// Resource refusals and their usage must match a candidate written by hand,
/// so the frontend adds no hidden discount or cost at execution time.
#[test]
fn reported_resource_prefixes_match_independently_authored_ir() {
    use safex_vm::ir::{AmbiguityPolicy, Ir, MatchPolicy, ScopePolicy};
    use safex_vm::{Extent, Limits};
    let mut refused = 0;
    let mut finished = 0;
    for (scope, extent) in [
        (Scope::WholeText, Extent::WholeText),
        (Scope::AtStart, Extent::AtStart),
        (Scope::Search, Extent::Search),
    ] {
        let mut builder = Ir::new();
        let literal = builder.literal("ab");
        let root = builder.repeat(literal, 3, Some(3));
        let mut pattern = builder.finish(root, extent);
        pattern.policies.match_policy = MatchPolicy::LeftmostFirst;
        pattern.policies.ambiguity = AmbiguityPolicy::Report;
        pattern.policies.scope = ScopePolicy::Api;
        for limit in 0..96 {
            for decode in [false, true] {
                let mut vm = Limits::default();
                if decode {
                    vm.max_decode_steps = limit;
                } else {
                    vm.max_match_steps = limit;
                }
                let options = ExactLiteralOptions {
                    scope,
                    vm,
                    ..ExactLiteralOptions::default()
                };
                let compiled = compile_exact_literal("'ab'{3}", &options).unwrap();
                let authored = CheckedPattern::compile(&pattern, vm).unwrap();
                for text in ["", "ababab", "xxababab", "ababax", "abababab"] {
                    let found = compiled.checked().find_reported(text);
                    let expected = authored.find_reported(text);
                    assert_eq!(found.result, expected.result);
                    assert_eq!(found.usage, expected.usage);
                    assert_eq!(found.execution, expected.execution);
                    let boolean = compiled.checked().is_match_reported(text);
                    let expected = authored.is_match_reported(text);
                    assert_eq!(boolean.result, expected.result);
                    assert_eq!(boolean.usage, expected.usage);
                    assert_eq!(boolean.execution, expected.execution);
                    refused += usize::from(found.result.is_err());
                    finished += usize::from(found.result.is_ok());
                }
            }
        }
    }
    assert!(refused > 0 && finished > 0);
}
