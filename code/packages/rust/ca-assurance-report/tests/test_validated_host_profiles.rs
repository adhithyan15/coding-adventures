//! D171b host-boundary coverage across B2-only and nullary role profiles.
//! These tests consume actual Warrant writer manifests; they do not claim a
//! full section-8 report or compiled-proof result.

use coding_adventures_ca_assurance_report::evidence::{
    validate_host_snapshot, EvidenceError, HostSnapshotExpectations, HostSnapshotInput,
    ValidatedHostRun,
};
use coding_adventures_test_bootstrap::manifest::source_tree_framing;
use coding_adventures_warrant_grammar::evidence::RegistrationCredit;
use std::fs;
use std::path::{Path, PathBuf};

const B2_FIXTURES: &str = "tests/fixtures/b2_consumer";
const NULLARY_FIXTURE: &str = "tests/fixtures/d171_host/nullary";
const ROLE_DRIVER_FIXTURE: &str = "tests/fixtures/d171_host/role_driver";

fn fixture_path(relative: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join(relative)
}

fn validate_fixture(root: &Path, module: &str) -> ValidatedHostRun {
    let manifest = fs::read(
        root.join("code/packages/rust")
            .join(module)
            .join("evidence/test-manifest.json"),
    )
    .unwrap();
    validate_fixture_manifest(root, module, &manifest)
        .expect("actual host snapshot validates against its exact source inputs")
}

fn validate_fixture_manifest(
    root: &Path,
    module: &str,
    manifest: &[u8],
) -> Result<ValidatedHostRun, EvidenceError> {
    let package = root.join("code/packages/rust").join(module);
    let spec = fs::read(root.join("code/specs").join(format!("{module}.warrant"))).unwrap();
    let bindings = fs::read(package.join("evidence.bindings")).unwrap();
    let source = source_tree_framing(&package.join("src")).unwrap();
    validate_host_snapshot(HostSnapshotInput {
        package_id: &format!("rust/{module}"),
        expected_spec_path: &format!("code/specs/{module}.warrant"),
        spec_bytes: &spec,
        bindings_bytes: Some(&bindings),
        source_frame: &source,
        test_manifest: manifest,
        expected: HostSnapshotExpectations::default(),
    })
}

fn mutate_manifest_row_field(
    manifest: &[u8],
    id: &str,
    field: &str,
    replacement: Option<&str>,
) -> Vec<u8> {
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
    if let Some(relative) = row.find(&field_marker) {
        let line_start = row[..relative].rfind('\n').map_or(0, |index| index + 1);
        let line_end = row[relative..]
            .find('\n')
            .map(|index| relative + index)
            .unwrap_or(row.len());
        let mut output = text.to_string();
        let absolute_start = row_start + line_start;
        let absolute_end = row_start + line_end;
        match replacement {
            Some(value) => output.replace_range(
                absolute_start..absolute_end,
                &format!("      \"{field}\": {value},"),
            ),
            None => output.replace_range(absolute_start..absolute_end + 1, ""),
        }
        output.into_bytes()
    } else {
        let Some(value) = replacement else {
            panic!("requested field {field} is absent already");
        };
        let mut output = text.to_string();
        let id_line_start = text[..id_position].rfind('\n').unwrap() + 1;
        output.insert_str(id_line_start, &format!("      \"{field}\": {value},\n"));
        output.into_bytes()
    }
}

fn point<'a>(
    run: &'a ValidatedHostRun,
    id: &str,
) -> &'a coding_adventures_ca_assurance_report::evidence::ValidatedHostPoint {
    run.points()
        .expect("snapshot has an authoritative writer roster")
        .iter()
        .find(|point| point.id() == id)
        .unwrap_or_else(|| panic!("missing registered point {id}"))
}

fn producer_tests() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../warrant-grammar/tests")
}

fn assert_matches_producer(
    root: &Path,
    module: &str,
    spec_fixture: &str,
    binding_fixture: &str,
    native_fixture: &str,
    capability_fixture: &str,
) {
    let package = root.join("code/packages/rust").join(module);
    let producer = producer_tests();
    assert_eq!(
        fs::read(root.join("code/specs").join(format!("{module}.warrant"))).unwrap(),
        fs::read(producer.join("fixtures").join(spec_fixture)).unwrap()
    );
    assert_eq!(
        fs::read(package.join("evidence.bindings")).unwrap(),
        fs::read(producer.join("fixtures").join(binding_fixture)).unwrap()
    );
    assert_eq!(
        fs::read(package.join("src/lib.rs")).unwrap(),
        fs::read(producer.join("support").join(native_fixture)).unwrap()
    );
    assert_eq!(
        fs::read(package.join("src/capabilities.rs")).unwrap(),
        fs::read(producer.join("fixtures").join(capability_fixture)).unwrap()
    );
}

#[test]
fn b2_profiles_without_b1_keep_actual_witnesses_and_diagnostic_failures() {
    let root = fixture_path(B2_FIXTURES);

    let diagnostic = validate_fixture(&root.join("roles_diagnostic"), "b2_roles_subject");
    // This fixture has both B1 bounds/postconditions and B2 roles, so both
    // observation profiles are expected and share the advance call roster.
    assert!(diagnostic.operation_observations().is_some());
    assert_matches_producer(
        &root.join("roles_diagnostic"),
        "b2_roles_subject",
        "b2_roles.warrant",
        "b2_roles.bindings",
        "b2_roles_subject.rs",
        "b2_roles_capabilities.rs",
    );
    let observations = diagnostic.state_role_observations().unwrap();
    let true_witness = observations
        .iter()
        .find(|row| {
            row.test_id == "warrant/b2_roles/example/advance_true_antecedent_satisfied"
                && row.op == "advance"
        })
        .unwrap();
    assert_eq!(true_witness.calls_completed, 1);
    assert_eq!(true_witness.true_antecedent_satisfied, Some(1));
    assert_eq!(
        point(
            &diagnostic,
            "warrant/b2_roles/example/advance_true_antecedent_satisfied"
        )
        .verdict(),
        "pass"
    );
    let failed = observations
        .iter()
        .find(|row| {
            row.test_id == "warrant/b2_roles/example/advance_closure_failure" && row.op == "advance"
        })
        .unwrap();
    assert_eq!(failed.closure_violated, Some(1));
    assert_eq!(
        point(
            &diagnostic,
            "warrant/b2_roles/example/advance_closure_failure"
        )
        .verdict(),
        "fail"
    );
    let unavailable = observations
        .iter()
        .find(|row| {
            row.test_id == "warrant/b2_roles/example/advance_closure_unavailable"
                && row.op == "advance"
        })
        .unwrap();
    assert_eq!(unavailable.closure_unevaluable, Some(1));
    assert_eq!(
        point(
            &diagnostic,
            "warrant/b2_roles/example/advance_closure_unavailable"
        )
        .verdict(),
        "fail"
    );
    let step = diagnostic
        .state_role_summaries()
        .unwrap()
        .iter()
        .find(|summary| summary.op == "advance")
        .unwrap();
    assert_eq!(step.closure.as_deref(), Some("open"));

    let init_only = validate_fixture(&root.join("init_only"), "b2_init_only_subject");
    assert!(init_only.operation_observations().is_none());
    assert_matches_producer(
        &root.join("init_only"),
        "b2_init_only_subject",
        "b2_init_only.warrant",
        "b2_init_only.bindings",
        "b2_init_only_subject.rs",
        "b2_init_only_capabilities.rs",
    );
    let init = init_only.state_role_summaries().unwrap();
    assert_eq!(init.len(), 1);
    assert_eq!(init[0].role, "init");
    assert_eq!(init[0].closure, None);
    assert_eq!(init[0].init.as_deref(), Some("evidenced"));
    let init_observation = &init_only.state_role_observations().unwrap()[0];
    assert_eq!(init_observation.calls_completed, 1);
    assert_eq!(init_observation.init_admitted_completed, Some(1));

    let post_only = validate_fixture(&root.join("post_only"), "b2_post_only_subject");
    assert!(post_only.operation_observations().is_none());
    assert_matches_producer(
        &root.join("post_only"),
        "b2_post_only_subject",
        "b2_post_only.warrant",
        "b2_post_only.bindings",
        "b2_post_only_subject.rs",
        "b2_post_only_capabilities.rs",
    );
    assert!(post_only
        .state_role_observations()
        .unwrap()
        .iter()
        .all(|row| row.op != "marker"));
    let failed_post = post_only
        .state_role_observations()
        .unwrap()
        .iter()
        .find(|row| {
            row.test_id == "warrant/b2_post_only/example/advance_actual_post_failure"
                && row.op == "advance"
        })
        .unwrap();
    assert_eq!(failed_post.calls_completed, 1);
    assert_eq!(failed_post.closure_not_reached, Some(1));
    assert_eq!(
        point(
            &post_only,
            "warrant/b2_post_only/example/advance_actual_post_failure"
        )
        .verdict(),
        "fail"
    );
}

#[test]
fn actual_nullary_writer_records_pass_false_model_and_panic_without_credit_laundering() {
    let root = fixture_path(NULLARY_FIXTURE);
    let producer = producer_tests();
    let package = root.join("code/packages/rust/b2_nullary");
    assert_eq!(
        fs::read(root.join("code/specs/b2_nullary.warrant")).unwrap(),
        fs::read(producer.join("fixtures/b2_nullary.warrant")).unwrap()
    );
    assert_eq!(
        fs::read(package.join("evidence.bindings")).unwrap(),
        fs::read(producer.join("fixtures/b2_nullary.bindings")).unwrap()
    );
    assert_eq!(
        fs::read(package.join("src/lib.rs")).unwrap(),
        fs::read(producer.join("support/b2_nullary_subject.rs")).unwrap()
    );
    assert_eq!(
        fs::read(package.join("src/capabilities.rs")).unwrap(),
        fs::read(producer.join("fixtures/b2_nullary_capabilities.rs")).unwrap()
    );

    let run = validate_fixture(&root, "b2_nullary");
    assert_eq!(
        run.test_manifest_sha256(),
        "5e53df3e02d2e00442601f1f14d546f748bd98cbc27875cdd59fd1249b0921ce"
    );
    assert_eq!(
        run.source_frame_sha256(),
        "b0499d01ea12898ef42a6093050774e4d2cde6815ee2c0dbc6afa97942f6ecdd"
    );
    assert_eq!(
        run.spec_sha256(),
        "5d1924fa00b8b66da6d16ea58f417c2f26e2f348c8303ac603973a1e210c96e6"
    );
    assert_eq!(
        run.bindings_sha256(),
        Some("1d4dc25fb1215e026c9ea8aaff34c9bc89203006bc345b35d725cb54cc2fbc4d")
    );
    assert!(run.operation_observations().is_none());

    let observations = run.state_role_observations().unwrap();
    let pass = observations
        .iter()
        .find(|row| row.test_id == "warrant/b2_nullary/example/start_honest")
        .unwrap();
    assert_eq!(pass.calls_attempted, 1);
    assert_eq!(pass.calls_completed, 1);
    assert_eq!(pass.init_admitted_completed, Some(1));
    assert_eq!(pass.init_no_argument, Some(true));
    assert_eq!(
        point(&run, "warrant/b2_nullary/example/start_honest").verdict(),
        "pass"
    );

    let false_model = observations
        .iter()
        .find(|row| row.test_id == "warrant/b2_nullary/example/bad_model")
        .unwrap();
    assert_eq!(false_model.calls_attempted, 1);
    assert_eq!(false_model.calls_completed, 1);
    assert_eq!(false_model.init_admitted_completed, Some(1));
    assert_eq!(false_model.init_no_argument, Some(true));
    assert_eq!(
        point(&run, "warrant/b2_nullary/example/bad_model").verdict(),
        "fail"
    );

    let panic = observations
        .iter()
        .find(|row| row.test_id == "warrant/b2_nullary/example/panic_init")
        .unwrap();
    assert_eq!(panic.calls_attempted, 1);
    assert_eq!(panic.calls_completed, 0);
    assert_eq!(panic.init_admitted_completed, Some(0));
    assert_eq!(panic.init_no_argument, Some(true));
    assert_eq!(
        point(&run, "warrant/b2_nullary/example/panic_init").verdict(),
        "fail"
    );

    let summaries = run.state_role_summaries().unwrap();
    let summary = |op: &str| summaries.iter().find(|row| row.op == op).unwrap();
    assert_eq!(summary("start").init.as_deref(), Some("evidenced"));
    assert_eq!(summary("bad").init.as_deref(), Some("not-stated"));
    assert_eq!(summary("explode").init.as_deref(), Some("not-stated"));
    for op in ["start", "bad", "explode"] {
        let item = summary(op);
        assert_eq!(item.init_no_argument, Some(true));
        assert!(item.init_config_sha256.is_none());
        assert!(item.init_config_type.is_none());
    }
}

#[test]
fn actual_writer_keeps_wxf_driver_rows_noncrediting_beside_a_nullary_role() {
    let root = fixture_path(ROLE_DRIVER_FIXTURE);
    let producer = producer_tests();
    let package = root.join("code/packages/rust/d171_role_driver");
    assert_eq!(
        fs::read(root.join("code/specs/d171_role_driver.warrant")).unwrap(),
        fs::read(producer.join("fixtures/d171_role_driver.warrant")).unwrap()
    );
    assert_eq!(
        fs::read(package.join("evidence.bindings")).unwrap(),
        fs::read(producer.join("fixtures/d171_role_driver.bindings")).unwrap()
    );
    assert_eq!(
        fs::read(package.join("src/lib.rs")).unwrap(),
        fs::read(producer.join("support/d171_role_driver_subject.rs")).unwrap()
    );

    let run = validate_fixture(&root, "d171_role_driver");
    assert_eq!(
        run.test_manifest_sha256(),
        "e4f4ae7cd3f09dfb6321a6ed67f9681bcc81898e36496c89415a753fdf268bfc"
    );
    assert!(run.operation_observations().is_none());
    let observations = run.state_role_observations().unwrap();
    let start = observations
        .iter()
        .find(|row| {
            row.test_id == "warrant/d171_role_driver/example/start_honest" && row.op == "start"
        })
        .unwrap();
    assert_eq!(start.calls_attempted, 1);
    assert_eq!(start.calls_completed, 1);
    assert_eq!(start.init_admitted_completed, Some(1));
    assert_eq!(start.init_no_argument, Some(true));
    assert_eq!(
        point(&run, "warrant/d171_role_driver/example/start_honest").verdict(),
        "pass"
    );
    let start_summary = run
        .state_role_summaries()
        .unwrap()
        .iter()
        .find(|summary| summary.op == "start")
        .unwrap();
    assert_eq!(start_summary.init.as_deref(), Some("evidenced"));

    let drivers: Vec<_> = run
        .points()
        .unwrap()
        .iter()
        .filter(|point| point.kind() == "driver")
        .collect();
    assert!(!drivers.is_empty());
    assert!(drivers.iter().all(|point| {
        point.op() == "digest_chunks"
            && point.claim().is_empty()
            && point.calls().is_empty()
            && point.registration_credit() == RegistrationCredit::DriverDiagnostic
    }));
}

#[test]
fn host_snapshot_refuses_malformed_empty_registration_fields_and_driver_selectors() {
    let driver_root = fixture_path(ROLE_DRIVER_FIXTURE);
    let driver_manifest_path =
        driver_root.join("code/packages/rust/d171_role_driver/evidence/test-manifest.json");
    let driver_manifest = fs::read(driver_manifest_path).unwrap();
    let driver_id = "warrant/d171_role_driver/driver/digest_chunks/shape";
    for (field, replacement) in [
        ("op", None),
        ("op", Some("false")),
        ("claim", None),
        ("claim", Some("null")),
        ("fault", Some("false")),
        ("fault", Some("\"drop-last-chunk\"")),
        ("target", Some("null")),
        ("target", Some("{}")),
        ("target", Some("\"exhaustive\"")),
    ] {
        let changed = mutate_manifest_row_field(&driver_manifest, driver_id, field, replacement);
        assert!(
            validate_fixture_manifest(&driver_root, "d171_role_driver", &changed).is_err(),
            "driver row accepts malformed or unexpected {field}={replacement:?}"
        );
    }
}

#[test]
fn host_snapshot_refuses_pass_verdicts_contradicted_by_role_observations() {
    let post_root = fixture_path(B2_FIXTURES).join("post_only");
    let post_manifest_path =
        post_root.join("code/packages/rust/b2_post_only_subject/evidence/test-manifest.json");
    let post_manifest = fs::read(post_manifest_path).unwrap();
    let step_id = "warrant/b2_post_only/example/advance_honest";
    let violated =
        mutate_manifest_row_field(&post_manifest, step_id, "closure_violated", Some("1"));
    let contradictory =
        mutate_manifest_row_field(&violated, step_id, "closure_satisfied", Some("0"));
    assert!(
        validate_fixture_manifest(&post_root, "b2_post_only_subject", &contradictory).is_err(),
        "a B2-only passing step cannot carry a violated closure row"
    );

    let nullary_root = fixture_path(NULLARY_FIXTURE);
    let nullary_manifest_path =
        nullary_root.join("code/packages/rust/b2_nullary/evidence/test-manifest.json");
    let nullary_manifest = fs::read(nullary_manifest_path).unwrap();
    let init_id = "warrant/b2_nullary/example/start_honest";
    let no_completion =
        mutate_manifest_row_field(&nullary_manifest, init_id, "calls_completed", Some("0"));
    let no_admission = mutate_manifest_row_field(
        &no_completion,
        init_id,
        "init_admitted_completed",
        Some("0"),
    );
    assert!(
        validate_fixture_manifest(&nullary_root, "b2_nullary", &no_admission).is_err(),
        "a passing nullary initializer requires its actual completed/admitted call"
    );

    let no_admission = mutate_manifest_row_field(
        &nullary_manifest,
        init_id,
        "init_admitted_completed",
        Some("0"),
    );
    assert!(
        validate_fixture_manifest(&nullary_root, "b2_nullary", &no_admission).is_err(),
        "a passing nullary initializer must report one admitted call"
    );
    let missing_admission =
        mutate_manifest_row_field(&nullary_manifest, init_id, "init_admitted_completed", None);
    assert!(
        validate_fixture_manifest(&nullary_root, "b2_nullary", &missing_admission).is_err(),
        "a passing nullary initializer cannot omit its admission fact"
    );

    let failed_init_id = "warrant/b2_nullary/example/bad_model";
    let inconsistent_failure = mutate_manifest_row_field(
        &nullary_manifest,
        failed_init_id,
        "init_admitted_completed",
        Some("0"),
    );
    assert!(
        validate_fixture_manifest(&nullary_root, "b2_nullary", &inconsistent_failure).is_err(),
        "a failing nullary initializer still records D = C"
    );
}
