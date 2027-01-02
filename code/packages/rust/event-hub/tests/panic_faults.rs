//! The hub runs two pieces of code that are not its own: the event's `Clone`
//! and `Drop`, and the injected sequence source. Each is made to panic here, at
//! every place it can, and then the same hub is shown working.
//!
//! The rule: a panic reaches the publisher, and **no subscriber loses an event
//! without being told**. For each one, delivered plus `missed` still equals the
//! number of publications that got a number.

use std::cell::Cell;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::rc::Rc;

use event_hub::{
    Delivery, Hub, HubLimits, HubTag, Overflow, Retained, SeqSource, SubId, SubscriptionOptions,
};

/// Set to `n` to make the `n`th call from now panic (0: never).
#[derive(Clone, Default)]
struct Fuse(Rc<Cell<u32>>);

impl Fuse {
    fn arm(&self, n: u32) {
        self.0.set(n);
    }
    fn burn(&self, what: &str) {
        match self.0.get() {
            0 => {}
            1 => {
                self.0.set(0);
                panic!("injected {what} panic");
            }
            n => self.0.set(n - 1),
        }
    }
}

/// An event whose copies and destructors can be made to panic.
struct Fragile {
    clones: Fuse,
    drops: Fuse,
}

impl Clone for Fragile {
    fn clone(&self) -> Self {
        self.clones.burn("clone");
        Fragile {
            clones: self.clones.clone(),
            drops: self.drops.clone(),
        }
    }
}

impl Drop for Fragile {
    fn drop(&mut self) {
        if !std::thread::panicking() {
            self.drops.burn("drop");
        }
    }
}

const OVERFLOWS: [Overflow; 2] = [Overflow::DropOldest, Overflow::DropNewest];

/// Three subscribers of one policy, with `before` events already published.
fn setup(overflow: Overflow, before: u64) -> (Hub<Fragile>, Vec<SubId>, Fuse, Fuse) {
    let mut hub = Hub::new(
        HubTag(1),
        HubLimits {
            max_subscribers: 3,
            max_capacity: 2,
        },
    );
    let options = SubscriptionOptions {
        capacity: 2,
        overflow,
    };
    let ids = (0..3).map(|_| hub.subscribe(options).unwrap()).collect();
    let (clones, drops) = (Fuse::default(), Fuse::default());
    for _ in 0..before {
        hub.publish(Fragile {
            clones: clones.clone(),
            drops: drops.clone(),
        });
    }
    (hub, ids, clones, drops)
}

/// Drains a subscriber, checking that every number is delivered or announced
/// missing exactly where it belongs.
fn accounted(hub: &mut Hub<Fragile>, id: SubId, context: &str) {
    let mut next = 1;
    while let Some(delivery) = hub.poll(id).unwrap() {
        match delivery {
            Delivery::Event { seq, .. } => {
                assert_eq!(seq, next, "{context}: a silent gap");
                next = seq + 1;
            }
            Delivery::Lagged { missed } => next += missed,
        }
    }
    assert_eq!(next, hub.last_seq() + 1, "{context}: a silent loss");
}

fn publish_expecting_panic(hub: &mut Hub<Fragile>, clones: &Fuse, drops: &Fuse) {
    let event = Fragile {
        clones: clones.clone(),
        drops: drops.clone(),
    };
    let outcome = catch_unwind(AssertUnwindSafe(|| hub.publish(event)));
    assert!(outcome.is_err(), "the fault did not fire");
}

fn recovers(hub: &mut Hub<Fragile>, ids: &[SubId], clones: &Fuse, drops: &Fuse) {
    let seq = hub.publish(Fragile {
        clones: clones.clone(),
        drops: drops.clone(),
    });
    for &id in ids {
        assert!(matches!(hub.poll(id).unwrap(), Some(Delivery::Event { seq: s, .. }) if s == seq));
        assert!(hub.poll(id).unwrap().is_none());
    }
}

#[test]
fn a_panicking_clone_loses_nothing_silently() {
    for overflow in OVERFLOWS {
        // Rings empty, part full: every subscriber clones.
        for before in [0, 1, 2] {
            // A full DropNewest ring never clones.
            if overflow == Overflow::DropNewest && before == 2 {
                continue;
            }
            for victim in 1..=3 {
                let context = format!("{overflow:?}, {before} before, clone {victim}");
                let (mut hub, ids, clones, drops) = setup(overflow, before);
                clones.arm(victim);
                publish_expecting_panic(&mut hub, &clones, &drops);
                assert_eq!(hub.last_seq(), before + 1, "{context}");
                for &id in &ids {
                    accounted(&mut hub, id, &context);
                }
                recovers(&mut hub, &ids, &clones, &drops);
            }
        }
    }
}

#[test]
fn a_panicking_drop_of_a_discarded_event_loses_nothing_silently() {
    // Full DropOldest rings: each publish drops one old copy per subscriber
    // (then the publisher's own event, which is the fourth drop).
    for victim in 1..=4 {
        let context = format!("drop {victim}");
        let (mut hub, ids, clones, drops) = setup(Overflow::DropOldest, 2);
        drops.arm(victim);
        publish_expecting_panic(&mut hub, &clones, &drops);
        for &id in &ids {
            accounted(&mut hub, id, &context);
        }
        recovers(&mut hub, &ids, &clones, &drops);
    }
}

/// A source that panics once, on its second call.
struct Flaky(u32);

impl SeqSource for Flaky {
    fn next_seq(&mut self, last: u64) -> u64 {
        self.0 += 1;
        assert!(self.0 != 2, "injected source panic");
        last + 1
    }
}

#[test]
fn a_panicking_source_publishes_nothing() {
    let limits = HubLimits {
        max_subscribers: 1,
        max_capacity: 2,
    };
    let mut hub = Hub::with_source(HubTag(1), limits, Flaky(0));
    let id = hub
        .subscribe(SubscriptionOptions {
            capacity: 2,
            overflow: Overflow::DropOldest,
        })
        .unwrap();
    assert_eq!(hub.publish(1u8), 1);
    assert!(catch_unwind(AssertUnwindSafe(|| hub.publish(2))).is_err());
    assert_eq!(hub.last_seq(), 1, "no number was used");
    assert_eq!(hub.publish(3), 2);
    assert_eq!(
        hub.poll(id).unwrap(),
        Some(Delivery::Event { seq: 1, event: 1 })
    );
    assert_eq!(
        hub.poll(id).unwrap(),
        Some(Delivery::Event { seq: 2, event: 3 })
    );
    assert_eq!(hub.poll(id).unwrap(), None);
}

/// The abandoned walk also crosses places nobody holds.
#[test]
fn a_panic_with_a_vacant_place_still_tells_the_rest() {
    for overflow in OVERFLOWS {
        let (mut hub, ids, clones, drops) = setup(overflow, 1);
        hub.unsubscribe(ids[1]).unwrap();
        clones.arm(1);
        publish_expecting_panic(&mut hub, &clones, &drops);
        for id in [ids[0], ids[2]] {
            accounted(&mut hub, id, &format!("{overflow:?}"));
        }
        assert!(hub.poll(ids[1]).unwrap().is_none());
        recovers(&mut hub, &[ids[0], ids[2]], &clones, &drops);
    }
}

/// An addition to a running total, whose copy can be made to panic.
struct Add(u32, Fuse);

impl Clone for Add {
    fn clone(&self) -> Self {
        self.1.burn("clone");
        Add(self.0, self.1.clone())
    }
}

/// A publisher that catches a panicking publish has not reached its
/// `Retained::set`. Its subscriber is told `Lagged`, reads the old state and
/// never learns of the event, unless the publisher sets the state at
/// `last_seq` before anyone polls or publishes again.
#[test]
fn after_a_caught_panic_the_publisher_must_set_the_state() {
    for repair in [false, true] {
        let mut hub: Hub<Add> = Hub::new(
            HubTag(1),
            HubLimits {
                max_subscribers: 1,
                max_capacity: 4,
            },
        );
        let id = hub
            .subscribe(SubscriptionOptions {
                capacity: 4,
                overflow: Overflow::DropOldest,
            })
            .unwrap();
        let fuse = Fuse::default();
        let mut state: Retained<u32> = Retained::new();
        let seq = hub.publish(Add(1, fuse.clone()));
        state.set(seq, 1);

        let before = hub.last_seq();
        fuse.arm(1);
        let event = Add(10, fuse.clone());
        assert!(catch_unwind(AssertUnwindSafe(|| hub.publish(event))).is_err());
        assert!(hub.last_seq() > before, "the event was published");
        if repair {
            state.set(hub.last_seq(), 11);
        }

        let (mut upto, mut seen) = (0, 0);
        while let Some(delivery) = hub.poll(id).unwrap() {
            match delivery {
                Delivery::Event { seq, .. } if seq <= upto => {}
                Delivery::Event { event, .. } => seen += event.0,
                Delivery::Lagged { .. } => {
                    (upto, seen) = state.get().map(|(seq, s)| (seq, *s)).unwrap();
                }
            }
        }
        assert_eq!(seen, if repair { 11 } else { 1 });
    }
}
