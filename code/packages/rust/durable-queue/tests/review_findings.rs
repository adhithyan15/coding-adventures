//! Regressions for losses: what a damaged log must never make the queue
//! forget or confuse.

mod support;

use durable_queue::*;
use fault_plan::FaultPlan;
use record_log::*;
use support::*;

/// The loss is reported even if `open` fails part way through.
#[test]
fn a_loss_is_not_forgotten_when_open_fails_after_recording_it() {
    let mut medium = MemoryMedium::new(GEOMETRY);
    {
        let mut q = open(&mut medium);
        q.subscribe(&topic(), &reader()).unwrap();
        publish(&mut q, 1);
        let Claim::Message(c) = claim(&mut q) else {
            panic!()
        };
        q.ack(&c.token).unwrap();
        publish(&mut q, 2);
    }
    flip_in(&mut medium, b"payload-2");
    for call in 0..4 {
        let mut medium = medium.clone();
        let mut plan: FaultPlan<StoreOp, StoreEffect<MediumError>> = FaultPlan::new();
        let fail = StoreEffect::Fail(LogError::Medium(MediumError::SyncFailed));
        plan.queue_after(StoreOp::Append, call, fail);
        let first = Queue::open_on(
            FaultyRecordStore::new(Salvage(&mut medium), &mut plan),
            config(),
            Box::new(Plain),
            Box::new(Hand::default()),
        );
        drop(first);
        let (q, reopened) = salvage(&mut medium).unwrap();
        let reported = reopened.recovery.salvaged || q.losses().next().is_some();
        assert!(reported, "forgotten after failing append {call}");
    }
}

/// Rot inside a compacted snapshot must not leave a queue that never opens.
#[test]
fn salvage_of_a_damaged_snapshot_opens_and_holds_the_survivors() {
    let mut medium = MemoryMedium::new(GEOMETRY);
    {
        let mut q = open(&mut medium);
        q.subscribe(&topic(), &reader()).unwrap();
        publish(&mut q, 1);
        publish(&mut q, 2);
        q.compact().unwrap();
    }
    flip_in(&mut medium, b"payload-2");
    for turn in 0..3 {
        let (q, _) = salvage(&mut medium).unwrap_or_else(|e| panic!("turn {turn}: {e:?}"));
        let views: Vec<_> = q.messages(&topic()).collect();
        assert_eq!(views.len(), 1);
        assert!(views[0].deliveries.iter().all(|d| d.hold.is_some()));
    }
}

/// A loss is remembered when nothing was unsettled, through compaction and
/// reopening, until the caller acknowledges it.
#[test]
fn a_loss_stays_until_acknowledged() {
    let mut medium = MemoryMedium::new(GEOMETRY);
    {
        let mut q = open(&mut medium);
        q.subscribe(&topic(), &reader()).unwrap();
        publish(&mut q, 1);
        // A record after the damaged one, so that it is not just a torn tail.
        claim(&mut q);
    }
    flip_in(&mut medium, b"payload-1");
    let (q, _) = salvage(&mut medium).unwrap();
    assert_eq!(q.messages(&topic()).count(), 0);
    let first: Vec<Loss> = q.losses().collect();
    assert_eq!(first.len(), 1);
    assert_eq!(first[0].cause, HoldReason::Salvaged);
    assert!(first[0].discarded_bytes > 0);
    drop(q);
    let mut q = open(&mut medium);
    q.compact().unwrap();
    drop(q);
    let mut q = open(&mut medium);
    assert_eq!(q.losses().collect::<Vec<_>>(), first);
    q.acknowledge_losses().unwrap();
    q.acknowledge_losses().unwrap();
    drop(q);
    assert_eq!(open(&mut medium).losses().count(), 0);
}

/// A salvage hold is listed, and survives restart and compaction unweakened.
#[test]
fn a_salvage_hold_is_not_downgraded() {
    let mut medium = MemoryMedium::new(GEOMETRY);
    {
        let mut q = open(&mut medium);
        q.subscribe(&topic(), &reader()).unwrap();
        publish(&mut q, 1);
        publish(&mut q, 2);
        claim(&mut q);
    }
    flip_in(&mut medium, b"payload-2");
    drop(salvage(&mut medium).unwrap());
    let mut q = open(&mut medium);
    q.compact().unwrap();
    drop(q);
    let q = open(&mut medium);
    let held: Vec<_> = q.held().map(|h| h.2).collect();
    assert_eq!(held, [HoldReason::Salvaged]);
}
