//! D005b2+B1 overlap positive publication witness.

#[allow(dead_code, unused_variables, unused_parens, unused_mut, clippy::all)]
mod harness {
    pub mod b2_positive {
        include!("support/b2_positive_subject.rs");
    }
    include!("generated/b2_positive_evidence.rs");

    pub fn set_fixture_source_digest(digest: &str) {
        assert!(!digest.is_empty());
        mixed_set_source_digest_for_next_suite(digest);
    }
}

#[path = "support/b2_runner.rs"]
#[allow(dead_code)]
mod runner;

use harness::Fault;
use runner::{
    number, object_with_string, objects_in_array, operation_observation, state_role, FixturePackage,
};

#[test]
fn positive_writer_reconciles_overlap_and_b2_role_records() {
    let spec = include_str!("fixtures/b2_positive.warrant");
    let bindings = include_str!("fixtures/b2_positive.bindings");
    let subject = include_bytes!("support/b2_positive_subject.rs");
    let run = runner::run_suite(
        FixturePackage::new(
        "b2_positive",
        "b2_positive",
        "b2_positive_consumer_valid",
        spec,
        bindings,
        subject,
        )
        .with_proof_rows(&[
            (
                "start",
                "start",
                "parse refused at 3:11: Expected ';' after expression, found LBrace (line: `State {`)",
            ),
            (
                "advance",
                "advance",
                "parse refused at 4:10: Expected RParen, found Comma (line: `0,`)",
            ),
            (
                "marker",
                "marker",
                "parse refused at 3:11: Expected ';' after expression, found LBrace (line: `State {`)",
            ),
        ])
        .with_capability_module(include_bytes!("fixtures/b2_positive_capabilities.rs")),
        harness::set_fixture_source_digest,
        || harness::build_suite(Fault::None),
        harness::write_manifest_for,
    );
    assert!(
        !run.manifest.is_empty(),
        "writer artifact at {}",
        run.manifest_path.display()
    );
    assert_eq!(run.summary.failed, 0);
    assert!(!run.summary.bailed);
    assert_eq!(run.summary.passed, run.outcomes.len());
    assert_eq!(
        run.package_dir.file_name().and_then(|name| name.to_str()),
        Some("b2_positive")
    );
    let profile = std::fs::read_to_string(run.package_dir.join("assurance-profile.json"))
        .expect("fixture profile is complete");
    assert!(profile.contains("\"name\": \"b2-positive\""));
    assert!(profile.contains("\"407\": {\"applicability\":\"applicable\""));
    let proofs = std::fs::read_to_string(run.package_dir.join("evidence/proof-manifest.json"))
        .expect("fixture proof context is complete");
    assert_eq!(proofs.matches("\"verdict\":\"not-live\"").count(), 3);
    assert_eq!(proofs.matches("\"kind\":\"source-equivalence\"").count(), 3);
    assert!(!proofs.contains("steps-bound"));
    assert!(!proofs.contains("constant-time"));
    assert!(proofs.contains("isolated export attempt: parse refused at 4:10: Expected RParen, found Comma (line: `0,`);"));
    assert!(proofs.contains("no source-to-Warrant equivalence proof is claimed"));
    assert_eq!(
        std::fs::read(run.package_dir.join("src/lib.rs")).expect("retained source"),
        subject
    );
    assert_eq!(
        std::fs::read(run.package_dir.join("src/capabilities.rs"))
            .expect("generated capability source"),
        include_bytes!("fixtures/b2_positive_capabilities.rs")
    );

    let tests = objects_in_array(&run.manifest, "tests");
    for claim in [
        "start_initializes_live",
        "advance_keeps_zero_tag",
        "marker_initializes_live",
    ] {
        for kind in ["exhaustive", "property", "fuzz"] {
            let id = format!("warrant/b2_positive/{kind}/{claim}");
            let row = object_with_string(&tests, "id", &id);
            assert!(row.contains("\"verdict\": \"pass\""), "{row}");
        }
    }
    let init = object_with_string(&tests, "id", "warrant/b2_positive/example/start_honest");
    let init_role = state_role(init, "start").expect("selected initializer observation");
    assert!(init_role.contains("\"role\": \"init\""), "{init_role}");
    assert!(
        init_role.contains("\"role_inv\": \"state_ok\""),
        "{init_role}"
    );
    assert_eq!(number(init_role, "calls_attempted"), 1, "{init_role}");
    assert_eq!(number(init_role, "calls_completed"), 1, "{init_role}");
    assert_eq!(
        number(init_role, "init_admitted_completed"),
        1,
        "{init_role}"
    );
    assert!(init_role.contains("\"init_example\": \"start_honest\""));
    assert!(init_role.contains("\"init_config_type\": \"U8\""));

    let step = object_with_string(
        &tests,
        "id",
        "warrant/b2_positive/example/advance_true_antecedent_satisfied",
    );
    let step_role = state_role(step, "advance").expect("step role observation");
    assert_eq!(number(step_role, "calls_attempted"), 1, "{step_role}");
    assert_eq!(number(step_role, "calls_completed"), 1, "{step_role}");
    assert_eq!(number(step_role, "closure_row"), 3, "{step_role}");
    assert_eq!(number(step_role, "closure_satisfied"), 1, "{step_role}");
    assert_eq!(
        number(step_role, "true_antecedent_satisfied"),
        1,
        "{step_role}"
    );
    let step_operation = operation_observation(step, "advance").expect("B1 post/heap overlap");
    assert_eq!(
        number(step_operation, "calls_attempted"),
        1,
        "{step_operation}"
    );
    assert_eq!(
        number(step_operation, "calls_completed"),
        1,
        "{step_operation}"
    );
    assert_eq!(
        number(step_operation, "heap_bound_checks"),
        1,
        "{step_operation}"
    );
    let post_rows = objects_in_array(step_operation, "post_rows");
    let closure_post_row = post_rows
        .iter()
        .copied()
        .find(|row| number(row, "row") == number(step_role, "closure_row"))
        .expect("the B1 post row selected by the source-derived closure is present");
    assert_eq!(
        number(closure_post_row, "satisfied"),
        number(step_role, "closure_satisfied"),
        "closure/B1 satisfaction count must refer to the same one-based row"
    );
    assert_eq!(
        number(closure_post_row, "violated"),
        number(step_role, "closure_violated"),
        "closure/B1 violation count must refer to the same one-based row"
    );
    assert_eq!(
        number(closure_post_row, "unevaluable"),
        number(step_role, "closure_unevaluable"),
        "closure/B1 unevaluable count must refer to the same one-based row"
    );
    assert_eq!(
        number(closure_post_row, "not_reached"),
        number(step_role, "closure_not_reached"),
        "closure/B1 not-reached count must refer to the same one-based row"
    );
    assert_eq!(
        number(step_role, "closure_reached"),
        number(closure_post_row, "satisfied")
            + number(closure_post_row, "violated")
            + number(closure_post_row, "unevaluable"),
        "closure reached count agrees with selected B1 row"
    );
    assert_eq!(
        number(closure_post_row, "satisfied"),
        1,
        "{closure_post_row}"
    );

    let false_antecedent = object_with_string(
        &tests,
        "id",
        "warrant/b2_positive/example/advance_false_antecedent",
    );
    let false_role = state_role(false_antecedent, "advance").expect("step role observation");
    assert_eq!(number(false_role, "closure_satisfied"), 1, "{false_role}");
    assert_eq!(
        number(false_role, "true_antecedent_satisfied"),
        0,
        "{false_role}"
    );

    let dead = object_with_string(
        &tests,
        "id",
        "warrant/b2_positive/example/advance_dead_branch",
    );
    let dead_role = state_role(dead, "advance").expect("complete role roster includes zero calls");
    assert_eq!(number(dead_role, "calls_attempted"), 0, "{dead_role}");
    assert_eq!(number(dead_role, "calls_completed"), 0, "{dead_role}");

    let ordinary = object_with_string(
        &tests,
        "id",
        "warrant/b2_positive/example/marker_empty_role_roster",
    );
    assert!(
        ordinary.contains("\"state_role_observations\": []"),
        "{ordinary}"
    );
}
