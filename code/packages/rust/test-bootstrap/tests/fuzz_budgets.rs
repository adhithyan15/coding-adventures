//! # Step and time budgets (VER06 §10.2, #22650 §4)
//!
//! Every looping target here has its own escape hatch far beyond the budget,
//! so that an engine whose budget does not work makes a test **fail** rather
//! than hang it.

use std::cell::Cell;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::time::Duration;

use coding_adventures_test_bootstrap::fuzz::{
    fuzz_target, fuzz_target_with, FuzzLimits, FuzzOptions, FuzzOutcome,
};
use coding_adventures_test_bootstrap::pbt::{check_property, gen_bytes_slice, gen_u8, PbtOptions};
use coding_adventures_test_bootstrap::{Deadline, ExecBudget, Verdict};

/// Far above any budget used here; reached only if a budget failed to stop.
const ESCAPE: u32 = 100_000;

fn options(max_iterations: usize) -> FuzzOptions {
    FuzzOptions {
        max_iterations,
        seed: 7,
        max_input_len: 32,
        base_energy: 4,
    }
}

fn hangs_on(input: &[u8], magic: u8, budget: &ExecBudget<'_>) -> FuzzOutcome {
    if input.contains(&magic) {
        for _ in 0..ESCAPE {
            budget.tick();
        }
    }
    FuzzOutcome::Pass
}

#[test]
fn a_looping_target_is_a_minimized_timeout() {
    let limits = FuzzLimits::default().max_steps(100);
    let report = fuzz_target_with(&[vec![1, 9, 0xEE]], &options(20), &limits, |i, _, b| {
        hangs_on(i, 0xEE, b)
    })
    .expect("limits");
    assert!(report.timeouts >= 1);
    assert_eq!(report.timeout_witness.unwrap().minimal_input, vec![0xEE]);
    assert!(report.crashes.is_empty());
}

#[test]
fn property_every_hanging_target_yields_a_witness_that_still_hangs() {
    let opts = PbtOptions {
        num_tests: 30,
        max_retries: 0,
        max_shrink_steps: 0,
        is_ci: false,
    };
    let verdict = check_property(
        12,
        &opts,
        |rng| Ok((gen_u8(rng), gen_bytes_slice(rng, 0, 12), gen_u8(rng))),
        |(magic, junk, at)| {
            let mut seed = junk.clone();
            seed.insert(usize::from(*at) % (junk.len() + 1), *magic);
            let limits = FuzzLimits::default().max_steps(10);
            let report = fuzz_target_with(&[seed], &options(5), &limits, |i, _, b| {
                hangs_on(i, *magic, b)
            })
            .expect("limits");
            report.timeouts >= 1
                && report.crashes.is_empty()
                && report
                    .timeout_witness
                    .is_some_and(|w| w.minimal_input == [*magic])
        },
        |c, _| (c, 0),
    );
    assert_eq!(verdict, Verdict::Pass);
}

#[test]
fn a_target_within_its_budget_is_clean() {
    let limits = FuzzLimits::default().max_steps(32);
    let report = fuzz_target_with(&[vec![1; 8]], &options(100), &limits, |input, _, b| {
        input.iter().for_each(|_| b.tick());
        FuzzOutcome::Pass
    })
    .expect("limits");
    assert!(report.is_clean(), "{report:?}");
    assert!(report.timeout_witness.is_none() && report.oom_witness.is_none());
}

#[test]
fn step_timeouts_replay_exactly() {
    let run = || {
        let limits = FuzzLimits::default().max_steps(3);
        let report = fuzz_target_with(&[vec![1]], &options(300), &limits, |input, _, b| {
            input.iter().for_each(|_| b.tick());
            FuzzOutcome::Pass
        })
        .expect("limits");
        (
            report.timeouts,
            report.iterations,
            report.timeout_witness.map(|w| w.minimal_input),
        )
    };
    let first = run();
    assert!(first.0 > 0);
    assert_eq!(first, run());
}

#[test]
fn an_injected_clock_times_out_without_any_real_time() {
    let now = Cell::new(Duration::ZERO);
    let clock = || now.get();
    let limits = FuzzLimits::default().deadline(Deadline::new(Duration::from_secs(1), &clock));
    let report = fuzz_target_with(&[vec![0xEE]], &options(0), &limits, |_, _, budget| {
        for _ in 0..ESCAPE {
            now.set(now.get() + Duration::from_millis(100));
            budget.tick();
        }
        FuzzOutcome::Pass
    })
    .expect("limits");
    assert_eq!(report.timeouts, 1);
}

/// Fault: the budget runs out while a *crash* is being minimized. Candidates
/// that hang are not the same crash, so they are rejected and the campaign
/// ends with the crash intact.
#[test]
fn fault_budget_exhaustion_during_shrinking_keeps_the_crash() {
    let limits = FuzzLimits::default().max_steps(20);
    let report = fuzz_target_with(&[vec![1, 2, 3, 4]], &options(0), &limits, |input, _, b| {
        if input.len() < 4 {
            for _ in 0..ESCAPE {
                b.tick();
            }
        }
        panic!("full-length only");
    })
    .expect("limits");
    assert_eq!(report.crashes.len(), 1);
    assert_eq!(report.crashes[0].minimal_input.len(), 4);
    assert_eq!(report.timeouts, 0);
}

/// Fault: a target that catches the unwind and claims success is still a
/// timeout.
#[test]
fn fault_a_target_that_swallows_the_trip_still_times_out() {
    let limits = FuzzLimits::default().max_steps(1);
    let report = fuzz_target_with(&[vec![1]], &options(0), &limits, |_, _, budget| {
        for _ in 0..5 {
            let _ = catch_unwind(AssertUnwindSafe(|| budget.tick()));
        }
        FuzzOutcome::Pass
    })
    .expect("limits");
    assert_eq!(report.timeouts, 1);
    assert!(!report.is_clean());
}

#[test]
fn hang_minimization_is_bounded_and_off_for_the_plain_entry_point() {
    let calls = Cell::new(0);
    let limits = FuzzLimits::default().max_steps(0).hang_shrink_probes(3);
    // Only the full length hangs, so every probe is rejected and the cap binds.
    let report = fuzz_target_with(&[vec![5; 64]], &options(0), &limits, |input, _, b| {
        calls.set(calls.get() + 1);
        if input.len() == 64 {
            b.tick();
        }
        FuzzOutcome::Pass
    })
    .expect("limits");
    assert_eq!(calls.get(), 1 + 3);
    assert_eq!(report.timeouts, 1);

    calls.set(0);
    let plain = fuzz_target(&[vec![5; 64]], &options(0), |_, _| {
        calls.set(calls.get() + 1);
        FuzzOutcome::Timeout
    });
    assert_eq!(calls.get(), 1);
    assert_eq!(plain.timeout_witness.unwrap().minimal_input.len(), 64);
}

#[test]
fn a_private_hang_witness_is_not_printed_and_a_shorter_one_replaces_it() {
    let limits = FuzzLimits::default().private().hang_shrink_probes(0);
    let report = fuzz_target_with(
        &[vec![173, 201, 7], vec![173]],
        &options(0),
        &limits,
        |_, _, _| FuzzOutcome::Oom,
    )
    .expect("limits");
    assert_eq!(report.ooms, 2);
    let witness = report.oom_witness.clone().unwrap();
    assert_eq!(witness.minimal_input, vec![173]);
    let shown = format!("{report:?}");
    assert!(
        !shown.contains("173") && shown.contains("<private>"),
        "{shown}"
    );
    let public = fuzz_target(&[vec![173]], &options(0), |_, _| FuzzOutcome::Oom);
    assert!(format!("{public:?}").contains("173"));
}

/// Private mode runs no shrink probes at all: a smaller candidate could panic,
/// and the process panic hook would echo it.
#[test]
fn private_mode_never_probes_a_hang_or_a_returned_crash() {
    for outcome in [
        FuzzOutcome::Timeout,
        FuzzOutcome::Crash {
            kind: "oracle".into(),
            frames: vec!["mismatch".into()],
        },
    ] {
        let calls = Cell::new(0);
        let limits = FuzzLimits::default().private();
        let _report = fuzz_target_with(&[vec![5; 8]], &options(0), &limits, |input, _, _| {
            calls.set(calls.get() + 1);
            assert!(input.len() == 8, "a probe reached the target");
            outcome.clone()
        });
        assert_eq!(calls.get(), 1);
    }
}
