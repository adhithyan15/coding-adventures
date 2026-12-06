//! B2 initializer selector variant: absent.

#[allow(dead_code, unused_variables, unused_parens, unused_mut, clippy::all)]
mod harness {
    pub mod b2_roles_subject {
        include!("support/b2_roles_subject.rs");
    }
    include!("generated/b2_roles_init_absent_evidence.rs");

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
fn initializer_selector_absent_is_reported_from_actual_execution() {
    let run = run_suite(
        FixturePackage::new(
            "b2_roles",
            "b2_roles_subject",
            "b2_roles_init_absent",
            include_str!("fixtures/b2_roles.warrant"),
            include_str!("fixtures/b2_init_absent.bindings"),
            include_bytes!("support/b2_roles_subject.rs"),
        )
        .with_capability_module(include_bytes!("fixtures/b2_roles_capabilities.rs")),
        harness::set_fixture_source_digest,
        || harness::build_suite(Fault::None),
        harness::write_manifest_for,
    );
    assert!(!run.manifest.is_empty());
    assert!(!run.summary.bailed);
    let tests = objects_in_array(&run.manifest, "tests");
    let selected = object_with_string(&tests, "id", "warrant/b2_roles/example/start_honest");
    let role = state_role(selected, "start").expect("initializer role observation");
    assert_eq!(number(role, "calls_attempted"), 1, "{role}");
    assert_eq!(number(role, "calls_completed"), 1, "{role}");
    assert!(selected.contains("\"verdict\": \"pass\""), "{selected}");
    assert!(!role.contains("init_example"), "{role}");
    assert!(!role.contains("init_admitted_completed"), "{role}");
    assert!(!role.contains("init_config_sha256"), "{role}");
}
