//! W1 grammar-level acceptance and subtree witnesses for interface ports.

use serde_json::Value;

#[allow(dead_code)]
mod support;
use support::{parse, witnesses, Fault};

const CASES: &str = include_str!("../../../../specs/fixtures/warrant-syntax-v2/cases.json");

#[test]
fn interface_syntax_agrees_for_the_loaded_and_embedded_grammars() {
    let corpus: Value = serde_json::from_str(CASES).expect("valid syntax corpus JSON");
    assert_eq!(corpus["format"], "warrant-syntax-v2");
    let cases = corpus["cases"].as_array().expect("syntax cases");
    assert!(!cases.is_empty());

    for case in cases {
        let id = case["id"].as_str().expect("case identifier");
        let source = case["source"].as_str().expect("case source");
        let accept = case["accept"].as_bool().expect("authored syntax verdict");
        let required = case["witnesses"].as_array().expect("subtree witnesses");
        assert_eq!(
            accept,
            !required.is_empty(),
            "{id}: case needs matching witnesses"
        );

        let loaded = parse(source, true, Fault::None);
        let embedded = parse(source, false, Fault::None);
        assert_eq!(loaded.is_some(), accept, "{id}: wrong syntax verdict");
        assert_eq!(loaded, embedded, "{id}: grammar artifacts disagree");
        if let Some(tree) = loaded {
            let observed = witnesses(&tree);
            for witness in required {
                let witness = witness.as_str().expect("text witness");
                assert!(observed.contains(witness), "{id}: missing {witness}");
            }
        }
    }
}
