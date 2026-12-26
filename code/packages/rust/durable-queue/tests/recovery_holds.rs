//! After a torn or salvaged log, nothing unsettled is delivered until a person
//! or a caller says so (DQ02, "After a torn or salvaged log").
//!
//! A torn tail or a salvage means records are **gone**. A lost `Claim`, `Ack`,
//! `Cancel` or `Discard` would bring a message back as if it had never been
//! touched, and offering it again would deliver twice. So the queue holds
//! every unsettled delivery, visibly, until somebody calls `unhold`.

mod support;

use durable_queue::*;
use fault_plan::FaultPlan;
use record_log::{
    FaultyMedium, FaultyRecordStore, LogError, LogSource, MediumEffect, MediumError, MediumOp,
    MemoryMedium, StoreEffect, StoreOp, Tail,
};
use support::*;

#[test]
fn a_torn_open_offers_nothing_it_cannot_vouch_for() {
    let mut medium = MemoryMedium::new(GEOMETRY);
    let mut q = open(&mut medium);
    q.subscribe(&topic(), &reader()).unwrap();
    publish(&mut q, 1);
    publish(&mut q, 2);
    drop(q);
    // The next append (a publish) is cut short.
    let mut plan = fault_plan::FaultPlan::new();
    plan.queue_after(MediumOp::Append, 1, MediumEffect::TornAppend { keep: 9 });
    let mut faulty = FaultyMedium::new(medium, plan);
    let mut q = open(&mut faulty);
    assert!(try_publish(&mut q, 3).is_err());
    drop(q);
    let mut medium = faulty.reboot();

    let (mut q, reopened) = try_open(&mut medium).unwrap();
    assert_eq!(reopened.recovery.tail, Tail::Torn);
    assert_eq!(claim(&mut q), Claim::Empty, "a torn open delivers nothing");
    drop(q);
    // The hold is durable: a later, clean open still offers nothing.
    let (mut q, reopened) = try_open(&mut medium).unwrap();
    assert_eq!(reopened.recovery.tail, Tail::Clean);
    assert_eq!(claim(&mut q), Claim::Empty);
}

#[test]
fn a_salvaged_open_offers_nothing_it_cannot_vouch_for() {
    let mut medium = MemoryMedium::new(GEOMETRY);
    let mut q = open(&mut medium);
    q.subscribe(&topic(), &reader()).unwrap();
    publish(&mut q, 1);
    publish(&mut q, 2);
    drop(q);
    // Damage in the middle: a payload with records after it.
    flip_in(&mut medium, b"payload-1");
    assert!(matches!(
        try_open(&mut medium),
        Err(QueueError::Log(record_log::LogError::Corrupt { .. }))
    ));
    let (mut q, reopened) = salvage(&mut medium).unwrap();
    assert!(reopened.recovery.salvaged || reopened.recovery.tail == Tail::Torn);
    assert_eq!(claim(&mut q), Claim::Empty, "a salvage delivers nothing");
}

/// Two published messages, the first claimed, then an append cut short.
fn torn() -> (MemoryMedium, MessageId, MessageId) {
    let mut medium = MemoryMedium::new(GEOMETRY);
    let mut q = open(&mut medium);
    q.subscribe(&topic(), &reader()).unwrap();
    let (one, two) = (publish(&mut q, 1), publish(&mut q, 2));
    assert!(matches!(claim(&mut q), Claim::Message(_)));
    drop(q);
    let mut plan = FaultPlan::new();
    plan.queue_after(MediumOp::Append, 2, MediumEffect::TornAppend { keep: 9 });
    let mut faulty = FaultyMedium::new(medium, plan);
    let mut q = open(&mut faulty);
    assert!(try_publish(&mut q, 3).is_err());
    drop(q);
    (faulty.reboot(), one, two)
}

fn holds<S: record_log::RecordStore>(q: &Queue<S>, id: MessageId) -> Option<HoldReason>
where
    S::Error: std::fmt::Debug,
{
    q.get(id).unwrap().unwrap().deliveries[0].hold
}

#[test]
fn a_person_resolves_each_held_delivery_and_work_goes_on() {
    let (mut medium, one, two) = torn();
    let (mut q, _) = try_open(&mut medium).unwrap();
    let (one, two) = (now(&q, one), now(&q, two));
    for id in [one, two] {
        assert_eq!(holds(&q, id), Some(HoldReason::Torn), "visibly held");
    }
    q.unhold(one, &reader()).unwrap();
    let Claim::Message(c) = claim(&mut q) else {
        panic!("lifted");
    };
    assert_eq!(c.view.id, one);
    q.ack(&c.token).unwrap();
    assert_eq!(claim(&mut q), Claim::Empty, "the other stays held");
    // Withdrawing what may have gone out is not offered; decide first.
    assert_eq!(q.cancel(two), Err(QueueError::NotAllowed));
    q.unhold(two, &reader()).unwrap();
    q.cancel(two).unwrap();
    // New work is not held.
    let three = publish(&mut q, 3);
    drop(q);
    let (mut q, reopened) = try_open(&mut medium).unwrap();
    assert_eq!(reopened.recovery.tail, Tail::Clean);
    assert!(matches!(claim(&mut q), Claim::Message(c) if c.view.id == three));
}

#[test]
fn a_held_delivery_is_neither_replayed_nor_moved() {
    let (mut medium, one, two) = torn();
    let (mut q, _) = try_open(&mut medium).unwrap();
    let (one, two) = (now(&q, one), now(&q, two));
    let elsewhere = TopicId::new(b"u").unwrap();
    assert_eq!(q.transfer(two, &elsewhere), Err(QueueError::NotAllowed));
    assert_eq!(holds(&q, one), Some(HoldReason::Torn));
}

#[test]
fn a_dead_letter_held_after_a_torn_open_cannot_be_replayed() {
    let mut medium = MemoryMedium::new(GEOMETRY);
    let mut q = open(&mut medium);
    q.subscribe(&topic(), &reader()).unwrap();
    let id = publish(&mut q, 1);
    for _ in 0..3 {
        assert!(matches!(claim(&mut q), Claim::Message(_)));
        drop(q);
        q = open(&mut medium);
    }
    assert_eq!(q.dead(&topic()).count(), 1);
    drop(q);
    let mut plan = FaultPlan::new();
    plan.queue_after(MediumOp::Append, 1, MediumEffect::TornAppend { keep: 9 });
    let mut faulty = FaultyMedium::new(medium, plan);
    let mut q = open(&mut faulty);
    assert!(try_publish(&mut q, 2).is_err());
    drop(q);
    let mut medium = faulty.reboot();
    let (mut q, _) = try_open(&mut medium).unwrap();
    assert_eq!(
        q.dead(&topic()).next().unwrap().hold,
        Some(HoldReason::Torn)
    );
    let id = now(&q, id);
    let again = || Replay {
        key: Key::new(b"again").unwrap(),
        fingerprint: Fingerprint([1; 32]),
        expires: None,
    };
    let name = reader();
    assert_eq!(
        q.replay(id, Some(&name), again()),
        Err(QueueError::NotAllowed)
    );
    q.unhold(id, &name).unwrap();
    assert!(matches!(
        q.replay(id, Some(&name), again()),
        Ok(Published::New(_))
    ));
}

#[test]
fn a_held_delivery_is_not_dropped_by_a_newer_sequence_of_its_key() {
    let keyed = |n: u8| Publish {
        key: Key::new(&[b'k', n]).unwrap(),
        fingerprint: Fingerprint([n; 32]),
        topic: topic(),
        priority: Priority(0),
        deadline: None,
        cost: Cost(1),
        expires: None,
        latest: Some((CompactKey::new(b"c").unwrap(), u64::from(n))),
        meta: b"",
        payload: b"x",
    };
    let mut medium = MemoryMedium::new(GEOMETRY);
    let mut q = open(&mut medium);
    q.subscribe(&topic(), &reader()).unwrap();
    let Ok(Published::New(old)) = q.publish(keyed(1)) else {
        panic!("published");
    };
    drop(q);
    let mut plan = FaultPlan::new();
    plan.queue_after(MediumOp::Append, 1, MediumEffect::TornAppend { keep: 9 });
    let mut faulty = FaultyMedium::new(medium, plan);
    let mut q = open(&mut faulty);
    assert!(try_publish(&mut q, 9).is_err());
    drop(q);
    let mut medium = faulty.reboot();
    let (mut q, _) = try_open(&mut medium).unwrap();
    q.publish(keyed(2)).unwrap();
    let old = now(&q, old);
    assert_eq!(
        q.get(old).unwrap().unwrap().state,
        MessageState::Live,
        "still in sight"
    );
    // Lifting it applies latest-wins at last.
    q.unhold(old, &reader()).unwrap();
    assert_eq!(q.get(old).unwrap().unwrap().state, MessageState::Superseded);
}

/// The compaction that records the loss fails: `open` fails, nothing has been
/// appended, and the next one hears of the loss again.
#[test]
fn a_loss_that_cannot_be_recorded_is_heard_again() {
    let crashed = LogError::Medium(MediumError::Crashed);
    for (effect, expected) in [
        (crashed, QueueError::Log(crashed)),
        (LogError::Full, QueueError::NoRoom),
    ] {
        let (mut medium, one, two) = torn();
        let mut plan = FaultPlan::new();
        plan.queue(StoreOp::Compact, StoreEffect::Fail(effect));
        let source = LogSource {
            medium: &mut medium,
            limits: LIMITS,
        };
        let opened = Queue::open_on(
            FaultyRecordStore::new(source, &mut plan),
            config(),
            Box::new(Plain),
            Box::new(Hand::default()),
            &mut Nonces,
        );
        assert_eq!(opened.map(|_| ()), Err(expected));
        let (mut q, reopened) = try_open(&mut medium).unwrap();
        assert_eq!(reopened.recovery.tail, Tail::Torn);
        assert_eq!(claim(&mut q), Claim::Empty);
        for id in [one, two] {
            assert_eq!(holds(&q, now(&q, id)), Some(HoldReason::Torn));
        }
    }
}

/// The medium fails while the loss is being written: `open` fails and the next one
/// still knows.
#[test]
fn an_open_that_cannot_write_the_hold_fails() {
    let (medium, one, _) = torn();
    for effect in [MediumEffect::CrashBefore, MediumEffect::Full] {
        let mut plan = FaultPlan::new();
        plan.queue(MediumOp::Append, effect);
        let mut faulty = FaultyMedium::new(medium.clone(), plan);
        assert!(try_open(&mut faulty).is_err());
        let mut after = faulty.reboot();
        let (mut q, _) = try_open(&mut after).unwrap();
        assert_eq!(claim(&mut q), Claim::Empty);
        assert_eq!(holds(&q, now(&q, one)), Some(HoldReason::Torn));
    }
}

/// A lease that lapses on an expired message ends in dead letters, with a
/// notice saying so.
#[test]
fn a_lapsed_lease_of_an_expired_message_is_dead_lettered_with_notice() {
    let mut medium = MemoryMedium::new(GEOMETRY);
    let time = Hand::default();
    let (mut q, _) = Queue::open(
        &mut medium,
        LIMITS,
        config(),
        Box::new(Plain),
        Box::new(time.clone()),
        &mut Nonces,
    )
    .unwrap();
    q.subscribe(&topic(), &reader()).unwrap();
    let Ok(Published::New(id)) = q.publish(Publish {
        key: Key::new(b"e").unwrap(),
        fingerprint: Fingerprint([1; 32]),
        topic: topic(),
        priority: Priority(0),
        deadline: None,
        cost: Cost(1),
        // The wall clock stands at 100.
        expires: Some(WallSecs(101)),
        latest: None,
        meta: b"",
        payload: b"x",
    }) else {
        panic!("published");
    };
    assert!(matches!(claim(&mut q), Claim::Message(_)));
    // It expires while leased; the lease lapses later.
    time.1.set(101);
    assert_eq!(q.maintain(), Ok(vec![]));
    time.0.set(40_000_000);
    let notices = q.maintain().unwrap();
    assert!(notices.contains(&Notice::LeaseReturned(id, reader())));
    assert_eq!(q.dead(&topic()).count(), 1);
}
