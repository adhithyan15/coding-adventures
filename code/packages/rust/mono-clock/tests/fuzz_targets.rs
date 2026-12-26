//! E4: byte-decoded advance and query sequences against a plain `u128` model.
//!
//! Each input is at most 256 bytes and each operation consumes at least one
//! byte, so an input performs at most 256 steps. The counting allocator also
//! caps the heap use of one execution.

use std::panic::{catch_unwind, AssertUnwindSafe};

use coding_adventures_test_bootstrap::counting_alloc::measure;
use coding_adventures_test_bootstrap::fuzz::{fuzz_target, FuzzOptions, FuzzOutcome};
use core::time::Duration;
use mono_clock::{MonoClock, Pacer, SimClock, Ticks, Wait};

coding_adventures_test_bootstrap::install_counting_allocator!();

const CASES: usize = 50_000;
const MAX_STEPS: usize = 256;
/// A `SimClock` is one `Rc`; 4 KiB is far more than an execution needs.
const MAX_BYTES_PER_CASE: u64 = 4_096;

/// Takes `n` bytes as a little-endian number; missing bytes are zero.
fn take(input: &mut &[u8], n: usize) -> u64 {
    let mut value = 0;
    for i in 0..n {
        if let Some((&b, rest)) = input.split_first() {
            value |= u64::from(b) << (8 * i);
            *input = rest;
        }
    }
    value
}

fn duration(input: &mut &[u8]) -> Duration {
    match take(input, 1) % 5 {
        0 => Duration::from_nanos(take(input, 2)),
        1 => Duration::from_micros(take(input, 2)),
        2 => Duration::from_micros(take(input, 8)),
        3 => Duration::from_secs(take(input, 8)),
        _ => Duration::MAX,
    }
}

/// The obvious model: exact arithmetic in a wider integer, clamped.
fn model_add(t: u128, d: Duration) -> u128 {
    let us = d.as_nanos().div_ceil(1_000);
    t.saturating_add(us).min(u128::from(u64::MAX))
}

/// Runs one decoded sequence; returns the number of steps taken.
fn run(mut input: &[u8], edges: &mut dyn FnMut(usize)) -> usize {
    let mut clock = SimClock::new();
    let mut model: u128 = 0;
    let mut wait = Wait::NoWait;
    let mut deadline: Option<u128> = None;
    let mut steps = 0;
    while !input.is_empty() && steps < MAX_STEPS {
        steps += 1;
        let op = take(&mut input, 1) % 5;
        edges(op as usize);
        match op {
            0 => {
                let d = duration(&mut input);
                clock.advance(d);
                model = model_add(model, d);
            }
            1 => {
                let d = duration(&mut input);
                clock.pause(d);
                model = model_add(model, d);
            }
            2 => {
                let d = duration(&mut input);
                wait = Wait::after(&clock, d);
                let extra = u128::from(!d.is_zero());
                deadline = Some((model_add(model, d) + extra).min(u128::from(u64::MAX)));
            }
            3 => {
                let expired = wait.is_expired(clock.now());
                assert_eq!(expired, deadline.is_some_and(|t| model >= t));
                assert_eq!(
                    wait.may_retry(clock.now()),
                    deadline.is_some_and(|t| model < t)
                );
                edges(8 + usize::from(expired));
            }
            _ => {
                let earlier = Ticks(take(&mut input, 8));
                let since = clock.now().saturating_since(earlier);
                let expect = model.saturating_sub(u128::from(earlier.0));
                assert_eq!(since.as_micros(), expect);
            }
        }
        assert_eq!(u128::from(clock.now().0), model);
        edges(16 + usize::from(model == u128::from(u64::MAX)));
    }
    steps
}

#[test]
fn clock_sequences_match_the_model() {
    let options = FuzzOptions {
        max_iterations: CASES,
        seed: 0x0D10_0002,
        max_input_len: MAX_STEPS,
        base_energy: 10,
    };
    let seeds = [
        vec![0, 4, 3, 2, 1, 7, 0, 3],
        vec![2, 0, 1, 0, 3, 1, 1, 9, 0, 3, 4],
    ];
    let report = fuzz_target(&seeds, &options, |input, coverage| {
        let (outcome, stats) = measure(|| {
            catch_unwind(AssertUnwindSafe(|| {
                run(input, &mut |edge| coverage.record_edge(edge))
            }))
        });
        match outcome {
            Err(_) => FuzzOutcome::Crash {
                kind: "panic".into(),
                frames: vec!["clock_sequences".into()],
            },
            Ok(steps) if steps > MAX_STEPS => FuzzOutcome::Timeout,
            Ok(_) if stats.is_none_or(|s| s.bytes_allocated > MAX_BYTES_PER_CASE) => {
                FuzzOutcome::Oom
            }
            Ok(_) => FuzzOutcome::Pass,
        }
    });
    assert_eq!(report.iterations, CASES);
    // Only counts are printed, never an input.
    assert!(
        report.is_clean(),
        "crashes={} timeouts={} ooms={}",
        report.crashes.len(),
        report.timeouts,
        report.ooms
    );
}
