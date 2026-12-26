//! The hub has one dependency, its sequence source, and otherwise what can go
//! wrong is what subscribers do. Each row of the README's table is one test here: the
//! behaviour is injected, the specified answer is checked, and then the same
//! hub is shown working normally again.

use event_hub::{
    Delivery, FaultySeqSource, Hub, HubError, HubLimits, Overflow, SeqFault, SubId,
    SubscriptionOptions,
};

const BOTH: [Overflow; 2] = [Overflow::DropOldest, Overflow::DropNewest];

fn hub() -> Hub<u64> {
    Hub::new(HubLimits {
        max_subscribers: 2,
        max_capacity: 4,
    })
}

fn sub(hub: &mut Hub<u64>, overflow: Overflow) -> SubId {
    let o = SubscriptionOptions {
        capacity: 4,
        overflow,
    };
    hub.subscribe(o).expect("room")
}

fn publish(hub: &mut Hub<u64>) -> u64 {
    let next = hub.last_seq() + 1;
    hub.publish(next)
}

fn event(n: u64) -> Option<Delivery<u64>> {
    Some(Delivery::Event { seq: n, event: n })
}

/// Recovery: the subscriber is up to date again and gets the next event.
fn recovered(hub: &mut Hub<u64>, id: SubId) {
    while hub.poll(id).is_some() {}
    let n = publish(hub);
    assert_eq!(hub.poll(id), event(n));
    assert_eq!(hub.poll(id), None);
}

#[test]
fn a_subscriber_that_never_polls_does_not_slow_the_others() {
    for overflow in BOTH {
        let mut hub = hub();
        let (stuck, keen) = (sub(&mut hub, overflow), sub(&mut hub, overflow));
        for n in 1..=1_000 {
            assert_eq!(publish(&mut hub), n);
            assert_eq!(hub.poll(keen), event(n));
        }
        let lagged = Some(Delivery::Lagged { missed: 996 });
        match overflow {
            Overflow::DropOldest => {
                assert_eq!(hub.poll(stuck), lagged);
                for n in 997..=1_000 {
                    assert_eq!(hub.poll(stuck), event(n));
                }
            }
            Overflow::DropNewest => {
                for n in 1..=4 {
                    assert_eq!(hub.poll(stuck), event(n));
                }
                assert_eq!(hub.poll(stuck), lagged);
            }
        }
        recovered(&mut hub, stuck);
    }
}

/// `DropNewest` keeps refusing until the gap has been announced, even though
/// the subscriber has made room.
#[test]
fn a_burst_then_a_partial_drain() {
    let mut hub = hub();
    let id = sub(&mut hub, Overflow::DropNewest);
    for _ in 0..6 {
        publish(&mut hub);
    }
    assert_eq!(hub.poll(id), event(1));
    publish(&mut hub);
    for n in 2..=4 {
        assert_eq!(hub.poll(id), event(n));
    }
    assert_eq!(hub.poll(id), Some(Delivery::Lagged { missed: 3 }));
    recovered(&mut hub, id);
}

#[test]
fn unsubscribing_mid_stream() {
    for overflow in BOTH {
        let mut hub = hub();
        let (leaver, stayer) = (sub(&mut hub, overflow), sub(&mut hub, overflow));
        publish(&mut hub);
        publish(&mut hub);
        hub.unsubscribe(leaver);
        assert_eq!(hub.poll(leaver), None);
        assert_eq!(hub.poll(stayer), event(1));
        // The slot is reused; the old id stays dead and removes nobody.
        let again = sub(&mut hub, overflow);
        hub.unsubscribe(leaver);
        let n = publish(&mut hub);
        assert_eq!(hub.poll(leaver), None);
        assert_eq!(hub.poll(again), event(n));
        recovered(&mut hub, stayer);
    }
}

#[test]
fn subscribing_late() {
    let mut hub = hub();
    for _ in 0..10 {
        publish(&mut hub);
    }
    let id = sub(&mut hub, Overflow::DropOldest);
    assert_eq!(hub.poll(id), None, "no history is replayed");
    recovered(&mut hub, id);
}

#[test]
fn too_many_subscribers() {
    let mut hub = hub();
    let first = sub(&mut hub, Overflow::DropOldest);
    sub(&mut hub, Overflow::DropOldest);
    let o = SubscriptionOptions {
        capacity: 1,
        overflow: Overflow::DropOldest,
    };
    assert_eq!(hub.subscribe(o), Err(HubError::TooManySubscribers));
    hub.unsubscribe(first);
    let id = hub.subscribe(o).expect("a place came free");
    recovered(&mut hub, id);
}

/// Every way the injected sequence source can be wrong, one at a time: the
/// fault is absorbed, it is counted if the answer was refused, and the next
/// publications are numbered normally again.
#[test]
fn a_misbehaving_sequence_source() {
    use SeqFault::*;
    for (fault, want) in [
        (Repeat, 2),
        (Backwards(1), 2),
        (Zero, 2),
        (Jump(10), 12),
        (Max, 2),
        (Jump(u64::MAX - 4), 2),
    ] {
        let limits = HubLimits {
            max_subscribers: 1,
            max_capacity: 4,
        };
        let source = FaultySeqSource::new([None, Some(fault)]);
        let mut hub = Hub::with_source(limits, source);
        let options = SubscriptionOptions {
            capacity: 4,
            overflow: Overflow::DropOldest,
        };
        let id = hub.subscribe(options).expect("room");
        assert_eq!(hub.publish(0u64), 1);
        assert_eq!(hub.publish(1), want, "{fault:?}");
        let after = want + 1;
        assert_eq!(hub.publish(2), after, "{fault:?}");
        // A believed jump is not a refusal; everything else here is.
        let refused = u64::from(want != 12);
        assert_eq!(hub.source_faults(), refused, "{fault:?}");
        for (seq, event) in [(1, 0), (want, 1), (after, 2)] {
            assert_eq!(hub.poll(id), Some(Delivery::Event { seq, event }));
        }
        assert_eq!(hub.poll(id), None, "a hole in the numbers is not a loss");
    }
}

/// The ceiling itself is believed, one above it is not, and numbering goes on
/// strictly increasing from either.
#[test]
fn the_ceiling_is_the_last_number_a_source_can_reach() {
    let top = event_hub::MAX_SEQ_PROPOSAL;
    let limits = HubLimits {
        max_subscribers: 1,
        max_capacity: 1,
    };
    // `Jump(n)` proposes `last + 1 + n`; the first call has `last == 0`.
    let source = FaultySeqSource::new([Some(SeqFault::Jump(top - 1)), Some(SeqFault::Jump(5))]);
    let mut hub = Hub::with_source(limits, source);
    assert_eq!(hub.publish(0u64), top);
    assert_eq!(hub.publish(0), top + 1);
    assert_eq!(hub.publish(0), top + 2);
    assert_eq!(hub.source_faults(), 1);

    let source = FaultySeqSource::new([Some(SeqFault::Jump(top))]);
    let mut hub = Hub::with_source(limits, source);
    assert_eq!(hub.publish(0u64), 1);
    assert_eq!(hub.publish(0), 2);
    assert_eq!(hub.source_faults(), 1);
}
