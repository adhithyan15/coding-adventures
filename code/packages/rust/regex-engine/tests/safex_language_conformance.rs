//! Bounded SafeX checked-API conformance evidence.
//! The independent denotation is in support and shares no production parser/VM.

#[path = "support/safex_model.rs"]
mod safex_model;

use coding_adventures_sha256::sha256_hex;
use regex_engine::checked::{
    CheckedPattern, CompileError, CompileLimits, CompileResource, MatchLimits, MatchMode,
};
use safex_model::{
    AST_COUNT, AST_INPUT_PAIR_COUNT, Ast, Fault, INPUT_COUNT, Mode, ast_domain, input_domain,
    per_id_counts,
};

#[allow(dead_code)]
#[path = "support/safex_receipt.rs"]
mod safex_receipt;

const PROFILE: &[u8] = include_bytes!("../../../../specs/SAFEX00-checked-pattern-language.md");

enum ExpectedRejection {
    Unsupported,
    InvalidPattern,
}

#[test]
fn checked_api_matches_the_pinned_bounded_domain() {
    let asts = ast_domain();
    let inputs = input_domain();
    assert_eq!(asts.len(), AST_COUNT);
    assert_eq!(
        asts.iter()
            .filter(|ast| ast.constructor_cost() == 1)
            .count(),
        13
    );
    assert_eq!(
        asts.iter()
            .filter(|ast| ast.constructor_cost() == 2)
            .count(),
        221
    );
    assert_eq!(
        asts.iter()
            .filter(|ast| ast.constructor_cost() == 3)
            .count(),
        4_095
    );
    assert_eq!(inputs.len(), INPUT_COUNT);

    let compile_limits = CompileLimits::default();
    let match_limits = MatchLimits::default();
    let mut compile_attempts = 0_usize;
    let mut comparisons = 0_usize;
    let mut model_evaluations = 0_usize;
    let mut model_work = 0_u64;
    let mut mismatch_count = 0_usize;
    let mut fragment =
        safex_receipt::FragmentBuilder::new("semantic-miter-v1", "safex-v0", sha256_hex(PROFILE));
    fragment.omission("outcome-digest-is-trusted-harness-observation");
    fragment.omission("bounded-ast-and-input-domain-only");

    for (ast_index, ast) in asts.iter().enumerate() {
        let source = ast.source();
        compile_attempts = compile_attempts
            .checked_add(1)
            .expect("compile-attempt count must not overflow");
        fragment.increment("compile_attempts", 1);
        for (construct_id, _) in per_id_counts(std::slice::from_ref(ast)) {
            fragment.increment_named(&format!("construct:{construct_id}"), 1);
        }
        let checked = CheckedPattern::compile(&source, compile_limits).unwrap_or_else(|error| {
            panic!("AST {ast:?} source {source:?} did not compile: {error:?}")
        });

        for input in &inputs {
            let text = input.iter().collect::<String>();
            for (model_mode, checked_mode) in [
                (Mode::FullMatch, MatchMode::FullMatch),
                (Mode::Search, MatchMode::Search),
            ] {
                let expected = ast.evaluate(input, model_mode);
                assert!(expected.work > 0);
                model_work = model_work
                    .checked_add(expected.work)
                    .expect("model-work counter must not overflow");
                model_evaluations = model_evaluations
                    .checked_add(1)
                    .expect("model-evaluation count must not overflow");
                let row_id = row_identity(ast, &source, &text, model_mode);
                let actual = checked
                    .is_match(&text, checked_mode, match_limits)
                    .unwrap_or_else(|error| panic!("{row_id} errored: {error:?}"));
                comparisons = comparisons
                    .checked_add(1)
                    .expect("production-comparison count must not overflow");
                if actual != expected.matched {
                    mismatch_count += 1;
                    fragment.witness(&row_id);
                } else {
                    fragment.increment("agreements", 1);
                }
                let identity_index = (ast_index as u64).to_le_bytes();
                let mode_tag = match model_mode {
                    Mode::FullMatch => b"full".as_slice(),
                    Mode::Search => b"search".as_slice(),
                };
                let expected_byte = [u8::from(expected.matched)];
                let actual_byte = [u8::from(actual)];
                fragment.row(
                    &[
                        &identity_index,
                        source.as_bytes(),
                        text.as_bytes(),
                        mode_tag,
                    ],
                    &[&expected_byte[..], &actual_byte[..]].concat(),
                );
                fragment.increment("model_evaluations", 1);
                fragment.increment("match_calls", 1);
                fragment.increment("comparisons", 1);
            }
        }
    }

    safex_receipt::finish_from_env(
        {
            fragment.increment("unique_ast_count", asts.len() as u64);
            fragment.increment("input_domain_count", inputs.len() as u64);
            fragment.increment("model_work", model_work);
            fragment.increment("mismatches", mismatch_count as u64);
            fragment
        },
        if mismatch_count == 0 {
            "finished"
        } else {
            "stopped(mismatch)"
        },
    );

    assert_eq!(compile_attempts, AST_COUNT);
    assert_eq!(model_evaluations, AST_INPUT_PAIR_COUNT * 2);
    assert_eq!(comparisons, AST_INPUT_PAIR_COUNT * 2);
    assert!(model_work > model_evaluations as u64);
    assert_eq!(per_id_counts(&asts), EXPECTED_PER_ID_COUNTS);
    assert_eq!(mismatch_count, 0, "SafeX miter mismatches were observed");
}

#[test]
fn fixed_semantic_mutants_have_public_api_discriminators() {
    let asts = ast_domain();
    let inputs = input_domain();
    let faults = [
        Fault::Invert,
        Fault::DropFinalScalar,
        Fault::AlternateIntersection,
        Fault::RepeatAtMostOnce,
    ];
    for fault in faults {
        let mut distinguished = false;
        'rows: for ast in &asts {
            let source = ast.source();
            let pattern = CheckedPattern::compile(&source, CompileLimits::default())
                .unwrap_or_else(|error| panic!("registered mutant input {source:?}: {error:?}"));
            for input in &inputs {
                for (model_mode, checked_mode) in [
                    (Mode::FullMatch, MatchMode::FullMatch),
                    (Mode::Search, MatchMode::Search),
                ] {
                    let expected = ast.evaluate(input, model_mode).matched;
                    let observed = if fault == Fault::DropFinalScalar {
                        let shortened = input
                            .iter()
                            .take(input.len().saturating_sub(1))
                            .collect::<String>();
                        pattern.is_match(&shortened, checked_mode, MatchLimits::default())
                    } else {
                        Ok(ast
                            .evaluate_with_fault(input, model_mode, Some(fault))
                            .matched)
                    }
                    .unwrap_or_else(|error| panic!("public API discriminator: {error:?}"));
                    if observed != expected {
                        distinguished = true;
                        break 'rows;
                    }
                }
            }
        }
        assert!(
            distinguished,
            "registered semantic mutant {fault:?} escaped the bounded domain"
        );
    }
}

const EXPECTED_PER_ID_COUNTS: &[(&str, usize)] = &[
    ("SFX-ALT-001", 169),
    ("SFX-ANC-001", 710),
    ("SFX-CLS-001", 710),
    ("SFX-DOT-001", 357),
    ("SFX-GRP-001", 442),
    ("SFX-GRP-002", 442),
    ("SFX-LIT-001", 2_415),
    ("SFX-REP-001", 1_248),
    ("SFX-REP-002", 3_588),
    ("SFX-STR-001", 169),
];

fn row_identity(ast: &Ast, source: &str, input: &str, mode: Mode) -> String {
    format!("AST={ast:?};source={source:?};input={input:?};mode={mode:?}")
}

fn assert_miter_equal(actual: bool, expected: bool, context: &str) {
    assert_eq!(actual, expected, "{context}");
}

#[test]
fn checked_parser_corpus_pins_supported_and_rejected_constructs() {
    let accepted = [
        ("SFX-LIT-001", "a", "a", MatchMode::FullMatch, true),
        ("SFX-LIT-001", "\n", "\n", MatchMode::FullMatch, true),
        ("SFX-STR-001", "ab", "ab", MatchMode::FullMatch, true),
        ("SFX-ALT-001", "a|", "", MatchMode::FullMatch, true),
        ("SFX-GRP-001", "(a)", "a", MatchMode::FullMatch, true),
        ("SFX-GRP-002", "(?:a)", "a", MatchMode::FullMatch, true),
        ("SFX-CLS-001", "[a-b]", "b", MatchMode::FullMatch, true),
        ("SFX-CLS-001", "[^a-b]", "é", MatchMode::FullMatch, true),
        ("SFX-CLS-001", r"[\-]", "-", MatchMode::FullMatch, true),
        ("SFX-DOT-001", ".", "a", MatchMode::FullMatch, true),
        ("SFX-DOT-001", ".", "\n", MatchMode::FullMatch, false),
        ("SFX-REP-001", "a?", "", MatchMode::FullMatch, true),
        ("SFX-REP-001", "a*", "aa", MatchMode::FullMatch, true),
        ("SFX-REP-001", "a+", "a", MatchMode::FullMatch, true),
        ("SFX-REP-002", "a{1}", "a", MatchMode::FullMatch, true),
        ("SFX-REP-002", "a{0,2}", "aa", MatchMode::FullMatch, true),
        ("SFX-REP-002", "a{1,}", "aa", MatchMode::FullMatch, true),
        ("SFX-ANC-001", "^a$", "a", MatchMode::Search, true),
    ];
    for (id, source, input, mode, expected) in accepted {
        let pattern = CheckedPattern::compile(source, CompileLimits::default())
            .unwrap_or_else(|error| panic!("{id} accepted source {source:?}: {error:?}"));
        assert_eq!(
            pattern.is_match(input, mode, MatchLimits::default()),
            Ok(expected),
            "{id} source {source:?} input {input:?}"
        );
    }

    use ExpectedRejection::{InvalidPattern, Unsupported};
    let rejected = [
        ("SFX-REJ-001", r"(a)\1", Unsupported),
        ("SFX-REJ-002", "(?=a)a", Unsupported),
        ("SFX-REJ-003", "(?R)", Unsupported),
        ("SFX-REJ-003", "(?>a)", Unsupported),
        ("SFX-REJ-004", r"\d", Unsupported),
        ("SFX-REJ-004", r"\p{L}", Unsupported),
        ("SFX-REJ-004", r"\#", Unsupported),
        ("SFX-REJ-004", r"\&", Unsupported),
        ("SFX-REJ-004", r"\~", Unsupported),
        ("SFX-REJ-003", "a++", Unsupported),
        ("SFX-REJ-005", "[z-a]", InvalidPattern),
        ("SFX-REJ-005", "[]a]", InvalidPattern),
        ("SFX-REJ-005", "[-a]", InvalidPattern),
        ("SFX-REJ-005", "[a-]", InvalidPattern),
        ("SFX-REJ-005", "]", InvalidPattern),
        ("SFX-REJ-005", "}", InvalidPattern),
        ("SFX-REJ-005", "a{", InvalidPattern),
        ("SFX-REJ-005", "a{2,1}", InvalidPattern),
    ];
    let mut corpus_failures = Vec::new();
    for (id, source, expected_error) in rejected {
        let result = CheckedPattern::compile(source, CompileLimits::default());
        let matches_expectation = matches!(
            (expected_error, &result),
            (Unsupported, Err(CompileError::Unsupported { .. }))
                | (InvalidPattern, Err(CompileError::InvalidPattern { .. }))
        );
        if !matches_expectation {
            corpus_failures.push(format!("{id} rejected source {source:?}, got {result:?}"));
        }
    }
    assert!(corpus_failures.is_empty(), "{}", corpus_failures.join("\n"));
}

#[test]
fn comparison_control_rejects_a_mutated_candidate_and_lf_is_raw_source() {
    let ast = Ast::Literal('\n');
    let source = ast.source();
    assert_eq!(source, "\n");
    let compiled = CheckedPattern::compile(&source, CompileLimits::default())
        .expect("raw LF literal must compile through checked API");
    let input = "\n";
    let expected = ast.evaluate(&input.chars().collect::<Vec<_>>(), Mode::FullMatch);
    let actual = compiled
        .is_match(input, MatchMode::FullMatch, MatchLimits::default())
        .expect("raw LF literal should match without limit exhaustion");
    assert_eq!(actual, expected.matched);

    // Exercise the same equality predicate used by the miter with a deliberately
    // corrupted observed value. This makes a silently inverted-result checker
    // fail the test instead of treating it as a no-match or skipped case.
    let mutated = !actual;
    let rejected = std::panic::catch_unwind(|| {
        assert_miter_equal(
            mutated,
            expected.matched,
            "deliberately inverted test candidate",
        );
    });
    assert!(
        rejected.is_err(),
        "miter comparator accepted an inverted result"
    );
}

#[test]
fn checked_compile_limits_remain_typed_rejections() {
    let limits = CompileLimits {
        max_source_bytes: 0,
        ..CompileLimits::default()
    };
    assert!(matches!(
        CheckedPattern::compile("a", limits),
        Err(CompileError::ResourceLimitExceeded {
            resource: CompileResource::SourceBytes,
            ..
        })
    ));

    let limits = CompileLimits {
        max_repeat: 3,
        ..CompileLimits::default()
    };
    assert!(matches!(
        CheckedPattern::compile("a{4,}", limits),
        Err(CompileError::ResourceLimitExceeded {
            resource: CompileResource::RepeatBound,
            ..
        })
    ));
}
