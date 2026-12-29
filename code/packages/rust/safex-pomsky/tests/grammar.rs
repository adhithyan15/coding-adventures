//! Canonical projections and independently authored values, never generated
//! expected results from the frontend under test. No files/processes at runtime.
use coding_adventures_sha256::sha256_hex;
use grammar_tools::{
    compiler::{compile_parser_grammar, compile_token_grammar},
    cross_validator::cross_validate,
    parser_grammar::{parse_parser_grammar, validate_parser_grammar},
    token_grammar::{parse_token_grammar, validate_token_grammar},
};
use safex_pomsky::{parse, SourceLimits, PROFILE, UPSTREAM_COMMIT};

const TOKENS: &str = include_str!("../../../../grammars/pomsky/pomsky.tokens");
const GRAMMAR: &str = include_str!("../../../../grammars/pomsky/pomsky.grammar");

fn fields(value: &serde_json::Value, expected: &[&str]) {
    let got: std::collections::BTreeSet<_> = value
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .collect();
    let expected: std::collections::BTreeSet<_> = expected.iter().copied().collect();
    assert_eq!(got, expected, "companion ledger schema drift");
}

#[test]
fn canonical_pair_and_native_projections_agree() {
    let tokens = parse_token_grammar(TOKENS).unwrap();
    let grammar = parse_parser_grammar(GRAMMAR).unwrap();
    assert!(validate_token_grammar(&tokens).is_empty());
    assert!(validate_parser_grammar(&grammar, None).is_empty());
    let cross = cross_validate(&tokens, &grammar);
    // OTHER deliberately has no accepting syntax rule; it retains unknown
    // punctuation for a full-input refusal rather than dropping that source.
    assert!(
        cross.iter().all(|issue| issue.contains("Warning")
            && (issue.contains("OTHER") || issue.contains("UNTERMINATED"))),
        "{cross:?}"
    );
    assert_eq!(
        compile_token_grammar(&tokens, "pomsky.tokens").trim_end(),
        include_str!("../src/_tokens.rs").trim_end()
    );
    assert_eq!(
        compile_parser_grammar(&grammar, "pomsky.grammar").trim_end(),
        include_str!("../src/_grammar.rs").trim_end()
    );
}

#[test]
fn companion_ledger_pins_sources_grammars_and_independent_expected_values() {
    let ledger: serde_json::Value =
        serde_json::from_str(include_str!("../fixtures/p0a.json")).unwrap();
    fields(
        &ledger,
        &[
            "schema_version",
            "profile",
            "upstream_commit",
            "source_evidence",
            "provenance",
            "grammars",
            "cases",
        ],
    );
    assert_eq!(ledger["schema_version"], 1);
    assert_eq!(ledger["profile"], PROFILE);
    assert_eq!(ledger["upstream_commit"], UPSTREAM_COMMIT);
    let grammars = ledger["grammars"].as_array().unwrap();
    assert_eq!(grammars.len(), 2);
    for (record, (path, source)) in grammars.iter().zip([
        ("code/grammars/pomsky/pomsky.tokens", TOKENS),
        ("code/grammars/pomsky/pomsky.grammar", GRAMMAR),
    ]) {
        fields(record, &["path", "sha256"]);
        assert_eq!(record["path"], path);
        assert_eq!(record["sha256"], sha256_hex(source.as_bytes()));
    }
    let sources = ledger["source_evidence"].as_array().unwrap();
    assert_eq!(sources.len(), 6);
    let mut source_paths = std::collections::BTreeSet::new();
    for source in sources {
        fields(source, &["path", "url", "sha256", "bytes"]);
        assert!(source_paths.insert(source["path"].as_str().unwrap()));
        assert!(source["url"].as_str().unwrap().contains(UPSTREAM_COMMIT));
        let hash = source["sha256"].as_str().unwrap();
        assert_eq!(hash.len(), 64);
        assert!(hash.bytes().all(|b| b.is_ascii_hexdigit()));
        assert!(source["bytes"].as_u64().unwrap() > 0);
    }
    let cases = ledger["cases"].as_array().unwrap();
    assert_eq!(cases.len(), 12);
    let mut ids = std::collections::BTreeSet::new();
    for case in cases {
        assert!(ids.insert(case["id"].as_str().unwrap()));
        fields(
            case,
            if case.get("error").is_some() {
                &["id", "source", "error"]
            } else {
                &["id", "source", "literals"]
            },
        );
        let result = parse(case["source"].as_str().unwrap(), &SourceLimits::default());
        if let Some(error) = case.get("error") {
            assert_eq!(
                result.unwrap_err().code,
                error.as_str().unwrap(),
                "{}",
                case["id"]
            );
        } else {
            let ast = result.unwrap();
            let expected = case["literals"].as_array().unwrap();
            assert_eq!(ast.literals.len(), expected.len());
            for (got, expected) in ast.literals.iter().zip(expected) {
                fields(expected, &["value", "span"]);
                assert_eq!(
                    got.value,
                    expected["value"].as_str().unwrap(),
                    "{}",
                    case["id"]
                );
                assert_eq!(
                    got.span,
                    expected["span"][0].as_u64().unwrap() as usize
                        ..expected["span"][1].as_u64().unwrap() as usize,
                    "{}",
                    case["id"]
                );
            }
        }
    }
}

#[test]
fn cpu_atom_grammar_and_generated_projections_are_independently_regenerated() {
    let tokens = parse_token_grammar(include_str!(
        "../../../../grammars/pomsky/pomsky-cpu.tokens"
    ))
    .unwrap();
    let grammar = parse_parser_grammar(include_str!(
        "../../../../grammars/pomsky/pomsky-cpu.grammar"
    ))
    .unwrap();
    assert!(validate_token_grammar(&tokens).is_empty());
    assert!(validate_parser_grammar(&grammar, None).is_empty());
    assert!(cross_validate(&tokens, &grammar)
        .iter()
        .all(|issue| issue.contains("Warning")
            && (issue.contains("OTHER") || issue.contains("UNTERMINATED"))));
    assert_eq!(
        compile_token_grammar(&tokens, "pomsky-cpu.tokens").trim_end(),
        include_str!("../src/_cpu_tokens.rs").trim_end()
    );
    assert_eq!(
        compile_parser_grammar(&grammar, "pomsky-cpu.grammar").trim_end(),
        include_str!("../src/_cpu_grammar.rs").trim_end()
    );
}
