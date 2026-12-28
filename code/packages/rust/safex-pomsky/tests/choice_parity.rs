//! Source/model trees were frozen by a different author before native runs.
//! This interpreter reads those authored trees, never our parser/IR/regex output.
use coding_adventures_sha256::sha256_hex;
use safex_pomsky::{compile_choices, ChoiceOptions, Scope};
use safex_vm::ir::{
    AmbiguityPolicy, CaseMode, MatchPolicy, Node, Policies, ScopePolicy, Span, IR_VERSION,
};
use safex_vm::{CheckedPattern, Extent, Limits, NodeId, NodeKind, Pattern};
use serde_json::Value;
use std::ops::Range;

fn width(node: &Value) -> usize {
    assert_eq!(node.as_object().unwrap().len(), 1);
    if let Some(value) = node.get("literal") {
        return value.as_str().unwrap().len();
    }
    if let Some(value) = node.get("members") {
        let mut last = None;
        for value in value.as_array().unwrap() {
            let n = value.as_u64().unwrap();
            assert!(n < 128 && last.is_none_or(|p| p < n));
            last = Some(n);
        }
        assert!(last.is_some());
        return 1;
    }
    if let Some(value) = node.get("sequence") {
        return value.as_array().unwrap().iter().map(width).sum();
    }
    let arms = node["choice"].as_array().unwrap();
    assert!((2..=16).contains(&arms.len()));
    let widths: Vec<_> = arms.iter().map(width).collect();
    assert!(widths[0] > 0 && widths.iter().all(|n| *n == widths[0]));
    widths[0]
}
fn endpoint(node: &Value, text: &str, start: usize) -> Option<usize> {
    if let Some(literal) = node.get("literal") {
        let literal = literal.as_str().unwrap();
        return text[start..]
            .starts_with(literal)
            .then_some(start + literal.len());
    }
    if let Some(members) = node.get("members") {
        let c = text[start..].chars().next()?;
        return members
            .as_array()
            .unwrap()
            .iter()
            .any(|n| n.as_u64() == Some(c as u64))
            .then_some(start + c.len_utf8());
    }
    if let Some(children) = node.get("sequence") {
        let mut at = start;
        for child in children.as_array().unwrap() {
            at = endpoint(child, text, at)?;
        }
        return Some(at);
    }
    node["choice"]
        .as_array()
        .unwrap()
        .iter()
        .find_map(|arm| endpoint(arm, text, start))
}
fn model(node: &Value, text: &str, scope: Scope) -> Option<Range<usize>> {
    for start in text.char_indices().map(|(i, _)| i).chain([text.len()]) {
        if scope != Scope::Search && start != 0 {
            break;
        }
        if let Some(end) = endpoint(node, text, start) {
            if scope != Scope::WholeText || end == text.len() {
                return Some(start..end);
            }
        }
    }
    None
}
fn span(value: &Value) -> Option<Range<usize>> {
    if value.is_null() {
        None
    } else {
        Some(value[0].as_u64().unwrap() as usize..value[1].as_u64().unwrap() as usize)
    }
}
fn separate_ir(node: &Value, nodes: &mut Vec<Node>) -> NodeId {
    let kind = if let Some(value) = node.get("literal") {
        NodeKind::Literal {
            text: value.as_str().unwrap().to_owned(),
            case: CaseMode::Exact,
        }
    } else if let Some(value) = node.get("members") {
        let mut ranges: Vec<(u32, u32)> = Vec::new();
        for n in value
            .as_array()
            .unwrap()
            .iter()
            .map(|n| n.as_u64().unwrap() as u32)
        {
            if let Some(last) = ranges.last_mut().filter(|last| last.1 + 1 == n) {
                last.1 = n;
            } else {
                ranges.push((n, n));
            }
        }
        NodeKind::Set { ranges }
    } else {
        let choice = node.get("choice").is_some();
        let children: Vec<_> = node[if choice { "choice" } else { "sequence" }]
            .as_array()
            .unwrap()
            .iter()
            .map(|child| separate_ir(child, nodes))
            .collect();
        if choice {
            NodeKind::Choice(children)
        } else {
            NodeKind::Seq(children)
        }
    };
    let id = NodeId(nodes.len());
    nodes.push(Node {
        span: Span { start: 0, end: 0 },
        kind,
    });
    id
}
fn checked_model(tree: &Value, scope: Scope, limits: Limits) -> CheckedPattern {
    let mut nodes = Vec::new();
    let root = separate_ir(tree, &mut nodes);
    CheckedPattern::compile(
        &Pattern {
            ir_version: IR_VERSION,
            extent: match scope {
                Scope::WholeText => Extent::WholeText,
                Scope::AtStart => Extent::AtStart,
                Scope::Search => Extent::Search,
            },
            root,
            nodes,
            policies: Policies {
                match_policy: MatchPolicy::LeftmostFirst,
                ambiguity: AmbiguityPolicy::Report,
                scope: ScopePolicy::Api,
                ..Policies::default()
            },
        },
        limits,
    )
    .unwrap()
}

#[test]
fn frozen_official_common_choice_observations_match_independent_model_and_cpu() {
    const FIXTURE: &str = include_str!("../fixtures/p0d-common-parity.json");
    assert_eq!(
        sha256_hex(FIXTURE.as_bytes()),
        "12ec71465269abc21de71c77b066b7ba1e5f4e107af0ed61218f8a8e2166153f"
    );
    let fixture: Value = serde_json::from_str(FIXTURE).unwrap();
    let keys: std::collections::BTreeSet<_> = fixture
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .collect();
    assert_eq!(
        keys,
        [
            "schema_version",
            "profile",
            "pattern_count",
            "scope_cells",
            "native_prefix_queries",
            "provenance",
            "patterns"
        ]
        .into_iter()
        .collect()
    );
    assert_eq!(fixture["schema_version"], 1);
    assert_eq!(fixture["pattern_count"], 21);
    assert_eq!(fixture["scope_cells"], 9546);
    assert_eq!(
        fixture["provenance"]["upstream_commit"],
        safex_pomsky::UPSTREAM_COMMIT
    );
    assert_eq!(
        fixture["provenance"]["initial_cases_sha256"],
        "c2fcbd02af668decc738229ed22de9f87ea7b1743b29f1c68d8917cc0895a472"
    );
    let mut cells = 0;
    let mut ids = std::collections::BTreeSet::new();
    for case in fixture["patterns"].as_array().unwrap() {
        assert!(ids.insert(case["id"].as_str().unwrap()));
        let tree = &case["model"];
        assert_eq!(
            width(tree),
            case["positive_byte_width"].as_u64().unwrap() as usize
        );
        for (scope, name) in [
            (Scope::AtStart, "at_start"),
            (Scope::WholeText, "whole_text"),
            (Scope::Search, "search"),
        ] {
            let mut options = ChoiceOptions::default();
            options.cpu.scope = scope;
            let compiled = compile_choices(case["source"].as_str().unwrap(), &options).unwrap();
            let separate = checked_model(tree, scope, Limits::default());
            for cell in case["texts"].as_array().unwrap() {
                let text = cell["text"].as_str().unwrap();
                let expected = model(tree, text, scope);
                assert_eq!(span(&cell["observed_spans"][name]), expected);
                assert_eq!(
                    compiled.find(text),
                    Ok(expected.clone()),
                    "{} {name} {text:?}",
                    case["id"]
                );
                assert_eq!(compiled.is_match(text), Ok(expected.is_some()));
                // This semantic IR omits source grouping wrappers, which can
                // change optimization eligibility and program/workspace size.
                // Exact resource-prefix controls use a fixed structure below.
                assert_eq!(separate.find(text).map(|m| m.map(|m| m.span)), Ok(expected));
                cells += 1;
            }
        }
    }
    assert_eq!(ids.len(), 21);
    assert_eq!(cells, 9546);
}

#[test]
fn separately_built_ir_preserves_dynamic_resource_prefixes_at_choice_joins() {
    let tree = serde_json::json!({"sequence":[{"choice":[{"literal":"ab"},{"sequence":[{"members":[97,98]},{"literal":"c"}]}]},{"literal":"!"}]});
    let source = "('ab' | (['ab'] 'c')) '!'";
    for scope in [Scope::WholeText, Scope::AtStart, Scope::Search] {
        for max_match_steps in [0, 1, 7, 80] {
            for max_decode_steps in [0, 1, 9, 80] {
                let limits = Limits {
                    max_match_steps,
                    max_decode_steps,
                    ..Limits::default()
                };
                let mut options = ChoiceOptions::default();
                options.cpu.scope = scope;
                options.cpu.vm = limits;
                let compiled = compile_choices(source, &options).unwrap();
                let separate = checked_model(&tree, scope, limits);
                for text in ["", "ab!", "ac!", "bc!", "a!", "λab!🙂", "ab!!"] {
                    assert_eq!(
                        compiled.checked().find_reported(text).result,
                        separate.find_reported(text).result
                    );
                    assert_eq!(
                        compiled.checked().find_reported(text).usage,
                        separate.find_reported(text).usage
                    );
                    assert_eq!(
                        compiled.checked().is_match_with_usage(text),
                        separate.is_match_with_usage(text)
                    );
                }
            }
        }
    }
}

#[test]
fn independently_frozen_unicode_choices_use_byte_width_and_all_three_scopes() {
    const FIXTURE: &str = include_str!("../fixtures/p0d-unicode-parity.json");
    assert_eq!(
        sha256_hex(FIXTURE.as_bytes()),
        "0969e3955b29044f96712a9225e88a5010379fb6472d080a66d22ff95f3cf514"
    );
    let fixture: Value = serde_json::from_str(FIXTURE).unwrap();
    let keys: std::collections::BTreeSet<_> = fixture
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .collect();
    assert_eq!(
        keys,
        [
            "schema_version",
            "profile",
            "pattern_count",
            "scope_cells",
            "provenance",
            "patterns"
        ]
        .into_iter()
        .collect()
    );
    assert_eq!(fixture["schema_version"], 1);
    assert_eq!(fixture["pattern_count"], 12);
    assert_eq!(fixture["scope_cells"], 5454);
    let mut ids = std::collections::BTreeSet::new();
    let mut cells = 0;
    for case in fixture["patterns"].as_array().unwrap() {
        assert!(ids.insert(case["id"].as_str().unwrap()));
        assert_eq!(
            width(&case["model"]),
            case["positive_byte_width"].as_u64().unwrap() as usize
        );
        for (scope, name) in [
            (Scope::AtStart, "at_start"),
            (Scope::WholeText, "whole_text"),
            (Scope::Search, "search"),
        ] {
            let mut options = ChoiceOptions::default();
            options.cpu.scope = scope;
            let compiled = compile_choices(case["source"].as_str().unwrap(), &options).unwrap();
            let separate = checked_model(&case["model"], scope, Limits::default());
            for cell in case["texts"].as_array().unwrap() {
                let text = cell["text"].as_str().unwrap();
                let expected = model(&case["model"], text, scope);
                assert_eq!(span(&cell["observed_spans"][name]), expected);
                assert_eq!(
                    compiled.find(text),
                    Ok(expected.clone()),
                    "{} {name} {text:?}",
                    case["id"]
                );
                assert_eq!(compiled.is_match(text), Ok(expected.is_some()));
                assert_eq!(separate.find(text).map(|m| m.map(|m| m.span)), Ok(expected));
                cells += 1;
            }
        }
    }
    assert_eq!(ids.len(), 12);
    assert_eq!(cells, 5454);
}

#[test]
fn upstream_compiled_unequal_byte_controls_are_typed_profile_refusals() {
    const FIXTURE: &str = include_str!("../fixtures/p0d-outside-profile.json");
    assert_eq!(
        sha256_hex(FIXTURE.as_bytes()),
        "cd5669b2ce40e635d62e1d71c2d41b64ef6444057637e71ee50ee3a9d46026f1"
    );
    let fixture: Value = serde_json::from_str(FIXTURE).unwrap();
    assert_eq!(fixture["schema_version"], 1);
    assert_eq!(fixture["pattern_count"], 2);
    assert_eq!(fixture["matching_queries"], 0);
    let cases = fixture["patterns"].as_array().unwrap();
    assert_eq!(cases.len(), 2);
    for case in cases {
        assert_eq!(case["compiled"], true);
        let arms: Vec<_> = case["model"]["choice"]
            .as_array()
            .unwrap()
            .iter()
            .map(width)
            .collect();
        assert!(arms.iter().any(|n| *n != arms[0]));
        let error = compile_choices(case["source"].as_str().unwrap(), &ChoiceOptions::default())
            .unwrap_err();
        assert_eq!(error.profile(), safex_pomsky::CHOICE_MATCH_PROFILE);
        let safex_pomsky::ChoiceCompileError::Frontend(d) = error else {
            panic!("deliberate frontend refusal")
        };
        assert_eq!(d.category, safex_pomsky::Category::UnsupportedSemantics);
        assert_eq!(d.code, "SFX-POM-014");
        assert_eq!(d.phase, safex_pomsky::Phase::Decoding);
    }
}
