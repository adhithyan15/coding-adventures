//! Regressions for losses: what a damaged log must never make the queue
//! forget or confuse.

mod support;

use durable_queue::*;
use fault_plan::FaultPlan;
use record_log::*;
use support::*;

/// A token from before a salvage must not act on a message published after it.
#[test]
fn a_stale_token_cannot_ack_a_new_message() {
    let mut medium = MemoryMedium::new(GEOMETRY);
    let old = {
        let mut q = open(&mut medium);
        q.subscribe(&topic(), &reader()).unwrap();
        publish(&mut q, 2);
        let Claim::Message(c) = claim(&mut q) else {
            panic!()
        };
        c.token
    };
    flip_in(&mut medium, b"payload-2");
    let (mut q, _) = salvage(&mut medium).unwrap();
    let id = publish(&mut q, 3);
    assert!(matches!(claim(&mut q), Claim::Message(_)));
    assert_eq!(q.ack(&old), Err(QueueError::StaleIncarnation));
    assert_eq!(q.renew(&old), Err(QueueError::StaleIncarnation));
    assert_eq!(q.release(&old, None), Err(QueueError::StaleIncarnation));
    assert_eq!(q.cancel(old.id), Err(QueueError::StaleIncarnation));
    assert_eq!(
        q.complete(old.id, &reader()),
        Err(QueueError::StaleIncarnation)
    );
    assert_eq!(q.get(old.id), Err(QueueError::StaleIncarnation));
    assert_ne!(id.incarnation, old.id.incarnation);
    assert_eq!(q.get(id).unwrap().unwrap().state, MessageState::Live);
}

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
            &mut Nonces,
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

/// Without a fresh number a loss cannot be recorded, so `open` writes nothing.
/// A source that repeats the current incarnation gives nothing fresh either.
#[test]
fn no_fresh_incarnation_means_no_open_after_a_loss() {
    struct Stuck(Option<u64>);
    impl NonceSource for Stuck {
        fn nonce(&mut self) -> Option<u64> {
            self.0
        }
    }
    let mut medium = MemoryMedium::new(GEOMETRY);
    {
        let mut q = open(&mut medium);
        q.subscribe(&topic(), &reader()).unwrap();
        publish(&mut q, 1);
        claim(&mut q);
    }
    flip_in(&mut medium, b"payload-1");
    for stuck in [None, Some(0)] {
        let refused = Queue::open_on(
            Salvage(&mut medium),
            config(),
            Box::new(Plain),
            Box::new(Hand::default()),
            &mut Stuck(stuck),
        );
        assert_eq!(refused.map(|_| ()), Err(QueueError::NoNonce));
    }
    let (q, reopened) = salvage(&mut medium).unwrap();
    assert!(reopened.recovery.salvaged && q.incarnation() != 0);
}

/// Nor is a queue made without one.
#[test]
fn no_nonce_means_no_new_queue() {
    struct Silent;
    impl NonceSource for Silent {
        fn nonce(&mut self) -> Option<u64> {
            None
        }
    }
    let mut medium = MemoryMedium::new(GEOMETRY);
    let refused = Queue::open(
        &mut medium,
        LIMITS,
        config(),
        Box::new(Plain),
        Box::new(Hand::default()),
        &mut Silent,
    );
    assert_eq!(refused.map(|_| ()), Err(QueueError::NoNonce));
    assert_eq!(open(&mut medium).messages(&topic()).count(), 0);
}

/// The default policy.
struct Cautious;

impl TopicPolicies for Cautious {
    fn settings(&self, topic: &TopicId) -> TopicSettings {
        TopicSettings {
            lapse: LapsePolicy::default(),
            ..Plain.settings(topic)
        }
    }
    fn policy(&self, topic: &TopicId) -> Box<dyn schedule_policy::OrderingPolicy> {
        Plain.policy(topic)
    }
}

fn reopen<'a>(medium: &'a mut MemoryMedium, time: &Hand) -> Q<&'a mut MemoryMedium> {
    Queue::open(
        medium,
        LIMITS,
        config(),
        Box::new(Cautious),
        Box::new(time.clone()),
        &mut Nonces,
    )
    .unwrap()
    .0
}

/// By default a lease that ends without an answer, by a crash or by time, is
/// not offered again until somebody releases it.
#[test]
fn an_in_doubt_delivery_is_not_redelivered_by_itself() {
    let mut medium = MemoryMedium::new(GEOMETRY);
    let time = Hand::default();
    {
        let mut q = reopen(&mut medium, &time);
        q.subscribe(&topic(), &reader()).unwrap();
        publish(&mut q, 1);
        claim(&mut q);
    }
    // The process died holding the lease.
    let mut q = reopen(&mut medium, &time);
    assert_eq!(claim(&mut q), Claim::Empty);
    let id = publish(&mut q, 2);
    assert!(matches!(claim(&mut q), Claim::Message(c) if c.view.id == id));
    // The consumer slept past this one.
    time.0.set(time.0.get() + 3_600_000_000);
    q.maintain().unwrap();
    assert_eq!(claim(&mut q), Claim::Empty);
    let held: Vec<_> = q.held().map(|h| h.2).collect();
    assert_eq!(held, [HoldReason::Lapsed; 2]);
    // Somebody decides; only then is it offered again.
    q.unhold(now(&q, first(1)), &reader()).unwrap();
    assert!(matches!(claim(&mut q), Claim::Message(c) if c.view.id.number == 1));
}

/// Moving a message keeps what is known about it, and one that was out once is
/// not reported withdrawn.
#[test]
fn a_returned_message_keeps_its_attempts_and_is_not_reported_withdrawn() {
    let mut medium = MemoryMedium::new(GEOMETRY);
    let mut q = open(&mut medium);
    q.subscribe(&topic(), &reader()).unwrap();
    let id = publish(&mut q, 1);
    let Claim::Message(c) = claim(&mut q) else {
        panic!()
    };
    q.release(&c.token, Some(HoldReason::Backoff)).unwrap();
    assert_eq!(q.cancel(id), Err(QueueError::NotAllowed));
    let elsewhere = TopicId::new(b"u").unwrap();
    q.transfer(id, &elsewhere).unwrap();
    let delivery = &q.get(id).unwrap().unwrap().deliveries[0];
    assert_eq!(delivery.hold, Some(HoldReason::Backoff));
    assert_eq!(delivery.fence, 1);
    assert_eq!(q.cancel(id), Err(QueueError::NotAllowed));
}

/// The same for attempts that ran out of time: a transfer is not a way round
/// `max_attempts`.
#[test]
fn a_transfer_does_not_reset_the_attempts() {
    let mut medium = MemoryMedium::new(GEOMETRY);
    let mut q = open(&mut medium);
    q.subscribe(&topic(), &reader()).unwrap();
    publish(&mut q, 1);
    claim(&mut q);
    drop(q);
    let mut q = open(&mut medium);
    let id = now(&q, first(1));
    let elsewhere = TopicId::new(b"u").unwrap();
    q.transfer(id, &elsewhere).unwrap();
    assert_eq!(q.get(id).unwrap().unwrap().deliveries[0].failures, 1);
}

/// Every queue has its own incarnation from the start: a token from one medium
/// does not act on the medium that replaced it.
#[test]
fn a_token_does_not_cross_to_a_replacement_medium() {
    let mut first = MemoryMedium::new(GEOMETRY);
    let old = {
        let mut q = open(&mut first);
        q.subscribe(&topic(), &reader()).unwrap();
        publish(&mut q, 1);
        let Claim::Message(c) = claim(&mut q) else {
            panic!()
        };
        c.token
    };
    let mut second = MemoryMedium::new(GEOMETRY);
    let mut q = open(&mut second);
    q.subscribe(&topic(), &reader()).unwrap();
    publish(&mut q, 2);
    assert!(matches!(claim(&mut q), Claim::Message(_)));
    assert_eq!(q.ack(&old), Err(QueueError::StaleIncarnation));
    assert_ne!(q.incarnation(), old.id.incarnation);
}

/// A salvage that kept nothing has forgotten who owned the queue. Until the
/// caller has seen the loss, nobody can claim it.
#[test]
fn an_emptied_queue_is_not_claimed_before_the_loss_is_acknowledged() {
    let mut medium = MemoryMedium::new(GEOMETRY);
    {
        let mut q = open(&mut medium);
        q.claim_owner(b"OWNERAAA").unwrap();
        q.subscribe(&topic(), &reader()).unwrap();
        publish(&mut q, 1);
    }
    flip_in(&mut medium, b"OWNERAAA");
    let (mut q, _) = salvage(&mut medium).unwrap();
    assert_eq!(q.owner(), None);
    assert_eq!(q.claim_owner(b"other"), Err(QueueError::LossUnacknowledged));
    drop(q);
    let mut q = open(&mut medium);
    assert!(q.claim_owner(b"other").is_err());
    q.acknowledge_losses().unwrap();
    q.claim_owner(b"other").unwrap();
}

/// Publishes message `n` of one compact key.
fn keyed(q: &mut Q<&mut MemoryMedium>, n: u8) -> MessageId {
    let published = q.publish(Publish {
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
    });
    match published.unwrap() {
        Published::New(id) => id,
        other => panic!("{other:?}"),
    }
}

/// While an older message of a key is in doubt, its consumer may still be at
/// work: a newer one of the key waits.
#[test]
fn an_in_doubt_delivery_keeps_its_key_busy() {
    let mut medium = MemoryMedium::new(GEOMETRY);
    let old = {
        let mut q = reopen(&mut medium, &Hand::default());
        q.subscribe(&topic(), &reader()).unwrap();
        let old = keyed(&mut q, 1);
        claim(&mut q);
        old
    };
    let mut q = reopen(&mut medium, &Hand::default());
    keyed(&mut q, 2);
    assert_eq!(
        claim(&mut q),
        Claim::NoneEligible {
            scan_limited: false
        }
    );
    let old = now(&q, old);
    q.unhold(old, &reader()).unwrap();
    assert!(matches!(claim(&mut q), Claim::Message(_)));
}
