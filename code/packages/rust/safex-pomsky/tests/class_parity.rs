//! Offline finite parity: the source/model cells were frozen by another author
//! before official compilation. The production translator never sees emitted
//! regex, reference executables, files or host process services.
use coding_adventures_sha256::sha256_hex;
use safex_pomsky::{compile, Options, Scope};
use std::ops::Range;

fn model(atoms: &[serde_json::Value], text: &str, scope: Scope) -> Option<Range<usize>> {
    for start in text.char_indices().map(|(i, _)| i).chain([text.len()]) {
        if scope != Scope::Search && start != 0 {
            break;
        }
        let mut end = start;
        let matched = atoms.iter().all(|atom| {
            if let Some(literal) = atom.get("literal") {
                let literal = literal.as_str().unwrap();
                assert!(!literal.is_empty());
                if text[end..].starts_with(literal) {
                    end += literal.len();
                    true
                } else {
                    false
                }
            } else {
                let members = atom["members"].as_array().unwrap();
                let mut last = None;
                for byte in members {
                    let byte = byte.as_u64().unwrap();
                    assert!(byte <= 127 && last.is_none_or(|b| b < byte));
                    last = Some(byte);
                }
                if let Some(c) = text[end..].chars().next() {
                    if members.iter().any(|b| b.as_u64() == Some(u64::from(c))) {
                        end += c.len_utf8();
                        return true;
                    }
                }
                false
            }
        });
        if matched && (scope != Scope::WholeText || end == text.len()) {
            return Some(start..end);
        }
    }
    None
}
fn span(value: &serde_json::Value) -> Option<Range<usize>> {
    if value.is_null() {
        None
    } else {
        Some(value[0].as_u64().unwrap() as usize..value[1].as_u64().unwrap() as usize)
    }
}
#[test]
fn separately_frozen_membership_and_official_observations_agree_with_checked_cpu() {
    const FIXTURE: &str = include_str!("../fixtures/p0c-parity.json");
    assert_eq!(
        sha256_hex(FIXTURE.as_bytes()),
        "8d3d2428ae8f72c21aefdaf8d8ad927a43fa8b411e1ba03cb55a0a5605019432"
    );
    let fixture: serde_json::Value = serde_json::from_str(FIXTURE).unwrap();
    let keys: std::collections::BTreeSet<_> = fixture
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .collect();
    assert_eq!(
        keys,
        std::collections::BTreeSet::from([
            "schema_version",
            "profile",
            "pattern_count",
            "scope_cells",
            "native_prefix_queries",
            "provenance",
            "patterns"
        ])
    );
    assert_eq!(fixture["schema_version"], 1);
    assert_eq!(fixture["pattern_count"], 154);
    assert_eq!(fixture["scope_cells"], 69906);
    assert_eq!(fixture["native_prefix_queries"], 0);
    assert_eq!(
        fixture["provenance"]["upstream_commit"],
        safex_pomsky::UPSTREAM_COMMIT
    );
    assert_eq!(
        fixture["provenance"]["initial_cases_sha256"],
        "6b9cc80027f764f53e7b16a948bc268f335db2b31a727d0f7cb1122308505dc0"
    );
    assert_eq!(
        fixture["provenance"]["full_observations_sha256"],
        "f14a7e5789cfcf8c4a51e84a0c6246d063368a50c524828f84d94ed3707b7d41"
    );
    let patterns = fixture["patterns"].as_array().unwrap();
    assert_eq!(patterns.len(), 154);
    let mut ids = std::collections::BTreeSet::new();
    let mut cells = 0;
    for case in patterns {
        let id = case["id"].as_str().unwrap();
        assert!(ids.insert(id));
        let source = case["source"].as_str().unwrap();
        let atoms = case["atoms"].as_array().unwrap();
        for (scope, name) in [
            (Scope::WholeText, "whole_text"),
            (Scope::AtStart, "at_start"),
            (Scope::Search, "search"),
        ] {
            let cpu = compile(
                source,
                &Options {
                    scope,
                    ..Options::default()
                },
            )
            .unwrap();
            for input in case["texts"].as_array().unwrap() {
                let text = input["text"].as_str().unwrap();
                let expected = model(atoms, text, scope);
                assert_eq!(
                    span(&input["observed_spans"][name]),
                    expected,
                    "native reference vs independent model {id}/{name}"
                );
                assert_eq!(
                    cpu.find(text),
                    Ok(expected.clone()),
                    "CPU {id}/{name} {text:?}"
                );
                assert_eq!(cpu.is_match(text), Ok(expected.is_some()));
                cells += 1;
            }
        }
    }
    assert_eq!(cells, 69906);
}
