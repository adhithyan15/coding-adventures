//! # Hang witnesses: which input hung, and how small it can be made (#22650 §4)
//!
//! A crash has always come with its input. A timeout or an OOM was only a
//! count: "something hung" with no way to replay it. `GuardedReport` now keeps
//! one witness for each, and `Budgets::hang_shrink_probes` buys a smaller one.
//!
//! | target            | probes > 0                  | control: probes = 0        |
//! |-------------------|-----------------------------|----------------------------|
//! | loops on a byte   | witness is that byte        | witness is the seed, as is |
//! | hoards on a byte  | witness is that byte        | witness is the seed, as is |
//! | hangs at full len | search cut, says so         | target called once         |
//!
//! Every looping target has an escape hatch far beyond its budget, so an
//! engine whose budget did not work would make a test **fail**, not hang.
//!
//! libtest runs these; allocation tallies are per thread.

use std::cell::Cell;
use std::hint::black_box;

use coding_adventures_test_bootstrap::fuzz::{
    fuzz_target_guarded, Budgets, Clock, CoverageBitmap, FuzzOptions, FuzzOutcome, GuardedReport,
    StepCounter,
};
use coding_adventures_test_bootstrap::pbt::{check_property, gen_bytes_slice, gen_u8, PbtOptions};
use coding_adventures_test_bootstrap::Verdict;

coding_adventures_test_bootstrap::install_counting_allocator!();

/// Far above any budget used here; reached only if a budget failed to stop.
const ESCAPE: u32 = 100_000;
const CEILING: u64 = 64 * 1024;

fn options(max_iterations: usize) -> FuzzOptions {
    FuzzOptions {
        max_iterations,
        seed: 7,
        max_input_len: 32,
        base_energy: 4,
    }
}

fn run<F>(seeds: &[Vec<u8>], iterations: usize, budgets: &Budgets<'_>, target: F) -> GuardedReport
where
    F: FnMut(&[u8], &mut CoverageBitmap, &mut StepCounter) -> FuzzOutcome,
{
    fuzz_target_guarded(seeds, &options(iterations), budgets, target).expect("allocator")
}

fn step_budget(max_steps: u64, probes: usize) -> Budgets<'static> {
    Budgets {
        max_steps: Some(max_steps),
        hang_shrink_probes: probes,
        ..Budgets::default()
    }
}

fn alloc_budget(probes: usize) -> Budgets<'static> {
    Budgets {
        max_alloc_bytes: Some(CEILING),
        hang_shrink_probes: probes,
        ..Budgets::default()
    }
}

fn hangs_on(input: &[u8], magic: u8, steps: &mut StepCounter) -> FuzzOutcome {
    if input.contains(&magic) {
        for _ in 0..ESCAPE {
            steps.tick();
        }
    }
    FuzzOutcome::Pass
}

fn hoards_on(input: &[u8], magic: u8) -> FuzzOutcome {
    if input.contains(&magic) {
        black_box(vec![0u8; 2 * CEILING as usize]);
    }
    FuzzOutcome::Pass
}

#[test]
fn a_looping_target_yields_a_minimized_timeout_witness() {
    let found = run(
        &[vec![1, 9, 0xEE]],
        20,
        &step_budget(100, 4096),
        |i, _, s| hangs_on(i, 0xEE, s),
    );
    assert!(found.report.timeouts >= 1);
    assert!(found.report.crashes.is_empty());
    let witness = found.timeout_witness.expect("a timeout has a witness");
    assert_eq!(witness.minimal_input, [0xEE]);
    assert!(witness.shrink_complete);
    assert!(found.oom_witness.is_none());
}

#[test]
fn control_without_probes_the_witness_is_the_input_as_found() {
    let seed = vec![1, 9, 0xEE];
    let found = run(
        std::slice::from_ref(&seed),
        0,
        &step_budget(100, 0),
        |i, _, s| hangs_on(i, 0xEE, s),
    );
    let witness = found.timeout_witness.expect("still a witness");
    assert_eq!(witness.minimal_input, seed);
    assert!(!witness.shrink_complete, "nothing was shrunk");
}

/// The engine tested with the property engine: whatever byte makes a target
/// hang and wherever it sits, the witness is exactly that byte.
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
            let found = run(&[seed], 5, &step_budget(10, 4096), |i, _, s| {
                hangs_on(i, *magic, s)
            });
            found.report.timeouts >= 1
                && found.report.crashes.is_empty()
                && found
                    .timeout_witness
                    .is_some_and(|w| w.minimal_input == [*magic] && w.shrink_complete)
        },
        |c, _| (c, 0),
    );
    assert_eq!(verdict, Verdict::Pass);
}

#[test]
fn a_target_within_its_budget_has_no_witness() {
    let found = run(&[vec![1; 8]], 100, &step_budget(32, 4096), |input, _, s| {
        input.iter().for_each(|_| s.tick());
        FuzzOutcome::Pass
    });
    assert!(found.is_clean(), "{found:?}");
    assert!(found.timeout_witness.is_none() && found.oom_witness.is_none());
}

#[test]
fn witnesses_replay_exactly() {
    let once = || {
        let found = run(&[vec![1]], 300, &step_budget(3, 64), |input, _, s| {
            input.iter().for_each(|_| s.tick());
            FuzzOutcome::Pass
        });
        (
            found.report.timeouts,
            found.report.iterations,
            found.timeout_witness.map(|w| w.minimal_input),
        )
    };
    let first = once();
    assert!(first.0 > 0);
    assert_eq!(
        first.2.as_ref().map(Vec::len),
        Some(4),
        "3 ticks pass, 4 trip"
    );
    assert_eq!(first, once());
}

#[test]
fn the_probe_cap_bounds_the_search_and_the_witness_says_it_was_cut() {
    let calls = Cell::new(0);
    // Only the full length hangs, so every probe is rejected and the cap binds.
    let found = run(&[vec![5; 64]], 0, &step_budget(0, 3), |input, _, s| {
        calls.set(calls.get() + 1);
        if input.len() == 64 {
            s.tick();
        }
        FuzzOutcome::Pass
    });
    assert_eq!(calls.get(), 1 + 3, "the seed, then three probes");
    assert_eq!(found.report.timeouts, 1);
    let witness = found.timeout_witness.expect("witness");
    assert_eq!(witness.minimal_input.len(), 64);
    assert!(!witness.shrink_complete);
}

#[test]
fn control_a_returned_timeout_is_not_probed_by_default() {
    let calls = Cell::new(0);
    let found = run(&[vec![5; 64]], 0, &Budgets::default(), |_, _, _| {
        calls.set(calls.get() + 1);
        FuzzOutcome::Timeout
    });
    assert_eq!(calls.get(), 1, "the target is called as often as before");
    assert_eq!(
        found.timeout_witness.expect("witness").minimal_input.len(),
        64
    );
}

#[test]
fn a_shorter_hang_replaces_the_witness_and_debug_never_shows_it() {
    let found = run(
        &[vec![173, 201, 7], vec![173]],
        0,
        &Budgets::default(),
        |_, _, _| FuzzOutcome::Oom,
    );
    assert_eq!(found.report.ooms, 2);
    let witness = found.oom_witness.clone().expect("witness");
    assert_eq!(witness.minimal_input, [173]);
    assert!(!witness.shrink_complete, "found, not shrunk");
    let shown = format!("{found:?}");
    assert!(shown.contains("<redacted>"), "{shown}");
    assert!(!shown.contains("173") && !shown.contains("201"), "{shown}");
}

#[test]
fn an_allocating_target_yields_a_minimized_oom_witness() {
    let found = run(&[vec![1, 2, 0xEE]], 20, &alloc_budget(4096), |i, _, _| {
        hoards_on(i, 0xEE)
    });
    assert!(found.report.ooms >= 1);
    assert_eq!(found.report.timeouts, 0);
    let witness = found.oom_witness.expect("an OOM has a witness");
    assert_eq!(witness.minimal_input, [0xEE]);
    assert!(witness.shrink_complete);
    assert!(found.timeout_witness.is_none());
}

#[test]
fn property_every_hoarding_target_yields_a_witness_that_still_hoards() {
    let opts = PbtOptions {
        num_tests: 30,
        max_retries: 0,
        max_shrink_steps: 0,
        is_ci: false,
    };
    let verdict = check_property(
        13,
        &opts,
        |rng| Ok((gen_u8(rng), gen_bytes_slice(rng, 0, 12), gen_u8(rng))),
        |(magic, junk, at)| {
            let mut seed = junk.clone();
            seed.insert(usize::from(*at) % (junk.len() + 1), *magic);
            let found = run(&[seed], 5, &alloc_budget(4096), |i, _, _| {
                hoards_on(i, *magic)
            });
            found.report.ooms >= 1
                && found.report.crashes.is_empty()
                && found
                    .oom_witness
                    .is_some_and(|w| w.minimal_input == [*magic])
        },
        |c, _| (c, 0),
    );
    assert_eq!(verdict, Verdict::Pass);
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

#[test]
fn the_wall_clock_cuts_a_hang_search_short_and_the_witness_says_so() {
    let clock = FakeClock::default();
    let budgets = Budgets {
        max_steps: Some(100),
        hang_shrink_probes: 4096,
        // Read once at the start and once before the seed; the third read,
        // before the first probe, is past the limit.
        wall_clock: Some((20, &clock)),
        ..Budgets::default()
    };
    let seed = vec![1, 9, 0xEE];
    let found = run(std::slice::from_ref(&seed), 20, &budgets, |i, _, s| {
        hangs_on(i, 0xEE, s)
    });
    assert!(found.stopped_by_time);
    assert!(!found.is_clean());
    let witness = found.timeout_witness.expect("witness");
    assert_eq!(witness.minimal_input, seed, "kept as found");
    assert!(!witness.shrink_complete);
}

/// Fault: the step budget runs out while a *crash* is being minimized.
/// Candidates that hang are not the same crash, so they are rejected and the
/// campaign ends with the crash intact and no timeout invented.
#[test]
fn fault_budget_exhaustion_during_crash_shrinking_keeps_the_crash() {
    let found = run(
        &[vec![1, 2, 3, 4]],
        0,
        &step_budget(20, 0),
        |input, _, s| {
            if input.len() < 4 {
                for _ in 0..ESCAPE {
                    s.tick();
                }
            }
            panic!("full-length only");
        },
    );
    assert_eq!(found.report.crashes.len(), 1);
    assert_eq!(found.report.crashes[0].minimal_input.len(), 4);
    assert_eq!(found.report.timeouts, 0);
    assert!(found.timeout_witness.is_none());
}

/// Fault: the target allocates far past the ceiling while panicking. The
/// finding is the crash; the panic's own memory never turns it into an OOM.
#[test]
fn fault_allocating_during_a_panic_stays_a_crash() {
    let found = run(&[vec![1]], 0, &alloc_budget(0), |_, _, _| {
        panic!("{}", "x".repeat(4 * CEILING as usize));
    });
    assert_eq!(found.report.ooms, 0);
    assert_eq!(found.report.crashes.len(), 1);
    assert_eq!(found.report.crashes[0].kind, "panic");
    assert!(found.oom_witness.is_none());
}
