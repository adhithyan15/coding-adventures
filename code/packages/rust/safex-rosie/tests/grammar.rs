//! Grammar projection and independent source-ledger checks are development
//! evidence. They never invoke an upstream tool or rewrite expected values.
use coding_adventures_sha256::sha256_hex;
use grammar_tools::{
    compiler::{compile_parser_grammar, compile_token_grammar},
    cross_validator::cross_validate,
    parser_grammar::{parse_parser_grammar, validate_parser_grammar},
    token_grammar::{parse_token_grammar, validate_token_grammar},
};
use safex_rosie::{
    parse, AsciiClass, Expression, ExpressionKind, SourceLimits, PROFILE, UPSTREAM_COMMIT,
};

const TOKENS: &str = include_str!("../../../../grammars/rosie/rosie.tokens");
const GRAMMAR: &str = include_str!("../../../../grammars/rosie/rosie.grammar");

#[test]
fn canonical_pair_and_generated_native_projections_are_exact() {
    let tokens = parse_token_grammar(TOKENS).unwrap();
    let grammar = parse_parser_grammar(GRAMMAR).unwrap();
    assert!(validate_token_grammar(&tokens).is_empty());
    assert!(validate_parser_grammar(&grammar, None).is_empty());
    assert!(cross_validate(&tokens, &grammar)
        .iter()
        .all(|issue| issue.contains("Warning")
            && (issue.contains("OTHER") || issue.contains("UNTERMINATED"))));
    assert_eq!(
        compile_token_grammar(&tokens, "rosie.tokens").trim_end(),
        include_str!("../src/_tokens.rs").trim_end()
    );
    assert_eq!(
        compile_parser_grammar(&grammar, "rosie.grammar").trim_end(),
        include_str!("../src/_grammar.rs").trim_end()
    );
}

fn fields(value: &serde_json::Value, expected: &[&str]) {
    let got: std::collections::BTreeSet<_> = value
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .collect();
    assert_eq!(got, expected.iter().copied().collect());
}

fn compare(expression: &Expression, expected: &serde_json::Value) {
    assert_eq!(
        expression.span.start,
        expected["span"][0].as_u64().unwrap() as usize
    );
    assert_eq!(
        expression.span.end,
        expected["span"][1].as_u64().unwrap() as usize
    );
    match &expression.kind {
        ExpressionKind::Literal(value) => {
            fields(expected, &["value", "span"]);
            assert_eq!(value, expected["value"].as_str().unwrap());
        }
        ExpressionKind::AsciiClass(class) => match class {
            AsciiClass::List(items) => {
                fields(expected, &["list", "span"]);
                assert_eq!(serde_json::to_value(items).unwrap(), expected["list"]);
            }
            AsciiClass::Range { first, last } => {
                fields(expected, &["range", "span"]);
                assert_eq!(serde_json::json!([first, last]), expected["range"]);
            }
        },
        ExpressionKind::Choice(_) => panic!("legacy syntax must never admit choices"),
        ExpressionKind::RawGroup(children) => {
            fields(expected, &["raw", "span"]);
            let values = expected["raw"].as_array().unwrap();
            assert_eq!(children.len(), values.len());
            for (child, value) in children.iter().zip(values) {
                compare(child, value);
            }
        }
    }
}

#[test]
fn separate_companion_ledger_pins_grammar_sources_and_independent_structure() {
    let ledger: serde_json::Value =
        serde_json::from_str(include_str!("../fixtures/r0c.json")).unwrap();
    fields(
        &ledger,
        &[
            "schema_version",
            "profile",
            "upstream_commit",
            "provenance",
            "source_evidence",
            "historical_ledger_sha256",
            "grammars",
            "cases",
        ],
    );
    assert_eq!(ledger["schema_version"], 1);
    assert_eq!(ledger["profile"], PROFILE);
    assert_eq!(ledger["upstream_commit"], UPSTREAM_COMMIT);
    assert_eq!(
        ledger["historical_ledger_sha256"],
        sha256_hex(include_bytes!("../fixtures/r0a.json"))
    );
    assert_eq!(
        ledger["provenance"],
        "independently authored syntax observations; no Rosie executable run"
    );
    let grammars = ledger["grammars"].as_array().unwrap();
    assert_eq!(grammars.len(), 2);
    for (record, (path, text)) in grammars.iter().zip([
        ("code/grammars/rosie/rosie.tokens", TOKENS),
        ("code/grammars/rosie/rosie.grammar", GRAMMAR),
    ]) {
        fields(record, &["path", "sha256"]);
        assert_eq!(record["path"], path);
        assert_eq!(record["sha256"], sha256_hex(text.as_bytes()));
    }
    let evidence = ledger["source_evidence"].as_array().unwrap();
    assert_eq!(evidence.len(), 7);
    let mut paths = std::collections::BTreeSet::new();
    for source in evidence {
        fields(source, &["path", "url", "sha256", "bytes"]);
        assert!(paths.insert(source["path"].as_str().unwrap()));
        assert!(source["url"].as_str().unwrap().contains(UPSTREAM_COMMIT));
        let hash = source["sha256"].as_str().unwrap();
        assert_eq!(hash.len(), 64);
        assert!(hash.bytes().all(|byte| byte.is_ascii_hexdigit()));
        assert!(source["bytes"].as_u64().unwrap() > 0);
    }
    let cases = ledger["cases"].as_array().unwrap();
    assert_eq!(cases.len(), 27);
    let mut ids = std::collections::BTreeSet::new();
    for case in cases {
        assert!(ids.insert(case["id"].as_str().unwrap()));
        fields(
            case,
            if case.get("error").is_some() {
                &["id", "source", "error"]
            } else {
                &["id", "source", "tree"]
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
            let syntax = result.unwrap();
            assert_eq!(syntax.profile, PROFILE);
            compare(&syntax.root, &case["tree"]);
        }
    }
}
