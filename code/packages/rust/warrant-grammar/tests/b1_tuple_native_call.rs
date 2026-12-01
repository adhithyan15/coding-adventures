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

use coding_adventures_test_bootstrap::Verdict;
use harness::Fault;
use std::process::Command;

fn with_panic_hook<R>(hook: fn(&std::panic::PanicHookInfo<'_>), body: impl FnOnce() -> R) -> R {
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(hook));
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(body));
    std::panic::set_hook(previous);
    match result {
        Ok(value) => value,
        Err(payload) => std::panic::resume_unwind(payload),
    }
}

fn production_panic_hook(_: &std::panic::PanicHookInfo<'_>) {}

fn allocating_panic_hook(_: &std::panic::PanicHookInfo<'_>) {
    let allocation = vec![0_u8; 256];
    std::hint::black_box(allocation);
}

fn run_panic_example_with_hook(hook: fn(&std::panic::PanicHookInfo<'_>)) -> runner::Run {
    with_panic_hook(hook, || {
        runner::run_filtered_suite(
            "raw_subject_panic_becomes_a_real_error_value",
            "b1_tuple_native_panic",
            include_bytes!("support/b1_tuple_subject.rs"),
            harness::set_fixture_source_digest,
            || harness::build_suite(Fault::None),
        )
    })
}

fn observed_heap_measurement(message: &str) -> Option<(u64, u64)> {
    let after_marker = message.split_once(" reached ")?.1;
    let (peak_text, after_peak) = after_marker.split_once(" bytes against a heap bound of ")?;
    let bound_text = after_peak.split(';').next()?;
    if peak_text.is_empty()
        || peak_text.len() > 20
        || bound_text.is_empty()
        || bound_text.len() > 20
        || !peak_text.bytes().all(|byte| byte.is_ascii_digit())
        || !bound_text.bytes().all(|byte| byte.is_ascii_digit())
    {
        return None;
    }
    Some((peak_text.parse().ok()?, bound_text.parse().ok()?))
}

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
        "panic-noop" => {
            harness::b1_tuple_subject::RAW_CALLS.store(0, std::sync::atomic::Ordering::Relaxed);
            let run = run_panic_example_with_hook(production_panic_hook);
            assert_eq!(run.outcomes.len(), 1);
            println!(
                "D212 production-hook control: summary={:#?}; outcome={:#?}",
                run.summary, run.outcomes[0]
            );
            assert_eq!(
                run.outcomes[0].id,
                "warrant/b1_tuple/example/raw_subject_panic_becomes_a_real_error_value"
            );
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
        "panic-allocating" => {
            harness::b1_tuple_subject::RAW_CALLS.store(0, std::sync::atomic::Ordering::Relaxed);
            let run = run_panic_example_with_hook(allocating_panic_hook);
            assert_eq!(run.outcomes.len(), 1);
            println!(
                "D212 allocating-hook control: summary={:#?}; outcome={:#?}",
                run.summary, run.outcomes[0]
            );
            assert_eq!(
                run.outcomes[0].id,
                "warrant/b1_tuple/example/raw_subject_panic_becomes_a_real_error_value"
            );
            assert_eq!(run.summary.passed, 0);
            assert_eq!(run.summary.failed, 1);
            assert!(!run.summary.bailed);
            match &run.outcomes[0].verdict {
                Verdict::Fail {
                    failure_id,
                    message,
                } => {
                    assert_eq!(*failure_id, "not-deep-equal");
                    let (peak, bound) = observed_heap_measurement(message)
                        .expect("the message contains a bounded decimal heap measurement");
                    assert!(peak >= 256, "measured {peak} bytes: {message}");
                    assert_eq!(bound, 128, "the fixture bound remains unchanged");
                }
                Verdict::Pass => panic!("the deliberately allocating hook must exceed the bound"),
            }
            assert_eq!(
                harness::b1_tuple_subject::RAW_CALLS.load(std::sync::atomic::Ordering::Relaxed),
                1,
                "the deliberately allocating hook still surrounds one native export call"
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
    run_child("panic-noop");
    run_child("panic-allocating");
}

#[test]
fn host_unreachable_narrow_does_not_enter_the_native_export() {
    run_child("unreachable");
}
