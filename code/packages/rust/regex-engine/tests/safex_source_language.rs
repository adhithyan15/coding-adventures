//! Exhaustive SafeX source-language check over the fixed T^0..T^3 domain.
//! The grammar oracle lives in support and is independent of production code.

#[path = "support/safex_model.rs"]
#[allow(dead_code)]
mod safex_model;
#[path = "support/safex_source.rs"]
mod safex_source;

use coding_adventures_sha256::sha256_hex;
use regex_engine::checked::{CheckedPattern, CompileError, CompileLimits, MatchLimits, MatchMode};
use safex_model::{Mode, input_domain};
use safex_source::{Ast, ParseError, Reject, Resource, load_domain, recognize};
#[allow(dead_code)]
#[path = "support/safex_receipt.rs"]
mod safex_receipt;

use std::collections::BTreeMap;

const TOKEN_FIXTURE: &str = include_str!("../../../../specs/fixtures/safex-v0/source_tokens.json");

#[test]
fn independent_grammar_agrees_on_every_token_sequence() {
    let domain = load_domain(TOKEN_FIXTURE);
    assert_eq!(domain.tokens.len(), safex_source::TOKEN_COUNT);
    assert!(domain
        .tokens
        .iter()
        .any(|token| token.id == "TOK-021" && token.codepoints == [92, 92]));
    assert!(!domain.tokens.iter().any(|token| token.codepoints == [92]));
    let semantic_inputs = input_domain();
    let mut attempts = 0_usize;
    let mut unique_sources = std::collections::BTreeSet::new();
    let mut accepted = 0_usize;
    let mut unsupported = 0_usize;
    let mut invalid = 0_usize;
    let mut valid_but_resource_limited = 0_usize;
    let mut recognizer_limits = 0_usize;
    let mut compiler_comparisons = 0_usize;
    let mut semantic_comparisons = 0_usize;
    let mut rejection_counts = BTreeMap::<Reject, usize>::new();
    let mut mismatch_count = 0_usize;
    let mut mismatches = Vec::with_capacity(32);
    let mut fragment = safex_receipt::FragmentBuilder::new(
        "source-oracle-v1",
        "safex-v0",
        sha256_hex(include_bytes!(
            "../../../../specs/SAFEX00-checked-pattern-language.md"
        )),
    );
    fragment.increment("compile_resource_refusal", 0);
    fragment.increment("recognizer_resource_refusal", 0);
    fragment.omission("outcome-digest-is-trusted-harness-observation");
    fragment.omission("bounded-token-sequences-only");

    for case in &domain.cases {
        let mismatches_before = mismatch_count;
        let comparisons_before = semantic_comparisons;
        attempts = attempts.checked_add(1).expect("attempt count overflow");
        if unique_sources.insert(case.source.clone()) {
            fragment.increment("unique_sources", 1);
        }
        let identity = format!("tokens={:?};source={:?}", case.token_indices, case.source);
        let expected = recognize(&case.source);
        let result = CheckedPattern::compile(&case.source, CompileLimits::default());
        let oracle_status = match &expected {
            Ok(_) => 1_u8,
            Err(ParseError::Rejected(Reject::UnsupportedConstruct)) => 2,
            Err(ParseError::Rejected(Reject::InvalidSyntax)) => 3,
            Err(ParseError::ResourceLimit(_)) => 4,
        };
        let compile_status = match &result {
            Ok(_) => 1_u8,
            Err(CompileError::InvalidPattern { .. }) => 2,
            Err(CompileError::Unsupported { .. }) => 3,
            Err(CompileError::ResourceLimitExceeded { .. }) => 4,
            Err(CompileError::CompilerInvariant { .. }) => 5,
        };
        compiler_comparisons = compiler_comparisons
            .checked_add(1)
            .expect("compiler comparison count overflow");
        match expected {
            Ok(ast) => {
                accepted += 1;
                fragment.increment("recognized", 1);
                match result {
                    Ok(checked) => {
                        fragment.increment("compile_accepted", 1);
                        for input in &semantic_inputs {
                            let text = input.iter().collect::<String>();
                            for (model_mode, checked_mode) in [
                                (Mode::FullMatch, MatchMode::FullMatch),
                                (Mode::Search, MatchMode::Search),
                            ] {
                                let expected_match = ast.matches(input, model_mode == Mode::Search);
                                semantic_comparisons = semantic_comparisons
                                    .checked_add(1)
                                    .expect("semantic comparison count overflow");
                                match checked.is_match(&text, checked_mode, MatchLimits::default())
                                {
                                    Ok(actual) if actual == expected_match => {}
                                    Ok(actual) => record_mismatch(
                                        &mut mismatch_count,
                                        &mut mismatches,
                                        format!(
                                            "{identity}, input={text:?}, mode={checked_mode:?}: expected {expected_match}, got {actual}"
                                        ),
                                    ),
                                    Err(error) => record_mismatch(
                                        &mut mismatch_count,
                                        &mut mismatches,
                                        format!(
                                            "{identity}, input={text:?}, mode={checked_mode:?}: runtime error {error:?}"
                                        ),
                                    ),
                                }
                            }
                        }
                    }
                    Err(CompileError::ResourceLimitExceeded { resource, .. }) => {
                        valid_but_resource_limited += 1;
                        fragment.increment("compile_resource_refusal", 1);
                        record_mismatch(
                            &mut mismatch_count,
                            &mut mismatches,
                            format!(
                                "independently accepted {identity}, but compile exhausted {resource:?}"
                            ),
                        );
                    }
                    Err(error) => record_mismatch(
                        &mut mismatch_count,
                        &mut mismatches,
                        format!(
                            "independently accepted {identity}, production rejected: {error:?}"
                        ),
                    ),
                }
            }
            Err(ParseError::Rejected(expected_reject)) => {
                *rejection_counts.entry(expected_reject).or_default() += 1;
                match expected_reject {
                    Reject::UnsupportedConstruct => {
                        unsupported += 1;
                        fragment.increment("unsupported", 1);
                    }
                    Reject::InvalidSyntax => {
                        invalid += 1;
                        fragment.increment("invalid_syntax", 1);
                    }
                }
                match result {
                    Err(CompileError::Unsupported { .. })
                        if expected_reject == Reject::UnsupportedConstruct => {}
                    Err(CompileError::InvalidPattern { .. })
                        if expected_reject == Reject::InvalidSyntax => {}
                    Err(CompileError::ResourceLimitExceeded { resource, .. }) => {
                        record_mismatch(
                            &mut mismatch_count,
                            &mut mismatches,
                            format!(
                                "independent rejection {expected_reject:?} became resource limit {resource:?}: {identity}"
                            ),
                        );
                    }
                    Err(actual) => record_mismatch(
                        &mut mismatch_count,
                        &mut mismatches,
                        format!(
                            "{identity}: expected {expected_reject:?}, production returned {actual:?}"
                        ),
                    ),
                    Ok(_) => record_mismatch(
                        &mut mismatch_count,
                        &mut mismatches,
                        format!(
                            "independent rejection {expected_reject:?} accepted by production: {identity}"
                        ),
                    ),
                }
            }
            Err(ParseError::ResourceLimit(resource)) => {
                recognizer_limits += 1;
                fragment.increment("recognizer_resource_refusal", 1);
                record_mismatch(
                    &mut mismatch_count,
                    &mut mismatches,
                    format!("independent recognizer limit {resource:?} on {identity}"),
                );
            }
        }
        let token_indices = case
            .token_indices
            .iter()
            .flat_map(|index| (*index as u64).to_le_bytes())
            .collect::<Vec<_>>();
        let mismatch_delta = (mismatch_count - mismatches_before).to_le_bytes();
        let comparison_delta = (semantic_comparisons - comparisons_before).to_le_bytes();
        let observed_outcomes = [oracle_status, compile_status];
        fragment.row(
            &[&token_indices, case.source.as_bytes()],
            &[
                &observed_outcomes[..],
                &mismatch_delta[..],
                &comparison_delta[..],
            ]
            .concat(),
        );
        fragment.increment("sequence_attempts", 1);
        fragment.increment("compiler_comparisons", 1);
        if mismatch_count > mismatches_before {
            fragment.witness(&identity);
        }
    }

    fragment.increment("semantic_comparisons", semantic_comparisons as u64);
    fragment.increment("mismatches", mismatch_count as u64);
    let loop_state = if mismatch_count == 0 {
        "finished"
    } else {
        "stopped(mismatch)"
    };
    let report = fragment.report_value(loop_state);
    assert_eq!(
        report.get("row_count").and_then(serde_json::Value::as_u64),
        Some(attempts as u64)
    );
    let report_counters = report
        .get("counters")
        .and_then(serde_json::Value::as_object)
        .expect("source report counters must be an object");
    for (name, expected) in [
        ("unsupported", unsupported as u64),
        ("invalid_syntax", invalid as u64),
        ("sequence_attempts", attempts as u64),
        ("compiler_comparisons", compiler_comparisons as u64),
    ] {
        assert_eq!(
            report_counters
                .get(name)
                .and_then(serde_json::Value::as_u64),
            Some(expected),
            "source report counter {name} must match live outcomes"
        );
    }
    safex_receipt::finish_from_env(fragment, loop_state);

    assert_eq!(attempts, safex_source::SEQUENCE_ATTEMPT_COUNT);
    assert_eq!(unique_sources.len(), safex_source::UNIQUE_SOURCE_COUNT);
    assert_eq!(domain.distinct_sources, unique_sources.len());
    assert_eq!(compiler_comparisons, attempts);
    assert_eq!(accepted + unsupported + invalid, attempts);
    eprintln!(
        "SafeX source domain: attempts={attempts}, unique_sources={}, accepted={accepted}, unsupported={unsupported}, invalid={invalid}, valid_but_resource_limited={valid_but_resource_limited}, recognizer_limits={recognizer_limits}, compiler_comparisons={compiler_comparisons}, semantic_comparisons={semantic_comparisons}, rejection_counts={rejection_counts:?}",
        unique_sources.len()
    );
    assert_eq!(
        mismatch_count,
        0,
        "source-language mismatches (first {}):\n{}",
        mismatches.len(),
        mismatches.join("\n")
    );
}

fn record_mismatch(count: &mut usize, sample: &mut Vec<String>, message: String) {
    *count = count.checked_add(1).expect("mismatch count overflow");
    if sample.len() < 32 {
        sample.push(message);
    }
}

#[test]
fn escaped_literals_remain_atoms_before_every_greedy_quantifier() {
    let escaped_metacharacters = [
        '\\', '.', '^', '$', '|', '?', '*', '+', '{', '}', '(', ')', '[', ']', '-',
    ];
    let quantifiers = ["?", "*", "+", "{0}", "{0,1}", "{0,}"];
    for literal in escaped_metacharacters {
        let mut atom_source = String::new();
        atom_source.push('\\');
        atom_source.push(literal);
        for quantifier in quantifiers {
            let source = format!("{atom_source}{quantifier}");
            let compiled = CheckedPattern::compile(&source, CompileLimits::default())
                .unwrap_or_else(|error| panic!("escaped literal {source:?}: {error:?}"));
            for copies in 0..=2 {
                let input = std::iter::repeat_n(literal, copies).collect::<String>();
                let expected = match quantifier {
                    "?" | "{0,1}" => copies <= 1,
                    "*" | "{0,}" => true,
                    "+" => copies >= 1,
                    "{0}" => copies == 0,
                    _ => unreachable!(),
                };
                assert_eq!(
                    compiled.is_match(&input, MatchMode::FullMatch, MatchLimits::default()),
                    Ok(expected),
                    "source={source:?}, input={input:?}"
                );
            }
        }
    }
}

#[test]
fn class_escapes_are_single_items_and_raw_bracket_carets_follow_grammar() {
    for (source, input, expected) in [
        (r"[\-]", "-", true),
        ("[[a]", "[", true),
        ("[[a]", "a", true),
        ("[a^]", "^", true),
        ("[a^]", "a", true),
    ] {
        let parsed =
            recognize(source).unwrap_or_else(|error| panic!("expected {source:?}: {error:?}"));
        assert!(matches!(parsed, Ast::Class { .. }));
        let compiled = CheckedPattern::compile(source, CompileLimits::default())
            .unwrap_or_else(|error| panic!("expected {source:?}: {error:?}"));
        assert_eq!(
            compiled.is_match(input, MatchMode::FullMatch, MatchLimits::default()),
            Ok(expected),
            "source={source:?}, input={input:?}"
        );
    }
    for source in [r"[\--a]", "[]a]", "[-a]", "[a-]"] {
        assert_eq!(
            recognize(source),
            Err(ParseError::Rejected(Reject::InvalidSyntax)),
            "source={source:?}"
        );
    }
}

#[test]
fn directed_source_mutations_keep_independent_error_precedence() {
    let accepted = [
        &[40, 97, 41][..],
        &[40, 63, 58, 97, 41][..],
        &[97, 123, 49, 125][..],
        &[92, 46][..],
        &[91, 92, 45, 93][..],
    ];
    for codepoints in accepted {
        let source = from_codepoints(codepoints);
        assert!(recognize(&source).is_ok(), "accepted source {source:?}");
        assert!(
            CheckedPattern::compile(&source, CompileLimits::default()).is_ok(),
            "production rejected accepted source {source:?}"
        );
    }

    let invalid = [
        &[40, 97][..],
        &[97, 41][..],
        &[40, 63, 58, 97][..],
        &[97, 123, 49][..],
        &[97, 123, 49, 125, 125][..],
        &[41, 40, 63, 61, 97][..],
        &[92][..],
    ];
    for codepoints in invalid {
        let source = from_codepoints(codepoints);
        assert_eq!(
            recognize(&source),
            Err(ParseError::Rejected(Reject::InvalidSyntax)),
            "independent invalid source {source:?}"
        );
        assert!(
            matches!(
                CheckedPattern::compile(&source, CompileLimits::default()),
                Err(CompileError::InvalidPattern { .. })
            ),
            "production must use parser-first InvalidSyntax for {source:?}"
        );
    }

    let unsupported = [
        &[92, 113][..],
        &[91, 92, 113, 93][..],
        &[97, 123, 49, 125, 63][..],
        &[97, 123, 49, 125, 43][..],
        &[40, 63, 61, 97][..],
        &[40, 63, 105, 41][..],
    ];
    for codepoints in unsupported {
        let source = from_codepoints(codepoints);
        assert_eq!(
            recognize(&source),
            Err(ParseError::Rejected(Reject::UnsupportedConstruct)),
            "independent unsupported source {source:?}"
        );
        assert!(
            matches!(
                CheckedPattern::compile(&source, CompileLimits::default()),
                Err(CompileError::Unsupported { .. })
            ),
            "production must use UnsupportedConstruct for {source:?}"
        );
    }
}

fn from_codepoints(codepoints: &[u32]) -> String {
    codepoints
        .iter()
        .map(|codepoint| char::from_u32(*codepoint).expect("valid scalar in directed corpus"))
        .collect()
}

#[test]
fn recognizer_resource_limits_are_independent_and_preallocation_bounded() {
    assert_eq!(
        recognize(&"a".repeat(safex_source::MAX_SOURCE_BYTES + 1)),
        Err(ParseError::ResourceLimit(Resource::SourceBytes))
    );
    let over_nesting = format!(
        "{}a{}",
        "(".repeat(safex_source::MAX_NESTING + 1),
        ")".repeat(safex_source::MAX_NESTING + 1)
    );
    assert_eq!(
        recognize(&over_nesting),
        Err(ParseError::ResourceLimit(Resource::Nesting))
    );
}
