//! E4.
//!
//! (a) `open` on arbitrary images never panics, and whatever `open_salvage`
//!     accepts, `open` accepts afterwards (1,000,000 cases).
//! (b) append sequences under an injected crash (200,000 cases).
//!
//! Budgets per case: at most `MAX_READS` medium reads (the step budget; every
//! loop in recovery reads) and `MAX_BYTES_PER_CASE` of heap.

mod common;

use std::panic::{catch_unwind, AssertUnwindSafe};

use coding_adventures_test_bootstrap::counting_alloc::measure;
use coding_adventures_test_bootstrap::fuzz::{fuzz_target, FuzzOptions, FuzzOutcome};
use common::*;
use fault_plan::FaultPlan;
use record_log::{
    Entry, FaultyMedium, Geometry, Log, LogError, LogMedium, MediumEffect, MediumError, MediumOp,
    MemoryMedium,
};

coding_adventures_test_bootstrap::install_counting_allocator!();

/// The release run does the full counts of DQ00; the debug run, about twenty
/// times slower per case, does a tenth and adds overflow checks.
const SCALE: usize = if cfg!(debug_assertions) { 10 } else { 1 };

const MAX_READS: u32 = 20_000;
const MAX_BYTES_PER_CASE: u64 = 64 * 1024;

const SHAPE: Geometry = Geometry {
    segments: 4,
    segment_bytes: 96,
    erased: 0xFF,
    write_unit: 1,
};

/// Counts reads, and fails the case rather than looping for ever.
struct Budget<M> {
    inner: M,
    reads: u32,
}

impl<M: LogMedium> LogMedium for Budget<M> {
    type Error = M::Error;
    fn geometry(&self) -> Geometry {
        self.inner.geometry()
    }
    fn read(&mut self, seg: u16, offset: u32, buf: &mut [u8]) -> Result<(), M::Error> {
        self.reads += 1;
        assert!(self.reads <= MAX_READS, "read budget");
        self.inner.read(seg, offset, buf)
    }
    fn append(&mut self, seg: u16, offset: u32, data: &[u8]) -> Result<(), M::Error> {
        self.inner.append(seg, offset, data)
    }
    fn sync(&mut self, seg: u16) -> Result<(), M::Error> {
        self.inner.sync(seg)
    }
    fn erase(&mut self, seg: u16) -> Result<(), M::Error> {
        self.inner.erase(seg)
    }
}

fn byte(input: &mut &[u8]) -> u8 {
    match input.split_first() {
        Some((&b, rest)) => {
            *input = rest;
            b
        }
        None => 0,
    }
}

/// Either raw bytes, or a structured image with good checksums (so that
/// mutation reaches past them) followed by a few bit flips.
fn decode_image(mut input: &[u8]) -> MemoryMedium {
    let mode = byte(&mut input);
    let geometry = Geometry {
        erased: if mode & 2 == 0 { 0xFF } else { 0x00 },
        write_unit: if mode & 4 == 0 { 1 } else { 4 },
        ..SHAPE
    };
    let mut medium = MemoryMedium::new(geometry);
    if mode & 1 == 0 {
        for (i, chunk) in input.chunks(96).take(4).enumerate() {
            medium.overwrite(i as u16, 0, chunk);
        }
        return medium;
    }
    let mut lsn = 0u64;
    let mut ends = [0u32; 4];
    for seg in 0..4u16 {
        let shape = byte(&mut input);
        if shape & 1 == 0 {
            continue;
        }
        let generation = 1 + u64::from(seg) + u64::from((shape >> 1) & 1);
        let prev = if shape & 4 == 0 { generation - 1 } else { 0 };
        let flags = u16::from((shape >> 3) & 3);
        let previous_end = seg.checked_sub(1).map_or(0, |i| ends[usize::from(i)]);
        let prev_end = previous_end + u32::from((shape >> 5) == 7);
        medium.overwrite(seg, 0, &header(flags, generation, prev, prev_end));
        let mut offset = 32u32;
        for _ in 0..byte(&mut input) % 4 {
            let what = byte(&mut input);
            let kind = 1 + what % 3;
            lsn = lsn.saturating_add(u64::from((what >> 2) % 3));
            let length = if kind == END {
                0
            } else {
                usize::from(what >> 4)
            };
            let bytes = record(generation, kind, lsn, &vec![what; length]);
            medium.overwrite(seg, offset, &bytes);
            offset += (bytes.len() as u32).next_multiple_of(u32::from(geometry.write_unit));
        }
        ends[usize::from(seg)] = offset;
    }
    for _ in 0..byte(&mut input) % 4 {
        let seg = u16::from(byte(&mut input) % 4);
        let offset = u32::from(byte(&mut input) % 96);
        medium.flip_bit(seg, offset, byte(&mut input));
    }
    medium
}

fn replay<M: LogMedium>(medium: M, salvage: bool) -> Result<Vec<Vec<u8>>, LogError<M::Error>> {
    let mut entries = Vec::new();
    let mut visit = |_, e: Entry<'_>| {
        let (Entry::Snapshot(p) | Entry::Record(p)) = e;
        entries.push(p.to_vec());
    };
    if salvage {
        Log::open_salvage(medium, LIMITS, &mut visit)?;
    } else {
        Log::open(medium, LIMITS, &mut visit)?;
    }
    Ok(entries)
}

fn error_edge<T>(r: &Result<T, LogError<MediumError>>) -> usize {
    match r {
        Ok(_) => 0,
        Err(LogError::Corrupt { segment, .. }) => 1 + usize::from(*segment % 4),
        Err(LogError::Unformatted) => 5,
        Err(LogError::VersionUnsupported(_)) => 6,
        Err(_) => 7,
    }
}

fn open_anything(input: &[u8], edges: &mut dyn FnMut(usize)) {
    let mut medium = Budget {
        inner: decode_image(input),
        reads: 0,
    };
    let strict = replay(&mut medium, false);
    edges(error_edge(&strict));
    if let Ok(first) = &strict {
        edges(32 + first.len().min(15));
        medium.reads = 0;
        assert_eq!(replay(&mut medium, false).as_ref(), Ok(first));
        return;
    }
    medium.reads = 0;
    let salvaged = replay(&mut medium, true);
    edges(8 + error_edge(&salvaged));
    if let Ok(kept) = salvaged {
        edges(48 + kept.len().min(15));
        medium.reads = 0;
        assert_eq!(replay(&mut medium, false), Ok(kept));
        // What was damaged and then salvaged says so on every later open.
        if matches!(strict, Err(LogError::Corrupt { .. })) {
            medium.reads = 0;
            let (_, recovery) = Log::open(&mut medium, LIMITS, &mut |_, _| {}).unwrap();
            assert!(recovery.salvaged, "salvaged log reads as clean");
        }
    }
}

/// Byte-decoded appends under one crash; recovery must succeed and give back
/// everything acknowledged, plus at most the record in flight.
fn crash_sequence(mut input: &[u8], edges: &mut dyn FnMut(usize)) {
    let mode = byte(&mut input);
    let geometry = Geometry {
        erased: if mode & 1 == 0 { 0xFF } else { 0x00 },
        write_unit: if mode & 2 == 0 { 1 } else { 8 },
        segment_bytes: 128,
        ..SHAPE
    };
    let mut faults = FaultPlan::new();
    let op = [MediumOp::Append, MediumOp::Sync, MediumOp::Read][usize::from(byte(&mut input) % 3)];
    let effect = match byte(&mut input) % 5 {
        0 => MediumEffect::CrashBefore,
        1 => MediumEffect::CrashAfter,
        2 => MediumEffect::LoseUnsynced,
        3 => MediumEffect::TornAppend {
            keep: u32::from(byte(&mut input)),
        },
        _ => MediumEffect::SyncError,
    };
    faults.queue_after(op, u32::from(byte(&mut input) % 16), effect);
    let pattern = byte(&mut input);

    let mut medium = FaultyMedium::new(MemoryMedium::new(geometry), faults);
    let mut acked: Vec<Vec<u8>> = Vec::new();
    let mut in_flight = None;
    if let Ok((mut log, _)) = Log::open(&mut medium, LIMITS, &mut |_, _| {}) {
        for _ in 0..8 {
            if input.is_empty() {
                break;
            }
            let what = byte(&mut input);
            let record = vec![what; usize::from(what % 41)];
            match log.append(&record) {
                Ok(_) => acked.push(record),
                Err(LogError::Full) => edges(1),
                Err(_) => {
                    in_flight = Some(record);
                    break;
                }
            }
        }
    }
    let mut medium = medium.reboot_keeping(&mut |unit| pattern >> (unit % 8) & 1 == 1);
    let replayed = replay(&mut medium, false).expect("a crash is never corruption");
    edges(16 + replayed.len());
    assert!(replayed.starts_with(&acked), "acknowledged record lost");
    let extra = replayed.len() - acked.len();
    assert!(extra == 0 || (extra == 1 && replayed.last() == in_flight.as_ref()));
}

fn campaign(
    name: &str,
    cases: usize,
    seed: u64,
    max_input_len: usize,
    seeds: &[Vec<u8>],
    target: fn(&[u8], &mut dyn FnMut(usize)),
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
fn open_never_panics_on_arbitrary_images() {
    // Structured images and one raw, healthy log.
    let seeds = [
        vec![1, 1, 2, 0x40, 0x31, 0x09, 1, 0x20, 0, 0, 0],
        vec![1, 25, 3, 0x35, 0x06, 0x21, 1, 1, 0x40, 0, 0, 1, 1, 40, 3],
        [vec![0], header(0, 1, 0, 0), record(1, DATA, 1, b"seed")].concat(),
    ];
    campaign(
        "open",
        1_000_000 / SCALE,
        0x0D00_00E1,
        160,
        &seeds,
        open_anything,
    );
}

#[test]
fn crashes_during_appends_are_always_recovered() {
    let seeds = [
        vec![0, 0, 1, 2, 0xFF, 40, 40, 40, 1, 2, 3],
        vec![3, 1, 2, 3, 0x0F, 9, 39, 0, 17],
    ];
    campaign(
        "crash",
        200_000 / SCALE,
        0x0D00_00E2,
        32,
        &seeds,
        crash_sequence,
    );
}
