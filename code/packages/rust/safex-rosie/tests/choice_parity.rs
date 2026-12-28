//! Every frozen cell is compared offline with native observations, a separately
//! authored PEG model and independently assembled checked IR. No host services.
use coding_adventures_sha256::sha256_hex;
use safex_rosie::{compile_choices, ChoiceOptions, Options, Scope};
use safex_vm::{
    ir::{AmbiguityPolicy, MatchPolicy, ScopePolicy},
    CheckedPattern, Extent, Ir, Limits, NodeId,
};
use serde_json::Value;
use std::ops::Range;

fn fields(value: &Value, keys: &[&str]) {
    let actual: std::collections::BTreeSet<_> = value
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .collect();
    assert_eq!(actual, keys.iter().copied().collect());
}
#[derive(Default)]
struct Budget {
    nodes: usize,
    arms: usize,
    bytes: usize,
    members: usize,
}
fn width(node: &Value, depth: usize, budget: &mut Budget) -> usize {
    assert!(depth <= 16);
    budget.nodes += 1;
    assert!(budget.nodes <= 256);
    let object = node.as_object().unwrap();
    assert_eq!(object.len(), 1);
    if let Some(text) = node.get("literal") {
        let text = text.as_str().unwrap();
        assert!(!text.is_empty() && text.is_ascii());
        budget.bytes += text.len();
        assert!(budget.bytes <= 4096);
        return text.len();
    }
    if let Some(items) = node.get("members") {
        let items = items.as_array().unwrap();
        assert!(!items.is_empty());
        budget.members += items.len();
        assert!(budget.members <= 256);
        let values: Vec<_> = items.iter().map(|n| n.as_u64().unwrap()).collect();
        assert!(values.iter().all(|&n| n < 128));
        assert!(values.windows(2).all(|pair| pair[0] < pair[1]));
        return 1;
    }
    let choice = node.get("choice").is_some();
    let children = node[if choice { "choice" } else { "sequence" }]
        .as_array()
        .unwrap();
    assert!(!children.is_empty());
    if choice {
        assert!((2..=16).contains(&children.len()));
        budget.arms += children.len();
        assert!(budget.arms <= 256);
    }
    let widths: Vec<_> = children
        .iter()
        .map(|child| width(child, depth + 1, budget))
        .collect();
    if choice {
        assert!(widths.iter().all(|&n| n == widths[0]));
        widths[0]
    } else {
        widths.iter().sum()
    }
}
fn at(node: &Value, data: &[u8], start: usize) -> Option<usize> {
    if let Some(text) = node.get("literal") {
        let text = text.as_str().unwrap().as_bytes();
        return data
            .get(start..)
            .filter(|tail| tail.starts_with(text))
            .map(|_| start + text.len());
    }
    if let Some(items) = node.get("members") {
        return data
            .get(start)
            .filter(|&&c| {
                items
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|n| n.as_u64() == Some(u64::from(c)))
            })
            .map(|_| start + 1);
    }
    if let Some(children) = node.get("choice") {
        return children
            .as_array()
            .unwrap()
            .iter()
            .find_map(|child| at(child, data, start));
    }
    node["sequence"]
        .as_array()
        .unwrap()
        .iter()
        .try_fold(start, |cursor, child| at(child, data, cursor))
}
fn model_span(node: &Value, text: &str, scope: Scope) -> Option<Range<usize>> {
    let data = text.as_bytes();
    match scope {
        Scope::AtStart => at(node, data, 0).map(|end| 0..end),
        Scope::WholeText => at(node, data, 0)
            .filter(|&end| end == data.len())
            .map(|end| 0..end),
        Scope::Search => text
            .char_indices()
            .map(|(start, _)| start)
            .chain(std::iter::once(data.len()))
            .find_map(|start| at(node, data, start).map(|end| start..end)),
    }
}
fn ir_node(node: &Value, ir: &mut Ir) -> NodeId {
    if let Some(text) = node.get("literal") {
        return ir.literal(text.as_str().unwrap());
    }
    if let Some(items) = node.get("members") {
        let mut present = [false; 128];
        for member in items.as_array().unwrap() {
            present[member.as_u64().unwrap() as usize] = true;
        }
        // Scan the fixed alphabet independently; this is not the frontend's
        // in-place source-list sort and adjacent-extension implementation.
        let mut ranges = Vec::new();
        let mut point = 0;
        while point < 128 {
            if !present[point] {
                point += 1;
                continue;
            }
            let first = point;
            while point + 1 < 128 && present[point + 1] {
                point += 1;
            }
            ranges.push((char::from(first as u8), char::from(point as u8)));
            point += 1;
        }
        return ir.set(&ranges);
    }
    let choice = node.get("choice").is_some();
    let children: Vec<_> = node[if choice { "choice" } else { "sequence" }]
        .as_array()
        .unwrap()
        .iter()
        .map(|child| ir_node(child, ir))
        .collect();
    if choice {
        ir.choice(&children)
    } else {
        ir.seq(&children)
    }
}
fn reference(node: &Value, scope: Scope) -> CheckedPattern {
    let mut ir = Ir::new();
    let root = ir_node(node, &mut ir);
    let mut pattern = ir.finish(
        root,
        match scope {
            Scope::AtStart => Extent::AtStart,
            Scope::WholeText => Extent::WholeText,
            Scope::Search => Extent::Search,
        },
    );
    pattern.policies.match_policy = MatchPolicy::LeftmostFirst;
    pattern.policies.ambiguity = AmbiguityPolicy::Report;
    pattern.policies.scope = ScopePolicy::Api;
    CheckedPattern::compile(&pattern, Limits::default()).unwrap()
}
fn span(value: &Value, text: &str) -> Option<Range<usize>> {
    if value.is_null() {
        return None;
    }
    let pair = value.as_array().unwrap();
    assert_eq!(pair.len(), 2);
    let a = pair[0].as_u64().unwrap() as usize;
    let b = pair[1].as_u64().unwrap() as usize;
    assert!(a < b && b <= text.len() && text.is_char_boundary(a) && text.is_char_boundary(b));
    Some(a..b)
}
#[test]
fn all_frozen_native_choice_cells_match_independent_model_and_checked_vm() {
    let bytes = include_bytes!("../fixtures/r0d-parity.json");
    assert_eq!(
        sha256_hex(bytes),
        "c1386fa4bc3e4a10d4ed54d0b2c1a414231d5542ff1e38391f43b68ed8d58834"
    );
    let fixture: Value = serde_json::from_slice(bytes).unwrap();
    fields(
        &fixture,
        &[
            "schema_version",
            "profile",
            "pattern_count",
            "scope_cells",
            "native_prefix_queries",
            "provenance",
            "patterns",
        ],
    );
    assert_eq!(fixture["schema_version"], 1);
    assert_eq!(
        fixture["profile"],
        "rosie-fixed-width-choice-reference-initial"
    );
    assert_eq!(fixture["pattern_count"], 21);
    assert_eq!(fixture["scope_cells"], 9546);
    assert_eq!(fixture["native_prefix_queries"], 7341);
    let provenance = &fixture["provenance"];
    assert_eq!(
        provenance["initial_cases_sha256"],
        "d6ad3b739bfd7fa7871638604bd43902cb135e2bb28539ab8166acdc6f88fad4"
    );
    assert_eq!(
        provenance["full_observations_sha256"],
        "197bbbb854a843dd6e20c5bf806b6e83aa967b30d29930a77fcf605944b316b1"
    );
    let patterns = fixture["patterns"].as_array().unwrap();
    assert_eq!(patterns.len(), 21);
    let mut ids = std::collections::BTreeSet::new();
    let mut total = 0;
    for case in patterns {
        fields(
            case,
            &["id", "source", "model", "positive_byte_width", "texts"],
        );
        assert!(ids.insert(case["id"].as_str().unwrap()));
        let model = &case["model"];
        assert_eq!(
            width(model, 1, &mut Budget::default()),
            case["positive_byte_width"].as_u64().unwrap() as usize
        );
        let source = case["source"].as_str().unwrap();
        assert!(source.is_ascii() && source.len() <= 4096);
        let texts = case["texts"].as_array().unwrap();
        assert!(texts.len() <= 512);
        for (name, scope) in [
            ("at_start", Scope::AtStart),
            ("whole_text", Scope::WholeText),
            ("search", Scope::Search),
        ] {
            let actual = compile_choices(
                source,
                &ChoiceOptions {
                    base: Options {
                        scope,
                        ..Options::default()
                    },
                    ..ChoiceOptions::default()
                },
            )
            .unwrap();
            let checked = reference(model, scope);
            for cell in texts {
                fields(cell, &["text", "observed_spans"]);
                fields(
                    &cell["observed_spans"],
                    &["at_start", "whole_text", "search"],
                );
                let text = cell["text"].as_str().unwrap();
                assert!(text.len() <= 4096);
                let observed = span(&cell["observed_spans"][name], text);
                assert_eq!(
                    model_span(model, text, scope),
                    observed,
                    "model {source:?}/{text:?}/{name}"
                );
                assert_eq!(
                    actual.find(text).unwrap(),
                    observed,
                    "frontend {source:?}/{text:?}/{name}"
                );
                assert_eq!(checked.find(text).unwrap().map(|m| m.span), observed);
                assert_eq!(actual.is_match(text).unwrap(), observed.is_some());
                total += 1;
            }
        }
    }
    assert_eq!(total, 9546);
}
#[test]
fn independent_model_detects_dropped_alternatives_and_wrong_membership() {
    let model = serde_json::json!({"choice":[{"literal":"a"},{"members":[98,99]}]});
    let dropped = serde_json::json!({"literal":"a"});
    let wrong = serde_json::json!({"choice":[{"literal":"a"},{"members":[98]}]});
    for bad in [&dropped, &wrong] {
        assert_ne!(
            model_span(&model, "c", Scope::AtStart),
            model_span(bad, "c", Scope::AtStart)
        );
    }
}
