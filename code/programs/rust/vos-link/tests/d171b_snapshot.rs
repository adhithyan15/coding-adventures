use std::fs;
use std::path::{Path, PathBuf};

use coding_adventures_ca_assurance_report::evidence::{
    HostSnapshotExpectations, HostSnapshotInput,
};
use coding_adventures_sha256::sha256_hex;
use coding_adventures_test_bootstrap::manifest::source_tree_framing;
use vos_link::adopter::{
    capture_dependency_files, validate_vos_adapter_snapshot, VOSAdapterSnapshotInput,
};

const FIXTURE_ROOT_FROM_LINK: &str =
    "../../../packages/rust/ca-assurance-report/tests/fixtures/b2_consumer/roles_diagnostic";
const SPEC: &[u8] = include_bytes!(
    "../../../../packages/rust/ca-assurance-report/tests/fixtures/b2_consumer/roles_diagnostic/code/specs/b2_roles_subject.warrant"
);
const BINDINGS: &[u8] = include_bytes!(
    "../../../../packages/rust/ca-assurance-report/tests/fixtures/b2_consumer/roles_diagnostic/code/packages/rust/b2_roles_subject/evidence.bindings"
);
const TEST_MANIFEST: &[u8] = include_bytes!(
    "../../../../packages/rust/ca-assurance-report/tests/fixtures/b2_consumer/roles_diagnostic/code/packages/rust/b2_roles_subject/evidence/test-manifest.json"
);

fn fixture_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join(FIXTURE_ROOT_FROM_LINK)
        .canonicalize()
        .expect("the checked-in D171a writer fixture exists")
}

fn input(source_frame: &[u8]) -> HostSnapshotInput<'_> {
    HostSnapshotInput {
        package_id: "rust/b2_roles_subject",
        expected_spec_path: "code/specs/b2_roles_subject.warrant",
        spec_bytes: SPEC,
        bindings_bytes: Some(BINDINGS),
        source_frame,
        test_manifest: TEST_MANIFEST,
        expected: HostSnapshotExpectations::default(),
    }
}

#[test]
fn d171b_capture_reuses_one_real_d171a_writer_snapshot() {
    let root = fixture_root();
    let frame = source_tree_framing(&root.join("code/packages/rust/b2_roles_subject/src"))
        .expect("frame the exact checked-in fixture source");
    let captured =
        validate_vos_adapter_snapshot(VOSAdapterSnapshotInput::from_host_snapshot(input(&frame)))
            .expect(
                "D171a and D171b consume the same immutable source/spec/binding/manifest bytes",
            );

    let host = captured.host_run();
    assert_eq!(host.package_id(), "rust/b2_roles_subject");
    assert!(host.points().is_some_and(|points| !points.is_empty()));
    assert_eq!(
        host.state_role_observations().map_or(0, |rows| rows.len()),
        18
    );
    let roles = captured
        .state_roles()
        .expect("the exact bindings declare checked step and init roles");
    assert_eq!(roles.roles.len(), 2);
    assert_eq!(roles.roles[0].op, "start");
    assert_eq!(roles.roles[1].op, "advance");
    assert!(captured
        .source_files()
        .iter()
        .any(|file| file.path == "lib.rs"));
    let source = captured
        .lex_source_file("lib.rs")
        .expect("use the repository Rust lexer and bracket index");
    assert!(source.toks.iter().any(|token| token.is_ident("advance")));
    assert_eq!(source.toks.len(), source.pair.len());
    assert!(captured.lex_source_file("missing.rs").is_err());
    assert_eq!(captured.spec_bytes(), SPEC);
    assert_eq!(captured.bindings_bytes(), Some(BINDINGS));
}

#[test]
fn d171b_capture_refuses_a_different_source_frame() {
    let root = fixture_root();
    let mut frame = source_tree_framing(&root.join("code/packages/rust/b2_roles_subject/src"))
        .expect("frame the exact checked-in fixture source");
    frame.push(0);
    assert!(
        validate_vos_adapter_snapshot(VOSAdapterSnapshotInput::from_host_snapshot(input(&frame,)))
            .is_err()
    );
}

#[test]
fn roleless_real_writer_snapshot_with_bindings_remains_no_roles() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../../")
        .canonicalize()
        .expect("workspace root");
    let package = root.join("code/packages/rust/vos-sched-rr");
    let spec = fs::read(root.join("code/specs/vos-sched-rr.warrant")).unwrap();
    let bindings = fs::read(package.join("evidence.bindings")).unwrap();
    let manifest = fs::read(package.join("evidence/test-manifest.json")).unwrap();
    let frame = source_tree_framing(&package.join("src")).unwrap();
    let dependencies = capture_dependency_files(&root, "rust/vos-sched-rr", true)
        .expect("capture the component and sibling contract metadata once");
    let run = validate_vos_adapter_snapshot(VOSAdapterSnapshotInput::with_dependencies(
        HostSnapshotInput {
            package_id: "rust/vos-sched-rr",
            expected_spec_path: "code/specs/vos-sched-rr.warrant",
            spec_bytes: &spec,
            bindings_bytes: Some(&bindings),
            source_frame: &frame,
            test_manifest: &manifest,
            expected: HostSnapshotExpectations::default(),
        },
        &dependencies,
    ))
    .expect("the current real scheduler writer snapshot has valid roleless bindings");
    assert!(run.state_roles().is_none());
    assert!(run.host_run().state_role_summaries().is_none());
    assert!(run.has_dependency_snapshot());
    assert!(run.dependency_fingerprint().is_some());
    assert_eq!(run.configuration_label(), None);

    let b2_root = fixture_root();
    let b2_frame =
        source_tree_framing(&b2_root.join("code/packages/rust/b2_roles_subject/src")).unwrap();
    assert!(
        validate_vos_adapter_snapshot(VOSAdapterSnapshotInput::with_dependencies(
            input(&b2_frame),
            &dependencies,
        ))
        .is_err()
    );
}

#[test]
fn absent_legacy_bindings_do_not_create_a_role_plan() {
    let spec = b"warrant legacy_empty v1\n  model truth() -> Bool = true\n";
    let frame = [b"warrant-src-v1\0".as_slice(), &0u64.to_le_bytes()].concat();
    let manifest = format!(
        "{{\"schema\":\"warrant-test-evidence-v1\",\"module\":\"legacy_empty\",\
\"spec\":\"code/specs/legacy-empty.warrant\",\"spec_sha256\":\"{}\",\
\"source_sha256\":\"{}\",\"tests\":[]}}",
        sha256_hex(spec),
        sha256_hex(&frame)
    );
    let run = validate_vos_adapter_snapshot(VOSAdapterSnapshotInput::from_host_snapshot(
        HostSnapshotInput {
            package_id: "rust/legacy-empty",
            expected_spec_path: "code/specs/legacy-empty.warrant",
            spec_bytes: spec,
            bindings_bytes: None,
            source_frame: &frame,
            test_manifest: manifest.as_bytes(),
            expected: HostSnapshotExpectations::default(),
        },
    ))
    .expect("the legacy D171a no-bindings envelope remains roleless");
    assert!(run.state_roles().is_none());
    assert!(run.host_run().points().is_none());
    assert!(run.host_run().state_role_summaries().is_none());
}
