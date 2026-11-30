//! B2 role and ordinary postcondition paths without heap/output bounds.

#[allow(dead_code, unused_variables, unused_parens, unused_mut, clippy::all)]
mod harness {
    pub mod b2_post_only_subject {
        include!("support/b2_post_only_subject.rs");
    }
    include!("generated/b2_post_only_evidence.rs");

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
    number, object_with_string, objects_in_array, operation_observation, run_suite, state_role,
};

#[test]
fn post_only_writer_keeps_roled_and_unroled_post_failures() {
    let run = run_suite(
        "b2_post_only",
        "b2_post_only_subject",
        "b2_post_only",
        include_str!("fixtures/b2_post_only.warrant"),
        include_str!("fixtures/b2_post_only.bindings"),
        include_bytes!("support/b2_post_only_subject.rs"),
        harness::set_fixture_source_digest,
        || harness::build_suite(Fault::None),
        harness::write_manifest_for,
    );
    assert!(run.summary.failed > 0);
    assert!(!run.summary.bailed);
    assert!(!run.manifest.is_empty());

    let tests = objects_in_array(&run.manifest, "tests");
    let step_failure = object_with_string(
        &tests,
        "id",
        "warrant/b2_post_only/example/advance_actual_post_failure",
    );
    assert!(
        step_failure.contains("\"verdict\": \"fail\""),
        "{step_failure}"
    );
    let role = state_role(step_failure, "advance").expect("step role record");
    assert_eq!(number(role, "calls_attempted"), 1, "{role}");
    assert_eq!(number(role, "calls_completed"), 1, "{role}");
    assert_eq!(number(role, "closure_row"), 2, "{role}");
    assert_eq!(number(role, "closure_not_reached"), 1, "{role}");
    let step_operation = operation_observation(step_failure, "advance").expect("normal post row");
    let step_rows = objects_in_array(step_operation, "post_rows");
    let first_step_row = step_rows
        .iter()
        .copied()
        .find(|row| row.contains("\"row\": 1"))
        .expect("first ordinary post row");
    assert_eq!(number(first_step_row, "violated"), 1, "{first_step_row}");
    assert!(!step_operation.contains("heap_bound_checks"));

    let marker_failure = object_with_string(
        &tests,
        "id",
        "warrant/b2_post_only/example/marker_actual_post_failure",
    );
    assert!(
        marker_failure.contains("\"verdict\": \"fail\""),
        "{marker_failure}"
    );
    let marker_operation =
        operation_observation(marker_failure, "marker").expect("unroled post observation");
    let marker_rows = objects_in_array(marker_operation, "post_rows");
    let marker_row = marker_rows
        .iter()
        .copied()
        .find(|row| row.contains("\"row\": 1"))
        .expect("unroled postcondition row");
    assert_eq!(number(marker_row, "violated"), 1, "{marker_row}");
    assert!(marker_failure.contains("\"state_role_observations\": []"));
}
