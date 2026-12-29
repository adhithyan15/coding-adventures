//! The shared Spec 13 target vectors, plus the cage's construction and
//! provider behaviour for them.

use std::path::Path;

use coding_adventures_json_value::{parse, JsonValue};

use crate::{
    match_capability_target, match_target, secure_file, Action, Capability, Category,
    InvalidCombination, Manifest, ManifestError,
};

type Row = Vec<JsonValue>;

fn rows(key: &str) -> Vec<Row> {
    let fixture = parse(include_str!(
        "../../../../specs/fixtures/capability-security-v1/targets.json"
    ))
    .expect("shared target fixture must parse");
    let JsonValue::Object(root) = fixture else {
        panic!("target fixture must be an object");
    };
    let Some((_, JsonValue::Array(items))) = root.into_iter().find(|(name, _)| name == key) else {
        panic!("missing fixture array {key}");
    };
    items
        .into_iter()
        .map(|item| match item {
            JsonValue::Array(row) => row,
            _ => panic!("{key} rows must be arrays"),
        })
        .collect()
}

fn text(value: &JsonValue) -> &str {
    match value {
        JsonValue::String(text) => text,
        _ => panic!("expected a string"),
    }
}

fn pair(row: &Row) -> (Category, Action) {
    (
        text(&row[0]).parse().unwrap(),
        text(&row[1]).parse().unwrap(),
    )
}

#[test]
fn grammar_matches_the_shared_fixture() {
    let (valid, invalid) = (rows("valid"), rows("invalid"));
    assert!(valid.len() >= 40 && invalid.len() >= 100);
    for row in valid {
        let (category, action) = pair(&row);
        let target = text(&row[2]);
        assert!(
            Capability::new(category, action, target, "x").is_ok(),
            "{category}:{action}:{target:?} must be valid"
        );
    }
    for row in invalid {
        let (category, action) = pair(&row);
        let target = text(&row[2]);
        assert!(
            matches!(
                Capability::new(category, action, target, "x"),
                Err(InvalidCombination::InvalidTargetFormat { .. })
            ),
            "{category}:{action}:{target:?} must be rejected"
        );
    }
}

/// Named by Spec 13 S2 so that a fixture edit cannot drop them.
#[test]
fn a_bad_target_rejects_the_whole_manifest() {
    for (category, action, target) in [
        ("hid", "connect", "1050:*"),
        ("bluetooth", "connect", "service:*"),
        ("audio", "write", "studio*"),
        ("serial", "write", "/dev/*"),
        ("serial", "write", "/dev/tty*"),
        ("serial", "read", "*"),
        ("serial", "read", "/dev/../x"),
        ("serial", "read", r"\\\\.\\COM3"),
        ("clipboard", "read", "*"),
        ("fs", "read", "web-storage:*"),
        ("fs", "delete", "web-storage:x"),
        ("audio", "read", "default"),
        ("device", "write", "default"),
        ("camera", "read", "default"),
    ] {
        let manifest = format!(
            r#"{{"version":1,"capabilities":[
                {{"category":"fs","action":"read","target":"ok.txt"}},
                {{"category":"{category}","action":"{action}","target":"{target}"}}]}}"#
        );
        let loaded = Manifest::load_from_str(&manifest);
        assert!(
            matches!(
                loaded,
                Err(ManifestError::Schema { .. } | ManifestError::InvalidCombination(_))
            ),
            "{category}:{action}:{target} loaded: {loaded:?}"
        );
    }
}

#[test]
fn matching_follows_the_shared_fixture() {
    for row in rows("match") {
        let (category, action) = pair(&row);
        let (held, requested) = (text(&row[2]), text(&row[3]));
        let JsonValue::Bool(want) = row[4] else {
            panic!("covered must be a boolean");
        };
        assert_eq!(
            match_capability_target(category, action, held, requested),
            want,
            "{category}:{action} held {held:?} requested {requested:?}"
        );
    }
    assert!(!match_target("*", "web-storage:x"));
    assert!(!match_target("**", "web-storage:x"));
}

#[test]
fn device_checks_do_not_imply_other_actions_or_devices() {
    let manifest = Manifest::new(vec![
        Capability::new(Category::Clipboard, Action::Write, "default", "x").unwrap(),
        Capability::new(Category::Hid, Action::Connect, "1050:0407", "x").unwrap(),
    ]);
    assert!(manifest.has(Category::Clipboard, Action::Write, "default"));
    assert!(!manifest.has(Category::Clipboard, Action::Read, "default"));
    assert!(!manifest.has(Category::Hid, Action::List, "1050:0407"));
    assert!(!manifest.has(Category::Hid, Action::Connect, "1050:0408"));
    assert_eq!(manifest.capability_surface_summary().device_capabilities, 2);
}

#[test]
fn path_providers_refuse_web_storage_even_when_granted() {
    let grant = |action, target: &str| Capability::new(Category::Fs, action, target, "x").unwrap();
    let manifest = Manifest::new(vec![
        grant(Action::Read, "web-storage:x"),
        grant(Action::Write, "web-storage:x"),
        grant(Action::Create, "*"),
        grant(Action::Delete, "*"),
        grant(Action::List, "*"),
    ]);
    let path = Path::new("web-storage:x");
    for result in [
        secure_file::read_file(&manifest, path).map(drop),
        secure_file::write_file(&manifest, path, b""),
        secure_file::create_file(&manifest, path),
        secure_file::delete_file(&manifest, path),
        secure_file::list_dir(&manifest, path).map(drop),
    ] {
        assert_eq!(
            result.unwrap_err().kind(),
            std::io::ErrorKind::PermissionDenied
        );
    }
}
