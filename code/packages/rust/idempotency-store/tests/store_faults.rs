//! Faults at the table's own boundary: the [`RecordStore`] it writes.
//!
//! `fault_matrix.rs` breaks the medium under a real log. Here the log itself
//! answers badly, with every error it has, as a refusal and as a lost reply,
//! **at every store call** of a script. The store must report that error and
//! stop; a reopen on a clean log must hold everything acknowledged, and the
//! interrupted change wholly or not at all.

use fault_plan::FaultPlan;
use idempotency_store::{Begin, Fingerprint, Key, Note, Outcome, Retention, Store, StoreError};
use record_log::{
    FaultyRecordStore, Geometry, Log, LogError, LogLimits, LogSource, MediumError, MemoryMedium,
    StoreEffect, StoreOp,
};

type Effect = StoreEffect<MediumError>;
type Error = LogError<MediumError>;
type Plan = FaultPlan<StoreOp, Effect>;
type Faulty<'a> = Store<FaultyRecordStore<'a, Log<&'a mut MemoryMedium>, MediumError>>;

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

/// Every error a log can answer with.
const ERRORS: [Error; 10] = [
    LogError::Medium(MediumError::Crashed),
    LogError::Medium(MediumError::SyncFailed),
    LogError::Corrupt {
        segment: 1,
        offset: 2,
    },
    LogError::Unformatted,
    LogError::VersionUnsupported(9),
    LogError::TooLarge,
    LogError::Full,
    LogError::Poisoned,
    LogError::BadGeometry,
    LogError::BadPosition,
];

fn key(n: usize) -> Key {
    Key::new(&[b'k', n as u8]).unwrap()
}

fn open<'a>(
    medium: &'a mut MemoryMedium,
    plan: &'a mut Plan,
) -> Result<Faulty<'a>, StoreError<MediumError>> {
    let source = LogSource {
        medium,
        limits: LIMITS,
    };
    Store::open_on(FaultyRecordStore::new(source, plan), RETENTION)
}

/// What the caller was told, per key: nothing, begun or completed.
type Told = [Option<bool>; 3];

struct Run {
    told: Told,
    in_flight: Option<(usize, bool)>,
    error: Option<StoreError<MediumError>>,
}

/// Three keys begun and completed, with a compaction in the middle.
fn script(medium: &mut MemoryMedium, plan: &mut Plan) -> Run {
    let mut run = Run {
        told: [None; 3],
        in_flight: None,
        error: None,
    };
    let mut store = match open(medium, plan) {
        Ok(store) => store,
        Err(e) => {
            run.error = Some(e);
            return run;
        }
    };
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
            store.complete(&key(n), &FP, Outcome::empty(), None)
        } else {
            store
                .begin(&key(n), &FP, Note::empty())
                .map(|b| assert_eq!(b, Begin::Fresh))
        };
        match result {
            Ok(()) if n < 3 => run.told[n] = Some(done),
            Ok(()) => {}
            Err(e) => {
                run.error = Some(e);
                run.in_flight = (n < 3).then_some((n, done));
                assert_eq!(store.compact(), Err(StoreError::Log(LogError::Poisoned)));
                break;
            }
        }
    }
    run
}

fn state(store: &Faulty<'_>, n: usize) -> Option<bool> {
    match store.table().unwrap().decide(&key(n), &FP) {
        Begin::Fresh | Begin::Held => None,
        Begin::InProgress(_) => Some(false),
        Begin::Replay(_) => Some(true),
        Begin::Conflict => panic!("never a conflict"),
    }
}

/// A clean log on the same medium holds what was told and works.
fn assert_recovers(medium: &mut MemoryMedium, run: &Run) {
    let mut plan = Plan::new();
    let mut store = open(medium, &mut plan).expect("recovers");
    for (n, &told) in run.told.iter().enumerate() {
        let got = state(&store, n);
        let allowed = match run.in_flight {
            Some((k, done)) if k == n => got == told || got == Some(done),
            _ => got == told,
        };
        assert!(allowed, "key {n}: told {told:?}, recovered {got:?}");
    }
    store
        .complete(&key(9), &FP, Outcome::empty(), None)
        .expect("works after recovery");
}

/// The fault at each call of `op`; returns how many calls there were.
fn at_every_call(op: StoreOp, effect: Effect, expected: Error) -> u32 {
    for skip in 0.. {
        let mut medium = MemoryMedium::new(GEOMETRY);
        let mut plan = Plan::new();
        plan.queue_after(op, skip, effect);
        // One `Full` from an append is absorbed, so the caller needs two.
        if op == StoreOp::Append && effect == StoreEffect::Fail(LogError::Full) {
            plan.queue(op, effect);
        }
        let run = script(&mut medium, &mut plan);
        if plan.trace().iter().all(|t| !t.injected) {
            return skip;
        }
        assert_eq!(
            run.error,
            Some(StoreError::Log(expected)),
            "{op:?} {skip} {effect:?}"
        );
        assert_recovers(&mut medium, &run);
    }
    unreachable!()
}

#[test]
fn every_error_refused_at_every_call() {
    for error in ERRORS {
        assert_eq!(
            at_every_call(StoreOp::Replay, StoreEffect::Fail(error), error),
            1
        );
        assert!(at_every_call(StoreOp::Append, StoreEffect::Fail(error), error) >= 8);
        assert_eq!(
            at_every_call(StoreOp::Compact, StoreEffect::Fail(error), error),
            1
        );
    }
}

#[test]
fn every_lost_reply_at_every_call() {
    for error in ERRORS {
        // A `Full` promises nothing was written, so it cannot be a lost reply.
        if error == LogError::Full {
            continue;
        }
        let lost = StoreEffect::LostReply(error);
        assert_eq!(at_every_call(StoreOp::Append, lost, error), 9);
        assert_eq!(at_every_call(StoreOp::Compact, lost, error), 1);
    }
}

#[test]
fn one_full_append_is_absorbed() {
    for skip in 0..9 {
        let mut medium = MemoryMedium::new(GEOMETRY);
        let mut plan = Plan::new();
        plan.queue_after(StoreOp::Append, skip, StoreEffect::Fail(LogError::Full));
        let run = script(&mut medium, &mut plan);
        assert_eq!(run.error, None, "{skip}");
        assert_eq!(run.told, [Some(true); 3]);
        assert_recovers(&mut medium, &run);
    }
}

/// A damaged or missing record breaks the store's contract. Detection is not
/// promised; a typed error or a working table is, never a panic.
#[test]
fn damaged_and_missing_records_never_panic() {
    let mut medium = MemoryMedium::new(GEOMETRY);
    script(&mut medium, &mut Plan::new());
    let (mut refused, mut opened) = (0, 0);
    for record in 0..16 {
        for byte in 0..48 {
            for effect in [
                StoreEffect::Damage { record, byte },
                StoreEffect::Omit { record },
            ] {
                let mut copy = medium.clone();
                let mut plan = Plan::new();
                plan.queue(StoreOp::Replay, effect);
                match open(&mut copy, &mut plan) {
                    Err(StoreError::BadRecord(_) | StoreError::Idem(_)) => refused += 1,
                    Err(other) => panic!("{effect:?}: {other:?}"),
                    Ok(mut store) => {
                        opened += 1;
                        for n in 0..3 {
                            let _ = store.begin(&key(n), &FP, Note::empty());
                        }
                        let _ = store.compact();
                    }
                }
            }
        }
    }
    assert!(refused > 0 && opened > 0, "{refused} {opened}");
}
