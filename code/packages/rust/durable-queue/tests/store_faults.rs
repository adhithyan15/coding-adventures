//! Faults at the queue's own boundary: the [`RecordStore`] it is built on.
//!
//! `fault_matrix.rs` breaks the medium under a real log. Here the log itself
//! answers badly, including with errors a healthy medium never produces. Each
//! effect is injected **at every store call index** of the scripted scenario;
//! the queue must answer with that error, stop touching the store, and a
//! reopen over a clean log must show the reference model's state before or
//! after the interrupted call.

#[path = "../src/harness.rs"]
mod common;

use common::*;
use durable_queue::*;
use fault_plan::FaultPlan;
use record_log::{
    FaultyRecordStore, LogError, LogSource, MediumError, MemoryMedium, StoreEffect, StoreOp,
};

type Effect = StoreEffect<MediumError>;
type Error = LogError<MediumError>;
type Plan = FaultPlan<StoreOp, Effect>;
type Q<'a> = Queue<FaultyRecordStore<'a, record_log::Log<&'a mut MemoryMedium>, MediumError>>;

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

fn open<'a>(
    medium: &'a mut MemoryMedium,
    plan: &'a mut Plan,
    clocks: &Clocks,
) -> Result<(Q<'a>, Reopened), QueueError<MediumError>> {
    let source = LogSource {
        medium,
        limits: LIMITS,
    };
    Queue::open_on(
        FaultyRecordStore::new(source, plan),
        config(),
        Box::new(Topics),
        Box::new(clocks.clone()),
        &mut Nonces,
    )
}

/// How one faulted run ended: the error the queue gave and the states a
/// reopen may show.
struct Ran {
    error: Option<QueueError<MediumError>>,
    candidates: Vec<Model>,
}

/// Runs the scenario until the first error.
fn run(script: &[Act], medium: &mut MemoryMedium, plan: &mut Plan) -> Ran {
    let clocks = Clocks::default();
    let mut model = Model::default();
    let mut next = 0;
    loop {
        clocks.mono.set(model.mono);
        clocks.wall.set(model.wall_now());
        let after_open = model.reopened();
        let mut life = match open(medium, &mut *plan, &clocks) {
            Ok((q, _)) => q,
            Err(e) => {
                return Ran {
                    error: Some(e),
                    candidates: vec![model],
                }
            }
        };
        model = after_open;
        loop {
            let Some(&act) = script.get(next) else {
                return Ran {
                    error: None,
                    candidates: vec![model],
                };
            };
            next += 1;
            if matches!(act, Act::Restart) {
                break;
            }
            let before = model.clone();
            let (expected, states) = model.step(act);
            clocks.mono.set(model.mono);
            clocks.wall.set(model.wall_now());
            let Some(got) = perform(&mut life, &before, act) else {
                continue;
            };
            match got {
                Ok(answer) => assert_eq!(expected, Some(answer), "{act:?}"),
                Err(e) => {
                    // Whatever it was, the queue must now refuse to go on.
                    assert_eq!(
                        life.compact(),
                        Err(QueueError::Log(LogError::Poisoned)),
                        "not poisoned after {e:?}"
                    );
                    let mut candidates = vec![before];
                    candidates.extend(states);
                    return Ran {
                        error: Some(e),
                        candidates,
                    };
                }
            }
        }
    }
}

/// Injects `effect` at call `skip` of `op`. Returns false once the script has
/// no such call.
fn once(script: &[Act], op: StoreOp, skip: u32, effect: Effect, expect: Error) -> bool {
    let mut medium = MemoryMedium::new(GEOMETRY);
    let mut plan = Plan::new();
    plan.queue_after(op, skip, effect);
    // `Full` from an append is answered by compacting and trying again, so a
    // second one is needed for the caller to see it.
    if op == StoreOp::Append && expect == LogError::Full {
        plan.queue(op, effect);
    }
    let ran = run(script, &mut medium, &mut plan);
    if plan.calls() == 0 || plan.trace().iter().all(|t| !t.injected) {
        return false;
    }
    match &ran.error {
        Some(QueueError::Log(e)) => assert_eq!(*e, expect, "{op:?} {skip}"),
        // A position the queue recorded that the store does not know is damage.
        Some(QueueError::BadRecord) => assert_eq!(expect, LogError::BadPosition),
        other => panic!("{op:?} {skip} {effect:?}: {other:?}"),
    }
    // Recovery: a clean log over the same medium shows a permitted state, with
    // every key, and keeps working.
    recover(&Public, &medium, &ran.candidates).expect("recovers");
    true
}

/// Every call of `op`, every error, as a refusal or as a lost reply.
fn every_call(script: &[Act], op: StoreOp, errors: &[Error], lost: bool) -> u32 {
    let mut tried = 0;
    for &error in errors {
        let effect = if lost {
            StoreEffect::LostReply(error)
        } else {
            StoreEffect::Fail(error)
        };
        // A doubled `Full` cannot be expressed for a lost reply.
        if lost && error == LogError::Full {
            continue;
        }
        for skip in 0.. {
            if !once(script, op, skip, effect, error) {
                break;
            }
            tried += 1;
        }
    }
    tried
}

/// How many times the fault-free scenario makes each call, restart included.
fn calls(op: StoreOp) -> u32 {
    let mut medium = MemoryMedium::new(GEOMETRY);
    let mut plan = Plan::new();
    assert_eq!(run(&scenario(), &mut medium, &mut plan).error, None);
    plan.trace().iter().filter(|t| t.op == op).count() as u32
}

#[test]
fn a_refused_append_at_every_call() {
    let appends = calls(StoreOp::Append);
    assert!(appends > 30, "{appends}");
    // Every call with every error (a doubled `Full` needs one extra call).
    let tried = every_call(&scenario(), StoreOp::Append, &ERRORS, false);
    assert!(tried >= appends * 10 - 1, "{tried} of {appends}");
}

#[test]
fn an_append_whose_reply_is_lost_at_every_call() {
    let tried = every_call(&scenario(), StoreOp::Append, &ERRORS, true);
    assert_eq!(tried, calls(StoreOp::Append) * 9);
}

#[test]
fn a_failed_compaction_at_every_call() {
    assert!(every_call(&scenario(), StoreOp::Compact, &ERRORS, false) >= 10);
    assert!(every_call(&scenario(), StoreOp::Compact, &ERRORS, true) >= 9);
}

#[test]
fn a_replay_error_refuses_to_open() {
    assert!(every_call(&scenario(), StoreOp::Replay, &ERRORS, false) >= 10);
}

/// One `Full` from an append is not an error: the queue compacts and retries.
#[test]
fn one_full_append_is_absorbed() {
    for skip in 0.. {
        let mut medium = MemoryMedium::new(GEOMETRY);
        let mut plan = Plan::new();
        plan.queue_after(StoreOp::Append, skip, StoreEffect::Fail(LogError::Full));
        let ran = run(&scenario(), &mut medium, &mut plan);
        assert_eq!(ran.error, None, "{skip}");
        recover(&Public, &medium, &ran.candidates).expect("recovers");
        if plan.pending() > 0 {
            assert_eq!(skip, calls(StoreOp::Append));
            break;
        }
    }
}

/// A store that breaks its contract (damaged or missing records) is not
/// something the queue can detect in every case. What it must not do is panic.
/// A clean log over the same medium then shows the truth again.
#[test]
fn damaged_and_missing_records_never_panic() {
    let medium = {
        let mut medium = MemoryMedium::new(GEOMETRY);
        run(&scenario()[..24], &mut medium, &mut Plan::new());
        medium
    };
    let truth = |medium: &mut MemoryMedium| {
        let clocks = Clocks::default();
        clocks.wall.set(Some(1_000));
        let mut plan = Plan::new();
        let (q, _) = open(medium, &mut plan, &clocks).expect("a clean store opens");
        (0..TOPICS)
            .flat_map(|t| q.messages(&topic(t)).collect::<Vec<_>>())
            .collect::<Vec<_>>()
    };
    let want = truth(&mut medium.clone());
    let (mut refused, mut opened) = (0, 0);
    for record in 0..40 {
        for byte in 0..64 {
            let effects = [
                StoreEffect::Damage { record, byte },
                StoreEffect::Omit { record },
            ];
            for effect in effects {
                let mut copy = medium.clone();
                let mut plan = Plan::new();
                plan.queue(StoreOp::Replay, effect);
                let clocks = Clocks::default();
                clocks.wall.set(Some(1_000));
                match open(&mut copy, &mut plan, &clocks) {
                    Err(QueueError::BadRecord | QueueError::UnknownRecord) => {
                        refused += 1;
                        // Refusing wrote nothing: the truth is intact.
                        assert_eq!(truth(&mut copy), want);
                    }
                    Err(other) => panic!("{effect:?}: {other:?}"),
                    Ok((mut q, _)) => {
                        opened += 1;
                        for t in 0..TOPICS {
                            for view in q.messages(&topic(t)).collect::<Vec<_>>() {
                                let _ = q.payload(view.id, &mut Vec::new());
                                let _ = q.claim_next(&topic(t), &sub(0), &Default::default());
                                let _ = q.cancel(view.id);
                            }
                        }
                        let _ = q.maintain();
                        let _ = q.compact();
                    }
                }
            }
        }
    }
    assert!(refused > 0 && opened > 0, "{refused} {opened}");
}

/// A medium holding one message.
fn one_message() -> (MemoryMedium, MessageId) {
    let mut medium = MemoryMedium::new(GEOMETRY);
    let (mut q, _) = Public
        .open(&mut medium, LIMITS, config(), Clocks::default())
        .unwrap();
    let Ok(Published::New(id)) = q.publish(Publish {
        key: key(0),
        fingerprint: fp(0),
        topic: topic(0),
        priority: Priority(0),
        deadline: None,
        cost: Cost(1),
        expires: None,
        latest: None,
        meta: b"",
        payload: b"body",
    }) else {
        panic!("published");
    };
    drop(q);
    (medium, id)
}

#[test]
fn a_failed_payload_read_is_retried_by_the_caller() {
    let (mut medium, id) = one_message();
    let mut plan = Plan::new();
    let error = LogError::Medium(MediumError::ReadFailed);
    plan.queue(StoreOp::Read, StoreEffect::Fail(error));
    let (mut q, _) = open(&mut medium, &mut plan, &Clocks::default()).unwrap();
    let mut out = Vec::new();
    assert_eq!(q.payload(id, &mut out), Err(QueueError::Log(error)));
    assert_eq!(q.payload(id, &mut out), Ok(()));
    assert_eq!(out, b"body");
}

#[test]
fn damage_seen_during_compaction() {
    for error in [LogError::BadPosition, LogError::Unformatted] {
        let (mut medium, _) = one_message();
        let mut plan = Plan::new();
        plan.queue(StoreOp::Compact, StoreEffect::Fail(error));
        let (mut q, _) = open(&mut medium, &mut plan, &Clocks::default()).unwrap();
        let reported = match error {
            LogError::BadPosition => QueueError::BadRecord,
            other => QueueError::Log(other),
        };
        assert_eq!(q.compact(), Err(reported));
        assert_eq!(q.compact(), Err(QueueError::Log(LogError::Poisoned)));
    }
}
