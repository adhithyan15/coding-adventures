//! B2 initializer-role writer path with no B1 bounds or postconditions.

#[allow(dead_code, unused_variables, unused_parens, unused_mut, clippy::all)]
mod harness {
    pub mod b2_init_only_subject {
        include!("support/b2_init_only_subject.rs");
    }
    include!("generated/b2_init_only_evidence.rs");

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
fn init_only_writer_emits_role_records_without_b1_observations() {
    let run = run_suite(
        FixturePackage::new(
            "b2_init_only",
            "b2_init_only_subject",
            "b2_init_only",
            include_str!("fixtures/b2_init_only.warrant"),
            include_str!("fixtures/b2_init_only.bindings"),
            include_bytes!("support/b2_init_only_subject.rs"),
        )
        .with_capability_module(include_bytes!("fixtures/b2_init_only_capabilities.rs")),
        harness::set_fixture_source_digest,
        || harness::build_suite(Fault::None),
        harness::write_manifest_for,
    );
    assert_eq!(run.summary.failed, 0);
    assert!(!run.summary.bailed);
    assert!(!run.manifest.contains("operation_observations"));

    let tests = objects_in_array(&run.manifest, "tests");
    let init = object_with_string(&tests, "id", "warrant/b2_init_only/example/start_honest");
    let role = state_role(init, "start").expect("initializer role observation");
    assert_eq!(number(role, "calls_attempted"), 1, "{role}");
    assert_eq!(number(role, "calls_completed"), 1, "{role}");
    assert_eq!(number(role, "init_admitted_completed"), 1, "{role}");
    assert!(role.contains("\"init_example\": \"start_honest\""));
}
