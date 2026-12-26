//! E4.
//!
//! (a) `decode_op` on arbitrary bytes never panics, and whatever it accepts
//!     re-encodes to the same bytes (1,000,000 cases).
//! (b) `Store::open` on arbitrary media never panics (200,000 cases).
//!
//! The release run does the full counts; the debug run a tenth.

use std::panic::{catch_unwind, AssertUnwindSafe};

use coding_adventures_test_bootstrap::counting_alloc::measure;
use coding_adventures_test_bootstrap::fuzz::{fuzz_target, FuzzOptions, FuzzOutcome};
use idempotency_store::{decode_op, encode_op, Retention, Store};
use record_log::{Geometry, Log, LogLimits, MemoryMedium};

coding_adventures_test_bootstrap::install_counting_allocator!();

const SCALE: usize = if cfg!(debug_assertions) { 10 } else { 1 };
const MAX_BYTES_PER_CASE: u64 = 128 * 1024;

const GEOMETRY: Geometry = Geometry {
    segments: 3,
    segment_bytes: 512,
    erased: 0xFF,
    write_unit: 1,
};
const LIMITS: LogLimits = LogLimits {
    max_record: 400,
    reserve_segments: 1,
};

fn byte(input: &mut &[u8]) -> u8 {
    match input.split_first() {
        Some((&b, rest)) => {
            *input = rest;
            b
        }
        None => 0,
    }
}

fn decode(input: &[u8], edges: &mut dyn FnMut(usize)) {
    match decode_op(input) {
        Ok(op) => {
            let mut again = Vec::new();
            encode_op(&op, &mut again);
            assert!(again == input, "not canonical");
            edges(usize::from(input[1]));
        }
        Err(e) => edges(8 + e as usize),
    }
}

/// Either raw segment bytes, or a healthy log of made-up records (so that the
/// record decoder and the table are reached) with a few bits flipped.
fn open(mut input: &[u8], edges: &mut dyn FnMut(usize)) {
    let mode = byte(&mut input);
    let mut medium = MemoryMedium::new(GEOMETRY);
    if mode & 1 == 0 {
        for (i, chunk) in input.chunks(512).take(3).enumerate() {
            medium.overwrite(i as u16, 0, chunk);
        }
    } else {
        let (mut log, _) = Log::open(&mut medium, LIMITS, &mut |_, _| {}).unwrap();
        for _ in 0..byte(&mut input) % 6 {
            let (tag, k) = (1 + byte(&mut input) % 4, byte(&mut input) % 3);
            let mut record = vec![1, tag, 1, k];
            match tag {
                1 => {
                    record.extend_from_slice(&[0; 32]);
                    record.push(0);
                }
                2 => {
                    record.extend_from_slice(&[0; 32]);
                    record.extend_from_slice(&[0, 1, 0]);
                    record.push(byte(&mut input));
                }
                _ => {}
            }
            if mode & 2 != 0 {
                let at = usize::from(byte(&mut input)) % record.len();
                record[at] ^= byte(&mut input);
            }
            let _ = log.append(&record);
        }
        drop(log);
        if mode & 4 != 0 {
            for _ in 0..byte(&mut input) % 3 {
                let offset = u32::from(byte(&mut input));
                medium.flip_bit(0, offset, byte(&mut input));
            }
        }
    }
    let retention = Retention {
        max_entries: 4,
        max_completed: 2,
        max_age: Some(1),
        min_age: None,
    };
    match Store::open(&mut medium, LIMITS, retention) {
        Ok(store) => edges(1 + store.table().unwrap().len().min(8)),
        Err(_) => edges(0),
    }
}

fn campaign(
    name: &str,
    cases: usize,
    seed: u64,
    seeds: &[Vec<u8>],
    target: fn(&[u8], &mut dyn FnMut(usize)),
) {
    let options = FuzzOptions {
        max_iterations: cases,
        seed,
        max_input_len: 420,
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
fn decode_op_on_arbitrary_bytes() {
    let mut complete = vec![1, 2, 1, b'k'];
    complete.extend_from_slice(&[0; 32]);
    complete.extend_from_slice(&[0, 1, 0, 7]);
    let seeds = [vec![1, 3, 1, b'k'], vec![1, 4, 2, 1, 2], complete];
    campaign("decode", 1_000_000 / SCALE, 0x1D00_00E1, &seeds, decode);
}

#[test]
fn open_on_arbitrary_media() {
    let seeds = [
        vec![1, 3, 0, 0, 1, 0, 9, 3, 1],
        vec![7, 5, 0, 1, 1, 1, 0, 0, 2, 1],
        vec![0, b'R', b'L', b'G', b'1', 1, 0],
    ];
    campaign("open", 200_000 / SCALE, 0x1D00_00E2, &seeds, open);
}
