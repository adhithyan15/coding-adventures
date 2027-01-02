//! E4: byte-decoded operation sequences against a `Vec` model.
//!
//! An input is at most 512 bytes and every step consumes at least one, so an
//! execution takes at most 512 steps; the counting allocator caps its heap.

use std::panic::{catch_unwind, AssertUnwindSafe};

use coding_adventures_test_bootstrap::counting_alloc::measure;
use coding_adventures_test_bootstrap::fuzz::{fuzz_target, FuzzOptions, FuzzOutcome};
use fault_plan::{FaultPlan, TraceEntry};
use rng::Pcg32;

coding_adventures_test_bootstrap::install_counting_allocator!();

const CASES: usize = 100_000;
const MAX_STEPS: usize = 512;
const MAX_BYTES_PER_CASE: u64 = 256 * 1024;

fn byte(input: &mut &[u8]) -> u8 {
    match input.split_first() {
        Some((&b, rest)) => {
            *input = rest;
            b
        }
        None => 0,
    }
}

/// The reference: the documented rules written the slow, obvious way.
struct Model {
    queued: Vec<(u8, u32, u8)>,
    source: Pcg32,
    per_mille: u16,
    table: Vec<(u8, u8)>,
    remaining: u32,
}

impl Model {
    fn next(&mut self, op: u8) -> Option<u8> {
        if let Some(i) = self.queued.iter().position(|q| q.0 == op) {
            if self.queued[i].1 == 0 {
                return Some(self.queued.remove(i).2);
            }
            self.queued[i].1 -= 1;
        }
        let effects: Vec<u8> = self
            .table
            .iter()
            .filter(|e| e.0 == op)
            .map(|e| e.1)
            .collect();
        if effects.is_empty() || self.remaining == 0 {
            return None;
        }
        if self.source.next_int_in_range(0, 999) >= i64::from(self.per_mille) {
            return None;
        }
        self.remaining -= 1;
        let pick = self.source.next_int_in_range(0, effects.len() as i64 - 1);
        Some(effects[pick as usize])
    }
}

fn run(mut input: &[u8], edges: &mut dyn FnMut(usize)) -> usize {
    let seed = u64::from(byte(&mut input));
    let per_mille = u16::from(byte(&mut input)) * 8; // 0..=2040: past 1000 too
    let max = u32::from(byte(&mut input) % 8);
    let entries = byte(&mut input) % 6;
    let table: Vec<(u8, u8)> = (0..entries)
        .map(|_| (byte(&mut input) % 4, byte(&mut input)))
        .collect();

    let mut plan = FaultPlan::random(seed, per_mille, table.clone(), max);
    let mut model = Model {
        queued: Vec::new(),
        source: Pcg32::new(seed),
        per_mille: per_mille.min(1000),
        table,
        remaining: max,
    };
    let mut trace = Vec::new();
    let mut calls = 0u64;
    let mut steps = 0;
    while !input.is_empty() && steps < MAX_STEPS {
        steps += 1;
        let action = byte(&mut input);
        let op = (action >> 2) % 4;
        match action % 3 {
            0 => {
                let skip = match byte(&mut input) {
                    255 => u32::MAX,
                    n => u32::from(n % 5),
                };
                let effect = byte(&mut input);
                plan.queue_after(op, skip, effect);
                model.queued.push((op, skip, effect));
                edges(usize::from(op));
            }
            1 => {
                let effect = byte(&mut input);
                plan.queue(op, effect);
                model.queued.push((op, 0, effect));
                edges(8 + usize::from(op));
            }
            _ => {
                let got = plan.next(op);
                assert_eq!(got, model.next(op));
                calls += 1;
                trace.push(TraceEntry {
                    call: calls,
                    op,
                    injected: got.is_some(),
                });
                edges(16 + usize::from(got.is_some()));
                edges(24 + model.remaining as usize);
            }
        }
        assert_eq!(plan.pending(), model.queued.len());
    }
    assert_eq!(plan.calls(), calls);
    assert_eq!(plan.trace(), &trace[..]);
    steps
}

#[test]
fn plan_matches_the_model() {
    let options = FuzzOptions {
        max_iterations: CASES,
        seed: 0x0D10_00A1,
        max_input_len: MAX_STEPS,
        base_energy: 10,
    };
    let seeds = [
        vec![1, 125, 3, 2, 0, 9, 1, 8, 2, 2, 6, 10],
        vec![0, 0, 0, 0, 0, 2, 7, 1, 9, 2, 2, 2],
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
                frames: vec!["plan_matches_the_model".into()],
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
