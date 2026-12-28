//! Independent expected values, finite standard-string semantics and separately
//! built VM IR. No official Rosie executable or frontend-derived expected text.
use safex_rosie::{compile, translate, Options, Scope, UPSTREAM_COMMIT};
use safex_vm::ir::{
    AmbiguityPolicy, CaseMode, MatchPolicy, Node, Policies, ScopePolicy, Span, IR_VERSION,
};
use safex_vm::{CheckedPattern, ExecutionMode, Extent, NodeId, NodeKind, Pattern};
use std::ops::Range;

fn model(scope: Scope, needle: &str, text: &str) -> Option<Range<usize>> {
    match scope {
        Scope::WholeText => (text == needle).then_some(0..needle.len()),
        Scope::AtStart => text.starts_with(needle).then_some(0..needle.len()),
        Scope::Search => text.find(needle).map(|start| start..start + needle.len()),
    }
}
fn independent(needle: &str, options: &Options) -> CheckedPattern {
    let mut core = CheckedPattern::compile(
        &Pattern {
            ir_version: IR_VERSION,
            extent: match options.scope {
                Scope::AtStart => Extent::AtStart,
                Scope::WholeText => Extent::WholeText,
                Scope::Search => Extent::Search,
            },
            root: NodeId(0),
            nodes: vec![Node {
                span: Span { start: 0, end: 0 },
                kind: NodeKind::Literal {
                    text: needle.into(),
                    case: CaseMode::Exact,
                },
            }],
            policies: Policies {
                match_policy: MatchPolicy::LeftmostFirst,
                ambiguity: AmbiguityPolicy::Report,
                scope: ScopePolicy::Api,
                ..Policies::default()
            },
        },
        options.vm,
    )
    .unwrap();
    core.set_execution_mode(ExecutionMode::Reference).unwrap();
    core
}

#[test]
fn closed_independent_ledger_values_and_spans_match_in_all_scopes() {
    let ledger: serde_json::Value =
        serde_json::from_str(include_str!("../fixtures/r0b-model.json")).unwrap();
    let fields = |v: &serde_json::Value, keys: &[&str]| {
        let got: std::collections::BTreeSet<_> =
            v.as_object().unwrap().keys().map(String::as_str).collect();
        assert_eq!(got, keys.iter().copied().collect());
    };
    fields(
        &ledger,
        &[
            "schema_version",
            "profile",
            "upstream_commit",
            "provenance",
            "cases",
        ],
    );
    assert_eq!(ledger["schema_version"], 1);
    // Keep the earlier observations' profile identity; the R0c frontend also
    // reruns these exact immutable literal cases without relabeling the data.
    assert_eq!(ledger["profile"], "rosie-v1.4.1-r0b-raw-literal-cpu");
    assert_eq!(ledger["upstream_commit"], UPSTREAM_COMMIT);
    assert_eq!(ledger["provenance"], "synthetic independently authored literal values and IR spans; not an upstream executable oracle");
    let cases = ledger["cases"].as_array().unwrap();
    assert_eq!(cases.len(), 6);
    let mut ids = std::collections::BTreeSet::new();
    for case in cases {
        fields(case, &["id", "source", "value", "nodes", "root"]);
        assert!(ids.insert(case["id"].as_str().unwrap()));
        let source = case["source"].as_str().unwrap();
        let value = case["value"].as_str().unwrap();
        for scope in [Scope::AtStart, Scope::WholeText, Scope::Search] {
            let options = Options {
                scope,
                ..Options::default()
            };
            let translation = translate(source, &options).unwrap();
            let expected = case["nodes"].as_array().unwrap();
            assert_eq!(translation.pattern.nodes.len(), expected.len());
            assert_eq!(
                translation.pattern.root.0,
                case["root"].as_u64().unwrap() as usize
            );
            for (node, expected) in translation.pattern.nodes.iter().zip(expected) {
                assert_eq!(
                    [node.span.start, node.span.end],
                    [
                        expected["span"][0].as_u64().unwrap() as usize,
                        expected["span"][1].as_u64().unwrap() as usize
                    ]
                );
                match &node.kind {
                    NodeKind::Literal { text, case } => {
                        fields(expected, &["text", "span"]);
                        assert_eq!(*case, CaseMode::Exact);
                        assert_eq!(text, expected["text"].as_str().unwrap());
                    }
                    NodeKind::Seq(children) => {
                        fields(expected, &["children", "span"]);
                        assert_eq!(
                            children.iter().map(|id| id.0).collect::<Vec<_>>(),
                            expected["children"]
                                .as_array()
                                .unwrap()
                                .iter()
                                .map(|id| id.as_u64().unwrap() as usize)
                                .collect::<Vec<_>>()
                        );
                    }
                    _ => panic!("unoffered IR node"),
                }
            }
            let compiled = compile(source, &options).unwrap();
            let core = independent(value, &options);
            for text in [
                String::new(),
                value.into(),
                format!("{value}!"),
                format!("x{value}"),
                format!("🙂\0{value}🙂"),
                format!("{value}\0"),
                "unrelated\r\n".into(),
            ] {
                let expected = model(scope, value, &text);
                assert_eq!(
                    compiled.find(&text).unwrap(),
                    expected,
                    "{} / {scope:?}",
                    case["id"]
                );
                assert_eq!(compiled.is_match(&text), Ok(expected.is_some()));
                assert_eq!(core.find(&text).unwrap().map(|m| m.span), expected);
            }
        }
    }
}

#[test]
fn finite_generated_utf8_inputs_and_core_query_limits_agree() {
    // A tiny Cartesian product: no random service, corpus or parser-derived
    // expected value. The source's raw nesting must still mean exactly "ab".
    let source = "{{\"a\"} \"b\"}";
    for scope in [Scope::AtStart, Scope::WholeText, Scope::Search] {
        let options = Options {
            scope,
            ..Options::default()
        };
        let compiled = compile(source, &options).unwrap();
        for a in ["", "a", "ab", "é", "🙂", "\0"] {
            for b in ["", "b", "ab", "🙂", "\0"] {
                let text = format!("{a}{b}");
                assert_eq!(compiled.find(&text).unwrap(), model(scope, "ab", &text));
            }
        }
        for limit in [0, 1, 4] {
            let options = Options {
                vm: safex_vm::Limits {
                    max_match_steps: limit,
                    ..options.vm
                },
                ..options
            };
            let compiled = compile(source, &options).unwrap();
            // Same IR is the reference for logical usage/errors: a concatenated
            // one-literal model need not have the same instruction schedule.
            let mut core =
                CheckedPattern::compile(&compiled.translation().pattern, options.vm).unwrap();
            core.set_execution_mode(ExecutionMode::Reference).unwrap();
            for text in ["ab", "xab", "🙂ab", "a", ""] {
                assert_eq!(
                    format!("{:?}", compiled.find(text)),
                    format!("{:?}", core.find(text).map(|m| m.map(|m| m.span)))
                );
            }
        }
    }
}

#[test]
fn independently_prepared_ascii_model_cells_remain_immutable() {
    use coding_adventures_sha256::sha256_hex;
    let bytes = include_bytes!("../fixtures/r0b-independent-cases.json");
    assert_eq!(
        sha256_hex(bytes),
        "2eb9ff364756cd4e18e36d08c89dc9dde04e61de35050035855a12072b822bbe"
    );
    let ledger: serde_json::Value = serde_json::from_slice(bytes).unwrap();
    let fields = |v: &serde_json::Value, keys: &[&str]| {
        let got: std::collections::BTreeSet<_> =
            v.as_object().unwrap().keys().map(String::as_str).collect();
        assert_eq!(got, keys.iter().copied().collect());
    };
    fields(
        &ledger,
        &[
            "schema_version",
            "profile",
            "scope",
            "expectations",
            "pattern_count",
            "patterns",
        ],
    );
    assert_eq!(ledger["schema_version"], 1);
    assert_eq!(ledger["profile"], "rosie-v1.4.1-r0b-literal-raw-groups");
    assert_eq!(ledger["pattern_count"], 111);
    let cases = ledger["patterns"].as_array().unwrap();
    assert_eq!(cases.len(), 111);
    let mut ids = std::collections::BTreeSet::new();
    let mut cells = 0;
    for case in cases {
        fields(case, &["id", "source", "expected_literal", "texts"]);
        assert!(ids.insert(case["id"].as_str().unwrap()));
        let source = case["source"].as_str().unwrap();
        let needle = case["expected_literal"].as_str().unwrap();
        for (scope, key) in [
            (Scope::AtStart, "at_start"),
            (Scope::WholeText, "whole_text"),
            (Scope::Search, "search"),
        ] {
            let compiled = compile(
                source,
                &Options {
                    scope,
                    ..Options::default()
                },
            )
            .unwrap();
            for cell in case["texts"].as_array().unwrap() {
                fields(cell, &["text", "expected_spans"]);
                fields(
                    &cell["expected_spans"],
                    &["at_start", "whole_text", "search"],
                );
                let text = cell["text"].as_str().unwrap();
                let expected = model(scope, needle, text);
                let encoded = expected
                    .as_ref()
                    .map(|r| serde_json::json!([r.start, r.end]))
                    .unwrap_or(serde_json::Value::Null);
                assert_eq!(
                    encoded, cell["expected_spans"][key],
                    "{} / {key}",
                    case["id"]
                );
                assert_eq!(
                    compiled.find(text).unwrap(),
                    expected,
                    "{} / {key}",
                    case["id"]
                );
                assert_eq!(compiled.is_match(text), Ok(expected.is_some()));
                cells += 1;
            }
        }
    }
    assert_eq!(cells, 5370);
}
