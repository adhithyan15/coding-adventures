//! IDM00: after records may have been lost, no absent key is `Fresh` until a
//! person says so.
//!
//! Two things lose records: a **salvage** (any number of them) and a **torn
//! tail** (the last one). Either way the store's next `open` takes a hold
//! before it answers anything.

use fault_plan::FaultPlan;
use idempotency_store::{
    Begin, Fingerprint, HoldCause, IdemError, Key, Note, Op, Outcome, Retention, Store, StoreError,
    Table,
};
use record_log::{
    FaultyMedium, FaultyRecordStore, Geometry, Log, LogError, LogLimits, LogSource, MediumEffect,
    MediumError, MediumOp, MemoryMedium, StoreEffect, StoreOp,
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

/// Two acknowledged keys.
fn two_keys() -> MemoryMedium {
    let mut medium = MemoryMedium::new(GEOMETRY);
    let mut store = Store::open(&mut medium, LIMITS, RETENTION).unwrap();
    for n in 0..2 {
        let answer = store.begin(&key(n), &FP, Note::empty());
        assert_eq!(answer, Ok(Begin::Fresh));
    }
    drop(store);
    medium
}

/// Offsets of the used bytes of the first segment.
fn used(medium: &MemoryMedium) -> std::ops::Range<u32> {
    let last = medium.segment(0).iter().rposition(|&b| b != 0xFF);
    0..last.map_or(0, |at| at as u32 + 1)
}

/// Salvage after any damage: every acknowledged key is still known or held,
/// never `Fresh`.
#[test]
fn a_salvaged_log_never_answers_fresh() {
    let image = two_keys();
    let mut salvaged = 0;
    for offset in used(&image) {
        let mut damaged = image.clone();
        damaged.flip_bit(0, offset, 0);
        if Store::open(&mut damaged.clone(), LIMITS, RETENTION).is_ok() {
            continue;
        }
        if Log::open_salvage(&mut damaged, LIMITS, &mut |_, _| {}).is_err() {
            continue;
        }
        salvaged += 1;
        // Twice: the hold must survive a reopen.
        for _ in 0..2 {
            let mut store = Store::open(&mut damaged, LIMITS, RETENTION).unwrap();
            for n in 0..3 {
                let answer = store.begin(&key(n), &FP, Note::empty()).unwrap();
                assert_ne!(answer, Begin::Fresh, "{offset}: key {n}");
            }
        }
    }
    assert!(salvaged > 0);
}

/// The last record rots (read as torn), the store is opened, and then a second
/// byte rots. The first open must have left more than the entry behind.
#[test]
fn a_torn_log_never_answers_fresh_even_after_more_rot() {
    let image = two_keys();
    let mut torn = 0;
    for first in used(&image) {
        let mut once = image.clone();
        once.flip_bit(0, first, 0);
        let (_, recovery) = match Log::open(&mut once.clone(), LIMITS, &mut |_, _| {}) {
            Ok(opened) => opened,
            Err(_) => continue,
        };
        if recovery.tail != record_log::Tail::Torn {
            continue;
        }
        torn += 1;
        let mut store = Store::open(&mut once, LIMITS, RETENTION).unwrap();
        let unseen = store.begin(&key(2), &FP, Note::empty()).unwrap();
        assert_ne!(unseen, Begin::Fresh, "{first}");
        drop(store);
        for segment in 0..GEOMETRY.segments {
            let end = once.segment(segment).iter().rposition(|&b| b != 0xFF);
            for second in 0..end.map_or(0, |at| at as u32 + 1) {
                let mut twice = once.clone();
                twice.flip_bit(segment, second, 0);
                match Store::open(&mut twice, LIMITS, RETENTION) {
                    Ok(mut store) => {
                        for n in 0..3 {
                            let answer = store.begin(&key(n), &FP, Note::empty()).unwrap();
                            assert_ne!(answer, Begin::Fresh, "{first} {segment}:{second}");
                        }
                    }
                    Err(StoreError::Log(LogError::Corrupt { .. } | LogError::Unformatted)) => {}
                    Err(StoreError::Log(LogError::VersionUnsupported(_))) => {}
                    Err(e) => panic!("{first} {segment}:{second}: {e:?}"),
                }
            }
        }
    }
    assert!(torn > 0);
}

/// A torn medium: the last append of an unfinished `begin` was cut short.
fn torn() -> MemoryMedium {
    let mut faults = FaultPlan::new();
    // Appends: segment header, key 0 and its commit, then key 1's entry.
    faults.queue_after(MediumOp::Append, 3, MediumEffect::TornAppend { keep: 9 });
    let mut medium = FaultyMedium::new(MemoryMedium::new(GEOMETRY), faults);
    let mut store = Store::open(&mut medium, LIMITS, RETENTION).unwrap();
    assert_eq!(store.begin(&key(0), &FP, Note::empty()), Ok(Begin::Fresh));
    assert!(store.begin(&key(1), &FP, Note::empty()).is_err());
    drop(store);
    medium.reboot()
}

fn salvaged() -> MemoryMedium {
    let mut medium = two_keys();
    medium.flip_bit(0, 40, 0);
    Log::open_salvage(&mut medium, LIMITS, &mut |_, _| {}).unwrap();
    medium
}

/// The hold is itself written under faults: crash at every call of the open
/// that takes it, with and without the unsynced bytes surviving.
#[test]
fn a_crash_while_taking_the_hold_does_not_lose_the_warning() {
    for (image, cause) in [
        (torn as fn() -> MemoryMedium, HoldCause::Torn),
        (salvaged, HoldCause::Salvaged),
    ] {
        let image = image();
        for effect in [
            MediumEffect::CrashBefore,
            MediumEffect::CrashAfter,
            MediumEffect::LoseUnsynced,
            MediumEffect::TornAppend { keep: 3 },
        ] {
            for op in [
                MediumOp::Read,
                MediumOp::Append,
                MediumOp::Sync,
                MediumOp::Erase,
            ] {
                if matches!(effect, MediumEffect::TornAppend { .. }) && op != MediumOp::Append {
                    continue;
                }
                for skip in 0.. {
                    let mut fired = true;
                    for keep in [true, false] {
                        let mut faults = FaultPlan::new();
                        faults.queue_after(op, skip, effect);
                        let mut medium = FaultyMedium::new(image.clone(), faults);
                        let opened = Store::open(&mut medium, LIMITS, RETENTION).map(|_| ());
                        if medium.faults().pending() > 0 {
                            fired = false;
                            break;
                        }
                        assert!(opened.is_err(), "{op:?} {skip} {effect:?}");
                        let mut left = medium.reboot_keeping(&mut |_| keep);
                        let store = Store::open(&mut left, LIMITS, RETENTION).unwrap();
                        assert_eq!(store.held(), Some(cause), "{op:?} {skip} {effect:?} {keep}");
                        assert_eq!(store.table().unwrap().decide(&key(2), &FP), Begin::Held);
                    }
                    if !fired {
                        break;
                    }
                }
            }
        }
    }
}

/// A person releases the hold; existing entries answered normally all along.
#[test]
fn the_hold_lasts_until_a_person_releases_it() {
    let mut medium = torn();
    let mut store = Store::open(&mut medium, LIMITS, RETENTION).unwrap();
    assert_eq!(store.held(), Some(HoldCause::Torn));
    let known = store.begin(&key(0), &FP, Note::empty());
    assert_eq!(known, Ok(Begin::InProgress(Note::empty())));
    let other = store.begin(&key(0), &Fingerprint([2; 32]), Note::empty());
    assert_eq!(other, Ok(Begin::Conflict));
    // A key that leaves the table is held like any absent one.
    store.abandon(&key(0)).unwrap();
    assert_eq!(store.begin(&key(0), &FP, Note::empty()), Ok(Begin::Held));
    // Recording what a person found is allowed.
    store
        .complete(&key(1), &FP, Outcome::empty(), None)
        .unwrap();
    // The hold survives compaction and reopening.
    store.compact().unwrap();
    drop(store);
    let mut store = Store::open(&mut medium, LIMITS, RETENTION).unwrap();
    assert_eq!(store.held(), Some(HoldCause::Torn));
    store.clear_torn_hold().unwrap();
    assert_eq!(store.held(), None);
    assert_eq!(store.begin(&key(2), &FP, Note::empty()), Ok(Begin::Fresh));
    let free = store.table().unwrap().len();
    store.clear_torn_hold().unwrap();
    assert_eq!(store.table().unwrap().len(), free);
    drop(store);
    let store = Store::open(&mut medium, LIMITS, RETENTION).unwrap();
    assert_eq!(store.held(), None);
    let done = store.table().unwrap().decide(&key(1), &FP);
    assert_eq!(done, Begin::Replay(Outcome::empty()));
}

/// The table refuses a `Begin` of an absent key while held, so a user that
/// embeds it cannot slip past by not asking `decide` first.
#[test]
fn an_embedded_table_refuses_to_begin_while_held() {
    let mut table = Table::new(RETENTION);
    table
        .apply(&Op::Hold {
            cause: HoldCause::Torn,
            set: true,
        })
        .unwrap();
    let begin = Op::Begin {
        key: key(0),
        fp: FP,
        note: Note::empty(),
    };
    assert_eq!(table.check(&begin), Err(IdemError::Held));
    assert_eq!(table.apply(&begin), Err(IdemError::Held));
    assert!(table.is_empty());
    assert_eq!(
        table.snapshot_ops().next(),
        Some(Op::Hold {
            cause: HoldCause::Torn,
            set: true
        }),
        "a snapshot keeps the hold"
    );
    table
        .apply(&Op::Hold {
            cause: HoldCause::Torn,
            set: false,
        })
        .unwrap();
    assert_eq!(table.apply(&begin), Ok(()));
    let unknown = Op::Commit { key: key(9) };
    assert_eq!(table.check(&unknown), Err(IdemError::Unknown));
}

/// The hold's append answering `Full` is absorbed by a compaction whose
/// snapshot carries the hold.
#[test]
fn a_full_log_takes_the_hold_in_its_snapshot() {
    let mut medium = torn();
    let mut plan = FaultPlan::new();
    plan.queue(StoreOp::Append, StoreEffect::Fail(LogError::Full));
    let source = LogSource {
        medium: &mut medium,
        limits: LIMITS,
    };
    let store = Store::open_on(FaultyRecordStore::new(source, &mut plan), RETENTION).unwrap();
    assert_eq!(store.held(), Some(HoldCause::Torn));
    drop(store);
    assert!(Store::open(&mut medium, LIMITS, RETENTION)
        .unwrap()
        .held()
        .is_some());
}

/// If the hold cannot be written, the store does not open.
#[test]
fn a_store_that_cannot_record_the_hold_does_not_open() {
    for error in [
        LogError::Medium(MediumError::SyncFailed),
        LogError::Poisoned,
    ] {
        let mut medium = torn();
        let mut plan = FaultPlan::new();
        plan.queue(StoreOp::Append, StoreEffect::Fail(error));
        let source = LogSource {
            medium: &mut medium,
            limits: LIMITS,
        };
        let opened = Store::open_on(FaultyRecordStore::new(source, &mut plan), RETENTION);
        assert_eq!(opened.map(|_| ()), Err(StoreError::Log(error)));
        assert!(Store::open(&mut medium, LIMITS, RETENTION)
            .unwrap()
            .held()
            .is_some());
    }
}
