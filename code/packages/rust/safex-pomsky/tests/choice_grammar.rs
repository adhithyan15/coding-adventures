//! The new grammar is an independent opt-in projection, not an edited P0c table.
use grammar_tools::compiler::{compile_parser_grammar, compile_token_grammar};
use grammar_tools::cross_validator::cross_validate;
use grammar_tools::parser_grammar::{parse_parser_grammar, validate_parser_grammar};
use grammar_tools::token_grammar::{parse_token_grammar, validate_token_grammar};

#[test]
fn choice_grammar_projections_regenerate_byte_identically() {
    let tokens = parse_token_grammar(include_str!(
        "../../../../grammars/pomsky/pomsky-choice.tokens"
    ))
    .unwrap();
    let grammar = parse_parser_grammar(include_str!(
        "../../../../grammars/pomsky/pomsky-choice.grammar"
    ))
    .unwrap();
    assert!(validate_token_grammar(&tokens).is_empty());
    assert!(validate_parser_grammar(&grammar, None).is_empty());
    assert!(cross_validate(&tokens, &grammar)
        .iter()
        .all(|issue| issue.contains("Warning")
            && (issue.contains("OTHER") || issue.contains("UNTERMINATED"))));
    assert_eq!(
        compile_token_grammar(&tokens, "pomsky-choice.tokens").trim_end(),
        include_str!("../src/_choice_tokens.rs").trim_end()
    );
    assert_eq!(
        compile_parser_grammar(&grammar, "pomsky-choice.grammar").trim_end(),
        include_str!("../src/_choice_grammar.rs").trim_end()
    );
}

fn fields(value: &serde_json::Value, names: &[&str]) {
    let keys: std::collections::BTreeSet<_> = value
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .collect();
    assert_eq!(keys, names.iter().copied().collect());
}
fn compare(node: &safex_pomsky::ChoiceExpression, value: &serde_json::Value) {
    use safex_pomsky::ChoiceExpressionKind as Kind;
    assert_eq!(
        serde_json::json!([node.span.start, node.span.end]),
        value["span"]
    );
    match &node.kind {
        Kind::Literal(text) => {
            fields(value, &["kind", "value", "span"]);
            assert_eq!(value["kind"], "literal");
            assert_eq!(value["value"], text.as_str());
        }
        Kind::AsciiSet(ranges) => {
            fields(value, &["kind", "ranges", "span"]);
            assert_eq!(value["kind"], "set");
            assert_eq!(value["ranges"], serde_json::to_value(ranges).unwrap());
        }
        Kind::Sequence(children) | Kind::Choice(children) => {
            fields(value, &["kind", "children", "span"]);
            assert_eq!(
                value["kind"],
                if matches!(&node.kind, Kind::Choice(_)) {
                    "choice"
                } else {
                    "sequence"
                }
            );
            let expected = value["children"].as_array().unwrap();
            assert_eq!(expected.len(), children.len());
            for (child, value) in children.iter().zip(expected) {
                compare(child, value);
            }
        }
        Kind::Group(child) => {
            fields(value, &["kind", "children", "span"]);
            assert_eq!(value["kind"], "group");
            let expected = value["children"].as_array().unwrap();
            assert_eq!(expected.len(), 1);
            compare(child, &expected[0]);
        }
    }
}
#[test]
fn independent_syntax_ledger_binds_pinned_sources_and_original_group_ranges() {
    use coding_adventures_sha256::sha256_hex;
    use safex_pomsky::{parse_choices, ChoiceOptions, CHOICE_MATCH_PROFILE, UPSTREAM_COMMIT};
    let ledger: serde_json::Value =
        serde_json::from_str(include_str!("../fixtures/p0d-syntax.json")).unwrap();
    fields(
        &ledger,
        &[
            "schema_version",
            "profile",
            "upstream_commit",
            "provenance",
            "grammars",
            "source_evidence",
            "cases",
        ],
    );
    assert_eq!(ledger["schema_version"], 1);
    assert_eq!(ledger["profile"], CHOICE_MATCH_PROFILE);
    assert_eq!(ledger["upstream_commit"], UPSTREAM_COMMIT);
    let grammars = ledger["grammars"].as_array().unwrap();
    assert_eq!(grammars.len(), 2);
    for (record, (name, text)) in grammars.iter().zip([
        (
            "pomsky-choice.tokens",
            include_str!("../../../../grammars/pomsky/pomsky-choice.tokens"),
        ),
        (
            "pomsky-choice.grammar",
            include_str!("../../../../grammars/pomsky/pomsky-choice.grammar"),
        ),
    ]) {
        fields(record, &["path", "sha256"]);
        assert_eq!(record["path"], format!("code/grammars/pomsky/{name}"));
        assert_eq!(record["sha256"], sha256_hex(text.as_bytes()));
    }
    let sources = ledger["source_evidence"].as_array().unwrap();
    assert_eq!(sources.len(), 6);
    for source in sources {
        fields(source, &["path", "url", "bytes", "sha256", "git_blob"]);
        assert!(source["url"].as_str().unwrap().contains(UPSTREAM_COMMIT));
        assert!(source["bytes"].as_u64().unwrap() > 0);
        assert_eq!(source["sha256"].as_str().unwrap().len(), 64);
    }
    let cases = ledger["cases"].as_array().unwrap();
    assert_eq!(cases.len(), 13);
    let mut ids = std::collections::BTreeSet::new();
    for case in cases {
        assert!(ids.insert(case["id"].as_str().unwrap()));
        let result = parse_choices(case["source"].as_str().unwrap(), &ChoiceOptions::default());
        if let Some(code) = case.get("error") {
            fields(case, &["id", "source", "error"]);
            assert_eq!(
                result.unwrap_err().code,
                code.as_str().unwrap(),
                "{}",
                case["id"]
            );
        } else {
            fields(case, &["id", "source", "byte_width", "tree"]);
            let syntax = result.unwrap();
            assert_eq!(
                syntax.byte_width,
                case["byte_width"].as_u64().unwrap() as usize
            );
            compare(&syntax.root, &case["tree"]);
        }
    }
}
