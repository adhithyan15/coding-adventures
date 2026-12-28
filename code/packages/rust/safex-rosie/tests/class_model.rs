//! Independent atom membership was frozen before upstream execution. Expected
//! values are not decoded from Rosie source or produced by the frontend.
use coding_adventures_sha256::sha256_hex;
use safex_rosie::{compile, Options, Scope};
use safex_vm::ir::{
    AmbiguityPolicy, CaseMode, MatchPolicy, Node, Policies, ScopePolicy, Span, IR_VERSION,
};
use safex_vm::{CheckedPattern, ExecutionMode, Extent, Limits, NodeId, NodeKind, Pattern};
use serde_json::Value;
use std::ops::Range;

fn fields(value: &Value, names: &[&str]) {
    let got: std::collections::BTreeSet<_> = value
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .collect();
    assert_eq!(got, names.iter().copied().collect());
}
enum Atom {
    Literal(Vec<u8>),
    Members(Vec<u8>),
}
fn atoms(value: &Value) -> Vec<Atom> {
    let values = value.as_array().unwrap();
    assert!(!values.is_empty());
    values
        .iter()
        .map(|v| {
            if let Some(text) = v.get("literal") {
                fields(v, &["literal"]);
                let text = text.as_str().unwrap();
                assert!(!text.is_empty() && text.is_ascii());
                Atom::Literal(text.as_bytes().to_vec())
            } else {
                fields(v, &["members"]);
                let members: Vec<_> = v["members"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|n| u8::try_from(n.as_u64().unwrap()).unwrap())
                    .collect();
                assert!(!members.is_empty() && members.iter().all(u8::is_ascii));
                assert!(members.windows(2).all(|w| w[0] < w[1]));
                Atom::Members(members)
            }
        })
        .collect()
}
fn model(scope: Scope, atoms: &[Atom], text: &str) -> Option<Range<usize>> {
    let prefix = |start: usize| {
        let mut at = start;
        for atom in atoms {
            match atom {
                Atom::Literal(value) => {
                    if !text.as_bytes().get(at..)?.starts_with(value) {
                        return None;
                    }
                    at += value.len();
                }
                Atom::Members(members) => {
                    if !members.contains(text.as_bytes().get(at)?) {
                        return None;
                    }
                    at += 1;
                }
            }
        }
        Some(start..at)
    };
    match scope {
        Scope::AtStart => prefix(0),
        Scope::WholeText => prefix(0).filter(|r| r.end == text.len()),
        Scope::Search => text
            .char_indices()
            .map(|(i, _)| i)
            .chain(std::iter::once(text.len()))
            .find_map(prefix),
    }
}
fn span(value: &Value, text: &str) -> Option<Range<usize>> {
    if value.is_null() {
        return None;
    }
    let a = value.as_array().unwrap();
    assert_eq!(a.len(), 2);
    let start = usize::try_from(a[0].as_u64().unwrap()).unwrap();
    let end = usize::try_from(a[1].as_u64().unwrap()).unwrap();
    assert!(
        start < end
            && end <= text.len()
            && text.is_char_boundary(start)
            && text.is_char_boundary(end)
    );
    Some(start..end)
}
fn independent(atoms: &[Atom], scope: Scope) -> CheckedPattern {
    let mut nodes = Vec::new();
    for atom in atoms {
        let kind = match atom {
            Atom::Literal(text) => NodeKind::Literal {
                text: String::from_utf8(text.clone()).unwrap(),
                case: CaseMode::Exact,
            },
            Atom::Members(members) => {
                let mut ranges: Vec<(u32, u32)> = Vec::new();
                for member in members {
                    let point = u32::from(*member);
                    if let Some(range) = ranges.last_mut().filter(|r| r.1 + 1 == point) {
                        range.1 = point;
                    } else {
                        ranges.push((point, point));
                    }
                }
                NodeKind::Set { ranges }
            }
        };
        nodes.push(Node {
            span: Span::default(),
            kind,
        });
    }
    let root = NodeId(nodes.len());
    let children = (0..nodes.len()).map(NodeId).collect();
    nodes.push(Node {
        span: Span::default(),
        kind: NodeKind::Seq(children),
    });
    let mut pattern = CheckedPattern::compile(
        &Pattern {
            ir_version: IR_VERSION,
            extent: match scope {
                Scope::AtStart => Extent::AtStart,
                Scope::WholeText => Extent::WholeText,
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
        Limits::default(),
    )
    .unwrap();
    pattern
        .set_execution_mode(ExecutionMode::Reference)
        .unwrap();
    pattern
}

#[test]
fn frozen_independent_class_members_agree_with_cpu_and_separately_built_vm_ir() {
    let raw = include_bytes!("../fixtures/r0c-independent-cases.json");
    assert!(raw.len() < 3 * 1024 * 1024);
    assert_eq!(
        sha256_hex(raw),
        "5bc2cbd8a03ba7a4200dc78a1c06196876b44a02c7f3e33a4e5b14961921729b"
    );
    let fixture: Value = serde_json::from_slice(raw).unwrap();
    fields(
        &fixture,
        &[
            "schema_version",
            "profile",
            "expectation_scope",
            "pattern_count",
            "scope_cells",
            "patterns",
        ],
    );
    assert_eq!(fixture["schema_version"], 1);
    assert_eq!(
        fixture["profile"],
        "rosie-ascii-class-sequence-initial-membership"
    );
    assert_eq!(fixture["expectation_scope"],"Initial independently authored raw membership; codegen discrepancies retained separately, never silently repaired.");
    assert_eq!(fixture["pattern_count"], 79);
    assert_eq!(fixture["scope_cells"], 36669);
    let patterns = fixture["patterns"].as_array().unwrap();
    assert_eq!(patterns.len(), 79);
    let mut ids = std::collections::BTreeSet::new();
    let mut cells = 0;
    for case in patterns {
        fields(case, &["id", "source", "atoms", "texts"]);
        assert!(ids.insert(case["id"].as_str().unwrap()));
        let source = case["source"].as_str().unwrap();
        let values = atoms(&case["atoms"]);
        for (scope, name) in [
            (Scope::AtStart, "at_start"),
            (Scope::WholeText, "whole_text"),
            (Scope::Search, "search"),
        ] {
            let frontend = compile(
                source,
                &Options {
                    scope,
                    ..Options::default()
                },
            )
            .unwrap();
            let core = independent(&values, scope);
            for cell in case["texts"].as_array().unwrap() {
                fields(cell, &["text", "expected_spans"]);
                fields(
                    &cell["expected_spans"],
                    &["at_start", "whole_text", "search"],
                );
                let text = cell["text"].as_str().unwrap();
                let expected = span(&cell["expected_spans"][name], text);
                assert_eq!(
                    model(scope, &values, text),
                    expected,
                    "model {} {name} {text:?}",
                    case["id"]
                );
                assert_eq!(
                    frontend.find(text),
                    Ok(expected.clone()),
                    "frontend {} {name} {text:?}",
                    case["id"]
                );
                assert_eq!(frontend.is_match(text), Ok(expected.is_some()));
                assert_eq!(
                    core.find(text).unwrap().map(|m| m.span),
                    expected,
                    "core {} {name} {text:?}",
                    case["id"]
                );
                cells += 1;
            }
        }
    }
    assert_eq!(cells, 36669);
}

#[test]
fn class_checked_resource_failures_match_same_ir_reference_operations() {
    for scope in [Scope::AtStart, Scope::WholeText, Scope::Search] {
        for steps in [0, 1, 4, 16, 128] {
            let options = Options {
                scope,
                vm: Limits {
                    max_match_steps: steps,
                    ..Limits::default()
                },
                ..Options::default()
            };
            let frontend = compile(r#"{"x" [A-z] [0-9]}"#, &options).unwrap();
            let mut core =
                CheckedPattern::compile(&frontend.translation().pattern, options.vm).unwrap();
            core.set_execution_mode(ExecutionMode::Reference).unwrap();
            for text in ["", "xA9", "🙂x[0!", "xé7", "x_4", "\0xZ2"] {
                assert_eq!(
                    frontend.find(text),
                    core.find(text).map(|v| v.map(|m| m.span))
                );
                assert_eq!(frontend.is_match(text), core.is_match(text));
            }
        }
    }
}
