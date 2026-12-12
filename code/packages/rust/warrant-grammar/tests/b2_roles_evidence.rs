//! B2 diagnostic bundle for actual closure failure, unavailable rows and
//! short-circuit observations. This publishes diagnostic data, not a positive
//! assurance package.

#[allow(dead_code, unused_variables, unused_parens, unused_mut, clippy::all)]
mod harness {
    pub mod b2_roles_subject {
        include!("support/b2_roles_subject.rs");
    }
    include!("generated/b2_roles_evidence.rs");

    pub fn set_fixture_source_digest(digest: &str) {
        assert!(!digest.is_empty());
        mixed_set_source_digest_for_next_suite(digest);
    }
}

#[path = "support/b2_runner.rs"]
#[allow(dead_code)]
mod runner;

use harness::Fault;
use runner::{number, object_with_string, objects_in_array, run_suite, state_role, FixturePackage};

#[test]
fn diagnostic_writer_retains_real_postcondition_outcomes() {
    let run = run_suite(
        FixturePackage::new(
            "b2_roles",
            "b2_roles_subject",
            "b2_roles_diagnostic",
            include_str!("fixtures/b2_roles.warrant"),
            include_str!("fixtures/b2_roles.bindings"),
            include_bytes!("support/b2_roles_subject.rs"),
        )
        .with_capability_module(include_bytes!("fixtures/b2_roles_capabilities.rs")),
        harness::set_fixture_source_digest,
        || harness::build_suite(Fault::None),
        harness::write_manifest_for,
    );
    assert!(run.summary.failed > 0);
    assert!(!run.summary.bailed);
    assert!(
        !run.manifest.is_empty(),
        "diagnostic writer artifact at {}",
        run.manifest_path.display()
    );
    let tests = objects_in_array(&run.manifest, "tests");

    let closure_failure = object_with_string(
        &tests,
        "id",
        "warrant/b2_roles/example/advance_closure_failure",
    );
    assert!(
        closure_failure.contains("\"verdict\": \"fail\""),
        "{closure_failure}"
    );
    let failed_role = state_role(closure_failure, "advance").expect("closure role observation");
    assert_eq!(number(failed_role, "calls_attempted"), 1, "{failed_role}");
    assert_eq!(number(failed_role, "calls_completed"), 1, "{failed_role}");
    assert_eq!(number(failed_role, "closure_row"), 2, "{failed_role}");
    assert_eq!(number(failed_role, "closure_violated"), 1, "{failed_role}");
    assert_eq!(
        number(failed_role, "true_antecedent_satisfied"),
        0,
        "{failed_role}"
    );

    let closure_unavailable = object_with_string(
        &tests,
        "id",
        "warrant/b2_roles/example/advance_closure_unavailable",
    );
    let unavailable_role =
        state_role(closure_unavailable, "advance").expect("unavailable closure observation");
    assert_eq!(
        number(unavailable_role, "closure_unevaluable"),
        1,
        "{unavailable_role}"
    );

    let first_row_false = object_with_string(
        &tests,
        "id",
        "warrant/b2_roles/example/advance_prior_row_false",
    );
    let short_circuit_role = state_role(first_row_false, "advance").expect("step role observation");
    assert_eq!(
        number(short_circuit_role, "closure_not_reached"),
        1,
        "{short_circuit_role}"
    );
}
