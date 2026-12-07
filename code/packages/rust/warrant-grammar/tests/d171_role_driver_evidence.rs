//! Actual writer run for a direct nullary initializer role beside WX-F driver rows.

#[allow(dead_code, unused_variables, unused_parens, unused_mut, clippy::all)]
mod harness {
    pub mod d171_role_driver {
        include!("support/d171_role_driver_subject.rs");
    }
    include!("generated/d171_role_driver_evidence.rs");

    pub fn set_fixture_source_digest(digest: &str) {
        assert!(!digest.is_empty());
        mixed_set_source_digest_for_next_suite(digest);
    }
}

#[path = "support/b2_runner.rs"]
#[allow(dead_code)]
mod runner;

use harness::Fault;
use runner::{object_with_string, objects_in_array, run_suite, state_role, FixturePackage};

const SPEC: &str = include_str!("fixtures/d171_role_driver.warrant");
const BINDINGS: &str = include_str!("fixtures/d171_role_driver.bindings");

#[test]
fn writer_keeps_driver_rows_noncrediting_beside_the_nullary_role_witness() {
    let run = run_suite(
        FixturePackage::new(
            "d171_role_driver",
            "d171_role_driver",
            "d171_role_driver",
            SPEC,
            BINDINGS,
            include_bytes!("support/d171_role_driver_subject.rs"),
        ),
        harness::set_fixture_source_digest,
        || harness::build_suite(Fault::None),
        harness::write_manifest_for,
    );
    assert!(!run.summary.bailed, "{:?}", run.summary);
    assert_eq!(run.summary.failed, 0, "{:?}", run.summary);

    let rows = objects_in_array(&run.manifest, "tests");
    let drivers: Vec<_> = rows
        .iter()
        .copied()
        .filter(|row| row.contains("\"kind\": \"driver\""))
        .collect();
    assert!(
        !drivers.is_empty(),
        "WX-F driver registrations are retained"
    );
    assert!(drivers
        .iter()
        .all(|row| row.contains("\"op\": \"digest_chunks\"")));
    assert!(drivers
        .iter()
        .all(|row| !row.contains("state_role_observations")));

    let start = object_with_string(&rows, "id", "warrant/d171_role_driver/example/start_honest");
    let role = state_role(start, "start").expect("selected initializer telemetry");
    assert_eq!(runner::number(role, "calls_attempted"), 1);
    assert_eq!(runner::number(role, "calls_completed"), 1);
    assert_eq!(runner::number(role, "init_admitted_completed"), 1);
    assert!(role.contains("\"init_no_argument\": true"));

    // The artifact is intentionally a host boundary fixture only. The runner
    // exposes its exact package root so the report test can pin its input bytes.
    assert_eq!(
        std::fs::read(run.package_dir.join("src/lib.rs")).unwrap(),
        include_bytes!("support/d171_role_driver_subject.rs")
    );
}
