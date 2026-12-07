//! Consumer regressions over manifests written by the real Warrant B2 fixtures.

use coding_adventures_ca_assurance_report::evidence::Evidence;
use coding_adventures_sha256::sha256_hex;
use std::fs;
use std::path::{Path, PathBuf};

const FIXTURE_ROOT: &str = "tests/fixtures/b2_consumer";

struct Snapshot {
    root: PathBuf,
    package_dir: PathBuf,
}

impl Drop for Snapshot {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

fn copy_tree(from: &Path, to: &Path) {
    fs::create_dir_all(to).unwrap();
    for entry in fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        let target = to.join(entry.file_name());
        if entry.file_type().unwrap().is_dir() {
            copy_tree(&entry.path(), &target);
        } else {
            fs::copy(entry.path(), target).unwrap();
        }
    }
}

fn snapshot(case: &str, package: &str) -> Snapshot {
    let manifest_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
    let fixture_root = manifest_dir.join(FIXTURE_ROOT);
    let case_root = fixture_root.join(case);
    let root = std::env::temp_dir().join(format!(
        "ca-assurance-b2-role-{case}-{}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&root);
    let package_dir = root.join("code/packages/rust").join(package);

    copy_tree(
        &fixture_root.join("shared/code/assumptions"),
        &root.join("code/assumptions"),
    );
    copy_tree(
        &case_root.join("code/packages/rust").join(package),
        &package_dir,
    );
    copy_tree(&case_root.join("code/specs"), &root.join("code/specs"));
    Snapshot { root, package_dir }
}

struct Pins {
    manifest: &'static str,
    source: &'static str,
    spec: &'static str,
    bindings: &'static str,
}

fn assert_snapshot_pins(package_dir: &Path, pins: Pins) {
    let manifest_path = package_dir.join("evidence/test-manifest.json");
    let manifest_bytes = fs::read(&manifest_path).unwrap();
    assert_eq!(sha256_hex(&manifest_bytes), pins.manifest);
    let manifest = coding_adventures_ca_assurance_report::json::JsonValue::parse(
        std::str::from_utf8(&manifest_bytes).unwrap(),
    )
    .unwrap();
    let object = manifest.as_object().unwrap();
    assert_eq!(
        object.get("source_sha256").and_then(|v| v.as_str()),
        Some(pins.source)
    );
    assert_eq!(
        object.get("spec_sha256").and_then(|v| v.as_str()),
        Some(pins.spec)
    );
    assert_eq!(
        object
            .get("state_role_bindings_sha256")
            .and_then(|v| v.as_str()),
        Some(pins.bindings)
    );

    let spec_path = package_dir
        .ancestors()
        .nth(3)
        .expect("package is nested under code/packages/rust")
        .join("specs")
        .join(format!(
            "{}.warrant",
            package_dir.file_name().unwrap().to_string_lossy()
        ));
    let raw_spec = fs::read(spec_path).unwrap();
    assert_eq!(sha256_hex(&raw_spec), pins.spec);
    let raw_bindings = fs::read(package_dir.join("evidence.bindings")).unwrap();
    assert_eq!(sha256_hex(&raw_bindings), pins.bindings);
    let framed_source =
        coding_adventures_test_bootstrap::manifest::source_tree_framing(&package_dir.join("src"))
            .unwrap();
    assert_eq!(sha256_hex(&framed_source), pins.source);
}

fn checked_in_input(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../warrant-grammar/tests")
        .join(name)
}

fn assert_writer_inputs(
    package_dir: &Path,
    spec_fixture: &str,
    bindings_fixture: &str,
    source_fixture: &str,
    capabilities_fixture: &str,
) {
    let package_name = package_dir.file_name().unwrap().to_string_lossy();
    let spec_name = format!("fixtures/{spec_fixture}");
    let bindings_name = format!("fixtures/{bindings_fixture}");
    let source_name = format!("support/{source_fixture}");
    let capabilities_name = format!("fixtures/{capabilities_fixture}");
    let fixture_specs = checked_in_input(&spec_name);
    let fixture_bindings = checked_in_input(&bindings_name);
    let fixture_source = checked_in_input(&source_name);
    let fixture_capabilities = checked_in_input(&capabilities_name);

    let snapshot_root = package_dir.ancestors().nth(3).unwrap();
    assert_eq!(
        fs::read(
            snapshot_root
                .join("specs")
                .join(format!("{package_name}.warrant"))
        )
        .unwrap(),
        fs::read(fixture_specs).unwrap()
    );
    assert_eq!(
        fs::read(package_dir.join("evidence.bindings")).unwrap(),
        fs::read(fixture_bindings).unwrap()
    );
    assert_eq!(
        fs::read(package_dir.join("src/lib.rs")).unwrap(),
        fs::read(fixture_source).unwrap()
    );
    assert_eq!(
        fs::read(package_dir.join("src/capabilities.rs")).unwrap(),
        fs::read(fixture_capabilities).unwrap()
    );
}

#[test]
fn actual_writer_diagnostics_keep_failed_and_unevaluable_closure_observations() {
    let fixture = snapshot("roles_diagnostic", "b2_roles_subject");
    assert_writer_inputs(
        &fixture.package_dir,
        "b2_roles.warrant",
        "b2_roles.bindings",
        "b2_roles_subject.rs",
        "b2_roles_capabilities.rs",
    );
    assert_snapshot_pins(
        &fixture.package_dir,
        Pins {
            manifest: "6c518d993f652eabc251b56e61bee1c4ff73b09cb6cc15d335f6141280da2105",
            source: "9eb8db6181cb3ac7aed2c00fc61fa8761d391fe05f3043bb4284c4be0c0880af",
            spec: "0ab707578e8045ffd8ca5cdeecb10e95b42012581ae3c69b0afc1bb9a1ede6d2",
            bindings: "f674396d8bb016d4ecfdf35c89cda4f5d79a30b96d825dced539a8c5aed2b4ba",
        },
    );

    let evidence = Evidence::load(&fixture.package_dir).expect("actual writer bundle loads");
    let observations = evidence
        .state_role_observations_for_report()
        .expect("checked source declares state roles");
    let failed_id = "warrant/b2_roles/example/advance_closure_failure";
    let failed = observations
        .iter()
        .find(|row| row.test_id == failed_id && row.op == "advance")
        .expect("failed parent retains its step observation");
    assert_eq!(failed.calls_completed, 1);
    assert_eq!(failed.closure_violated, Some(1));
    assert_eq!(failed.closure_row, Some(Some(2)));
    assert_eq!(
        evidence
            .tests
            .iter()
            .find(|row| row.id == failed_id)
            .unwrap()
            .verdict,
        "fail"
    );

    let unavailable_id = "warrant/b2_roles/example/advance_closure_unavailable";
    let unavailable = observations
        .iter()
        .find(|row| row.test_id == unavailable_id && row.op == "advance")
        .expect("unavailable parent retains its step observation");
    assert_eq!(unavailable.calls_completed, 1);
    assert_eq!(unavailable.closure_unevaluable, Some(1));
    assert_eq!(
        evidence
            .tests
            .iter()
            .find(|row| row.id == unavailable_id)
            .unwrap()
            .verdict,
        "fail"
    );

    let summaries = evidence.state_role_summaries_for_report().unwrap();
    let step = summaries.iter().find(|row| row.op == "advance").unwrap();
    assert_eq!(step.closure.as_deref(), Some("open"));
}

#[test]
fn actual_initializer_only_bundle_needs_no_post_or_resource_observer() {
    let fixture = snapshot("init_only", "b2_init_only_subject");
    assert_writer_inputs(
        &fixture.package_dir,
        "b2_init_only.warrant",
        "b2_init_only.bindings",
        "b2_init_only_subject.rs",
        "b2_init_only_capabilities.rs",
    );
    assert_snapshot_pins(
        &fixture.package_dir,
        Pins {
            manifest: "131619a279a1fe511aa8764704e5278a7deb478038f1c434860b3e1c7fd619aa",
            source: "0d54931a5b640099677e66bb2ed9951bc9213550ec6aed86d96a0d75dbb7973a",
            spec: "8e5d7b1bd06b808d858fe2e4ab15a132036addcde538f51344030b1d62b1ca4b",
            bindings: "3a50ae8f5d508e1e28f732167ca0273778c7aca52eaa6c3549314b4c0ceecd41",
        },
    );

    let evidence = Evidence::load(&fixture.package_dir).expect("actual initializer bundle loads");
    assert!(evidence.operation_observations_for_report().is_none());
    let observations = evidence.state_role_observations_for_report().unwrap();
    assert_eq!(observations.len(), 1);
    let init = &observations[0];
    assert_eq!(init.role, "init");
    assert_eq!(init.calls_attempted, 1);
    assert_eq!(init.calls_completed, 1);
    assert_eq!(init.init_example.as_deref(), Some("start_honest"));
    assert_eq!(init.init_admitted_completed, Some(1));
    assert_eq!(init.closure_row, None);
    assert_eq!(init.post_outside_refinement, None);
    assert_eq!(init.post_refinement_unavailable, None);

    let summaries = evidence.state_role_summaries_for_report().unwrap();
    assert_eq!(summaries.len(), 1);
    assert_eq!(summaries[0].closure, None);
    assert_eq!(summaries[0].init.as_deref(), Some("evidenced"));
}

#[test]
fn actual_post_only_bundle_does_not_create_roles_for_an_unroled_operation() {
    let fixture = snapshot("post_only", "b2_post_only_subject");
    assert_writer_inputs(
        &fixture.package_dir,
        "b2_post_only.warrant",
        "b2_post_only.bindings",
        "b2_post_only_subject.rs",
        "b2_post_only_capabilities.rs",
    );
    assert_snapshot_pins(
        &fixture.package_dir,
        Pins {
            manifest: "b2723b482bcd9a48b301de11233927bf94e9f203b34bb21a621fc0768f99541e",
            source: "fbe575ae1a71e538feeb40d31176bacf4698aa1bffdbd42a0d2111c27a0e183f",
            spec: "ef924a0d006c058c2cf99597e537f2b44baac99999d702593ca72042a18ee2b2",
            bindings: "99a5a0a55441e743286c3a48a1918de7c447399c3914098bbd98d34830666892",
        },
    );

    let evidence = Evidence::load(&fixture.package_dir).expect("actual post-only bundle loads");
    assert!(evidence.operation_observations_for_report().is_none());
    let observations = evidence.state_role_observations_for_report().unwrap();
    assert!(observations.iter().all(|row| row.op != "marker"));
    let summaries = evidence.state_role_summaries_for_report().unwrap();
    assert!(summaries.iter().all(|row| row.op != "marker"));

    let failed_id = "warrant/b2_post_only/example/advance_actual_post_failure";
    let failed = observations
        .iter()
        .find(|row| row.test_id == failed_id && row.op == "advance")
        .expect("post-failing step retains its actual completed call");
    assert_eq!(failed.calls_completed, 1);
    assert_eq!(failed.closure_not_reached, Some(1));
    assert_eq!(
        evidence
            .tests
            .iter()
            .find(|row| row.id == failed_id)
            .unwrap()
            .verdict,
        "fail"
    );
}
