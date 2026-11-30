//! Filtered diagnostic fixture proves one wrapper invocation becomes one real
//! subject call. Filtered runs deliberately produce no accepted manifest.

#[allow(dead_code, unused_variables, unused_parens, unused_mut, clippy::all)]
mod harness {
    pub mod b1_tuple_subject {
        include!("support/b1_tuple_subject.rs");
    }
    include!("generated/b1_tuple_evidence.rs");
}

#[path = "support/b1_runner.rs"]
#[allow(dead_code)]
mod runner;

use harness::Fault;
use std::sync::{Mutex, MutexGuard};

static ENVIRONMENT_AND_COUNTERS: Mutex<()> = Mutex::new(());

fn serialized() -> MutexGuard<'static, ()> {
    ENVIRONMENT_AND_COUNTERS
        .lock()
        .unwrap_or_else(|poison| poison.into_inner())
}

#[test]
fn a_single_filtered_step_call_runs_the_native_export_once() {
    let _guard = serialized();
    harness::b1_tuple_subject::STEP_CALLS.store(0, std::sync::atomic::Ordering::Relaxed);
    let run = runner::run_filtered_suite("step_honest", "b1_tuple_native", || {
        harness::build_suite(Fault::None)
    });
    assert_eq!(
        run.outcomes.len(),
        1,
        "filter selects exactly the named point"
    );
    assert!(run.outcomes[0].passed(), "honest filtered fixture passes");
    assert!(
        run.manifest.is_empty(),
        "a filtered diagnostic has no artifact"
    );
    assert_eq!(
        harness::b1_tuple_subject::STEP_CALLS.load(std::sync::atomic::Ordering::Relaxed),
        1
    );
}

#[test]
fn observer_refusal_stays_distinct_from_a_normalized_subject_panic() {
    let _guard = serialized();
    harness::b1_tuple_subject::RAW_CALLS.store(0, std::sync::atomic::Ordering::Relaxed);
    let refusal = runner::run_filtered_suite(
        "raw_dropglue_nonclone_is_refused",
        "b1_tuple_raw_refusal",
        || harness::build_suite(Fault::None),
    );
    assert_eq!(refusal.outcomes.len(), 1);
    assert!(
        !refusal.outcomes[0].passed(),
        "observer refusal remains a failing point"
    );
    assert_eq!(
        harness::b1_tuple_subject::RAW_CALLS.load(std::sync::atomic::Ordering::Relaxed),
        1,
        "non-Clone result export runs once before observer refusal"
    );

    harness::b1_tuple_subject::RAW_CALLS.store(0, std::sync::atomic::Ordering::Relaxed);
    let panic = runner::run_filtered_suite(
        "raw_subject_panic_becomes_a_real_error_value",
        "b1_tuple_raw_panic",
        || harness::build_suite(Fault::None),
    );
    assert_eq!(panic.outcomes.len(), 1);
    assert!(
        panic.outcomes[0].passed(),
        "a real subject panic maps to the declared Err value"
    );
    assert_eq!(
        harness::b1_tuple_subject::RAW_CALLS.load(std::sync::atomic::Ordering::Relaxed),
        1,
        "normalized subject panic invokes the native export once"
    );
}

#[test]
fn host_unreachable_narrow_does_not_enter_the_native_export() {
    let _guard = serialized();
    harness::b1_tuple_subject::NARROW_CALLS.store(0, std::sync::atomic::Ordering::Relaxed);
    let run = runner::run_filtered_suite("narrow_host_unreachable", "b1_tuple_unreachable", || {
        harness::build_suite(Fault::None)
    });
    assert_eq!(run.outcomes.len(), 1);
    assert!(
        !run.outcomes[0].passed(),
        "the host-unreachable example is a negative point"
    );
    assert!(
        run.manifest.is_empty(),
        "filtered diagnostic creates no accepted artifact"
    );
    assert_eq!(
        harness::b1_tuple_subject::NARROW_CALLS.load(std::sync::atomic::Ordering::Relaxed),
        0,
        "host conversion refusal occurs before the native export"
    );
}
