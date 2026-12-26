//! E4.
//!
//! (a) operation scripts with a fault plan, judged by the reference model
//!     (200,000 cases);
//! (b) `open` on arbitrary media never panics (500,000 cases).
//!
//! The release run does the full counts; the debug run a tenth. The record
//! decoder's own target (1,000,000 cases) is in `src/fuzz_tests.rs`, where the
//! decoder is visible.

#[path = "../src/harness.rs"]
mod common;

use std::panic::{catch_unwind, AssertUnwindSafe};

use coding_adventures_test_bootstrap::counting_alloc::measure;
use coding_adventures_test_bootstrap::fuzz::{fuzz_target, FuzzOptions, FuzzOutcome};
use coding_adventures_test_bootstrap::prng::SplitMix64;
use common::*;
use record_log::{Entry, Log, MemoryMedium};

coding_adventures_test_bootstrap::install_counting_allocator!();

const SCALE: usize = if cfg!(debug_assertions) { 10 } else { 1 };
const MAX_BYTES_PER_CASE: u64 = 8 * 1024 * 1024;

fn byte(input: &mut &[u8]) -> u8 {
    match input.split_first() {
        Some((&b, rest)) => {
            *input = rest;
            b
        }
        None => 0,
    }
}

/// The input chooses the fault, and seeds each step of the script.
fn operations(mut input: &[u8], edges: &mut dyn FnMut(usize)) {
    let effect = EFFECTS[usize::from(byte(&mut input)) % EFFECTS.len()];
    let first = usize::from(byte(&mut input));
    let op = (0..4)
        .map(|i| OPS[(first + i) % 4])
        .find(|&op| applies(effect, op))
        .expect("every effect applies to something");
    let fault = Fault {
        op,
        skip: u32::from(byte(&mut input) % 24),
        effect,
        pattern: u64::from(byte(&mut input)) * 0x0101_0101_0101_0101,
    };
    let script: Vec<Act> = input
        .chunks(2)
        .take(14)
        .map(|c| {
            let seed = u64::from(c[0]) << 8 | u64::from(*c.get(1).unwrap_or(&0));
            act(&mut SplitMix64::new(seed))
        })
        .collect();
    let crashed = crash(&Public, &script, fault, true);
    let why = crashed.as_ref().err().copied();
    assert!(why.is_none(), "{why:?}");
    edges(usize::from(crashed.is_ok_and(|c| c.fired)));
    edges(8 + script.len());
}

/// The records a real run writes, to build hostile logs out of.
fn pool() -> Vec<Vec<u8>> {
    let mut records = Vec::new();
    let script = scenario();
    for end in [8, 24, 34, script.len()] {
        let mut medium = MemoryMedium::new(GEOMETRY);
        let finished = run(
            &Public,
            &mut medium,
            Model::default(),
            &script[..end],
            &mut Invariants::default(),
        );
        assert!(matches!(finished, End::Finished(_)));
        Log::open(&mut medium, LIMITS, &mut |_, e| {
            let (Entry::Snapshot(p) | Entry::Record(p)) = e;
            records.push(p.to_vec());
        })
        .expect("a real log");
    }
    records.sort();
    records.dedup();
    records
}

/// Either raw segment bytes, or a well formed log of real records that have
/// been dropped, repeated, reordered and altered.
fn media(mut input: &[u8], pool: &[Vec<u8>], edges: &mut dyn FnMut(usize)) {
    let mode = byte(&mut input);
    let mut medium = MemoryMedium::new(GEOMETRY);
    if mode & 1 == 0 {
        for (i, chunk) in input.chunks(64).take(4).enumerate() {
            medium.overwrite(i as u16, 0, chunk);
        }
    } else {
        let (mut log, _) = Log::open(&mut medium, LIMITS, &mut |_, _| {}).expect("empty");
        for step in input.chunks(3).take(12) {
            let choice = usize::from(step[0]) | (usize::from(mode >> 2) << 8);
            let mut record = pool[choice % pool.len()].clone();
            if let [_, at, with] = *step {
                if mode & 2 != 0 {
                    let at = usize::from(at) % record.len();
                    record[at] ^= with;
                }
            }
            let _ = log.append(&record);
        }
    }
    let clocks = Clocks::default();
    clocks.wall.set(Some(1_000));
    match Public.open(&mut medium, LIMITS, config(), clocks) {
        Ok((mut q, _)) => {
            edges(1);
            // Whatever opened must go on working.
            for t in 0..TOPICS {
                for view in q.messages(&topic(t)).collect::<Vec<_>>() {
                    let _ = q.payload(view.id, &mut Vec::new());
                    let _ = q.claim_next(&topic(t), &sub(0), &Default::default());
                    let _ = q.cancel(view.id);
                    edges(8 + view.state as usize);
                }
            }
            let _ = q.maintain();
            let _ = q.compact();
        }
        Err(e) => edges(2 + std::mem::discriminant(&e).hash_edge()),
    }
}

/// A small coverage edge per error kind.
trait HashEdge {
    fn hash_edge(&self) -> usize;
}

impl<T> HashEdge for std::mem::Discriminant<T> {
    fn hash_edge(&self) -> usize {
        use std::hash::{BuildHasher, BuildHasherDefault, DefaultHasher};
        BuildHasherDefault::<DefaultHasher>::default().hash_one(self) as usize % 32 + 32
    }
}

fn campaign(
    name: &str,
    cases: usize,
    seed: u64,
    max_input_len: usize,
    seeds: &[Vec<u8>],
    target: impl Fn(&[u8], &mut dyn FnMut(usize)),
) {
    let options = FuzzOptions {
        max_iterations: cases,
        seed,
        max_input_len,
        base_energy: 10,
    };
    let report = fuzz_target(seeds, &options, |input, coverage| {
        let (outcome, stats) = measure(|| {
            catch_unwind(AssertUnwindSafe(|| {
                target(input, &mut |edge| coverage.record_edge(edge))
            }))
        });
        match outcome {
            Err(_) => FuzzOutcome::Crash {
                kind: "panic".into(),
                frames: vec![name.into()],
            },
            Ok(()) if stats.is_none_or(|s| s.bytes_allocated > MAX_BYTES_PER_CASE) => {
                FuzzOutcome::Oom
            }
            Ok(()) => FuzzOutcome::Pass,
        }
    });
    assert_eq!(report.iterations, cases);
    // Only counts are printed, never an input.
    assert!(
        report.is_clean(),
        "{name}: crashes={} timeouts={} ooms={}",
        report.crashes.len(),
        report.timeouts,
        report.ooms
    );
}

#[test]
fn operation_scripts_with_faults() {
    let seeds = [
        vec![0, 1, 3, 0xFF, 0, 1, 0, 9, 0, 33, 1, 7, 2, 2],
        vec![9, 2, 1, 0x55, 7, 7, 8, 8, 9, 9, 10, 10, 11, 11],
    ];
    campaign(
        "operations",
        200_000 / SCALE,
        0xD002_00E1,
        32,
        &seeds,
        operations,
    );
}

#[test]
fn open_on_arbitrary_media() {
    let pool = pool();
    let seeds = [
        vec![1, 0, 0, 0, 1, 0, 0, 2, 0, 0, 3, 0, 0],
        vec![3, 9, 4, 0xFF, 40, 2, 1],
        vec![0, b'R', b'L', b'G', b'1', 1, 0, 0, 0],
    ];
    campaign(
        "media",
        500_000 / SCALE,
        0xD002_00E2,
        40,
        &seeds,
        |input, edges| media(input, &pool, edges),
    );
}
