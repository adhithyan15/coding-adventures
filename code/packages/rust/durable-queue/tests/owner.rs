//! DQ-Q13 and the owner tag's failure modes: every medium fault at every call
//! made while claiming, and every store fault at the claim's compaction.

#[path = "../src/harness.rs"]
mod common;

use common::*;
use durable_queue::*;
use fault_plan::FaultPlan;
use record_log::{
    FaultyMedium, FaultyRecordStore, LogError, LogSource, MediumEffect, MediumError, MemoryMedium,
    StoreEffect, StoreOp,
};

const TAG: &[u8] = b"queue-one";

fn open<M: record_log::LogMedium>(medium: M) -> Queue<record_log::Log<M>>
where
    M::Error: std::fmt::Debug,
{
    Public
        .open(medium, LIMITS, config(), Clocks::default())
        .expect("opens")
        .0
}

/// After an interrupted claim the tag is wholly there or not at all, and
/// claiming again works.
fn assert_recovers(medium: &mut MemoryMedium) {
    let mut q = open(&mut *medium);
    assert!(matches!(q.owner(), None | Some(TAG)), "{:?}", q.owner());
    // A torn claim is a loss: the tag may have been in it, so the caller has
    // to see the loss first.
    if q.owner().is_none() && q.losses().next().is_some() {
        assert_eq!(q.claim_owner(TAG), Err(QueueError::LossUnacknowledged));
        q.acknowledge_losses().unwrap();
    }
    q.claim_owner(TAG).expect("claims after recovery");
    drop(q);
    assert_eq!(open(medium).owner(), Some(TAG));
}

#[test]
fn claiming_is_write_once() {
    let mut medium = MemoryMedium::new(GEOMETRY);
    let mut q = open(&mut medium);
    assert_eq!(q.owner(), None);
    for bad in [&[][..], &[0; MAX_OWNER + 1]] {
        assert_eq!(q.claim_owner(bad), Err(QueueError::TooLarge));
    }
    q.claim_owner(TAG).unwrap();
    q.claim_owner(TAG).unwrap();
    assert_eq!(q.claim_owner(b"other"), Err(QueueError::OtherOwner));
    assert_eq!(q.owner(), Some(TAG));
    drop(q);
    assert_eq!(open(&mut medium).owner(), Some(TAG));
}

#[test]
fn a_used_queue_without_an_owner_is_not_adopted() {
    let mut medium = MemoryMedium::new(GEOMETRY);
    let mut q = open(&mut medium);
    q.publish(Publish {
        key: key(0),
        fingerprint: fp(0),
        topic: topic(0),
        priority: Priority(0),
        deadline: None,
        cost: Cost(1),
        expires: None,
        latest: None,
        meta: b"",
        payload: b"x",
    })
    .unwrap();
    assert_eq!(q.claim_owner(TAG), Err(QueueError::OtherOwner));
    assert_eq!(q.owner(), None);
    q.compact().unwrap();
    drop(q);
    assert_eq!(
        open(&mut medium).claim_owner(TAG),
        Err(QueueError::OtherOwner)
    );
}

#[test]
fn every_medium_fault_at_every_call_while_claiming() {
    let effects = [
        MediumEffect::CrashBefore,
        MediumEffect::CrashAfter,
        MediumEffect::LoseUnsynced,
        MediumEffect::TornAppend { keep: 9 },
        MediumEffect::SyncError,
        MediumEffect::Full,
        MediumEffect::ReadError,
    ];
    let mut tried = 0;
    for op in OPS {
        for effect in effects {
            if !applies(effect, op) {
                continue;
            }
            for skip in 0.. {
                let mut plan = FaultPlan::new();
                plan.queue_after(op, skip, effect);
                let mut medium = FaultyMedium::new(MemoryMedium::new(GEOMETRY), plan);
                let opened = Public.open(&mut medium, LIMITS, config(), Clocks::default());
                if let Ok((mut q, _)) = opened {
                    if let Err(e) = q.claim_owner(TAG) {
                        assert!(matches!(e, QueueError::Log(_)), "{e:?}");
                        assert_eq!(q.claim_owner(TAG), Err(QueueError::Log(LogError::Poisoned)));
                    }
                }
                if medium.faults().pending() > 0 {
                    break;
                }
                tried += 1;
                assert_recovers(&mut medium.reboot_keeping(&mut |unit| unit % 2 == 0));
            }
        }
    }
    assert!(tried > 20, "{tried}");
}

#[test]
fn a_failed_or_unanswered_compaction_while_claiming() {
    for error in [
        LogError::Medium(MediumError::SyncFailed),
        LogError::Full,
        LogError::Poisoned,
    ] {
        for effect in [StoreEffect::Fail(error), StoreEffect::LostReply(error)] {
            let mut medium = MemoryMedium::new(GEOMETRY);
            let mut plan = FaultPlan::new();
            plan.queue(StoreOp::Compact, effect);
            let source = LogSource {
                medium: &mut medium,
                limits: LIMITS,
            };
            let (mut q, _) = Queue::open_on(
                FaultyRecordStore::new(source, &mut plan),
                config(),
                Box::new(Topics),
                Box::new(Clocks::default()),
                &mut Nonces,
            )
            .unwrap();
            assert_eq!(q.claim_owner(TAG), Err(QueueError::Log(error)));
            assert_eq!(q.claim_owner(TAG), Err(QueueError::Log(LogError::Poisoned)));
            drop(q);
            assert_recovers(&mut medium);
        }
    }
}
