//! A genuine, isolated writer snapshot for the first natural paired-state
//! adapter shape. This is a staged fixture, not a production adopter claim.

extern crate self as d171b_paired_fixture;

use std::path::{Path, PathBuf};

use coding_adventures_bounded_json::{parse as parse_json, serialize as serialize_json, JsonValue};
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

fn dependency_snapshot_is_valid(root: &Path, host: HostSnapshotInput<'_>) -> bool {
    let Ok(dependencies) = capture_dependency_files(root, host.package_id, true) else {
        return false;
    };
    validate_vos_adapter_snapshot(VOSAdapterSnapshotInput::with_dependencies(
        host,
        &dependencies,
    ))
    .is_ok()
}

fn manifest_mutation(manifest: &[u8], mutate: impl FnOnce(&mut JsonValue)) -> Vec<u8> {
    let mut value = parse_json(std::str::from_utf8(manifest).unwrap()).unwrap();
    mutate(&mut value);
    serialize_json(&value).unwrap().into_bytes()
}

fn object_mut(value: &mut JsonValue) -> &mut Vec<(String, JsonValue)> {
    match value {
        JsonValue::Object(fields) => fields,
        _ => panic!("fixture manifest object expected"),
    }
}

fn field_mut<'a>(fields: &'a mut [(String, JsonValue)], name: &str) -> &'a mut JsonValue {
    fields
        .iter_mut()
        .find(|(key, _)| key == name)
        .map(|(_, value)| value)
        .unwrap_or_else(|| panic!("fixture manifest field {name} expected"))
}

fn find_test_mut<'a>(root: &'a mut JsonValue, id: &str) -> Option<&'a mut JsonValue> {
    let fields = object_mut(root);
    let tests = field_mut(fields, "tests");
    let JsonValue::Array(tests) = tests else {
        panic!("fixture tests array expected");
    };
    tests.iter_mut().find(|test| {
        let JsonValue::Object(fields) = test else {
            return false;
        };
        fields.iter().any(|(key, value)| {
            key == "id" && matches!(value, JsonValue::String(value) if value == id)
        })
    })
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
    let getter_point = run
        .host_run()
        .points()
        .unwrap()
        .iter()
        .find(|point| point.id() == "warrant/d171b_paired_fixture/example/cfg_b_is_eight")
        .expect("the exact configuration getter example is registered");
    assert_eq!(getter_point.op(), "cfg_b");
    assert!(!run
        .host_run()
        .operation_observations()
        .unwrap_or_default()
        .iter()
        .any(|row| row.test_id == getter_point.id()));
    assert!(!run
        .host_run()
        .state_role_observations()
        .unwrap_or_default()
        .iter()
        .any(|row| row.test_id == getter_point.id()));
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
    let summaries = run
        .host_run()
        .state_role_summaries()
        .expect("the checked roles produce summaries");
    assert_eq!(summaries.len(), 2);
    assert_eq!(summaries[0].op, "init");
    assert_eq!(summaries[0].init.as_deref(), Some("evidenced"));
    assert_eq!(summaries[0].init_example.as_deref(), Some("init_honest"));
    assert_eq!(summaries[1].op, "advance");
    assert_eq!(summaries[1].closure.as_deref(), Some("evidenced"));
    assert_eq!(summaries[1].closure_row, Some(Some(3)));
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
    let component_dir = root.join("code/packages/rust/d171b-paired-fixture");
    let component_vos_path = component_dir.join("vos.toml");
    let component_cargo_path = component_dir.join("Cargo.toml");
    let contract_vos_path = root.join("code/packages/rust/d171b-paired-contract/contract.vos");

    let alternate_kind =
        b"kind = \"reference\"\ncontract = \"d171b-paired-contract\"\nobligations = [\"safety\"]\n";
    std::fs::write(&component_vos_path, alternate_kind).unwrap();
    let alternate_kind_dependencies =
        capture_dependency_files(&root, host.package_id, true).unwrap();
    let alternate_kind_run = validate_vos_adapter_snapshot(
        VOSAdapterSnapshotInput::with_dependencies(host, &alternate_kind_dependencies),
    )
    .expect("the alternate implementation kind is valid dependency metadata");
    let alternate_kind_error = alternate_kind_run
        .match_reviewed_descriptor("d171b-paired-fixture-v1")
        .expect_err("the exact Production descriptor refuses the Reference kind");
    assert!(alternate_kind_error
        .to_string()
        .contains("component kind or ordered obligations"));

    let contract_with_policy = String::from_utf8(CONTRACT_VOS.to_vec())
        .unwrap()
        .replace("tier safety\n", "tier policy\ntier safety\n");
    assert_ne!(contract_with_policy.as_bytes(), CONTRACT_VOS);
    std::fs::write(&contract_vos_path, &contract_with_policy).unwrap();
    let valid_multi_tier_component = b"kind = \"production\"\ncontract = \"d171b-paired-contract\"\nobligations = [\"policy\", \"safety\"]\n";
    std::fs::write(&component_vos_path, valid_multi_tier_component).unwrap();
    let multi_tier_dependencies = capture_dependency_files(&root, host.package_id, true).unwrap();
    let multi_tier_run = validate_vos_adapter_snapshot(VOSAdapterSnapshotInput::with_dependencies(
        host,
        &multi_tier_dependencies,
    ))
    .expect("the captured two-tier obligation list is valid and canonical");
    let multi_tier_error = multi_tier_run
        .match_reviewed_descriptor("d171b-paired-fixture-v1")
        .expect_err("the descriptor expects exactly the captured single safety tier");
    assert!(multi_tier_error
        .to_string()
        .contains("component kind or ordered obligations"));

    std::fs::write(&component_vos_path, COMPONENT_VOS).unwrap();
    let changed_contract_dependencies =
        capture_dependency_files(&root, host.package_id, true).unwrap();
    let changed_contract_run = validate_vos_adapter_snapshot(
        VOSAdapterSnapshotInput::with_dependencies(host, &changed_contract_dependencies),
    )
    .expect("the component's single safety obligation remains valid for the changed contract");
    let changed_contract_error = changed_contract_run
        .match_reviewed_descriptor("d171b-paired-fixture-v1")
        .expect_err("matching component metadata still requires the exact contract digest");
    assert!(changed_contract_error
        .to_string()
        .contains("captured contract metadata does not match"));
    std::fs::write(&contract_vos_path, CONTRACT_VOS).unwrap();

    for invalid_vos in [
        "contract = \"d171b-paired-contract\"\nobligations = [\"safety\"]\n",
        "kind = \"contract\"\ncontract = \"d171b-paired-contract\"\nobligations = [\"safety\"]\n",
        "kind = \"production\"\ncontract = \"d171b-paired-contract\"\n",
        "kind = \"production\"\ncontract = \"d171b-paired-contract\"\nobligations = [\"policy\"]\n",
    ] {
        std::fs::write(&component_vos_path, invalid_vos).unwrap();
        assert!(
            !dependency_snapshot_is_valid(&root, host),
            "invalid component metadata should be refused: {invalid_vos}"
        );
    }
    std::fs::write(&component_vos_path, COMPONENT_VOS).unwrap();

    let regular_dependency_table = b"[package]\nname = \"d171b-paired-fixture\"\nversion = \"0.1.0\"\n[[package.metadata.records]]\nlabel = \"unrelated\"\n[dependencies.d171b-paired-contract]\npath = \"../d171b-paired-contract\"\n";
    std::fs::write(&component_cargo_path, regular_dependency_table).unwrap();
    assert!(dependency_snapshot_is_valid(&root, host));
    let regular_parent_and_child_tables = b"[package]\nname = \"d171b-paired-fixture\"\nversion = \"0.1.0\"\n[dependencies]\n[dependencies.d171b-paired-contract]\npath = \"../d171b-paired-contract\"\n";
    std::fs::write(&component_cargo_path, regular_parent_and_child_tables).unwrap();
    assert!(dependency_snapshot_is_valid(&root, host));
    let child_then_parent_with_unrelated_key = b"[package]\nname = \"d171b-paired-fixture\"\nversion = \"0.1.0\"\n[dependencies.d171b-paired-contract]\npath = \"../d171b-paired-contract\"\n[dependencies]\nother = \"unrelated\"\n";
    std::fs::write(&component_cargo_path, child_then_parent_with_unrelated_key).unwrap();
    assert!(dependency_snapshot_is_valid(&root, host));
    let inline_identity_and_dependency = b"package = { name = \"d171b-paired-fixture\", version = \"0.1.0\" }\ndependencies = { d171b-paired-contract = { path = \"../d171b-paired-contract\" } }\n";
    std::fs::write(&component_cargo_path, inline_identity_and_dependency).unwrap();
    assert!(dependency_snapshot_is_valid(&root, host));
    for (index, invalid_cargo) in [
        b"[[package]]\nname = \"d171b-paired-fixture\"\nversion = \"0.1.0\"\n[dependencies.d171b-paired-contract]\npath = \"../d171b-paired-contract\"\n".as_slice(),
        b"[package]\nname = \"d171b-paired-fixture\"\nversion = \"0.1.0\"\n[[dependencies.d171b-paired-contract]]\npath = \"../d171b-paired-contract\"\n".as_slice(),
        b"[package]\nname = \"d171b-paired-fixture\"\nversion = \"0.1.0\"\n[dependencies.d171b-paired-contract]\npath = \"../wrong-contract\"\n[[bin]]\nname = \"unrelated\"\npath = \"src/main.rs\"\n[dependencies.d171b-paired-contract]\npath = \"../d171b-paired-contract\"\n".as_slice(),
        b"[package]\nname = \"d171b-paired-fixture\"\nversion = \"0.1.0\"\n[[dependencies]]\nd171b-paired-contract = { path = \"../d171b-paired-contract\" }\n".as_slice(),
        b"[package]\nname = \"d171b-paired-fixture\"\nversion = \"0.1.0\"\n[dependencies]\nd171b-paired-contract = { path = \"../d171b-paired-contract\" }\n[dependencies.d171b-paired-contract]\npath = \"../d171b-paired-contract\"\n".as_slice(),
        b"[package]\nname = \"d171b-paired-fixture\"\nversion = \"0.1.0\"\n[dependencies]\nd171b-paired-contract = { path = \"../d171b-paired-contract\" }\n[[bin]]\nname = \"unrelated\"\npath = \"src/main.rs\"\n[dependencies]\nd171b-paired-contract.path = \"../d171b-paired-contract\"\n".as_slice(),
        b"dependencies = false\n[package]\nname = \"d171b-paired-fixture\"\nversion = \"0.1.0\"\n[dependencies.d171b-paired-contract]\npath = \"../d171b-paired-contract\"\n".as_slice(),
        b"[[package]]\nname = \"d171b-paired-fixture\"\nversion = \"0.1.0\"\n[dependencies.d171b-paired-contract]\npath = \"../d171b-paired-contract\"\n".as_slice(),
        b"[package]\nname = \"d171b-paired-fixture\"\nversion = \"0.1.0\"\n[dependencies]\nd171b-paired-contract = { path = \"../d171b-paired-contract\" }\n[[bin]]\nname = \"unrelated\"\npath = \"src/main.rs\"\n[dependencies]\nd171b-paired-contract.path = \"../d171b-paired-contract\"\n".as_slice(),
        b"[package]\nname = \"d171b-paired-fixture\"\nversion = \"0.1.0\"\n[dependencies.d171b-paired-contract]\npath = \"../d171b-paired-contract\"\n[[bin]]\nname = \"unrelated\"\npath = \"src/main.rs\"\n[dependencies]\nd171b-paired-contract.path = \"../d171b-paired-contract\"\n".as_slice(),
        b"package = {}\npackage.name = \"d171b-paired-fixture\"\npackage.version = \"0.1.0\"\n[dependencies.d171b-paired-contract]\npath = \"../d171b-paired-contract\"\n".as_slice(),
        b"dependencies.d171b-paired-contract = {}\ndependencies.d171b-paired-contract.path = \"../d171b-paired-contract\"\n[package]\nname = \"d171b-paired-fixture\"\nversion = \"0.1.0\"\n".as_slice(),
        b"dependencies = { d171b-paired-contract = {} }\ndependencies.d171b-paired-contract.path = \"../d171b-paired-contract\"\n[package]\nname = \"d171b-paired-fixture\"\nversion = \"0.1.0\"\n".as_slice(),
        b"dependencies = { d171b-paired-contract = {}, d171b-paired-contract.path = \"../d171b-paired-contract\" }\n[package]\nname = \"d171b-paired-fixture\"\nversion = \"0.1.0\"\n".as_slice(),
        b"dependencies = { d171b-paired-contract.path = \"../d171b-paired-contract\", d171b-paired-contract = {} }\n[package]\nname = \"d171b-paired-fixture\"\nversion = \"0.1.0\"\n".as_slice(),
        b"dependencies = { d171b-paired-contract = { path = \"../d171b-paired-contract\" }, d171b-paired-contract.extra = \"ignored\" }\n[package]\nname = \"d171b-paired-fixture\"\nversion = \"0.1.0\"\n".as_slice(),
        b"[package]\nname = \"d171b-paired-fixture\"\nversion = \"0.1.0\"\n[dependencies.d171b-paired-contract]\npath = \"../d171b-paired-contract\"\npath.extra = \"ignored\"\n".as_slice(),
        b"package.name = \"d171b-paired-fixture\"\npackage.version = \"0.1.0\"\n[package]\nversion = \"0.1.0\"\n[dependencies.d171b-paired-contract]\npath = \"../d171b-paired-contract\"\n".as_slice(),
        b"[package]\nname = \"d171b-paired-fixture\"\nversion = \"0.1.0\"\n[dependencies]\nd171b-paired-contract.path = \"../d171b-paired-contract\"\n[dependencies.d171b-paired-contract]\npath = \"../d171b-paired-contract\"\n".as_slice(),
        b"package = { name = \"d171b-paired-fixture\", version = \"0.1.0\" }\ndependencies.d171b-paired-contract.path = \"../d171b-paired-contract\"\n[dependencies]\nother = \"unrelated\"\n".as_slice(),
        b"[package]\nname = \"d171b-paired-fixture\"\nversion = \"0.1.0\"\n[dependencies.d171b-paired-contract]\npath = \"../d171b-paired-contract\"\n[dependencies]\nd171b-paired-contract.package = \"d171b-paired-contract\"\n".as_slice(),
        b"[package]\nname = \"d171b-paired-fixture\"\nversion = \"0.1.0\"\n[dependencies.d171b-paired-contract]\npath = \"../d171b-paired-contract\"\n[dependencies]\nd171b-paired-contract.features = []\n".as_slice(),
        b"[package]\nname = \"d171b-paired-fixture\"\nversion = \"0.1.0\"\n[dependencies]\nd171b-paired-contract.path = \"../d171b-paired-contract\"\n[dependencies.d171b-paired-contract]\npath = \"../d171b-paired-contract\"\nd171b-paired-contract.package.name = \"unexpected\"\n".as_slice(),
        b"[package]\nname = \"d171b-paired-fixture\"\nversion = \"0.1.0\"\n[dependencies.d171b-paired-contract]\npath = \"../d171b-paired-contract\"\npackage.name = \"unexpected\"\n".as_slice(),
    ]
    .into_iter()
    .enumerate()
    {
        std::fs::write(&component_cargo_path, invalid_cargo).unwrap();
        assert!(
            !dependency_snapshot_is_valid(&root, host),
            "ambiguous or array-table Cargo identity should be refused (case {index}): {}",
            std::str::from_utf8(invalid_cargo).unwrap()
        );
    }
    std::fs::write(&component_cargo_path, COMPONENT_CARGO).unwrap();

    let getter_id = "warrant/d171b_paired_fixture/example/cfg_b_is_eight";
    let failed_getter_manifest = manifest_mutation(&manifest, |root| {
        let point = find_test_mut(root, getter_id).expect("getter point exists");
        let fields = object_mut(point);
        *field_mut(fields, "verdict") = JsonValue::String("fail".into());
    });
    let failed_getter_host = HostSnapshotInput {
        test_manifest: &failed_getter_manifest,
        ..host
    };
    let failed_getter = validate_vos_adapter_snapshot(VOSAdapterSnapshotInput::with_dependencies(
        failed_getter_host,
        &dependencies,
    ))
    .expect("a coherent unsigned failing getter remains a diagnostic host run");
    assert_eq!(failed_getter.configuration_label(), None);
    assert!(failed_getter
        .match_reviewed_descriptor("d171b-paired-fixture-v1")
        .is_err());
    let failed_summaries = failed_getter.host_run().state_role_summaries().unwrap();
    assert_eq!(failed_summaries[0].init.as_deref(), Some("evidenced"));
    assert_eq!(failed_summaries[1].closure.as_deref(), Some("evidenced"));

    let missing_getter_manifest = manifest_mutation(&manifest, |root| {
        let fields = object_mut(root);
        let JsonValue::Array(tests) = field_mut(fields, "tests") else {
            panic!("fixture tests array expected");
        };
        tests.retain(|test| {
            let JsonValue::Object(fields) = test else {
                return true;
            };
            !fields.iter().any(|(key, value)| {
                key == "id" && matches!(value, JsonValue::String(value) if value == getter_id)
            })
        });
    });
    assert!(
        validate_vos_adapter_snapshot(VOSAdapterSnapshotInput::with_dependencies(
            HostSnapshotInput {
                test_manifest: &missing_getter_manifest,
                ..host
            },
            &dependencies,
        ))
        .is_err()
    );

    let bindings_mismatch = [BINDINGS, b"\n"].concat();
    assert!(
        validate_vos_adapter_snapshot(VOSAdapterSnapshotInput::with_dependencies(
            HostSnapshotInput {
                bindings_bytes: Some(&bindings_mismatch),
                ..host
            },
            &dependencies,
        ))
        .is_err()
    );

    for (index, (old, new)) in [
        ("const B: u8 = 8;", "const B: u8 = 9;"),
        ("code: mode,", "code: state.code,"),
        ("pub code: u8,", "pub code: u16,"),
    ]
    .into_iter()
    .enumerate()
    {
        let source_dir = root.join(format!("source-mutation-{index}"));
        std::fs::create_dir(&source_dir).unwrap();
        let source_text = std::fs::read_to_string(fixture_source().join("lib.rs")).unwrap();
        assert!(source_text.contains(old), "source mutation anchor exists");
        std::fs::write(source_dir.join("lib.rs"), source_text.replacen(old, new, 1)).unwrap();
        let changed_frame = source_tree_framing(&source_dir).unwrap();
        let changed_manifest = manifest_mutation(&manifest, |root| {
            let fields = object_mut(root);
            *field_mut(fields, "source_sha256") = JsonValue::String(sha256_hex(&changed_frame));
        });
        let changed_host = HostSnapshotInput {
            source_frame: &changed_frame,
            test_manifest: &changed_manifest,
            ..host
        };
        let changed = validate_vos_adapter_snapshot(VOSAdapterSnapshotInput::with_dependencies(
            changed_host,
            &dependencies,
        ))
        .expect("coherently repinned source mutation remains host evidence");
        assert!(changed
            .match_reviewed_descriptor("d171b-paired-fixture-v1")
            .is_err());
        assert_eq!(changed.configuration_label(), None);
    }
    let mismatched_contract = String::from_utf8(CONTRACT_VOS.to_vec())
        .unwrap()
        .replace("config B 8", "config B 9");
    std::fs::write(&contract_vos_path, mismatched_contract).unwrap();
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
    std::fs::write(&contract_vos_path, malformed_contract).unwrap();
    let malformed = capture_dependency_files(&root, host.package_id, true).unwrap();
    assert!(
        validate_vos_adapter_snapshot(
            VOSAdapterSnapshotInput::with_dependencies(host, &malformed,)
        )
        .is_err()
    );
    std::fs::remove_dir_all(root).expect("remove only this test's temporary dependency tree");
}
