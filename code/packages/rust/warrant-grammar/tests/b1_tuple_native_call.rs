//! Filtered diagnostics prove one wrapper invocation becomes one real subject
//! call. Each scenario runs in a fresh process because a telemetry ticket is
//! single-use; filtered runs deliberately produce no accepted manifest.

#[allow(dead_code, unused_variables, unused_parens, unused_mut, clippy::all)]
mod harness {
    pub mod b1_tuple_subject {
        include!("support/b1_tuple_subject.rs");
    }
    include!("generated/b1_tuple_evidence.rs");

    pub fn set_fixture_source_digest(digest: &str) {
        mixed_set_source_digest_for_next_suite(digest);
    }
}

#[path = "support/b1_runner.rs"]
#[allow(dead_code)]
mod runner;

use harness::Fault;
use std::process::Command;

fn run_child(case: &str) {
    let status = Command::new(std::env::current_exe().expect("test binary path"))
        .args(["--exact", "native_scenario_child", "--nocapture"])
        .env("B1_NATIVE_SCENARIO", case)
        .status()
        .expect("launch isolated telemetry scenario");
    assert!(
        status.success(),
        "isolated {case} scenario failed: {status}"
    );
}

#[test]
fn native_scenario_child() {
    let Ok(case) = std::env::var("B1_NATIVE_SCENARIO") else {
        return;
    };
    match case.as_str() {
        "step" => {
            harness::b1_tuple_subject::STEP_CALLS.store(0, std::sync::atomic::Ordering::Relaxed);
            let run = runner::run_filtered_suite(
                "step_honest",
                "b1_tuple_native_step",
                include_bytes!("support/b1_tuple_subject.rs"),
                harness::set_fixture_source_digest,
                || harness::build_suite(Fault::None),
            );
            assert_eq!(run.outcomes.len(), 1);
            assert!(run.outcomes[0].passed());
            assert!(run.manifest.is_empty());
            assert_eq!(
                harness::b1_tuple_subject::STEP_CALLS.load(std::sync::atomic::Ordering::Relaxed),
                1
            );
        }
        "refusal" => {
            harness::b1_tuple_subject::RAW_CALLS.store(0, std::sync::atomic::Ordering::Relaxed);
            let run = runner::run_filtered_suite(
                "raw_dropglue_nonclone_is_refused",
                "b1_tuple_native_refusal",
                include_bytes!("support/b1_tuple_subject.rs"),
                harness::set_fixture_source_digest,
                || harness::build_suite(Fault::None),
            );
            assert_eq!(run.outcomes.len(), 1);
            assert!(!run.outcomes[0].passed());
            assert_eq!(
                harness::b1_tuple_subject::RAW_CALLS.load(std::sync::atomic::Ordering::Relaxed),
                1,
                "non-Clone result export runs once before observer refusal"
            );
        }
        "panic" => {
            harness::b1_tuple_subject::RAW_CALLS.store(0, std::sync::atomic::Ordering::Relaxed);
            let run = runner::run_filtered_suite(
                "raw_subject_panic_becomes_a_real_error_value",
                "b1_tuple_native_panic",
                include_bytes!("support/b1_tuple_subject.rs"),
                harness::set_fixture_source_digest,
                || harness::build_suite(Fault::None),
            );
            assert_eq!(run.outcomes.len(), 1);
            assert!(
                run.outcomes[0].passed(),
                "summary: {:#?}\noutcome: {:#?}",
                run.summary,
                run.outcomes[0]
            );
            assert_eq!(
                harness::b1_tuple_subject::RAW_CALLS.load(std::sync::atomic::Ordering::Relaxed),
                1,
                "normalized subject panic invokes the native export once"
            );
        }
        "unreachable" => {
            harness::b1_tuple_subject::NARROW_CALLS.store(0, std::sync::atomic::Ordering::Relaxed);
            let run = runner::run_filtered_suite(
                "narrow_host_unreachable",
                "b1_tuple_native_unreachable",
                include_bytes!("support/b1_tuple_subject.rs"),
                harness::set_fixture_source_digest,
                || harness::build_suite(Fault::None),
            );
            assert_eq!(run.outcomes.len(), 1);
            assert!(!run.outcomes[0].passed());
            assert!(run.manifest.is_empty());
            assert_eq!(
                harness::b1_tuple_subject::NARROW_CALLS.load(std::sync::atomic::Ordering::Relaxed),
                0,
                "host conversion refusal occurs before the native export"
            );
        }
        other => panic!("unknown isolated scenario {other}"),
    }
}

#[test]
fn a_single_filtered_step_call_runs_the_native_export_once() {
    run_child("step");
}

#[test]
fn observer_refusal_stays_distinct_from_a_normalized_subject_panic() {
    run_child("refusal");
    run_child("panic");
}

#[test]
fn host_unreachable_narrow_does_not_enter_the_native_export() {
    run_child("unreachable");
}
