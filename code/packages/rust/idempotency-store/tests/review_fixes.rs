//! Cases from review: why a store is held, what a poisoned store says, and
//! how young a completion a count limit may evict.

use fault_plan::FaultPlan;
use idempotency_store::{
    Begin, Fingerprint, HoldCause, IdemError, Key, Note, Outcome, Retention, Store, StoreError,
};
use record_log::{
    FaultyMedium, Geometry, Log, LogError, LogLimits, MediumEffect, MediumError, MediumOp,
    MemoryMedium,
};

const GEOMETRY: Geometry = Geometry {
    segments: 7,
    segment_bytes: 1024,
    erased: 0xFF,
    write_unit: 1,
};
const LIMITS: LogLimits = LogLimits {
    max_record: 400,
    reserve_segments: 3,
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

fn open(medium: &mut MemoryMedium) -> Store<Log<&mut MemoryMedium>> {
    Store::open(medium, LIMITS, RETENTION).unwrap()
}

/// Cuts short the entry record of one more `begin`, leaving a torn tail.
fn tear(medium: MemoryMedium, n: u8) -> MemoryMedium {
    let mut faults = FaultPlan::new();
    faults.queue(MediumOp::Append, MediumEffect::TornAppend { keep: 9 });
    let mut faulty = FaultyMedium::new(medium, faults);
    // The open writes nothing; if the segment is new its header goes first.
    let result = Store::open(&mut faulty, LIMITS, RETENTION)
        .and_then(|mut store| store.complete(&key(n), &FP, Outcome::empty(), None));
    assert!(result.is_err());
    faulty.reboot()
}

/// Damages the first record and salvages.
fn salvage(medium: &mut MemoryMedium) {
    let segment = (0..GEOMETRY.segments)
        .find(|&s| medium.segment(s)[0] != 0xFF)
        .unwrap();
    medium.flip_bit(segment, 40, 0);
    Log::open_salvage(&mut *medium, LIMITS, &mut |_, _| {}).unwrap();
}

#[test]
fn a_salvage_hold_is_not_a_torn_hold_and_is_never_downgraded() {
    let mut medium = MemoryMedium::new(GEOMETRY);
    open(&mut medium)
        .begin(&key(0), &FP, Note::empty())
        .unwrap();
    let mut medium = tear(medium, 1);
    assert_eq!(open(&mut medium).held(), Some(HoldCause::Torn));

    salvage(&mut medium);
    assert_eq!(open(&mut medium).held(), Some(HoldCause::Salvaged));

    let mut medium = tear(medium, 2);
    let mut store = open(&mut medium);
    assert_eq!(store.held(), Some(HoldCause::Salvaged));
    // Releasing the torn hold leaves the salvage hold, through a compaction
    // and a restart.
    store.clear_torn_hold().unwrap();
    assert_eq!(store.held(), Some(HoldCause::Salvaged));
    store.compact().unwrap();
    drop(store);
    let mut store = open(&mut medium);
    assert_eq!(store.held(), Some(HoldCause::Salvaged));
    assert_eq!(store.begin(&key(3), &FP, Note::empty()), Ok(Begin::Held));
    store.clear_salvage_hold().unwrap();
    assert_eq!(store.held(), None);
    drop(store);
    assert_eq!(open(&mut medium).held(), None);
}

#[test]
fn releasing_the_salvage_hold_leaves_a_torn_hold() {
    let mut medium = MemoryMedium::new(GEOMETRY);
    open(&mut medium)
        .begin(&key(0), &FP, Note::empty())
        .unwrap();
    salvage(&mut medium);
    drop(open(&mut medium));
    let mut medium = tear(medium, 1);
    let mut store = open(&mut medium);
    assert_eq!(store.held(), Some(HoldCause::Salvaged));
    store.clear_salvage_hold().unwrap();
    assert_eq!(store.held(), Some(HoldCause::Torn));
    assert_eq!(store.begin(&key(3), &FP, Note::empty()), Ok(Begin::Held));
    store.clear_torn_hold().unwrap();
    assert_eq!(store.held(), None);
}

/// After a failed write the table may be behind the log, so it answers nothing.
#[test]
fn a_poisoned_store_does_not_show_its_table() {
    let mut faults = FaultPlan::new();
    // Header, entry, then the commit record.
    faults.queue_after(MediumOp::Append, 1, MediumEffect::CrashBefore);
    let mut medium = FaultyMedium::new(MemoryMedium::new(GEOMETRY), faults);
    let mut store = Store::open(&mut medium, LIMITS, RETENTION).unwrap();
    assert!(store.table().is_ok());
    let failed = store.begin(&key(0), &FP, Note::empty());
    assert_eq!(
        failed,
        Err(StoreError::Log(LogError::Medium(MediumError::Crashed)))
    );
    assert_eq!(
        store.table().map(|t| t.decide(&key(0), &FP)),
        Err(StoreError::Log(LogError::Poisoned))
    );
}

/// A burst of completions must not push a young one out by count.
#[test]
fn the_count_limit_cannot_evict_a_completion_younger_than_min_age() {
    let retention = Retention {
        max_entries: 4,
        max_completed: 1,
        max_age: None,
        min_age: Some(100),
    };
    let mut medium = MemoryMedium::new(GEOMETRY);
    let mut store = Store::open(&mut medium, LIMITS, retention).unwrap();
    for n in 0..4 {
        store
            .complete(&key(n), &FP, Outcome::empty(), Some(1000 + u64::from(n)))
            .unwrap();
        assert_eq!(store.expire(Some(1000 + u64::from(n))), Ok(0));
    }
    // Full, not forgetful.
    assert_eq!(
        store.begin(&key(9), &FP, Note::empty()),
        Err(StoreError::Idem(IdemError::Full))
    );
    // Without a clock, or with one that went backwards, ages are unknown.
    assert_eq!(store.expire(None), Ok(0));
    assert_eq!(store.expire(Some(0)), Ok(0));
    // One second short, then exactly old enough.
    assert_eq!(store.expire(Some(1099)), Ok(0));
    assert_eq!(store.expire(Some(1101)), Ok(2));
    // A completion with no time is never known to be old enough.
    store
        .complete(&key(5), &FP, Outcome::empty(), None)
        .unwrap();
    assert_eq!(store.expire(Some(u64::MAX)), Ok(2));
    let table = store.table().unwrap();
    assert_eq!(table.decide(&key(5), &FP), Begin::Replay(Outcome::empty()));
}

/// A stated limit, not a guarantee. `Torn` assumes only the last write is
/// damaged (DQ00). One damaged region that covers both the last entry and its
/// commit record still reads as a torn tail, so releasing the hold lets an
/// acknowledged request be `Fresh` again. The operator must check the effects'
/// own records first.
#[test]
fn damage_across_the_entry_and_its_commit_is_beyond_a_torn_hold() {
    let mut medium = MemoryMedium::new(GEOMETRY);
    let granted = open(&mut medium).begin(&key(0), &FP, Note::empty());
    assert_eq!(granted, Ok(Begin::Fresh));
    // Everything after the 40-byte segment header: the entry and the commit.
    let end = medium.segment(0).iter().rposition(|&b| b != 0xFF).unwrap() + 1;
    medium.overwrite(0, 40, &vec![0; end - 40]);

    let mut store = open(&mut medium);
    assert_eq!(store.held(), Some(HoldCause::Torn));
    assert_eq!(store.begin(&key(0), &FP, Note::empty()), Ok(Begin::Held));
    store.clear_torn_hold().unwrap();
    assert_eq!(store.begin(&key(0), &FP, Note::empty()), Ok(Begin::Fresh));
}
