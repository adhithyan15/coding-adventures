//! Rot after a salvage, and sequence numbers that never go back.
//!
//! The salvage mark is a flagged segment header *and* a mark record after it.
//! With only a header, one flipped bit made it look like the remnant of an
//! interrupted segment creation, which `open` erases: the mark vanished and the
//! log read as clean. These tests damage every byte of a salvaged medium and of
//! a guarded one, and require each `open` to refuse or to keep saying so.

mod common;

use common::{header, image, record, DATA, END, FIRST, LIMITS, PART, SNAPSHOT};
use fault_plan::FaultPlan;
use record_log::{
    FaultyMedium, Geometry, Log, LogError, MediumEffect, MediumError, MediumOp, MemoryMedium,
    Position, RecordReader, SnapshotSource, Tail,
};

type Error = LogError<MediumError>;

const GEOMETRY: Geometry = Geometry {
    segments: 6,
    ..common::GEOMETRY
};

struct Keep(Vec<Vec<u8>>, Vec<Position>);

impl SnapshotSource<MediumError> for Keep {
    fn next(
        &mut self,
        _old: &mut dyn RecordReader<MediumError>,
        out: &mut Vec<u8>,
    ) -> Result<bool, Error> {
        if self.0.is_empty() {
            return Ok(false);
        }
        out.extend_from_slice(&self.0.remove(0));
        Ok(true)
    }

    fn placed(&mut self, at: Position) {
        self.1.push(at);
    }
}

/// Media that only `open_salvage` can open: with and without a valid prefix,
/// and a snapshot that has to be closed.
fn damaged_images(erased: u8) -> Vec<(&'static str, MemoryMedium)> {
    let geometry = Geometry { erased, ..GEOMETRY };
    let build = |segments: &[Vec<u8>]| {
        let mut medium = MemoryMedium::new(geometry);
        for (i, bytes) in segments.iter().enumerate() {
            medium.overwrite(i as u16, 0, bytes);
        }
        medium
    };
    let first = [header(0, 1, 0, 0), record(1, DATA, 1, b"keep")].concat();
    let mut spoiled = record(5, PART, 2, b"q");
    *spoiled.last_mut().unwrap() ^= 1;
    vec![
        (
            "no valid prefix",
            build(&[[header(0, 5, 4, 0), record(5, DATA, 9, b"x")].concat()]),
        ),
        (
            "a later segment is dropped",
            build(&[
                first,
                [header(0, 3, 2, 0), record(3, DATA, 3, b"lost")].concat(),
            ]),
        ),
        (
            "a damaged snapshot",
            build(&[[
                header(SNAPSHOT | FIRST, 5, 4, 0),
                record(5, PART, 1, b"p"),
                spoiled,
                record(5, END, 3, b""),
            ]
            .concat()]),
        ),
    ]
}

/// Every byte, damaged three ways.
fn every_rot(healthy: &MemoryMedium, check: &mut dyn FnMut(MemoryMedium, &str)) {
    for seg in 0..GEOMETRY.segments {
        for offset in 0..GEOMETRY.segment_bytes {
            for mask in [0x01u8, 0x80, 0xFF] {
                let mut medium = healthy.clone();
                let byte = medium.segment(seg)[offset as usize];
                medium.overwrite(seg, offset, &[byte ^ mask]);
                check(medium, &format!("{seg}:{offset} ^{mask:#x}"));
            }
        }
    }
}

#[test]
fn a_rotted_byte_never_unmarks_a_salvaged_log() {
    for erased in [0xFF, 0x00] {
        for (name, mut medium) in damaged_images(erased) {
            let (_, recovery) =
                Log::open_salvage(&mut medium, LIMITS, &mut |_, _| {}).expect("salvage");
            assert!(recovery.salvaged, "{name}");
            every_rot(&medium, &mut |mut rotted, at| {
                // Twice: the first open must not erase the evidence.
                for _ in 0..2 {
                    match Log::open(&mut rotted, LIMITS, &mut |_, _| {}) {
                        Ok((_, r)) => assert!(r.salvaged, "{name} {erased:#x} {at}"),
                        Err(Error::Corrupt { .. } | Error::Unformatted) => {}
                        Err(other) => panic!("{name} {at}: {other:?}"),
                    }
                }
            });
        }
    }
}

/// The process dies after the flagged header is synced and before the mark
/// record is: the next `open` writes the record before it erases anything.
#[test]
fn a_header_only_mark_is_sealed_by_the_next_open() {
    for (name, damaged) in damaged_images(0xFF) {
        for op in [MediumOp::Append, MediumOp::Sync, MediumOp::Erase] {
            for skip in 0.. {
                let mut faults = FaultPlan::new();
                faults.queue_after(op, skip, MediumEffect::CrashAfter);
                let mut faulty = FaultyMedium::new(damaged.clone(), faults);
                let _ = Log::open_salvage(&mut faulty, LIMITS, &mut |_, _| {});
                if faulty.faults().pending() > 0 {
                    break;
                }
                let mut left = faulty.reboot();
                if Log::open(&mut left, LIMITS, &mut |_, _| {}).is_err() {
                    continue;
                }
                every_rot(&left, &mut |mut rotted, at| {
                    if let Ok((_, r)) = Log::open(&mut rotted, LIMITS, &mut |_, _| {}) {
                        assert!(r.salvaged, "{name} {op:?} {skip} {at}");
                    }
                });
            }
        }
    }
}

/// The same for the tail a guarding user relies on: after a torn write and a
/// durable hold, rot can lose the hold only by saying `Torn` or refusing.
#[test]
fn a_rotted_byte_never_hides_a_lost_hold() {
    let mut medium = MemoryMedium::new(GEOMETRY);
    let (mut log, _) = Log::open(&mut medium, LIMITS, &mut |_, _| {}).unwrap();
    log.append(b"first").unwrap();
    drop(log);
    medium.overwrite(0, 69, &[0; 3]);
    let (mut log, r) = Log::open(&mut medium, LIMITS, &mut |_, _| {}).unwrap();
    assert_eq!(r.tail, Tail::Torn);
    log.append(b"hold").unwrap();
    drop(log);
    every_rot(&medium, &mut |mut rotted, at| {
        let mut entries = 0;
        for _ in 0..2 {
            entries = 0;
            match Log::open(&mut rotted, LIMITS, &mut |_, _| entries += 1) {
                Ok((_, r)) => assert!(entries == 2 || r.tail == Tail::Torn, "{at}"),
                Err(Error::Corrupt { .. }) => {}
                Err(other) => panic!("{at}: {other:?}"),
            }
        }
        assert!(entries <= 2);
    });
}

// ── Sequence numbers ────────────────────────────────────────────────────────

#[test]
fn salvage_never_reuses_a_dropped_number() {
    let mut medium = image(
        GEOMETRY,
        &[
            [header(0, 1, 0, 0), record(1, DATA, 1, b"keep")].concat(),
            [header(0, 3, 2, 0), record(3, DATA, 70, b"lost")].concat(),
        ],
    );
    let (mut log, _) = Log::open_salvage(&mut medium, LIMITS, &mut |_, _| {}).unwrap();
    drop(log);
    // Also after the dropped segments are long gone.
    (log, _) = Log::open(&mut medium, LIMITS, &mut |_, _| {}).unwrap();
    let at = log.append(b"next").unwrap();
    assert!(at.lsn.0 > 70, "{at:?}");
}

/// A compaction handed out positions and then died (DQ00 rule 4). The next
/// process does not issue them again, and once anything has been written the
/// numbers are on the medium for good. (If that process dies first, they may
/// recur: those positions never became valid.)
#[test]
fn an_abandoned_compactions_numbers_are_kept_once_anything_is_written() {
    for (op, skip) in [
        (MediumOp::Append, 1),
        (MediumOp::Append, 2),
        (MediumOp::Append, 3),
        (MediumOp::Sync, 2),
    ] {
        let mut start = MemoryMedium::new(GEOMETRY);
        let (mut log, _) = Log::open(&mut start, LIMITS, &mut |_, _| {}).unwrap();
        log.append(b"committed").unwrap();
        drop(log);
        let mut faults = FaultPlan::new();
        faults.queue_after(op, skip, MediumEffect::CrashAfter);
        let mut faulty = FaultyMedium::new(start, faults);
        let mut source = Keep(vec![vec![b'a'; 40], vec![b'b'; 40]], Vec::new());
        let (mut log, _) = Log::open(&mut faulty, LIMITS, &mut |_, _| {}).unwrap();
        assert!(log.compact(&mut source).is_err());
        drop(log);
        let spent = source.1.iter().map(|p| p.lsn.0).max().unwrap_or(1);
        let mut medium = faulty.reboot();
        let (mut log, _) = Log::open(&mut medium, LIMITS, &mut |_, _| {}).unwrap();
        let at = log.append(b"next").unwrap();
        assert!(at.lsn.0 > spent, "{op:?} {skip}: {at:?} after {spent}");
        drop(log);
        let (mut log, _) = Log::open(&mut medium, LIMITS, &mut |_, _| {}).unwrap();
        assert!(log.append(b"later").unwrap().lsn.0 > at.lsn.0);
    }
}

/// Numbers of records a completed compaction dropped are remembered by the
/// segment headers alone.
#[test]
fn a_header_remembers_numbers_whose_records_are_gone() {
    let mut medium = MemoryMedium::new(GEOMETRY);
    let (mut log, _) = Log::open(&mut medium, LIMITS, &mut |_, _| {}).unwrap();
    let last = (0..3)
        .map(|_| log.append(b"x").unwrap().lsn.0)
        .max()
        .unwrap();
    log.compact(&mut Keep(vec![], Vec::new())).unwrap();
    drop(log);
    let (mut log, _) = Log::open(&mut medium, LIMITS, &mut |_, _| {}).unwrap();
    assert!(log.append(b"next").unwrap().lsn.0 > last + 1);
}
