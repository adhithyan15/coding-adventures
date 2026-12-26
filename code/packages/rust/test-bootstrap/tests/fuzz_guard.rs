//! # Guarded fuzzing: each detector, and proof that it is the detector (#22830)
//!
//! Every positive test has a negative control: the same target with the guard
//! removed behaves differently. If a detector were sabotaged to do nothing,
//! the positive half would fail; if it fired on everything, the control would.
//!
//! | target     | guarded             | control                       |
//! |------------|---------------------|-------------------------------|
//! | panics     | minimized `Crash`   | `fuzz_target` propagates it   |
//! | loops      | `Timeout`           | no step budget: clean         |
//! | allocates  | `Oom`               | no / large budget: clean      |
//! | slow       | stops on fake clock | no clock: runs to the end     |
//!
//! libtest runs these; allocation tallies are per thread.

use std::cell::Cell;
use std::hint::black_box;
use std::num::NonZeroUsize;
use std::panic::{catch_unwind, panic_any, AssertUnwindSafe};

use coding_adventures_test_bootstrap::fuzz::{
    fuzz_target, fuzz_target_guarded, Budgets, Clock, CoverageBitmap, FuzzOptions, FuzzOutcome,
    GuardedReport, StepCounter,
};

coding_adventures_test_bootstrap::install_counting_allocator!();

fn options(max_iterations: usize) -> FuzzOptions {
    FuzzOptions {
        max_iterations,
        seed: 11,
        max_input_len: 32,
        base_energy: 4,
    }
}

fn run<F>(seed: &[u8], budgets: &Budgets<'_>, target: F) -> GuardedReport
where
    F: FnMut(&[u8], &mut CoverageBitmap, &mut StepCounter) -> FuzzOutcome,
{
    fuzz_target_guarded(&[seed.to_vec()], &options(200), budgets, target).expect("allocator")
}

/// Panics on any input holding the byte 0xAB; the message quotes the input.
fn panicky(input: &[u8]) -> FuzzOutcome {
    if input.contains(&0xAB) {
        panic!("boom at {} in {input:?}", input.len());
    }
    FuzzOutcome::Pass
}

#[test]
fn a_panic_becomes_one_minimized_crash() {
    let found = run(&[9, 9, 0xAB, 9, 9], &Budgets::default(), |i, _, _| {
        panicky(i)
    });
    let report = &found.report;
    assert_eq!(
        report.crashes.len(),
        1,
        "one signature despite varying text"
    );
    assert_eq!(report.crashes[0].kind, "panic");
    assert_eq!(report.crashes[0].minimal_input, [0xAB]);
    assert!(!report.is_clean());
}

#[test]
fn control_the_unguarded_runner_lets_the_panic_escape() {
    let escaped = catch_unwind(|| {
        fuzz_target(&[vec![0xAB]], &options(1), |i, _| panicky(i));
    });
    assert!(escaped.is_err());
}

#[test]
fn reports_never_contain_the_input_or_the_panic_text() {
    let secret = [0xAB, 201, 202, 203];
    let found = run(&secret, &Budgets::default(), |i, _, _| {
        if i.len() > 3 && i.contains(&0xAB) {
            panic!("boom in {i:?}");
        }
        FuzzOutcome::Pass
    });
    let lines = found.failure_lines("demo");
    let signature = &found.report.crashes[0].signature;
    assert_eq!(lines, [format!("not ok 1 - demo [fuzz-crash:{signature}]")]);
    let debug = format!("{found:?}");
    assert!(debug.contains("<redacted>"), "{debug}");
    assert!(!debug.contains("201") && !debug.contains("boom"), "{debug}");
}

#[test]
fn every_payload_type_is_captured() {
    // &str, String and an arbitrary type each get their own signature.
    for (choice, expected) in [(0u8, 1usize), (1, 1), (2, 1)] {
        let found = run(&[choice], &Budgets::default(), |_, _, _| match choice {
            0 => panic!("static"),
            1 => panic_any(String::from("owned")),
            _ => panic_any(7u32),
        });
        assert_eq!(found.report.crashes.len(), expected);
    }
}

/// Spins `10_000` times on inputs that start with 0xFF, ticking as it goes.
fn looping(input: &[u8], steps: &mut StepCounter) -> FuzzOutcome {
    if input.first() == Some(&0xFF) {
        for i in 0..10_000u32 {
            black_box(i);
            steps.tick();
        }
    }
    FuzzOutcome::Pass
}

#[test]
fn a_loop_over_the_step_budget_is_a_timeout() {
    let budgets = Budgets {
        max_steps: Some(100),
        ..Budgets::default()
    };
    let found = run(&[0xFF], &budgets, |i, _, s| looping(i, s));
    assert!(found.report.timeouts > 0);
    assert!(found.report.crashes.is_empty(), "not a crash");
    assert!(!found.report.is_clean());
    assert!(found.failure_lines("t")[0].contains("[fuzz-timeout:"));
}

#[test]
fn control_without_a_step_budget_the_same_loop_passes() {
    let found = run(&[0xFF], &Budgets::default(), |i, _, s| looping(i, s));
    assert_eq!(found.report.timeouts, 0);
    assert!(found.report.is_clean());
    assert!(found.failure_lines("t").is_empty());
}

#[test]
fn a_truly_infinite_loop_terminates() {
    let budgets = Budgets {
        max_steps: Some(10),
        ..Budgets::default()
    };
    let found = run(&[0], &budgets, |_, _, steps| loop {
        steps.tick();
    });
    assert_eq!(found.report.timeouts, 1, "the only seed hung");
    assert_eq!(found.report.iterations, 0);
}

#[test]
fn swallowing_the_unwind_does_not_hide_the_hang() {
    let budgets = Budgets {
        max_steps: Some(3),
        ..Budgets::default()
    };
    let found = run(&[0], &budgets, |_, _, steps| {
        for _ in 0..3 {
            steps.tick();
        }
        assert_eq!(steps.used(), 3, "the budget is inclusive");
        let _ = catch_unwind(AssertUnwindSafe(|| steps.tick()));
        FuzzOutcome::Pass
    });
    assert_eq!(found.report.timeouts, 1);
}

/// Requests 4096 bytes for inputs that start with 0xEE.
fn greedy(input: &[u8]) -> FuzzOutcome {
    if input.first() == Some(&0xEE) {
        black_box(Vec::<u8>::with_capacity(4096));
    }
    FuzzOutcome::Pass
}

fn alloc_budget(limit: Option<u64>) -> Budgets<'static> {
    Budgets {
        max_alloc_bytes: limit,
        ..Budgets::default()
    }
}

#[test]
fn an_allocation_over_budget_is_an_oom() {
    let found = run(&[0xEE], &alloc_budget(Some(1024)), |i, _, _| greedy(i));
    assert!(found.report.ooms > 0);
    assert!(found.report.crashes.is_empty());
    assert!(found.failure_lines("a")[0].contains("[fuzz-oom:"));
}

#[test]
fn control_no_budget_or_a_large_one_finds_nothing() {
    for limit in [None, Some(1 << 20)] {
        let found = run(&[0xEE], &alloc_budget(limit), |i, _, _| greedy(i));
        assert_eq!(found.report.ooms, 0, "{limit:?}");
        assert!(found.report.is_clean(), "{limit:?}");
    }
}

#[test]
fn a_ticking_allocation_loop_is_stopped_early() {
    let rounds = Cell::new(0u64);
    let found = run(&[0], &alloc_budget(Some(1000)), |_, _, steps| loop {
        black_box(Vec::<u8>::with_capacity(100));
        rounds.set(rounds.get() + 1);
        steps.tick();
    });
    assert_eq!(found.report.ooms, 1);
    assert_eq!(rounds.get(), 11, "stopped at the first tick past 1000 B");
}

#[test]
fn a_crash_outranks_an_allocation_overrun() {
    let found = run(&[0xEE], &alloc_budget(Some(1)), |_, _, _| {
        black_box(Vec::<u8>::with_capacity(64));
        FuzzOutcome::Crash {
            kind: "claim".into(),
            frames: vec![],
        }
    });
    assert_eq!(found.report.ooms, 0);
    assert_eq!(found.report.crashes[0].kind, "claim");
}

/// A clock that advances 10 ms every time it is read.
#[derive(Default)]
struct FakeClock(Cell<u64>);

impl Clock for FakeClock {
    fn now_millis(&self) -> u64 {
        let now = self.0.get();
        self.0.set(now + 10);
        now
    }
}

fn timed(seed: &[u8], limit: u64, panics: bool) -> GuardedReport {
    let clock = FakeClock::default();
    let budgets = Budgets {
        wall_clock: Some((limit, &clock)),
        ..Budgets::default()
    };
    run(seed, &budgets, |_, _, _| {
        assert!(!panics, "always");
        FuzzOutcome::Pass
    })
}

#[test]
fn the_wall_clock_budget_stops_the_campaign() {
    let found = timed(&[0], 100, false);
    assert!(found.stopped_by_time);
    assert!(found.report.iterations > 0 && found.report.iterations < 200);
    assert!(found.report.is_clean(), "nothing was found ...");
    assert!(!found.is_clean(), "... but the campaign did not finish");
}

#[test]
fn control_a_generous_clock_runs_every_iteration() {
    let found = timed(&[0], u64::MAX, false);
    assert!(!found.stopped_by_time);
    assert_eq!(found.report.iterations, 200);
    assert!(found.is_clean());
}

#[test]
fn an_expired_clock_runs_nothing_and_is_not_clean() {
    let found = timed(&[0], 0, false);
    assert!(found.stopped_by_time);
    assert_eq!(found.report.iterations, 0);
    assert!(!found.report.is_clean());
}

#[test]
fn the_wall_clock_also_cuts_minimization_short() {
    // The seed panics; the clock expires after the triage check, so the
    // minimizer's probes are refused and the input is kept as found.
    let found = timed(&[1, 2, 3, 4], 20, true);
    assert!(found.stopped_by_time);
    assert_eq!(found.report.crashes.len(), 1);
    assert_eq!(found.report.crashes[0].minimal_input, [1, 2, 3, 4]);
}

#[test]
fn a_crash_found_by_mutation_stops_minimizing_at_the_deadline() {
    let clock = FakeClock::default();
    let budgets = Budgets {
        wall_clock: Some((40, &clock)),
        ..Budgets::default()
    };
    // Passes the seed, panics on every mutant.
    let found = run(&[1, 2, 3, 4], &budgets, |i, _, _| {
        assert!(i == [1, 2, 3, 4], "mutant");
        FuzzOutcome::Pass
    });
    assert!(found.stopped_by_time);
    assert!(!found.report.crashes.is_empty());
}

#[test]
fn without_guards_tripping_the_campaign_matches_fuzz_target() {
    let target = |i: &[u8], c: &mut CoverageBitmap| {
        c.record_edge(i.len());
        FuzzOutcome::Pass
    };
    let plain = fuzz_target(&[vec![0; 4]], &options(200), target);
    let guarded = run(&[0; 4], &Budgets::default(), |i, c, _| target(i, c));
    assert_eq!(format!("{plain:?}"), format!("{:?}", guarded.report));
}

/// Ticks when dropped, as a tracing or cleanup guard might.
struct TickOnDrop<'a>(&'a mut StepCounter);

impl Drop for TickOnDrop<'_> {
    fn drop(&mut self) {
        self.0.tick();
    }
}

fn five_steps() -> Budgets<'static> {
    Budgets {
        max_steps: Some(5),
        ..Budgets::default()
    }
}

#[test]
fn ticking_from_a_destructor_after_the_trip_does_not_abort() {
    let found = run(&[0], &five_steps(), |_, _, steps| {
        let guard = TickOnDrop(steps);
        loop {
            guard.0.tick();
        }
    });
    assert_eq!(found.report.timeouts, 1);
}

#[test]
fn a_panic_is_not_relabelled_by_a_budget_tripped_during_cleanup() {
    let found = run(&[0], &five_steps(), |_, _, steps| {
        for _ in 0..5 {
            steps.tick();
        }
        let _guard = TickOnDrop(steps);
        panic!("the real defect");
    });
    assert_eq!(found.report.timeouts, 0);
    assert_eq!(found.report.crashes[0].kind, "panic");
}

/// A panic payload whose destructor panics with another such payload.
struct Bomb;

impl Drop for Bomb {
    fn drop(&mut self) {
        panic_any(Bomb);
    }
}

#[test]
fn a_payload_whose_destructor_panics_does_not_escape() {
    let found = run(&[0], &Budgets::default(), |_, _, _| panic_any(Bomb));
    assert_eq!(found.report.crashes.len(), 1);
    assert_eq!(found.report.crashes[0].kind, "panic");
}

/// Panics on every input longer than two bytes with `message(input)`.
fn chatty(cap: Option<usize>, message: fn(&[u8]) -> String) -> GuardedReport {
    let budgets = Budgets {
        max_crash_records: cap.and_then(NonZeroUsize::new),
        ..Budgets::default()
    };
    run(&[1, 2], &budgets, |i, c, _| {
        c.record_edge(i.len());
        assert!(i.len() <= 2, "{}", message(i));
        FuzzOutcome::Pass
    })
}

#[test]
fn a_hex_dumping_target_yields_one_signature() {
    let found = chatty(None, |i| {
        let dump: String = i.iter().map(|b| format!("{b:02x}")).collect();
        format!("bad module {dump}")
    });
    assert_eq!(found.report.crashes.len(), 1);
    assert!(found.report.crashes[0].hits > 1);
}

#[test]
fn the_record_cap_bounds_messages_that_defeat_deduplication() {
    let message: fn(&[u8]) -> String = |i| "z".repeat(i.len());

    let uncapped = chatty(None, message);
    assert!(uncapped.report.crashes.len() > 2);
    assert_eq!(uncapped.unrecorded_crashes, 0);

    let capped = chatty(Some(2), message);
    assert_eq!(capped.report.crashes.len(), 2);
    assert!(capped.unrecorded_crashes > 0);
    assert!(!capped.is_clean());
}

#[test]
fn the_record_cap_also_applies_to_crashing_seeds() {
    let budgets = Budgets {
        max_crash_records: NonZeroUsize::new(1),
        ..Budgets::default()
    };
    let found = fuzz_target_guarded(&[vec![1], vec![2]], &options(10), &budgets, |i, _, _| {
        FuzzOutcome::Crash {
            kind: format!("kind{}", i.first().copied().unwrap_or(0)),
            frames: vec![],
        }
    })
    .expect("no allocation budget");
    assert_eq!(found.report.crashes.len(), 1);
    assert_eq!(found.unrecorded_crashes, 1);
}
