//! A genuine, isolated writer snapshot for the first natural paired-state
//! adapter shape. This is a staged fixture, not a production adopter claim.

extern crate self as d171b_paired_fixture;

use std::path::{Path, PathBuf};

use coding_adventures_ca_assurance_report::evidence::{
    HostSnapshotExpectations, HostSnapshotInput,
};
use coding_adventures_sha256::sha256_hex;
use coding_adventures_test_bootstrap::manifest::source_tree_framing;
use vos_link::adopter::{
    capture_dependency_files, validate_vos_adapter_snapshot, VOSAdapterSnapshotInput,
};

#[path = "fixtures/d171b_paired/src/lib.rs"]
mod subject;
pub use subject::*;

#[path = "fixtures/d171b_paired/generated/warrant_evidence.rs"]
#[allow(
    clippy::collapsible_if,
    clippy::collapsible_match,
    clippy::empty_line_after_doc_comments,
    clippy::needless_return,
    clippy::type_complexity,
    dead_code,
    unused_variables
)]
mod generated;

const SPEC: &[u8] = include_bytes!("fixtures/d171b_paired/spec.warrant");
const BINDINGS: &[u8] = include_bytes!("fixtures/d171b_paired/evidence.bindings");
const COMPONENT_VOS: &[u8] =
    include_bytes!("fixtures/d171b_paired/dependencies/component.vos.toml");
const COMPONENT_CARGO: &[u8] =
    include_bytes!("fixtures/d171b_paired/dependencies/component.Cargo.toml");
const CONTRACT_VOS_TOML: &[u8] =
    include_bytes!("fixtures/d171b_paired/dependencies/contract.vos.toml");
const CONTRACT_CARGO: &[u8] =
    include_bytes!("fixtures/d171b_paired/dependencies/contract.Cargo.toml");
const CONTRACT_VOS: &[u8] = include_bytes!("fixtures/d171b_paired/dependencies/contract.vos");

fn fixture_source() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/d171b_paired/src")
}

fn fixture_repository_root() -> PathBuf {
    let trusted_temp = std::env::temp_dir()
        .canonicalize()
        .expect("the operating-system temp directory is a trusted test base");
    let root = trusted_temp.join(format!("vos-d171b-dependencies-{}", std::process::id()));
    std::fs::create_dir(&root).expect("create a fresh private test root");
    let component = root.join("code/packages/rust/d171b-paired-fixture");
    let contract = root.join("code/packages/rust/d171b-paired-contract");
    std::fs::create_dir_all(&component).expect("create temporary component fixture");
    std::fs::create_dir_all(&contract).expect("create temporary contract fixture");
    std::fs::create_dir_all(root.join("code/specs")).expect("create expected specs directory");
    std::fs::write(component.join("vos.toml"), COMPONENT_VOS).unwrap();
    std::fs::write(component.join("Cargo.toml"), COMPONENT_CARGO).unwrap();
    std::fs::write(contract.join("vos.toml"), CONTRACT_VOS_TOML).unwrap();
    std::fs::write(contract.join("Cargo.toml"), CONTRACT_CARGO).unwrap();
    std::fs::write(contract.join("contract.vos"), CONTRACT_VOS).unwrap();
    root
}

#[test]
fn paired_transition_uses_one_real_writer_publication() {
    for key in [
        "WARRANT_EVIDENCE_FAULT",
        "WARRANT_EVIDENCE_FILTER",
        "WARRANT_EVIDENCE_ATTACK",
    ] {
        std::env::remove_var(key);
    }

    let root = fixture_repository_root();
    let output = root.join("test-manifest.json");
    let _ = std::fs::remove_file(&output);
    std::env::set_var("WARRANT_EVIDENCE_OUT", &output);

    // The generated runner installs a quiet panic hook for expected subject
    // panics. Restore this test process's hook before asserting on its result.
    let previous_hook = std::panic::take_hook();
    let exit = generated::run_main(&fixture_source());
    std::panic::set_hook(previous_hook);

    std::env::remove_var("WARRANT_EVIDENCE_OUT");
    assert_eq!(exit, 0, "the complete positive writer suite passes");
    let manifest = std::fs::read(&output).expect("the real writer emitted the manifest");
    let source_frame = source_tree_framing(&fixture_source())
        .expect("frame the same exact source bytes used by the writer");
    if let Some(retain) = std::env::var_os("VOS_D171B_RETAIN_DIR") {
        let retain = PathBuf::from(retain);
        std::fs::create_dir(&retain).expect("create a fresh retained evidence directory");
        std::fs::write(retain.join("test-manifest.json"), &manifest).unwrap();
        std::fs::write(retain.join("warrant-src-v1.bin"), &source_frame).unwrap();
        std::fs::write(retain.join("spec.warrant"), SPEC).unwrap();
        std::fs::write(retain.join("evidence.bindings"), BINDINGS).unwrap();
        std::fs::write(retain.join("component.vos.toml"), COMPONENT_VOS).unwrap();
        std::fs::write(retain.join("component.Cargo.toml"), COMPONENT_CARGO).unwrap();
        std::fs::write(retain.join("contract.vos.toml"), CONTRACT_VOS_TOML).unwrap();
        std::fs::write(retain.join("contract.Cargo.toml"), CONTRACT_CARGO).unwrap();
        std::fs::write(retain.join("contract.vos"), CONTRACT_VOS).unwrap();
        let receipt = format!(
            "package_id={}\nmodule={}\nspec_sha256={}\nbindings_sha256={}\nsource_frame_sha256={}\nmanifest_sha256={}\nnative_source_sha256={}\n",
            "rust/d171b-paired-fixture",
            "d171b_paired_fixture",
            sha256_hex(SPEC),
            sha256_hex(BINDINGS),
            sha256_hex(&source_frame),
            sha256_hex(&manifest),
            sha256_hex(include_bytes!("fixtures/d171b_paired/src/lib.rs")),
        );
        std::fs::write(retain.join("receipt.txt"), receipt).unwrap();
    }
    std::fs::remove_file(&output).expect("remove only this test's temporary output");
    let host = HostSnapshotInput {
        package_id: "rust/d171b-paired-fixture",
        expected_spec_path: "code/specs/d171b-paired-fixture.warrant",
        spec_bytes: SPEC,
        bindings_bytes: Some(BINDINGS),
        source_frame: &source_frame,
        test_manifest: &manifest,
        expected: HostSnapshotExpectations::default(),
    };
    let without_dependencies =
        validate_vos_adapter_snapshot(VOSAdapterSnapshotInput::from_host_snapshot(host))
            .expect("the generic host snapshot does not require optional dependency metadata");
    assert_eq!(without_dependencies.configuration_label(), None);
    assert!(without_dependencies
        .match_reviewed_descriptor("d171b-paired-fixture-v1")
        .is_err());
    let dependencies = capture_dependency_files(&root, host.package_id, true)
        .expect("capture bounded VOS and Cargo dependency bytes");
    let run = validate_vos_adapter_snapshot(VOSAdapterSnapshotInput::with_dependencies(
        host,
        &dependencies,
    ))
    .expect("D171a validates the actual writer bytes before the VOS adapter sees them");

    assert_eq!(sha256_hex(SPEC), generated::SPEC_SHA256);
    assert_eq!(run.host_run().package_id(), "rust/d171b-paired-fixture");
    assert!(run.host_run().points().is_some_and(|points| {
        !points.is_empty() && points.iter().all(|point| point.verdict() == "pass")
    }));
    assert_eq!(
        run.host_run()
            .state_role_observations()
            .map_or(0, |rows| rows.len()),
        5
    );
    let roles = run
        .state_roles()
        .expect("fixture declares typed init and step roles");
    assert_eq!(roles.roles.len(), 2);
    assert_eq!(roles.roles[0].op, "init");
    assert_eq!(roles.roles[1].op, "advance");
    assert!(roles.roles[1].closure.is_some());
    let matched = run
        .match_reviewed_descriptor("d171b-paired-fixture-v1")
        .expect("the closed fixture descriptor matches exact source and Warrant roles");
    assert_eq!(matched.descriptor_id(), "d171b-paired-fixture-v1");
    assert_eq!(
        matched.source_sha256(),
        sha256_hex(include_bytes!("fixtures/d171b_paired/src/lib.rs"))
    );
    assert_ne!(matched.fingerprint(), run.fingerprint());
    assert_eq!(matched.fingerprint().len(), 64);
    assert_eq!(matched.configuration_label(), Some(("B", 8)));
    assert_eq!(run.configuration_label(), None);
    assert!(run
        .match_reviewed_descriptor("caller-selected-arbitrary-descriptor")
        .is_err());
    let contract_path = root.join("code/packages/rust/d171b-paired-contract/contract.vos");
    let mismatched_contract = String::from_utf8(CONTRACT_VOS.to_vec())
        .unwrap()
        .replace("config B 8", "config B 9");
    std::fs::write(&contract_path, mismatched_contract).unwrap();
    let mismatched = capture_dependency_files(&root, host.package_id, true).unwrap();
    let mismatched_run = validate_vos_adapter_snapshot(VOSAdapterSnapshotInput::with_dependencies(
        host,
        &mismatched,
    ))
    .expect("a different captured contract remains a valid unlabelled host snapshot");
    assert!(mismatched_run
        .match_reviewed_descriptor("d171b-paired-fixture-v1")
        .is_err());
    let malformed_contract = String::from_utf8(CONTRACT_VOS.to_vec())
        .unwrap()
        .replace("config B 8", "config B true");
    std::fs::write(&contract_path, malformed_contract).unwrap();
    let malformed = capture_dependency_files(&root, host.package_id, true).unwrap();
    assert!(
        validate_vos_adapter_snapshot(
            VOSAdapterSnapshotInput::with_dependencies(host, &malformed,)
        )
        .is_err()
    );
    std::fs::remove_dir_all(root).expect("remove only this test's temporary dependency tree");
}
