//! EH-P1 to EH-P7 of EVT00.
//!
//! Each property runs random scripts and must pass with [`Switches::SOUND`]
//! and fail with the one switch that brings back the bug it is there to catch.

extern crate std;

use std::vec::Vec;

use coding_adventures_test_bootstrap::pbt::{check_property, PbtOptions};
use coding_adventures_test_bootstrap::prng::SplitMix64;
use coding_adventures_test_bootstrap::verdict::Verdict;

use crate::hub::Switches;
use crate::{
    Delivery, FaultySeqSource, Hub, HubLimits, Overflow, Retained, SeqFault, SubId,
    SubscriptionOptions,
};

const SEED: u64 = 0xE0E0_0001;
const CASES: usize = if cfg!(debug_assertions) { 500 } else { 5_000 };

#[derive(Clone, Copy, Debug)]
enum Op {
    Subscribe(u16, Overflow),
    Unsubscribe(usize),
    Publish,
    Poll(usize),
}

fn script(rng: &mut SplitMix64) -> Vec<Op> {
    (0..rng.bounded(60))
        .map(|_| match rng.bounded(10) {
            0 => Op::Subscribe(
                1 + rng.bounded(3) as u16,
                if rng.bounded(2) == 0 {
                    Overflow::DropOldest
                } else {
                    Overflow::DropNewest
                },
            ),
            1 => Op::Unsubscribe(rng.bounded(4) as usize),
            2..=6 => Op::Publish,
            _ => Op::Poll(rng.bounded(4) as usize),
        })
        .collect()
}

/// What an observer outside the hub knows about one subscription.
struct Watch {
    id: SubId,
    capacity: u16,
    live: bool,
    /// `last_seq` when it subscribed.
    start: u64,
    /// The sequence number that must come next.
    next: u64,
    delivered: u64,
    missed: u64,
    last: u64,
    /// Events seen since the previous time the subscriber was up to date.
    held: u64,
}

/// What a run saw go wrong; each property looks at its own field.
#[derive(Default)]
struct Faults {
    accounting: bool,
    order: bool,
    gap: bool,
    stale_read: bool,
    over_capacity: bool,
}

fn take(hub: &mut Hub<u64>, w: &mut Watch, faults: &mut Faults) -> bool {
    match hub.poll(w.id) {
        Some(Delivery::Event { seq, event }) => {
            faults.order |= seq <= w.last;
            faults.gap |= seq != w.next || event != seq;
            w.last = seq;
            w.next = seq + 1;
            w.delivered += 1;
            w.held += 1;
            true
        }
        Some(Delivery::Lagged { missed }) => {
            faults.gap |= missed == 0;
            w.next += missed;
            w.missed += missed;
            true
        }
        None => false,
    }
}

fn run(ops: &[Op], switches: Switches) -> Faults {
    let limits = HubLimits {
        max_subscribers: 3,
        max_capacity: 3,
    };
    let mut hub: Hub<u64> = Hub::with_switches(limits, switches);
    let mut subs: Vec<Watch> = Vec::new();
    let mut faults = Faults::default();
    for &op in ops {
        match op {
            Op::Subscribe(capacity, overflow) => {
                let options = SubscriptionOptions { capacity, overflow };
                if let Ok(id) = hub.subscribe(options) {
                    let start = hub.last_seq();
                    subs.push(Watch {
                        id,
                        capacity,
                        live: true,
                        start,
                        next: start + 1,
                        delivered: 0,
                        missed: 0,
                        last: 0,
                        held: 0,
                    });
                }
            }
            Op::Unsubscribe(i) => {
                if let Some(w) = subs.get_mut(i) {
                    hub.unsubscribe(w.id);
                    w.live = false;
                }
            }
            Op::Publish => {
                let next = hub.last_seq() + 1;
                hub.publish(next);
            }
            Op::Poll(i) => {
                if let Some(w) = subs.get_mut(i) {
                    if w.live {
                        take(&mut hub, w, &mut faults);
                    } else {
                        faults.stale_read |= hub.poll(w.id).is_some();
                    }
                }
            }
        }
    }
    for w in subs.iter_mut().filter(|w| w.live) {
        // What is still waiting can never exceed the ring.
        let before = w.delivered;
        for _ in 0..200 {
            if !take(&mut hub, w, &mut faults) {
                break;
            }
        }
        faults.over_capacity |= w.delivered - before > u64::from(w.capacity);
        faults.accounting |= w.delivered + w.missed != hub.last_seq() - w.start;
    }
    faults
}

fn check<T, P>(gen: impl Fn(&mut SplitMix64) -> T, prop: P) -> Verdict
where
    T: std::fmt::Debug + Clone + 'static,
    P: Fn(&T) -> bool + std::panic::RefUnwindSafe,
{
    let options = PbtOptions {
        num_tests: CASES,
        max_retries: 100,
        max_shrink_steps: 100,
        is_ci: true,
    };
    check_property(SEED, &options, |rng| Ok(gen(rng)), prop, |v, _| (v, 0))
}

/// The property holds for the hub as built and fails for the mutant.
fn holds_and_kills(mutant: Switches, broken: fn(&Faults) -> bool) {
    let sound = check(script, move |ops| !broken(&run(ops, Switches::SOUND)));
    assert!(matches!(sound, Verdict::Pass), "{sound:?}");
    let killed = check(script, move |ops| !broken(&run(ops, mutant)));
    assert!(!matches!(killed, Verdict::Pass), "the mutant survived");
}

/// EH-P1: a subscriber that keeps up gets every event, once, in order.
#[test]
fn eh_p1_keeping_up_loses_nothing() {
    let gen = |rng: &mut SplitMix64| (1 + rng.bounded(3) as u16, 1 + rng.bounded(40));
    let keeps_up = |switches: Switches, capacity: u16, events: u64| {
        let limits = HubLimits {
            max_subscribers: 1,
            max_capacity: 3,
        };
        let mut hub: Hub<u64> = Hub::with_switches(limits, switches);
        let options = SubscriptionOptions {
            capacity,
            overflow: Overflow::DropOldest,
        };
        let id = hub.subscribe(options).unwrap();
        (1..=events).all(|n| {
            hub.publish(n);
            hub.poll(id) == Some(Delivery::Event { seq: n, event: n }) && hub.poll(id).is_none()
        })
    };
    let sound = check(gen, move |&(c, n)| keeps_up(Switches::SOUND, c, n));
    assert!(matches!(sound, Verdict::Pass), "{sound:?}");
    let mutant = Switches {
        skip_one: true,
        ..Switches::SOUND
    };
    let killed = check(gen, move |&(c, n)| keeps_up(mutant, c, n));
    assert!(!matches!(killed, Verdict::Pass), "the mutant survived");
}

#[test]
fn eh_p2_delivered_plus_missed_is_published() {
    holds_and_kills(
        Switches {
            miscount_drop: true,
            ..Switches::SOUND
        },
        |f| f.accounting,
    );
}

#[test]
fn eh_p3_sequence_numbers_increase() {
    holds_and_kills(
        Switches {
            newest_to_front: true,
            ..Switches::SOUND
        },
        |f| f.order,
    );
}

#[test]
fn eh_p4_lagged_appears_at_the_gap() {
    holds_and_kills(
        Switches {
            marker_at_wrong_end: true,
            ..Switches::SOUND
        },
        |f| f.gap,
    );
}

/// EH-P5: subscribe, read the retained state, then apply the events it does
/// not cover: the result equals folding every event.
#[test]
fn eh_p5_retained_state_plus_later_events_is_everything() {
    // (publications before subscribing, after it, capacity, newest dropped?)
    let gen = |rng: &mut SplitMix64| {
        (
            rng.bounded(5),
            rng.bounded(8),
            1 + rng.bounded(3) as u16,
            rng.bounded(2) == 0,
        )
    };
    let converges = |early: bool, &(before, after, capacity, newest): &(u64, u64, u16, bool)| {
        let mut hub: Hub<u64> = Hub::new(HubLimits {
            max_subscribers: 1,
            max_capacity: 3,
        });
        let mut retained: Retained<u64> = Retained::new();
        retained.stamp_one_early = early;
        // The state is the sum of all events, so a repeat or a loss shows.
        let mut total = 0;
        let mut publish = |hub: &mut Hub<u64>, retained: &mut Retained<u64>| {
            let event = 1 + hub.last_seq();
            total += event;
            let seq = hub.publish(event);
            retained.set(seq, total);
            total
        };
        for _ in 0..before {
            publish(&mut hub, &mut retained);
        }
        let overflow = if newest {
            Overflow::DropNewest
        } else {
            Overflow::DropOldest
        };
        let id = hub
            .subscribe(SubscriptionOptions { capacity, overflow })
            .unwrap();
        let mut truth = retained.get().map_or(0, |(_, s)| *s);
        // Publications between subscribing and reading the snapshot.
        for _ in 0..after {
            truth = publish(&mut hub, &mut retained);
        }
        let mut seen = retained.get().map_or(0, |(_, s)| *s);
        let mut snapshot = retained.get().map_or(0, |(seq, _)| seq);
        // And some after it.
        for _ in 0..after / 2 {
            truth = publish(&mut hub, &mut retained);
        }
        while let Some(d) = hub.poll(id) {
            match d {
                Delivery::Event { seq, event } if seq > snapshot => seen += event,
                Delivery::Event { .. } => {}
                Delivery::Lagged { .. } => {
                    let (seq, state) = retained.get().expect("something was published");
                    seen = *state;
                    snapshot = seq;
                }
            }
        }
        seen == truth
    };
    let sound = check(gen, move |c| converges(false, c));
    assert!(matches!(sound, Verdict::Pass), "{sound:?}");
    let killed = check(gen, move |c| converges(true, c));
    assert!(!matches!(killed, Verdict::Pass), "the mutant survived");
}

#[test]
fn eh_p6_a_stale_id_reads_nothing() {
    holds_and_kills(
        Switches {
            ignore_generation: true,
            ..Switches::SOUND
        },
        |f| f.stale_read,
    );
}

#[test]
fn eh_p7_no_ring_outgrows_its_capacity() {
    holds_and_kills(
        Switches {
            unbounded_ring: true,
            ..Switches::SOUND
        },
        |f| f.over_capacity,
    );
}

#[test]
fn an_older_state_is_ignored_and_covers_follows_the_stamp() {
    let mut r: Retained<u8> = Retained::default();
    assert_eq!(r.get(), None);
    assert!(!r.covers(0));
    r.set(5, 1);
    r.set(4, 2);
    assert_eq!(r.get(), Some((5, &1)));
    r.set(5, 3);
    assert_eq!(r.get(), Some((5, &3)));
    assert!(r.covers(5) && !r.covers(6));
}

/// EH-P8: whatever the source proposes, the largest number included, numbers
/// strictly increase and every event still arrives.
#[test]
fn eh_p8_a_bad_source_cannot_reorder() {
    let gen = |rng: &mut SplitMix64| -> Vec<u64> {
        (0..1 + rng.bounded(20)).map(|_| rng.bounded(10)).collect()
    };
    let increases = |switches: Switches, script: &Vec<u64>| {
        let faults = script.iter().map(|&n| match n {
            0 => Some(SeqFault::Repeat),
            1 => Some(SeqFault::Backwards(3)),
            2 => Some(SeqFault::Jump(5)),
            3 => Some(SeqFault::Zero),
            4 => Some(SeqFault::Max),
            5 => Some(SeqFault::Jump(u64::MAX - 4)),
            _ => None,
        });
        let limits = HubLimits {
            max_subscribers: 1,
            max_capacity: 1,
        };
        let mut hub = Hub::build(limits, FaultySeqSource::new(faults), switches);
        let options = SubscriptionOptions {
            capacity: 1,
            overflow: Overflow::DropOldest,
        };
        let id = hub.subscribe(options).unwrap();
        let mut last = 0;
        script.iter().all(|&n| {
            let seq = hub.publish(n);
            let fine = seq > last && hub.poll(id) == Some(Delivery::Event { seq, event: n });
            last = seq;
            fine
        })
    };
    let sound = check(gen, move |s| increases(Switches::SOUND, s));
    assert!(matches!(sound, Verdict::Pass), "{sound:?}");
    // Two bugs: believing the source outright, and (the one this crate once
    // had) believing any forward answer, however large.
    for mutant in [
        Switches {
            trust_source: true,
            ..Switches::SOUND
        },
        Switches {
            no_ceiling: true,
            ..Switches::SOUND
        },
    ] {
        let killed = check(gen, move |s| increases(mutant, s));
        assert!(!matches!(killed, Verdict::Pass), "the mutant survived");
    }
}
