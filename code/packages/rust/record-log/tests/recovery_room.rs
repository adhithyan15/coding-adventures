//! Crashes cost nothing, and salvage costs little (DQ00 rules 1, 2 and 8).
//!
//! Recovery must not eat the room compaction needs. These tests fill a log,
//! then crash, tear and rot it, and check after every step that it can still be
//! compacted and that no more segments are in use than before.

mod common;

use std::collections::HashSet;

use common::{header, image, record, DATA, MARK, SALVAGED};
use fault_plan::FaultPlan;
use record_log::{
    FaultyMedium, Geometry, Log, LogError, LogLimits, MediumEffect, MediumError, MediumOp,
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

/// One snapshot record.
struct One(bool);

impl SnapshotSource<MediumError> for One {
    fn next(
        &mut self,
        _old: &mut dyn RecordReader<MediumError>,
        out: &mut Vec<u8>,
    ) -> Result<bool, Error> {
        out.push(1);
        Ok(std::mem::take(&mut self.0))
    }

    fn placed(&mut self, _at: Position) {}
}

/// Appends until the log says `Full`.
fn full(geometry: Geometry, limits: LogLimits) -> MemoryMedium {
    let mut medium = MemoryMedium::new(geometry);
    let (mut log, _) = Log::open(&mut medium, limits, &mut |_, _| {}).unwrap();
    while log.append(&[7; 24]).is_ok() {}
    drop(log);
    medium
}

fn used(medium: &MemoryMedium, geometry: Geometry) -> usize {
    (0..geometry.segments)
        .filter(|&s| medium.segment(s).iter().any(|&b| b != geometry.erased))
        .count()
}

fn image_of(medium: &MemoryMedium) -> Vec<u8> {
    (0..GEOMETRY.segments)
        .flat_map(|s| medium.segment(s).to_vec())
        .collect()
}

fn compacts(medium: &MemoryMedium, limits: LogLimits) -> Result<(), Error> {
    let mut copy = medium.clone();
    let (mut log, _) = Log::open(&mut copy, limits, &mut |_, _| {})?;
    log.compact(&mut One(true))
}

const EFFECTS: [(MediumOp, MediumEffect); 9] = [
    (MediumOp::Append, MediumEffect::CrashBefore),
    (MediumOp::Append, MediumEffect::CrashAfter),
    (MediumOp::Append, MediumEffect::TornAppend { keep: 5 }),
    (MediumOp::Append, MediumEffect::TornAppend { keep: 41 }),
    (MediumOp::Append, MediumEffect::LoseUnsynced),
    (MediumOp::Sync, MediumEffect::CrashBefore),
    (MediumOp::Sync, MediumEffect::LoseUnsynced),
    (MediumOp::Erase, MediumEffect::CrashBefore),
    (MediumOp::Erase, MediumEffect::CrashAfter),
];

/// Three crashes deep, at every call of open-then-compact: every state reached
/// can still be compacted, and opening it never leaves more segments in use
/// than the crashed process started with.
#[test]
fn no_sequence_of_crashes_uses_up_a_full_log() {
    let start = full(GEOMETRY, LIMITS);
    let mut seen = HashSet::new();
    let mut frontier = vec![start];
    let mut states = 0;
    for depth in 0..3 {
        let mut next = Vec::new();
        for medium in &frontier {
            let mut opened = medium.clone();
            Log::open(&mut opened, LIMITS, &mut |_, _| {}).unwrap();
            let before = used(&opened, GEOMETRY);
            for (op, effect) in EFFECTS {
                for skip in 0.. {
                    let mut faults = FaultPlan::new();
                    faults.queue_after(op, skip, effect);
                    let mut faulty = FaultyMedium::new(medium.clone(), faults);
                    if let Ok((mut log, _)) = Log::open(&mut faulty, LIMITS, &mut |_, _| {}) {
                        let _ = log.compact(&mut One(true));
                    }
                    if faulty.faults().pending() > 0 {
                        break;
                    }
                    let after = faulty.reboot();
                    if !seen.insert(image_of(&after)) {
                        continue;
                    }
                    states += 1;
                    let context = format!("depth {depth} {op:?} {skip} {effect:?}");
                    assert_eq!(compacts(&after, LIMITS), Ok(()), "{context}");
                    let mut reopened = after.clone();
                    Log::open(&mut reopened, LIMITS, &mut |_, _| {}).unwrap();
                    assert!(used(&reopened, GEOMETRY) <= before, "{context}");
                    next.push(after);
                }
            }
        }
        frontier = next;
    }
    assert!(states > 20, "{states}");
}

/// The highest generation's segment.
fn newest(medium: &MemoryMedium, geometry: Geometry) -> u16 {
    (0..geometry.segments)
        .filter(|&s| medium.segment(s).starts_with(b"RLG1"))
        .max_by_key(|&s| u64::from_le_bytes(medium.segment(s)[8..16].try_into().unwrap()))
        .unwrap()
}

fn salvage_then_compact(
    medium: &mut MemoryMedium,
    geometry: Geometry,
    limits: LogLimits,
) -> (usize, usize) {
    let before = used(medium, geometry);
    for _ in 0..3 {
        let (mut log, _) = Log::open_salvage(&mut *medium, limits, &mut |_, _| {}).unwrap();
        log.compact(&mut One(true)).expect("room to compact");
        drop(log);
    }
    (before, used(medium, geometry))
}

/// Damage in the first record of the active segment, with a good record after
/// it: nothing of the segment is kept, so the mark takes its place and salvage
/// costs no segment. Compaction still works at a reserve of one.
#[test]
fn salvage_of_a_husk_costs_nothing() {
    let geometry = Geometry {
        segment_bytes: 192,
        ..GEOMETRY
    };
    let mut medium = full(geometry, LIMITS);
    let active = newest(&medium, geometry);
    medium.flip_bit(active, 40 + 22, 0);
    assert!(matches!(
        Log::open(&mut medium.clone(), LIMITS, &mut |_, _| {}),
        Err(Error::Corrupt { .. })
    ));
    let (before, after) = salvage_then_compact(&mut medium, geometry, LIMITS);
    assert!(after <= before, "{before} {after}");
}

/// With a good record kept before the damage, salvage costs one segment, so
/// compaction needs a reserve of at least two.
#[test]
fn salvage_with_a_kept_prefix_is_compactable_at_reserve_two() {
    let geometry = Geometry {
        segments: 4,
        segment_bytes: 192,
        ..GEOMETRY
    };
    let limits = LogLimits {
        reserve_segments: 2,
        ..LIMITS
    };
    let mut medium = full(geometry, limits);
    let active = newest(&medium, geometry);
    // The second of three records.
    medium.flip_bit(active, 40 + 48 + 22, 0);
    assert!(matches!(
        Log::open(&mut medium.clone(), limits, &mut |_, _| {}),
        Err(Error::Corrupt { .. })
    ));
    let (before, after) = salvage_then_compact(&mut medium, geometry, limits);
    assert!(after <= before, "{before} {after}");
}

/// A torn mark record is retried as often as it takes without taking another
/// segment: any byte after the flagged header seals it.
#[test]
fn a_torn_seal_is_not_paid_for_twice() {
    let geometry = Geometry {
        segments: 6,
        segment_bytes: 192,
        ..GEOMETRY
    };
    let mut medium = MemoryMedium::new(geometry);
    let (mut log, _) = Log::open(&mut medium, LIMITS, &mut |_, _| {}).unwrap();
    for _ in 0..5 {
        log.append(&[7; 24]).unwrap();
    }
    drop(log);
    medium.flip_bit(0, 40 + 22, 0);
    let mut after_first = None;
    for _ in 0..6 {
        let mut faults = FaultPlan::new();
        // The second append of salvage is the mark record.
        faults.queue_after(MediumOp::Append, 1, MediumEffect::TornAppend { keep: 5 });
        let mut faulty = FaultyMedium::new(medium, faults);
        let _ = Log::open_salvage(&mut faulty, LIMITS, &mut |_, _| {});
        medium = faulty.reboot();
        let now = used(&medium, geometry);
        assert!(now <= *after_first.get_or_insert(now), "{now}");
    }
    let (_, r) = Log::open_salvage(&mut medium, LIMITS, &mut |_, _| {}).unwrap();
    assert!(r.salvaged);
}

/// A reused mark that remembers less than a segment about to be dropped gets a
/// new mark record, and no dropped number comes back.
#[test]
fn a_reused_mark_learns_the_dropped_numbers() {
    let geometry = Geometry {
        segments: 6,
        ..GEOMETRY
    };
    for torn in [false, true] {
        let mut marker = [header(SALVAGED, 2, 0, 0), record(2, MARK, 2, b"")].concat();
        if torn {
            marker.extend_from_slice(&[0, 0]);
        }
        let later = [header(SALVAGED, 4, 3, 0), record(4, DATA, 70, b"x")].concat();
        let mut medium = image(geometry, &[marker, later]);
        let (mut log, r) = Log::open_salvage(&mut medium, LIMITS, &mut |_, _| {}).unwrap();
        assert!(r.salvaged);
        assert!(log.append(b"n").unwrap().lsn.0 > 70, "{torn}");
    }
}

/// Every call of salvage crashed: what opens afterwards says salvaged and
/// numbers its next record above everything that was ever there.
#[test]
fn no_crash_during_salvage_lets_a_number_back() {
    let geometry = Geometry {
        segments: 6,
        ..GEOMETRY
    };
    let damaged = image(
        geometry,
        &[
            [header(0, 1, 0, 0), record(1, DATA, 1, b"keep")].concat(),
            [header(0, 3, 2, 0), record(3, DATA, 70, b"lost")].concat(),
        ],
    );
    for (op, effect) in EFFECTS {
        for skip in 0.. {
            let mut faults = FaultPlan::new();
            faults.queue_after(op, skip, effect);
            let mut faulty = FaultyMedium::new(damaged.clone(), faults);
            let _ = Log::open_salvage(&mut faulty, LIMITS, &mut |_, _| {});
            if faulty.faults().pending() > 0 {
                break;
            }
            let mut medium = faulty.reboot();
            if let Ok((_, r)) = Log::open(&mut medium.clone(), LIMITS, &mut |_, _| {}) {
                assert!(r.salvaged, "{op:?} {skip} {effect:?}");
            }
            let (mut log, _) = Log::open_salvage(&mut medium, LIMITS, &mut |_, _| {}).unwrap();
            let at = log.append(b"next").unwrap();
            assert!(at.lsn.0 > 70, "{op:?} {skip} {effect:?}: {at:?}");
        }
    }
}
