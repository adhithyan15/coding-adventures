//! Salvage on a full medium, numbers after an unfinished compaction, and the
//! previous format version (DQ00).

mod common;

use common::{header, image, record, DATA, FIRST, MARK, PART, SALVAGED, SNAPSHOT};
use fault_plan::FaultPlan;
use record_log::{
    crc32, FaultyMedium, Geometry, Log, LogError, LogLimits, MediumEffect, MediumError, MediumOp,
    MemoryMedium, Position, RecordReader, SnapshotSource,
};

type Error = LogError<MediumError>;

const GEOMETRY: Geometry = Geometry {
    segments: 3,
    segment_bytes: 128,
    erased: 0xFF,
    write_unit: 1,
};

const LIMITS: LogLimits = LogLimits {
    max_record: 40,
    reserve_segments: 1,
};

/// One snapshot record; remembers the numbers it was told.
struct One(bool, Vec<u64>);

impl SnapshotSource<MediumError> for One {
    fn next(
        &mut self,
        _old: &mut dyn RecordReader<MediumError>,
        out: &mut Vec<u8>,
    ) -> Result<bool, Error> {
        out.push(1);
        Ok(std::mem::take(&mut self.0))
    }

    fn placed(&mut self, at: Position) {
        self.1.push(at.lsn.0);
    }
}

fn open(medium: &mut MemoryMedium) -> Result<Log<&mut MemoryMedium>, Error> {
    Log::open(medium, LIMITS, &mut |_, _| {}).map(|(log, _)| log)
}

/// A full log whose compaction died right after starting its segment, with the
/// highest acknowledged number.
fn full_and_compacting(geometry: Geometry) -> (MemoryMedium, u64) {
    let mut medium = MemoryMedium::new(geometry);
    let mut log = open(&mut medium).unwrap();
    let mut last = 0;
    while let Ok(at) = log.append(&[7; 24]) {
        last = at.lsn.0;
    }
    drop(log);
    let mut faults = FaultPlan::new();
    faults.queue_after(MediumOp::Append, 1, MediumEffect::CrashBefore);
    let mut faulty = FaultyMedium::new(medium, faults);
    let (mut log, _) = Log::open(&mut faulty, LIMITS, &mut |_, _| {}).unwrap();
    assert!(log.compact(&mut One(true, Vec::new())).is_err());
    drop(log);
    (faulty.reboot(), last)
}

fn bytes(medium: &MemoryMedium, geometry: Geometry) -> Vec<u8> {
    (0..geometry.segments)
        .flat_map(|s| medium.segment(s).to_vec())
        .collect()
}

/// Rot in an older segment: the only room is the unfinished snapshot, which
/// salvage drops anyway. Crashed at every call, it never leaves a log that
/// opens unmarked, nor lets a number come back.
#[test]
fn salvage_reuses_an_unfinished_snapshot_for_its_mark() {
    for (geometry, rotten) in [
        // Nothing of the segment survives.
        (GEOMETRY, 0),
        // A record follows the damaged one.
        (
            Geometry {
                segment_bytes: 192,
                ..GEOMETRY
            },
            1,
        ),
    ] {
        let (mut damaged, last) = full_and_compacting(geometry);
        damaged.flip_bit(rotten, 40 + 22, 0);
        assert!(matches!(
            open(&mut damaged.clone()),
            Err(Error::Corrupt { .. })
        ));
        for op in [MediumOp::Append, MediumOp::Sync, MediumOp::Erase] {
            for effect in [
                MediumEffect::CrashBefore,
                MediumEffect::CrashAfter,
                MediumEffect::TornAppend { keep: 5 },
                MediumEffect::LoseUnsynced,
            ] {
                for skip in 0.. {
                    let mut faults = FaultPlan::new();
                    faults.queue_after(op, skip, effect);
                    let mut faulty = FaultyMedium::new(damaged.clone(), faults);
                    let _ = Log::open_salvage(&mut faulty, LIMITS, &mut |_, _| {});
                    let done = faulty.faults().pending() > 0;
                    let mut medium = faulty.reboot();
                    let context = format!("{rotten} {op:?} {skip} {effect:?}");
                    if let Ok((_, r)) = Log::open(&mut medium.clone(), LIMITS, &mut |_, _| {}) {
                        assert!(r.salvaged, "{context}");
                    }
                    let (mut log, r) =
                        Log::open_salvage(&mut medium, LIMITS, &mut |_, _| {}).expect(&context);
                    assert!(r.salvaged, "{context}");
                    // The log was full; it may still be, but it compacts.
                    if log.append(b"next") == Err(Error::Full) {
                        log.compact(&mut One(true, Vec::new())).expect(&context);
                    }
                    let at = log.append(b"after").expect(&context);
                    assert!(at.lsn.0 > last, "{context}");
                    if done {
                        break;
                    }
                }
            }
        }
    }
}

/// Damage that only the unfinished snapshot's header proves (the last record
/// before it) cannot give up that segment: `Full`, nothing changed.
#[test]
fn salvage_keeps_the_header_that_proves_the_damage() {
    let (mut medium, _) = full_and_compacting(GEOMETRY);
    medium.flip_bit(1, 40 + 22, 0);
    let before = bytes(&medium, GEOMETRY);
    let got = Log::open_salvage(&mut medium, LIMITS, &mut |_, _| {}).map(|_| ());
    assert_eq!(got, Err(Error::Full));
    assert_eq!(bytes(&medium, GEOMETRY), before);
}

/// DQ00 "Numbers": positions of a compaction that did not complete may be
/// issued again once the log is opened again with nothing written in between.
#[test]
fn an_unwritten_reopen_forgets_the_numbers_of_an_unfinished_compaction() {
    let mut medium = MemoryMedium::new(GEOMETRY);
    let mut log = open(&mut medium).unwrap();
    assert_eq!(log.append(b"committed").unwrap().lsn.0, 1);
    drop(log);
    let mut faults = FaultPlan::new();
    faults.queue_after(MediumOp::Append, 1, MediumEffect::CrashAfter);
    let mut faulty = FaultyMedium::new(medium, faults);
    let mut source = One(true, Vec::new());
    let (mut log, _) = Log::open(&mut faulty, LIMITS, &mut |_, _| {}).unwrap();
    assert!(log.compact(&mut source).is_err());
    drop(log);
    let mut medium = faulty.reboot();
    drop(open(&mut medium).unwrap());
    let mut log = open(&mut medium).unwrap();
    assert_eq!(log.append(b"next").unwrap().lsn.0, 2);
}

/// A snapshot with no older state, whose marked segment has room for one empty
/// record but salvage needs two: `Full` before either is written.
#[test]
fn a_mark_and_a_snapshot_end_are_checked_for_room_together() {
    let marked = [
        header(SNAPSHOT | SALVAGED, 3, 2, 64),
        record(3, MARK, 2, b""),
        record(3, MARK, 3, b""),
    ]
    .concat();
    assert_eq!(marked.len(), 88);
    let mut medium = image(
        GEOMETRY,
        &[
            [header(SNAPSHOT | FIRST, 2, 1, 0), record(2, PART, 1, b"")].concat(),
            marked,
            [header(0, 9, 8, 0), record(9, DATA, 50, b"x")].concat(),
        ],
    );
    let before = bytes(&medium, GEOMETRY);
    let got = Log::open_salvage(&mut medium, LIMITS, &mut |_, _| {}).map(|_| ());
    assert_eq!(got, Err(Error::Full));
    assert_eq!(bytes(&medium, GEOMETRY), before);
}

/// A version 1 medium is named, not called foreign, and left alone.
#[test]
fn a_version_one_medium_is_reported_and_left_alone() {
    let mut old = b"RLG1".to_vec();
    old.extend_from_slice(&1u16.to_le_bytes());
    old.extend_from_slice(&0u16.to_le_bytes());
    old.extend_from_slice(&1u64.to_le_bytes());
    old.extend_from_slice(&[0; 12]);
    old.extend_from_slice(&crc32(&old).to_le_bytes());
    old.extend_from_slice(&record(1, DATA, 1, b"old"));
    let mut medium = image(GEOMETRY, &[old]);
    let before = bytes(&medium, GEOMETRY);
    assert_eq!(
        open(&mut medium).map(|_| ()),
        Err(Error::VersionUnsupported(1))
    );
    let got = Log::open_salvage(&mut medium, LIMITS, &mut |_, _| {}).map(|_| ());
    assert_eq!(got, Err(Error::VersionUnsupported(1)));
    assert_eq!(bytes(&medium, GEOMETRY), before);
}

/// Which unfinished snapshots may be given up for the mark: only ones holding
/// snapshot parts and at most a torn last write.
#[test]
fn only_a_snapshot_of_parts_is_given_up_for_the_mark() {
    let part = |lsn| record(3, PART, lsn, b"s");
    let mut torn = part(5);
    torn.truncate(9);
    let mut bad = part(5);
    *bad.last_mut().unwrap() ^= 1;
    for (name, tail, reused) in [
        ("parts", [part(4), part(5)].concat(), true),
        ("a torn last part", [part(4), torn].concat(), true),
        ("a data record", record(3, DATA, 4, b"d"), false),
        ("damage before a good part", [bad, part(6)].concat(), false),
    ] {
        // The first record of segment 0 is damaged and another follows it.
        let mut rotten = record(1, DATA, 1, b"a");
        rotten[20] ^= 1;
        let mut medium = image(
            GEOMETRY,
            &[
                [header(0, 1, 0, 0), rotten, record(1, DATA, 2, b"b")].concat(),
                [header(0, 2, 1, 90), record(2, DATA, 3, b"c")].concat(),
                [header(SNAPSHOT | FIRST, 3, 2, 65), tail].concat(),
            ],
        );
        let before = bytes(&medium, GEOMETRY);
        let got = Log::open_salvage(&mut medium, LIMITS, &mut |_, _| {}).map(|x| x.1.salvaged);
        if reused {
            assert_eq!(got, Ok(true), "{name}");
        } else {
            assert_eq!(got, Err(Error::Full), "{name}");
            assert_eq!(bytes(&medium, GEOMETRY), before, "{name}");
        }
    }
}

/// Only an intact version 1 header is called version 1.
#[test]
fn a_damaged_old_header_is_not_named_version_one() {
    let mut old = b"RLG1".to_vec();
    old.extend_from_slice(&1u16.to_le_bytes());
    old.resize(48, 0);
    let mut medium = image(GEOMETRY, &[old]);
    assert_eq!(open(&mut medium).map(|_| ()), Err(Error::Unformatted));
}
