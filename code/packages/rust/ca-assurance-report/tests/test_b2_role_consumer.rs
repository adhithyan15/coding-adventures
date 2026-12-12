//! Consumer regressions over manifests written by the real Warrant B2 fixtures.

use coding_adventures_ca_assurance_report::evidence::Evidence;
use coding_adventures_ca_assurance_report::{verify_evidence, AssuranceReport, EvidenceCheckError};
use coding_adventures_sha256::sha256_hex;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

const FIXTURE_ROOT: &str = "tests/fixtures/b2_consumer";
static SNAPSHOT_ID: AtomicUsize = AtomicUsize::new(0);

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
    let snapshot_id = SNAPSHOT_ID.fetch_add(1, Ordering::Relaxed);
    let root = std::env::temp_dir().join(format!(
        "ca-assurance-b2-role-{case}-{}-{snapshot_id}",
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

fn mutate_manifest_row_field(manifest: &[u8], id: &str, field: &str, replacement: &str) -> Vec<u8> {
    let text = std::str::from_utf8(manifest).unwrap();
    let id_marker = format!("\"id\": \"{id}\"");
    let id_position = text.find(&id_marker).expect("registered row exists");
    let row_start = text[..id_position]
        .rfind("    {\n")
        .expect("row object starts with four spaces")
        + 5;
    let row_end = text[id_position..]
        .find("\n    }")
        .map(|relative| id_position + relative)
        .expect("registered row has a closing brace");
    let row = &text[row_start..row_end];
    let field_marker = format!("\"{field}\":");
    let relative = row.find(&field_marker).expect("field exists in the row");
    let line_start = row[..relative].rfind('\n').map_or(0, |index| index + 1);
    let line_end = row[relative..]
        .find('\n')
        .map(|index| relative + index)
        .unwrap_or(row.len());
    let mut output = text.to_string();
    let absolute_start = row_start + line_start;
    let absolute_end = row_start + line_end;
    let suffix = if text[absolute_start..absolute_end].trim_end().ends_with(',') {
        ","
    } else {
        ""
    };
    output.replace_range(
        absolute_start..absolute_end,
        &format!("      \"{field}\": {replacement}{suffix}"),
    );
    output.into_bytes()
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

    let false_antecedent_id = "warrant/b2_roles/example/advance_false_antecedent";
    let false_antecedent = observations
        .iter()
        .find(|row| row.test_id == false_antecedent_id && row.op == "advance")
        .expect("false-antecedent success remains a recorded non-witness");
    assert_eq!(false_antecedent.closure_satisfied, Some(1));
    assert_eq!(false_antecedent.true_antecedent_satisfied, Some(0));
    assert_eq!(
        evidence
            .tests
            .iter()
            .find(|row| row.id == false_antecedent_id)
            .unwrap()
            .verdict,
        "pass"
    );

    let prior_row_failure_id = "warrant/b2_roles/example/advance_prior_row_false";
    let prior_row_failure = observations
        .iter()
        .find(|row| row.test_id == prior_row_failure_id && row.op == "advance")
        .expect("later-row short-circuit remains a diagnostic");
    assert_eq!(prior_row_failure.closure_not_reached, Some(1));
    assert_eq!(
        evidence
            .tests
            .iter()
            .find(|row| row.id == prior_row_failure_id)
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

#[test]
fn full_loader_rejects_passing_parent_contradicted_by_valid_role_counters() {
    let fixture = snapshot("post_only", "b2_post_only_subject");
    let manifest_path = fixture.package_dir.join("evidence/test-manifest.json");
    let original = fs::read(&manifest_path).unwrap();
    Evidence::load(&fixture.package_dir).expect("genuine sidecar-complete bundle loads");

    // Preserve the row equation (reached = satisfied + violated + unevaluable)
    // while making the registered passing parent incompatible with its result.
    let violated = mutate_manifest_row_field(
        &original,
        "warrant/b2_post_only/example/advance_honest",
        "closure_satisfied",
        "0",
    );
    let violation = mutate_manifest_row_field(
        &violated,
        "warrant/b2_post_only/example/advance_honest",
        "closure_violated",
        "1",
    );
    let contradictory = mutate_manifest_row_field(
        &violation,
        "warrant/b2_post_only/example/advance_honest",
        "true_antecedent_satisfied",
        "0",
    );
    fs::write(&manifest_path, contradictory).unwrap();
    let error = Evidence::load(&fixture.package_dir)
        .expect_err("the full loader must reject a passing parent with a violated closure row");
    assert!(error.0.contains("passing parent contradicts"), "{error}");
}

#[test]
fn full_loader_keeps_unary_initializer_nonwitness_and_rejects_impossible_pass_parent() {
    let fixture = snapshot("init_only", "b2_init_only_subject");
    let manifest_path = fixture.package_dir.join("evidence/test-manifest.json");
    let original = fs::read(&manifest_path).unwrap();
    Evidence::load(&fixture.package_dir).expect("genuine init-only bundle loads");

    // A completed unary call that was not admitted is a diagnostic non-witness,
    // not a contradictory parent verdict. It remains loadable as not-stated.
    let nonwitness = mutate_manifest_row_field(
        &original,
        "warrant/b2_init_only/example/start_honest",
        "init_admitted_completed",
        "0",
    );
    fs::write(&manifest_path, &nonwitness).unwrap();
    let evidence =
        Evidence::load(&fixture.package_dir).expect("unary A=C=1,D=0 remains a valid non-witness");
    let summary = evidence.state_role_summaries_for_report().unwrap();
    assert_eq!(summary[0].init.as_deref(), Some("not-stated"));

    // A passing selected initializer with no attempted or completed call is
    // producer-impossible even though all individual counters remain in range.
    let no_attempt = mutate_manifest_row_field(
        &original,
        "warrant/b2_init_only/example/start_honest",
        "calls_attempted",
        "0",
    );
    let no_completion = mutate_manifest_row_field(
        &no_attempt,
        "warrant/b2_init_only/example/start_honest",
        "calls_completed",
        "0",
    );
    let no_admission = mutate_manifest_row_field(
        &no_completion,
        "warrant/b2_init_only/example/start_honest",
        "init_admitted_completed",
        "0",
    );
    fs::write(&manifest_path, no_admission).unwrap();
    let error = Evidence::load(&fixture.package_dir)
        .expect_err("pass cannot claim a selected initializer without the actual call");
    assert!(error.0.contains("passing selected initializer"), "{error}");
}

#[test]
fn full_loader_rejects_unknown_verdict_in_role_profile() {
    let fixture = snapshot("verified_positive", "b2_positive");
    let manifest_path = fixture.package_dir.join("evidence/test-manifest.json");
    let original = fs::read(&manifest_path).unwrap();
    Evidence::load(&fixture.package_dir).expect("genuine full bundle loads");

    let invalid = mutate_manifest_row_field(
        &original,
        "warrant/b2_positive/example/advance_true_antecedent_satisfied",
        "verdict",
        "\"unexpected\"",
    );
    fs::write(&manifest_path, invalid).unwrap();
    let error = Evidence::load(&fixture.package_dir)
        .expect_err("role-bearing registrations accept only pass or fail verdicts");
    assert!(
        error
            .0
            .contains("invalid verdict for a checked state-role profile"),
        "{error}"
    );
}

#[test]
fn verify_evidence_rechecks_public_evidence_parent_consistency() {
    let fixture = snapshot("verified_positive", "b2_positive");
    assert_snapshot_pins(
        &fixture.package_dir,
        Pins {
            manifest: "47614096baf33b5e37dd27275397be37efc29797339d0812813adc0b160a46f9",
            source: "46ebfb4340146a2a57c66fb8b7728423995ceae89a13c9c4e2069d1776bbfa58",
            spec: "71bb03e777d511a0692701e1cad9d1eff871a20503fce41965093f3f6368183d",
            bindings: "7b145e60baae0e7de868d91e0909ba6f36f35312768db27786040b6ca8f2494f",
        },
    );
    let mut evidence = Evidence::load(&fixture.package_dir).expect("genuine full bundle loads");
    let report_path = fixture.package_dir.join("assurance_report.json");
    let report = AssuranceReport::from_json_str(
        &fs::read_to_string(report_path).expect("actual report fixture exists"),
    )
    .expect("actual report fixture parses");
    verify_evidence(&report, &evidence)
        .expect("the unmodified actual report and full evidence bundle agree");

    // The public Evidence value can be mutated after load. Keep all row equations
    // coherent while changing a passing parent into a producer-impossible row.
    let rows = evidence
        .state_role_test_observations
        .get_mut("warrant/b2_positive/example/advance_true_antecedent_satisfied")
        .and_then(Option::as_mut)
        .expect("the registered point has role rows");
    let advance = rows.iter_mut().find(|row| row.op == "advance").unwrap();
    advance.closure_satisfied = Some(0);
    advance.closure_violated = Some(1);
    advance.true_antecedent_satisfied = Some(0);

    let error = verify_evidence(&report, &evidence).expect_err("mutated evidence is inconsistent");
    assert!(
        matches!(error, EvidenceCheckError::EvidenceMismatch(ref message) if message.contains("passing parent contradicts")),
        "expected reason-specific parent consistency refusal, got {error}"
    );
}
