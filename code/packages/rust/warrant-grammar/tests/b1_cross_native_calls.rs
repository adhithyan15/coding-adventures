//! One filtered row records repeated dynamic calls as an invocation count,
//! not as the number of syntactic call nodes.

#[allow(dead_code, unused_variables, unused_parens, unused_mut, clippy::all)]
mod harness {
    pub mod b1_cross_subject {
        include!("support/b1_cross_subject.rs");
    }
    include!("generated/b1_cross_evidence.rs");

    pub fn set_fixture_source_digest(digest: &str) {
        mixed_set_source_digest_for_next_suite(digest);
    }
}

#[path = "support/b1_runner.rs"]
#[allow(dead_code)]
mod runner;

use harness::Fault;

#[test]
fn repeated_calls_are_counted_as_two_actual_exports_per_operation() {
    harness::b1_cross_subject::TAG_CALLS.store(0, std::sync::atomic::Ordering::Relaxed);
    harness::b1_cross_subject::MEASURE_CALLS.store(0, std::sync::atomic::Ordering::Relaxed);
    let run = runner::run_filtered_suite(
        "mixed_repeated_calls",
        "b1_cross_native",
        include_bytes!("support/b1_cross_subject.rs"),
        harness::set_fixture_source_digest,
        || harness::build_suite(Fault::None),
    );
    assert_eq!(run.outcomes.len(), 1, "filter selects one named point");
    assert!(
        run.outcomes[0].passed(),
        "honest repeated-call fixture passes"
    );
    assert!(
        run.manifest.is_empty(),
        "a filtered diagnostic has no artifact"
    );
    assert_eq!(
        harness::b1_cross_subject::TAG_CALLS.load(std::sync::atomic::Ordering::Relaxed),
        2
    );
    assert_eq!(
        harness::b1_cross_subject::MEASURE_CALLS.load(std::sync::atomic::Ordering::Relaxed),
        2
    );
}
