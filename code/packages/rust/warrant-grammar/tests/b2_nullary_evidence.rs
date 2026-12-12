//! D167 compiled nullary initializer observations, including honest failures.

#[allow(dead_code, unused_variables, unused_parens, unused_mut, clippy::all)]
mod harness {
    pub mod b2_nullary {
        include!("support/b2_nullary_subject.rs");
    }
    include!("generated/b2_nullary_evidence.rs");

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
fn nullary_initializer_records_execution_facts_and_only_pass_earns_status() {
    let run = run_suite(
        FixturePackage::new(
            "b2_nullary",
            "b2_nullary",
            "b2_nullary",
            include_str!("fixtures/b2_nullary.warrant"),
            include_str!("fixtures/b2_nullary.bindings"),
            include_bytes!("support/b2_nullary_subject.rs"),
        )
        .with_capability_module(include_bytes!("fixtures/b2_nullary_capabilities.rs")),
        harness::set_fixture_source_digest,
        || harness::build_suite(Fault::None),
        harness::write_manifest_for,
    );
    assert!(!run.summary.bailed);
    assert!(
        run.summary.failed > 0,
        "false-result and panic examples remain failures"
    );

    let tests = objects_in_array(&run.manifest, "tests");
    let passed = object_with_string(&tests, "id", "warrant/b2_nullary/example/start_honest");
    assert!(passed.contains("\"verdict\": \"pass\""), "{passed}");
    let passed_start = state_role(passed, "start").expect("selected nullary role record");
    assert_eq!(number(passed_start, "calls_attempted"), 1, "{passed_start}");
    assert_eq!(number(passed_start, "calls_completed"), 1, "{passed_start}");
    assert_eq!(
        number(passed_start, "init_admitted_completed"),
        1,
        "{passed_start}"
    );
    assert!(
        passed_start.contains("\"init_no_argument\": true"),
        "{passed_start}"
    );
    assert!(!passed_start.contains("init_config_"), "{passed_start}");

    let failed_model = object_with_string(&tests, "id", "warrant/b2_nullary/example/bad_model");
    assert!(
        failed_model.contains("\"verdict\": \"fail\""),
        "{failed_model}"
    );
    let returned = state_role(failed_model, "bad").expect("false-model init observation");
    assert_eq!(number(returned, "calls_attempted"), 1, "{returned}");
    assert_eq!(number(returned, "calls_completed"), 1, "{returned}");
    assert_eq!(number(returned, "init_admitted_completed"), 1, "{returned}");
    assert!(
        returned.contains("\"init_no_argument\": true"),
        "{returned}"
    );

    let panicked = object_with_string(&tests, "id", "warrant/b2_nullary/example/panic_init");
    assert!(panicked.contains("\"verdict\": \"fail\""), "{panicked}");
    let panic_role = state_role(panicked, "explode").expect("panic init observation");
    assert_eq!(number(panic_role, "calls_attempted"), 1, "{panic_role}");
    assert_eq!(number(panic_role, "calls_completed"), 0, "{panic_role}");
    assert_eq!(
        number(panic_role, "init_admitted_completed"),
        0,
        "{panic_role}"
    );
    assert!(
        panic_role.contains("\"init_no_argument\": true"),
        "{panic_role}"
    );
    assert!(!panic_role.contains("init_config_"), "{panic_role}");

    let other = object_with_string(&tests, "id", "warrant/b2_nullary/example/start_other");
    let non_selected = state_role(other, "start").expect("unselected role roster entry");
    assert!(!non_selected.contains("init_no_argument"), "{non_selected}");
    assert!(
        !non_selected.contains("init_admitted_completed"),
        "{non_selected}"
    );
}
