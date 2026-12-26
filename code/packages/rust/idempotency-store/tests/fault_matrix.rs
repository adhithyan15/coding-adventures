//! One test per fault `FaultyMedium` can inject. Each test
//!
//! 1. injects the fault at every medium call it can apply to,
//! 2. asserts the typed error the store answers with and that it then answers
//!    nothing else, and
//! 3. recovers (reboot and reopen) and asserts that every acknowledged change
//!    is there, that the interrupted one happened wholly or not at all, and
//!    that the store takes new requests again.

use fault_plan::FaultPlan;
use idempotency_store::{Begin, Fingerprint, Key, Note, Outcome, Retention, Store, StoreError};
use record_log::{
    FaultyMedium, Geometry, Log, LogError, LogLimits, MediumEffect, MediumError, MediumOp,
    MemoryMedium,
};

type Error = StoreError<MediumError>;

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

/// What the caller was told, per key: `None` nothing, `Some(false)` begun,
/// `Some(true)` completed.
type Told = [Option<bool>; 3];

struct Run {
    told: Told,
    /// `(key, completed)` of the call that failed.
    in_flight: Option<(usize, bool)>,
    error: Option<Error>,
    poisoned_after: bool,
    medium: FaultyMedium,
}

/// Three keys begun and completed, with a compaction in the middle.
fn scenario(op: MediumOp, skip: u32, effect: MediumEffect) -> Run {
    let mut faults = FaultPlan::new();
    faults.queue_after(op, skip, effect);
    let mut medium = FaultyMedium::new(MemoryMedium::new(GEOMETRY), faults);
    let mut told: Told = [None; 3];
    let mut in_flight = None;
    let mut error = None;
    let mut poisoned_after = true;
    match Store::open(&mut medium, LIMITS, RETENTION) {
        Err(e) => error = Some(e),
        Ok(mut store) => {
            let steps = [
                (0, false),
                (1, false),
                (0, true),
                (3, false),
                (2, false),
                (1, true),
                (2, true),
            ];
            for (n, done) in steps {
                let result = if n == 3 {
                    store.compact()
                } else if done {
                    store.complete(&key(n as u8), &FP, Outcome::empty(), None)
                } else {
                    store
                        .begin(&key(n as u8), &FP, Note::empty())
                        .map(|b| assert_eq!(b, Begin::Fresh))
                };
                match result {
                    Ok(()) if n < 3 => told[n] = Some(done),
                    Ok(()) => {}
                    Err(e) => {
                        error = Some(e);
                        in_flight = (n < 3).then_some((n, done));
                        break;
                    }
                }
            }
            if error.is_some() {
                let poisoned = Err(StoreError::Log(LogError::Poisoned));
                poisoned_after = store.abandon(&key(0)) == poisoned
                    && store.compact() == poisoned
                    && store.begin(&key(0), &FP, Note::empty()).map(|_| ()) == poisoned;
            }
        }
    }
    Run {
        told,
        in_flight,
        error,
        poisoned_after,
        medium,
    }
}

fn state(store: &Store<Log<&mut MemoryMedium>>, n: usize) -> Option<bool> {
    match store.table().unwrap().decide(&key(n as u8), &FP) {
        Begin::Fresh | Begin::Held => None,
        Begin::InProgress(_) => Some(false),
        Begin::Replay(_) => Some(true),
        Begin::Conflict => panic!("never a conflict"),
    }
}

/// Everything acknowledged is there; the interrupted call happened or did not;
/// the store then works.
fn assert_recovers(mut medium: MemoryMedium, told: Told, in_flight: Option<(usize, bool)>) {
    let mut store = Store::open(&mut medium, LIMITS, RETENTION).expect("never corruption");
    for (n, &told) in told.iter().enumerate() {
        let got = state(&store, n);
        let allowed = match in_flight {
            Some((k, done)) if k == n => got == told || got == Some(done),
            _ => got == told,
        };
        assert!(allowed, "key {n}: told {told:?}, recovered {got:?}");
    }
    store
        .complete(&key(9), &FP, Outcome::empty(), None)
        .expect("works after recovery");
    drop(store);
    let store = Store::open(&mut medium, LIMITS, RETENTION).unwrap();
    assert_eq!(state(&store, 9), Some(true));
}

/// Calls `check` for the fault at every call of kind `op`.
fn at_every_call(op: MediumOp, effect: MediumEffect, check: &mut dyn FnMut(Run)) {
    let mut tried = 0;
    for skip in 0.. {
        let run = scenario(op, skip, effect);
        if run.medium.faults().pending() > 0 {
            break;
        }
        check(run);
        tried += 1;
    }
    assert!(tried > 0, "{op:?} {effect:?} is exercised");
}

const ALL_OPS: [MediumOp; 4] = [
    MediumOp::Read,
    MediumOp::Append,
    MediumOp::Sync,
    MediumOp::Erase,
];

fn medium_error(e: &Option<Error>, expected: MediumError) {
    assert_eq!(*e, Some(StoreError::Log(LogError::Medium(expected))));
}

/// A crash-like fault: the typed error, poison, and recovery after a reboot.
fn crashes(ops: &[MediumOp], effect: MediumEffect, error: MediumError) {
    for &op in ops {
        at_every_call(op, effect, &mut |run| {
            medium_error(&run.error, error);
            assert!(run.poisoned_after);
            assert_recovers(run.medium.reboot(), run.told, run.in_flight);
        });
    }
}

#[test]
fn crash_before_a_call() {
    crashes(&ALL_OPS, MediumEffect::CrashBefore, MediumError::Crashed);
}

#[test]
fn crash_after_a_call() {
    crashes(&ALL_OPS, MediumEffect::CrashAfter, MediumError::Crashed);
}

#[test]
fn torn_append() {
    for keep in [0, 1, 8, 21, 40, 1000] {
        let effect = MediumEffect::TornAppend { keep };
        crashes(&[MediumOp::Append], effect, MediumError::Crashed);
    }
}

#[test]
fn lost_unsynced_tail() {
    crashes(&ALL_OPS, MediumEffect::LoseUnsynced, MediumError::Crashed);
}

#[test]
fn sync_error() {
    crashes(
        &[MediumOp::Sync],
        MediumEffect::SyncError,
        MediumError::SyncFailed,
    );
}

#[test]
fn medium_full() {
    crashes(&[MediumOp::Append], MediumEffect::Full, MediumError::Full);
}

#[test]
fn read_error() {
    // Reads happen only while opening; a failed open changes nothing.
    at_every_call(MediumOp::Read, MediumEffect::ReadError, &mut |run| {
        medium_error(&run.error, MediumError::ReadFailed);
        assert_recovers(run.medium.reboot(), run.told, run.in_flight);
    });
}

#[test]
fn second_crash_during_recovery() {
    at_every_call(
        MediumOp::Append,
        MediumEffect::TornAppend { keep: 9 },
        &mut |first| {
            let torn = first.medium.reboot();
            for op in ALL_OPS {
                for skip in 0.. {
                    let mut faults = FaultPlan::new();
                    faults.queue_after(op, skip, MediumEffect::CrashAfter);
                    let mut medium = FaultyMedium::new(torn.clone(), faults);
                    let result = Store::open(&mut medium, LIMITS, RETENTION).map(|_| ());
                    if medium.faults().pending() > 0 {
                        break;
                    }
                    assert!(result.is_err());
                    assert_recovers(medium.reboot(), first.told, first.in_flight);
                }
            }
        },
    );
}

/// A finished log, then one bit at rest flips: the open refuses, or what it
/// recovers is exactly a state the store was really in.
#[test]
fn bit_flip() {
    let clean = scenario(MediumOp::Read, u32::MAX, MediumEffect::ReadError);
    assert_eq!(clean.error, None);
    let image = clean.medium.reboot();
    let states = |medium: &mut MemoryMedium| {
        Store::open(medium, LIMITS, RETENTION).map(|s| [0, 1, 2].map(|n| state(&s, n)))
    };
    let last = states(&mut image.clone()).unwrap();
    // Only the very last record may be taken for a torn write.
    let without_last = [Some(true), Some(true), Some(false)];
    let mut refused = 0;
    for segment in 0..GEOMETRY.segments {
        let used = image.segment(segment).iter().rposition(|&b| b != 0xFF);
        for offset in 0..used.map_or(0, |u| u as u32 + 1) {
            let mut damaged = image.clone();
            damaged.flip_bit(segment, offset, (offset % 8) as u8);
            match states(&mut damaged) {
                Ok(got) => assert!(got == last || got == without_last, "{segment}:{offset}"),
                Err(StoreError::Log(LogError::Corrupt { .. } | LogError::Unformatted)) => {
                    refused += 1;
                }
                Err(e) => assert!(
                    matches!(e, StoreError::Log(LogError::VersionUnsupported(_))),
                    "{e:?}"
                ),
            }
        }
    }
    assert!(refused > 0);
}

/// Appends that keep tearing leave no room in appendable segments; the store
/// compacts on its own and goes on.
#[test]
fn repeated_torn_appends_are_absorbed() {
    let mut medium = MemoryMedium::new(GEOMETRY);
    let mut done = Vec::new();
    for round in 0..40u8 {
        let mut faults = FaultPlan::new();
        faults.queue_after(MediumOp::Append, 4, MediumEffect::TornAppend { keep: 300 });
        let mut faulty = FaultyMedium::new(medium, faults);
        if let Ok(mut store) = Store::open(&mut faulty, LIMITS, RETENTION) {
            let outcome = Outcome::new(&[7; 200]).unwrap();
            for n in 0..2 {
                let k = key(round * 2 + n);
                if store.complete(&k, &FP, outcome.clone(), None).is_err() {
                    break;
                }
                done.push(k);
                if store.table().unwrap().len() >= 3 && store.expire(None).is_err() {
                    break;
                }
                // Keep the table small enough to take more.
                let _ = store.abandon(&key(200));
            }
        }
        medium = faulty.reboot();
        let small = Retention {
            max_completed: 1,
            ..RETENTION
        };
        let mut store = Store::open(&mut medium, LIMITS, small).expect("always recovers");
        store.expire(None).expect("expiry is never refused");
        if let Some(newest) = done.last() {
            let answer = store.table().unwrap().decide(newest, &FP);
            assert!(matches!(
                answer,
                Begin::Replay(_) | Begin::Fresh | Begin::Held
            ));
        }
    }
    assert!(done.len() > 20, "{}", done.len());
}
