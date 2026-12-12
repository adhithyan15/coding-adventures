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

use coding_adventures_test_bootstrap::Verdict;
use harness::Fault;
use runner::{number, object_with_string, objects_in_array, run_suite, state_role, FixturePackage};

#[test]
fn post_only_writer_keeps_roled_and_unroled_post_failures() {
    let run = run_suite(
        FixturePackage::new(
            "b2_post_only",
            "b2_post_only_subject",
            "b2_post_only",
            include_str!("fixtures/b2_post_only.warrant"),
            include_str!("fixtures/b2_post_only.bindings"),
            include_bytes!("support/b2_post_only_subject.rs"),
        )
        .with_capability_module(include_bytes!("fixtures/b2_post_only_capabilities.rs")),
        harness::set_fixture_source_digest,
        || harness::build_suite(Fault::None),
        harness::write_manifest_for,
    );
    assert!(run.summary.failed > 0);
    assert!(!run.summary.bailed);
    assert!(!run.manifest.is_empty());
    assert!(
        !run.manifest.contains("operation_observations"),
        "post-only input has no B1 bound telemetry feature"
    );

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
    let step_outcome = run
        .outcomes
        .iter()
        .find(|outcome| outcome.id == "warrant/b2_post_only/example/advance_actual_post_failure")
        .expect("step failure outcome");
    assert!(matches!(
        &step_outcome.verdict,
        Verdict::Fail { message, .. } if message.contains("postcondition-violated: advance row 1")
    ));

    let marker_failure = object_with_string(
        &tests,
        "id",
        "warrant/b2_post_only/example/marker_actual_post_failure",
    );
    assert!(
        marker_failure.contains("\"verdict\": \"fail\""),
        "{marker_failure}"
    );
    assert!(marker_failure.contains("\"state_role_observations\": []"));
    let marker_outcome = run
        .outcomes
        .iter()
        .find(|outcome| outcome.id == "warrant/b2_post_only/example/marker_actual_post_failure")
        .expect("unroled failure outcome");
    assert!(
        matches!(
            &marker_outcome.verdict,
            Verdict::Fail {
                failure_id: "not-deep-equal",
                message
            } if message == "postcondition-violated: marker row 1"
        ),
        "{marker_outcome:?}"
    );
}
