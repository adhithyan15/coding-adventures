//! D171a regressions using an actual Warrant writer snapshot.

use coding_adventures_ca_assurance_report::evidence::{
    validate_host_snapshot, HostSnapshotExpectations, HostSnapshotInput,
};
use coding_adventures_ca_assurance_report::json::JsonValue;
use coding_adventures_sha256::sha256_hex;
use coding_adventures_test_bootstrap::manifest::source_tree_framing;
use std::fs;
use std::path::{Path, PathBuf};

const FIXTURE: &str = "tests/fixtures/b2_consumer/roles_diagnostic";
const PACKAGE: &str = "b2_roles_subject";

fn object_mut(value: &mut JsonValue) -> &mut std::collections::BTreeMap<String, JsonValue> {
    match value {
        JsonValue::Object(object) => object,
        _ => panic!("expected JSON object"),
    }
}

fn fixture_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join(FIXTURE)
}

fn source_bytes() -> Vec<u8> {
    source_tree_framing(
        &fixture_root()
            .join("code/packages/rust")
            .join(PACKAGE)
            .join("src"),
    )
    .unwrap()
}

fn validate(
    manifest: &[u8],
    source: &[u8],
) -> coding_adventures_ca_assurance_report::evidence::ValidatedHostRun {
    try_validate(manifest, source).unwrap()
}

fn try_validate(
    manifest: &[u8],
    source: &[u8],
) -> Result<
    coding_adventures_ca_assurance_report::evidence::ValidatedHostRun,
    coding_adventures_ca_assurance_report::evidence::EvidenceError,
> {
    let root = fixture_root();
    let package = root.join("code/packages/rust").join(PACKAGE);
    let spec = fs::read(root.join("code/specs/b2_roles_subject.warrant")).unwrap();
    let bindings = fs::read(package.join("evidence.bindings")).unwrap();
    validate_host_snapshot(HostSnapshotInput {
        package_id: "rust/b2_roles_subject",
        expected_spec_path: "code/specs/b2_roles_subject.warrant",
        spec_bytes: &spec,
        bindings_bytes: Some(&bindings),
        source_frame: source,
        test_manifest: manifest,
        expected: HostSnapshotExpectations::default(),
    })
}

fn manifest_value() -> JsonValue {
    let path = fixture_root()
        .join("code/packages/rust")
        .join(PACKAGE)
        .join("evidence/test-manifest.json");
    JsonValue::parse(&fs::read_to_string(path).unwrap()).unwrap()
}

#[test]
fn exact_writer_snapshot_returns_complete_registered_points_and_role_view() {
    let manifest = fs::read(
        fixture_root()
            .join("code/packages/rust")
            .join(PACKAGE)
            .join("evidence/test-manifest.json"),
    )
    .unwrap();
    let source = source_bytes();
    let run = validate(&manifest, &source);
    let points = run
        .points()
        .expect("bindings provide an authoritative roster");
    assert_eq!(
        points.len(),
        manifest_value()
            .get("tests")
            .unwrap()
            .as_array()
            .unwrap()
            .len()
    );
    assert!(points.iter().any(|point| point.verdict() == "fail"));
    assert_eq!(run.state_role_observations().unwrap().len(), 18);
    assert_eq!(run.state_role_summaries().unwrap().len(), 2);
    assert_eq!(run.source_frame_sha256(), sha256_hex(&source));
    assert_eq!(run.test_manifest_sha256(), sha256_hex(&manifest));
    assert_eq!(run.fingerprint().len(), 64);
}

#[test]
fn deleting_or_reclassifying_a_registered_point_refuses() {
    let source = source_bytes();
    let mut value = manifest_value();
    let rows = match object_mut(&mut value).get_mut("tests").unwrap() {
        JsonValue::Array(rows) => rows,
        _ => unreachable!(),
    };
    let failed = rows
        .iter()
        .position(|row| row.get("verdict").and_then(JsonValue::as_str) == Some("fail"))
        .unwrap();
    rows.remove(failed);
    let deleted = value.to_pretty_string(2);
    assert!(try_validate(deleted.as_bytes(), &source).is_err());

    let mut value = manifest_value();
    let rows = match object_mut(&mut value).get_mut("tests").unwrap() {
        JsonValue::Array(rows) => rows,
        _ => unreachable!(),
    };
    object_mut(&mut rows[0]).insert("kind".into(), JsonValue::String("lemma".into()));
    let reclassified = value.to_pretty_string(2);
    assert!(try_validate(reclassified.as_bytes(), &source).is_err());

    let mut value = manifest_value();
    let rows = match object_mut(&mut value).get_mut("tests").unwrap() {
        JsonValue::Array(rows) => rows,
        _ => unreachable!(),
    };
    object_mut(&mut rows[0]).insert("op".into(), JsonValue::String("foreign_op".into()));
    let foreign_op = value.to_pretty_string(2);
    assert!(try_validate(foreign_op.as_bytes(), &source).is_err());

    let mut value = manifest_value();
    let rows = match object_mut(&mut value).get_mut("tests").unwrap() {
        JsonValue::Array(rows) => rows,
        _ => unreachable!(),
    };
    object_mut(&mut rows[0]).insert("claim".into(), JsonValue::String("foreign_claim".into()));
    let foreign_claim = value.to_pretty_string(2);
    assert!(try_validate(foreign_claim.as_bytes(), &source).is_err());
}

#[test]
fn negative_control_fault_and_target_are_source_bound() {
    let source = source_bytes();
    let control_index = manifest_value()
        .get("tests")
        .and_then(JsonValue::as_array)
        .unwrap()
        .iter()
        .position(|row| row.get("kind").and_then(JsonValue::as_str) == Some("negctl"))
        .expect("fixture has a registered negative control");

    for (field, replacement) in [
        ("fault", JsonValue::String("wrong-fault".into())),
        ("target", JsonValue::String("wrong-target".into())),
        ("fault", JsonValue::from_u64(7)),
    ] {
        let mut value = manifest_value();
        let rows = match object_mut(&mut value).get_mut("tests").unwrap() {
            JsonValue::Array(rows) => rows,
            _ => unreachable!(),
        };
        object_mut(&mut rows[control_index]).insert(field.into(), replacement);
        let changed = value.to_pretty_string(2);
        assert!(
            try_validate(changed.as_bytes(), &source).is_err(),
            "{field}"
        );
    }

    for field in ["fault", "target"] {
        let mut value = manifest_value();
        let rows = match object_mut(&mut value).get_mut("tests").unwrap() {
            JsonValue::Array(rows) => rows,
            _ => unreachable!(),
        };
        object_mut(&mut rows[control_index]).remove(field);
        let changed = value.to_pretty_string(2);
        assert!(
            try_validate(changed.as_bytes(), &source).is_err(),
            "missing {field}"
        );
    }

    for field in ["fault", "target"] {
        let mut value = manifest_value();
        let rows = match object_mut(&mut value).get_mut("tests").unwrap() {
            JsonValue::Array(rows) => rows,
            _ => unreachable!(),
        };
        let positive_index = rows
            .iter()
            .position(|row| row.get("kind").and_then(JsonValue::as_str) == Some("example"))
            .expect("fixture has a positive example");
        object_mut(&mut rows[positive_index])
            .insert(field.into(), JsonValue::String("unexpected".into()));
        let changed = value.to_pretty_string(2);
        assert!(
            try_validate(changed.as_bytes(), &source).is_err(),
            "{field}"
        );
    }
}

#[test]
fn registration_op_and_claim_must_be_present_strings() {
    let source = source_bytes();
    let example_index = manifest_value()
        .get("tests")
        .and_then(JsonValue::as_array)
        .unwrap()
        .iter()
        .position(|row| row.get("kind").and_then(JsonValue::as_str) == Some("example"))
        .expect("fixture has a registered example");

    for (field, wrong_type) in [("op", "op"), ("claim", "claim")] {
        for replacement in [None, Some(JsonValue::Bool(false))] {
            let mut value = manifest_value();
            let rows = match object_mut(&mut value).get_mut("tests").unwrap() {
                JsonValue::Array(rows) => rows,
                _ => unreachable!(),
            };
            let row = object_mut(&mut rows[example_index]);
            match replacement {
                Some(value) => {
                    row.insert(field.into(), value);
                }
                None => {
                    row.remove(field);
                }
            }
            let changed = value.to_pretty_string(2);
            assert!(
                try_validate(changed.as_bytes(), &source).is_err(),
                "malformed {wrong_type}"
            );
        }
    }
}

#[test]
fn coherent_unsigned_verdict_change_gets_a_new_fingerprint() {
    let source = source_bytes();
    let original = manifest_value().to_pretty_string(2);
    let original_run = validate(original.as_bytes(), &source);
    let mut changed = JsonValue::parse(&original).unwrap();
    let rows = match object_mut(&mut changed).get_mut("tests").unwrap() {
        JsonValue::Array(rows) => rows,
        _ => unreachable!(),
    };
    object_mut(&mut rows[0]).insert("verdict".into(), JsonValue::String("fail".into()));
    let changed = changed.to_pretty_string(2);
    let changed_run = validate(changed.as_bytes(), &source);
    assert_ne!(original_run.fingerprint(), changed_run.fingerprint());
}

#[test]
fn reordered_and_extra_registrations_refuse_without_trusting_summaries() {
    let source = source_bytes();
    let mut value = manifest_value();
    let rows = match object_mut(&mut value).get_mut("tests").unwrap() {
        JsonValue::Array(rows) => rows,
        _ => unreachable!(),
    };
    rows.swap(0, 1);
    let reordered = value.to_pretty_string(2);
    assert!(try_validate(reordered.as_bytes(), &source).is_err());

    let mut value = manifest_value();
    let rows = match object_mut(&mut value).get_mut("tests").unwrap() {
        JsonValue::Array(rows) => rows,
        _ => unreachable!(),
    };
    let first = rows[0].clone();
    rows.push(first);
    let extra = value.to_pretty_string(2);
    assert!(try_validate(extra.as_bytes(), &source).is_err());

    let mut value = manifest_value();
    object_mut(&mut value).insert("state_role_summaries".into(), JsonValue::Array(Vec::new()));
    let summary = value.to_pretty_string(2);
    assert!(try_validate(summary.as_bytes(), &source).is_err());

    let mut value = manifest_value();
    object_mut(&mut value).insert("module".into(), JsonValue::String("foreign_module".into()));
    let foreign_module = value.to_pretty_string(2);
    assert!(try_validate(foreign_module.as_bytes(), &source).is_err());
}

#[test]
fn active_profiles_require_explicit_empty_rosters() {
    let source = source_bytes();
    let mut value = manifest_value();
    let rows = match object_mut(&mut value).get_mut("tests").unwrap() {
        JsonValue::Array(rows) => rows,
        _ => unreachable!(),
    };
    let b1_row = rows
        .iter_mut()
        .find(|row| row.get("operation_observations").is_some())
        .unwrap();
    object_mut(b1_row).remove("operation_observations");
    let missing_b1 = value.to_pretty_string(2);
    assert!(try_validate(missing_b1.as_bytes(), &source).is_err());

    let mut value = manifest_value();
    let rows = match object_mut(&mut value).get_mut("tests").unwrap() {
        JsonValue::Array(rows) => rows,
        _ => unreachable!(),
    };
    let b2_empty = rows
        .iter_mut()
        .find(|row| {
            row.get("state_role_observations")
                .and_then(JsonValue::as_array)
                .is_some_and(|observations| observations.is_empty())
        })
        .unwrap();
    object_mut(b2_empty).remove("state_role_observations");
    let missing_b2 = value.to_pretty_string(2);
    assert!(try_validate(missing_b2.as_bytes(), &source).is_err());
}

#[test]
fn ordinary_example_must_keep_its_registered_single_case() {
    let source = source_bytes();
    let mut value = manifest_value();
    let rows = match object_mut(&mut value).get_mut("tests").unwrap() {
        JsonValue::Array(rows) => rows,
        _ => unreachable!(),
    };
    object_mut(&mut rows[0]).insert("cases".into(), JsonValue::from_u64(0));
    let zero_case = value.to_pretty_string(2);
    assert!(try_validate(zero_case.as_bytes(), &source).is_err());
}

#[test]
fn source_frame_and_external_digest_expectations_are_checked() {
    let manifest = fs::read(
        fixture_root()
            .join("code/packages/rust")
            .join(PACKAGE)
            .join("evidence/test-manifest.json"),
    )
    .unwrap();
    let source = source_bytes();
    let mut malformed = source.clone();
    malformed.push(0);
    assert!(try_validate(&manifest, &malformed).is_err());

    let root = fixture_root();
    let package = root.join("code/packages/rust").join(PACKAGE);
    let spec = fs::read(root.join("code/specs/b2_roles_subject.warrant")).unwrap();
    let bindings = fs::read(package.join("evidence.bindings")).unwrap();
    let wrong_spec_digest = "0".repeat(64);
    let result = validate_host_snapshot(HostSnapshotInput {
        package_id: "rust/b2_roles_subject",
        expected_spec_path: "code/specs/b2_roles_subject.warrant",
        spec_bytes: &spec,
        bindings_bytes: Some(&bindings),
        source_frame: &source,
        test_manifest: &manifest,
        expected: HostSnapshotExpectations {
            spec_sha256: Some(&wrong_spec_digest),
            ..HostSnapshotExpectations::default()
        },
    });
    assert!(result.is_err());
}

#[test]
fn legacy_without_bindings_has_no_validated_point_view() {
    let spec = b"warrant legacy_empty v1\n  model truth() -> Bool = true\n";
    let source = [b"warrant-src-v1\0".as_slice(), &0u64.to_le_bytes()].concat();
    let manifest = format!(
        "{{\"schema\":\"warrant-test-evidence-v1\",\"module\":\"legacy_empty\",\
\"spec\":\"code/specs/legacy-empty.warrant\",\"spec_sha256\":\"{}\",\
\"source_sha256\":\"{}\",\"tests\":[]}}",
        sha256_hex(spec),
        sha256_hex(&source)
    );
    let run = validate_legacy_host(
        "rust/legacy-empty",
        "code/specs/legacy-empty.warrant",
        spec,
        &source,
        manifest.as_bytes(),
    );
    assert!(run.points().is_none());
    assert!(run.operation_observations().is_none());
    assert!(run.state_role_summaries().is_none());
}

fn validate_legacy_host(
    package_id: &str,
    spec_path: &str,
    spec: &[u8],
    source: &[u8],
    manifest: &[u8],
) -> coding_adventures_ca_assurance_report::evidence::ValidatedHostRun {
    validate_host_snapshot(HostSnapshotInput {
        package_id,
        expected_spec_path: spec_path,
        spec_bytes: spec,
        bindings_bytes: None,
        source_frame: source,
        test_manifest: manifest,
        expected: HostSnapshotExpectations::default(),
    })
    .unwrap()
}

#[test]
fn host_snapshot_accepts_the_two_document_shapes_and_nothing_else() {
    let spec = b"warrant legacy_empty v1\n  model truth() -> Bool = true\n";
    let source = [b"warrant-src-v1\0".as_slice(), &0u64.to_le_bytes()].concat();
    let attempt = |path: &str| {
        let manifest = format!(
            "{{\"schema\":\"warrant-test-evidence-v1\",\"module\":\"legacy_empty\",\
\"spec\":{},\"spec_sha256\":\"{}\",\"source_sha256\":\"{}\",\"tests\":[]}}",
            JsonValue::String(path.into()).to_pretty_string(0),
            sha256_hex(spec),
            sha256_hex(&source)
        );
        validate_host_snapshot(HostSnapshotInput {
            package_id: "rust/legacy-empty",
            expected_spec_path: path,
            spec_bytes: spec,
            bindings_bytes: None,
            source_frame: &source,
            test_manifest: manifest.as_bytes(),
            expected: HostSnapshotExpectations::default(),
        })
    };
    for good in [
        "code/specs/legacy-empty.warrant",
        "code/specs/contracts/legacy-empty/legacy-empty.warrant",
    ] {
        attempt(good).expect(good);
    }
    for bad in [
        "/code/specs/legacy-empty.warrant",
        "code/specs/../specs/legacy-empty.warrant",
        "code\\specs\\legacy-empty.warrant",
        "code/specs/contracts/other/other.warrant",
        "code/specs/contracts/legacy-empty/other.warrant",
        "code/specs/contracts/other/legacy-empty.warrant",
        "code/specs/contracts/legacy-empty.warrant",
    ] {
        let e = attempt(bad).expect_err(bad);
        assert!(e.0.contains("canonical package assembly"), "{bad}: {e}");
    }
}
