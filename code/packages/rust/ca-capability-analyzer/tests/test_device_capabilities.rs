//! Spec 13 device categories and `web-storage:` targets: the closed pair
//! table and target grammars, checked against the shared fixtures.

mod common;

use coding_adventures_ca_capability_analyzer::manifest::{
    is_valid_capability_pair, load_manifest, JsonValue,
};
use common::Pkg;

fn fixture(source: &str) -> JsonValue {
    JsonValue::parse(source).expect("shared fixture must parse")
}

fn strings(value: &JsonValue) -> Vec<&str> {
    value
        .as_array()
        .expect("array")
        .iter()
        .map(|item| item.as_str().unwrap_or(""))
        .collect()
}

fn quote(text: &str) -> String {
    text.replace('\\', "\\\\").replace('\n', "\\n")
}

fn manifest(category: &str, action: &str, target: &str) -> String {
    format!(
        r#"{{"version":1,"package":"rust/devices","justification":"Exercises one capability row.","capabilities":[
            {{"category":"fs","action":"read","target":"ok.txt","justification":"A good row first."}},
            {{"category":"{category}","action":"{action}","target":"{}","justification":"The row under test."}}]}}"#,
        quote(target)
    )
}

#[test]
fn pair_table_matches_the_shared_taxonomy() {
    let root = fixture(include_str!(
        "../../../../specs/fixtures/capability-security-v1/taxonomy.json"
    ));
    let categories = root
        .get("categories")
        .and_then(JsonValue::as_object)
        .unwrap();
    let actions = strings(root.get("all_actions").unwrap());
    let (mut valid, mut invalid) = (0, 0);
    for (category, allowed) in categories {
        let allowed = strings(allowed);
        for action in &actions {
            let want = allowed.contains(action);
            assert_eq!(
                is_valid_capability_pair(category, action),
                want,
                "{category}:{action}"
            );
            if want {
                valid += 1;
            } else {
                invalid += 1;
            }
        }
    }
    assert_eq!((valid, invalid), (36, 270));
    for (category, action) in [("device", "write"), ("camera", "read"), ("audio", "read")] {
        assert!(!is_valid_capability_pair(category, action));
    }
}

#[test]
fn loader_enforces_the_shared_target_grammars() {
    let root = fixture(include_str!(
        "../../../../specs/fixtures/capability-security-v1/targets.json"
    ));
    for (key, want) in [("valid", true), ("invalid", false)] {
        let rows = root.get(key).and_then(JsonValue::as_array).unwrap();
        assert!(rows.len() >= 40);
        for row in rows {
            let row = strings(row);
            let (category, action, target) = (row[0], row[1], row[2]);
            // Ordinary fs paths are limited further by this analyzer's own
            // character set, which is not what this fixture is about.
            if category == "fs" && !target.starts_with("web-storage:") {
                continue;
            }
            let package = Pkg::with(
                "devices",
                &[(
                    "required_capabilities.json",
                    &manifest(category, action, target),
                )],
            );
            let loaded = load_manifest(package.dir());
            assert_eq!(loaded.is_ok(), want, "{row:?}: {loaded:?}");
        }
    }
}

#[test]
fn web_storage_never_covers_filesystem_access() {
    let package = Pkg::with(
        "webstorage",
        &[(
            "required_capabilities.json",
            r#"{"version":1,"package":"rust/devices","justification":"Exercises browser storage.","capabilities":[
                {"category":"fs","action":"read","target":"web-storage:progress","justification":"Reads saved progress."},
                {"category":"audio","action":"write","target":"default","justification":"Plays the lesson audio."}]}"#,
        )],
    );
    let loaded = load_manifest(package.dir()).unwrap();
    assert!(!loaded.covers_capability("fs", "read"));
    assert!(loaded.covers_capability("audio", "write"));
}
