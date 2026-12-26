//! IDM00 ID-P8: damage to the last record never costs an acknowledged key
//! its entry.
//!
//! `record-log` cannot tell rot in its very last record from a torn write, and
//! discards it. So whatever the store has told a caller must not rest on the
//! last record alone. Every used byte of the medium is flipped in turn; each
//! reopen must refuse the log or still know the acknowledged key.

use fault_plan::FaultPlan;
use idempotency_store::{Begin, Fingerprint, Key, Note, Outcome, Retention, Store, StoreError};
use record_log::{
    FaultyMedium, Geometry, LogError, LogLimits, MediumEffect, MediumError, MediumOp, MemoryMedium,
};

const GEOMETRY: Geometry = Geometry {
    segments: 5,
    segment_bytes: 1024,
    erased: 0xFF,
    write_unit: 1,
};
const LIMITS: LogLimits = LogLimits {
    max_record: 400,
    reserve_segments: 2,
};
const RETENTION: Retention = Retention {
    max_entries: 4,
    max_completed: 4,
    max_age: None,
    min_age: None,
};
const FP: Fingerprint = Fingerprint([1; 32]);

fn key(n: u8) -> Key {
    Key::new(&[b'k', n]).unwrap()
}

/// Flips every used byte; every reopen that succeeds still has `acknowledged`.
fn never_fresh_under_rot(image: &MemoryMedium, acknowledged: &Key) {
    for segment in 0..GEOMETRY.segments {
        let used = image.segment(segment).iter().rposition(|&b| b != 0xFF);
        for offset in 0..used.map_or(0, |u| u as u32 + 1) {
            let mut damaged = image.clone();
            damaged.flip_bit(segment, offset, (offset % 8) as u8);
            match Store::open(&mut damaged, LIMITS, RETENTION) {
                // The entry itself, not only a hold: a hold would hide a
                // missing commit record.
                Ok(store) => {
                    let answer = store.table().unwrap().decide(acknowledged, &FP);
                    assert!(
                        matches!(answer, Begin::InProgress(_) | Begin::Replay(_)),
                        "{segment}:{offset}: {answer:?}"
                    );
                }
                Err(StoreError::Log(
                    LogError::Corrupt { .. }
                    | LogError::Unformatted
                    | LogError::VersionUnsupported(_),
                )) => {}
                Err(e) => panic!("{segment}:{offset}: {e:?}"),
            }
        }
    }
}

#[test]
fn an_acknowledged_begin_survives_rot_of_the_last_record() {
    let mut medium = MemoryMedium::new(GEOMETRY);
    let mut store = Store::open(&mut medium, LIMITS, RETENTION).unwrap();
    assert_eq!(store.begin(&key(0), &FP, Note::empty()), Ok(Begin::Fresh));
    drop(store);
    never_fresh_under_rot(&medium, &key(0));
}

#[test]
fn an_acknowledged_first_completion_survives_rot_of_the_last_record() {
    let mut medium = MemoryMedium::new(GEOMETRY);
    let mut store = Store::open(&mut medium, LIMITS, RETENTION).unwrap();
    store
        .complete(&key(0), &FP, Outcome::empty(), None)
        .unwrap();
    drop(store);
    never_fresh_under_rot(&medium, &key(0));
}

/// The process dies before the commit record: nothing was acknowledged. The
/// next process answers from the entry (`InProgress`, or `Ok` to a repeated
/// completion), so from then on the entry must not rest on one record either.
#[test]
fn an_entry_found_uncommitted_is_committed_at_open() {
    for completed in [false, true] {
        let mut faults = FaultPlan::new();
        // Appends: segment header, the entry, then its commit record.
        faults.queue_after(MediumOp::Append, 2, MediumEffect::CrashBefore);
        let mut medium = FaultyMedium::new(MemoryMedium::new(GEOMETRY), faults);
        let mut store = Store::open(&mut medium, LIMITS, RETENTION).unwrap();
        let result = if completed {
            store.complete(&key(0), &FP, Outcome::empty(), None)
        } else {
            store.begin(&key(0), &FP, Note::empty()).map(|_| ())
        };
        assert_eq!(
            result,
            Err(StoreError::Log(LogError::Medium(MediumError::Crashed)))
        );
        drop(store);
        let mut medium = medium.reboot();
        let mut store = Store::open(&mut medium, LIMITS, RETENTION).unwrap();
        if completed {
            store
                .complete(&key(0), &FP, Outcome::empty(), None)
                .unwrap();
        } else {
            let answer = store.begin(&key(0), &FP, Note::empty());
            assert_eq!(answer, Ok(Begin::InProgress(Note::empty())));
        }
        drop(store);
        never_fresh_under_rot(&medium, &key(0));
    }
}
