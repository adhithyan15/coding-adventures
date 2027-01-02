//! # Private inputs: one panic reaches the panic hook, once (#22650 §4)
//!
//! A guarded report never shows an input. The process panic hook is another
//! matter: the engine does not own it, it prints every captured panic, and a
//! message may quote the input. `Budgets::private_inputs` limits what the hook
//! can see to a single panic.
//!
//! | a private campaign ...            | control: the same target, not private |
//! |-----------------------------------|---------------------------------------|
//! | stops at the first captured panic | runs on and minimizes                 |
//! | runs no minimization probe        | probes the crash and the hang         |
//! | has one constant panic signature  | two messages, two signatures          |
//!
//! These panics are real, so the hook prints them; libtest keeps that output
//! with the test and shows it only on failure.

use std::cell::Cell;
use std::panic::{catch_unwind, AssertUnwindSafe};

use coding_adventures_test_bootstrap::fuzz::{
    fuzz_target_guarded, Budgets, Clock, CoverageBitmap, FuzzOptions, FuzzOutcome, GuardedReport,
    StepCounter,
};

fn options(max_iterations: usize) -> FuzzOptions {
    FuzzOptions {
        max_iterations,
        seed: 7,
        max_input_len: 32,
        base_energy: 4,
    }
}

fn budgets(private_inputs: bool) -> Budgets<'static> {
    Budgets {
        private_inputs,
        // Asked for on purpose: a private campaign must ignore it.
        hang_shrink_probes: 4096,
        ..Budgets::default()
    }
}

fn run<F>(seeds: &[Vec<u8>], iterations: usize, private: bool, target: F) -> GuardedReport
where
    F: FnMut(&[u8], &mut CoverageBitmap, &mut StepCounter) -> FuzzOutcome,
{
    fuzz_target_guarded(seeds, &options(iterations), &budgets(private), target)
        .expect("no allocation budget")
}

/// Panics on any input that starts with 173; the message is secret.
fn secretive(input: &[u8]) -> FuzzOutcome {
    assert!(input.first() != Some(&173), "secret-text");
    FuzzOutcome::Pass
}

#[test]
fn a_private_campaign_stops_at_the_first_panic_and_minimizes_nothing() {
    let calls = Cell::new(0);
    let found = run(&[vec![173, 201], vec![173]], 100, true, |input, _, _| {
        calls.set(calls.get() + 1);
        secretive(input)
    });
    // One execution, so one line from the hook: no second seed, no probe.
    assert_eq!(calls.get(), 1);
    assert_eq!(found.report.iterations, 0);
    assert_eq!(found.report.crashes.len(), 1);
    assert_eq!(
        found.report.crashes[0].minimal_input,
        [173, 201],
        "as found"
    );
    assert_eq!(found.report.crashes[0].frames, ["msg:private"]);
    assert!(!found.is_clean());
    let shown = format!("{found:?}");
    assert!(!shown.contains("173") && !shown.contains("201"), "{shown}");
    assert!(!shown.contains("secret-text"), "{shown}");
}

#[test]
fn control_the_same_target_not_private_runs_on_and_minimizes() {
    let calls = Cell::new(0);
    let found = run(&[vec![173, 201], vec![173]], 100, false, |input, _, _| {
        calls.set(calls.get() + 1);
        secretive(input)
    });
    assert!(calls.get() > 2, "both seeds, and probes: {}", calls.get());
    assert_eq!(found.report.crashes[0].minimal_input, [173]);
    assert_ne!(found.report.crashes[0].frames, ["msg:private"]);
}

#[test]
fn a_private_campaign_stops_mutating_at_the_first_panic() {
    let panics = Cell::new(0);
    let found = run(&[vec![0]], 10_000, true, |input, _, _| {
        if input.len() > 1 {
            panics.set(panics.get() + 1);
            panic!("grew");
        }
        FuzzOutcome::Pass
    });
    assert_eq!(panics.get(), 1);
    assert!(found.report.iterations > 0 && found.report.iterations < 10_000);
    assert!(!found.stopped_by_time, "it was the panic, not a clock");
    assert!(!found.is_clean());
}

/// The signature is printed, so it must not be a hash of a message that may
/// quote the input.
#[test]
fn a_private_panic_signature_does_not_depend_on_the_message() {
    let signature = |private: bool, message: &'static str| {
        let found = run(&[vec![1]], 0, private, |_, _, _| panic!("{message}"));
        let lines = found.failure_lines("t");
        assert_eq!(lines.len(), 1);
        (found.report.crashes[0].signature.clone(), lines)
    };
    assert_eq!(
        signature(true, "bad input SECRET"),
        signature(true, "something else")
    );
    // Control: the hash is what told them apart.
    assert_ne!(
        signature(false, "bad input SECRET").0,
        signature(false, "something else").0
    );
}

/// No shrink probe of any kind: a smaller candidate could panic, and the hook
/// would echo it.
#[test]
fn a_private_campaign_never_probes_a_hang_or_a_returned_crash() {
    let outcomes = [
        FuzzOutcome::Timeout,
        FuzzOutcome::Oom,
        FuzzOutcome::Crash {
            kind: "oracle".into(),
            frames: vec!["mismatch".into()],
        },
    ];
    for outcome in outcomes {
        for (private, probed) in [(true, false), (false, true)] {
            let calls = Cell::new(0);
            let found = run(&[vec![5; 8]], 0, private, |_, _, _| {
                calls.set(calls.get() + 1);
                outcome.clone()
            });
            assert_eq!(calls.get() > 1, probed, "{outcome:?} private={private}");
            if let Some(witness) = found.timeout_witness.or(found.oom_witness) {
                assert_eq!(witness.shrink_complete, probed);
                assert_eq!(witness.minimal_input.len() == 8, private);
            }
            if let Some(crash) = found.report.crashes.first() {
                // A returned crash keeps the target's own tokens.
                assert_eq!((crash.kind.as_str(), crash.frames.len()), ("oracle", 1));
                assert_eq!(crash.minimal_input.len() == 8, private);
            }
        }
    }
}

#[test]
fn a_returned_crash_does_not_stop_a_private_campaign() {
    let found = run(&[vec![1], vec![2]], 50, true, |input, coverage, _| {
        coverage.record_edge(input.len());
        if input == [1] {
            return FuzzOutcome::Crash {
                kind: "oracle".into(),
                frames: vec![],
            };
        }
        FuzzOutcome::Pass
    });
    assert_eq!(
        found.report.iterations, 50,
        "only a captured panic stops it"
    );
    assert!(!found.report.crashes.is_empty());
}

/// Swallows the budget trip and then panics with the input in the message.
/// `hook_panics` counts the panics that reach the process panic hook; it is
/// injected, so no test replaces the hook to observe this.
fn swallows_the_trip_then_panics(
    input: &[u8],
    steps: &mut StepCounter,
    hook_panics: &Cell<u32>,
) -> FuzzOutcome {
    let tripped = catch_unwind(AssertUnwindSafe(|| {
        for _ in 0..ESCAPE {
            steps.tick();
        }
    }))
    .is_err();
    if tripped {
        hook_panics.set(hook_panics.get() + 1);
        panic!("failed on {input:?}");
    }
    FuzzOutcome::Pass
}

/// Far above the step budget; reached only if the budget failed to stop.
const ESCAPE: u32 = 100_000;

fn trip_then_panic_campaign(private_inputs: bool) -> (u32, u32, GuardedReport) {
    let (calls, hook_panics) = (Cell::new(0), Cell::new(0));
    let budgets = Budgets {
        max_steps: Some(4),
        private_inputs,
        ..Budgets::default()
    };
    let found = fuzz_target_guarded(
        &[vec![1], vec![2]],
        &options(50),
        &budgets,
        |input, coverage, steps| {
            calls.set(calls.get() + 1);
            coverage.record_edge(input.len());
            // Short inputs pass, so the campaign has a corpus to mutate.
            if input.len() < 2 {
                return FuzzOutcome::Pass;
            }
            swallows_the_trip_then_panics(input, steps, &hook_panics)
        },
    )
    .expect("no allocation budget");
    (calls.get(), hook_panics.get(), found)
}

/// The outcome is `Timeout` (the trip came first), but the panic went through
/// the hook all the same, so a private campaign ends there.
#[test]
fn a_panic_classified_as_a_timeout_still_ends_a_private_campaign() {
    let (calls, hook_panics, found) = trip_then_panic_campaign(true);
    assert_eq!(hook_panics, 1, "exactly one panic reached the hook");
    assert_eq!(found.report.timeouts, 1);
    assert!(found.report.crashes.is_empty(), "classified as a timeout");
    assert!(found.report.iterations < 50, "the campaign stopped early");
    assert!(calls < 52, "{calls}");
    assert!(!found.is_clean());
}

#[test]
fn control_not_private_the_same_target_panics_through_the_hook_repeatedly() {
    let (_, hook_panics, found) = trip_then_panic_campaign(false);
    assert!(hook_panics > 1, "{hook_panics}");
    assert_eq!(found.report.timeouts as u32, hook_panics);
    assert_eq!(found.report.iterations, 50);
}

/// A clock that counts how often it is read.
#[derive(Default)]
struct CountingClock(Cell<u64>);

impl Clock for CountingClock {
    fn now_millis(&self) -> u64 {
        self.0.set(self.0.get() + 1);
        0
    }
}

/// Probes that are not run must not read the clock either.
#[test]
fn a_private_campaign_reads_no_clock_for_probes_it_does_not_run() {
    let reads = |private: bool| {
        let clock = CountingClock::default();
        let with_clock = Budgets {
            wall_clock: Some((u64::MAX, &clock)),
            ..budgets(private)
        };
        let found = fuzz_target_guarded(&[vec![5; 8]], &options(0), &with_clock, |_, _, _| {
            FuzzOutcome::Timeout
        })
        .expect("no allocation budget");
        assert_eq!(found.report.timeouts, 1);
        clock.0.get()
    };
    assert!(reads(true) < reads(false));
}
