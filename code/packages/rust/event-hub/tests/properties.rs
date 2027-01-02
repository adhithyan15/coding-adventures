//! EH-P1 to EH-P8 of EVT00.
//!
//! Each property runs random scripts against the hub as shipped, and must
//! pass. To show that the property can fail at all, the same scripts then run
//! against a *mutant*: a wrapper, defined here and nowhere else, that puts one
//! bug between the hub and the observer. The hub itself has no way to misbehave
//! on request (see `no_test_hooks.rs`).
//!
//! ```text
//!   scripts ──▶ Hub ─────────────────▶ oracle   must pass
//!   scripts ──▶ Mutant { Hub + bug } ─▶ oracle   must find a counterexample
//! ```

use std::collections::VecDeque;

use coding_adventures_test_bootstrap::pbt::{check_property, PbtOptions};
use coding_adventures_test_bootstrap::prng::SplitMix64;
use coding_adventures_test_bootstrap::verdict::Verdict;

use event_hub::{
    Delivery, FaultySeqSource, Hub, HubError, HubLimits, HubTag, Overflow, Retained, SeqFault,
    SeqSource, SubId, SubscriptionOptions,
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

/// What the oracles need from a hub, so that a mutant can stand in for one.
trait Bus {
    fn subscribe(&mut self, o: SubscriptionOptions) -> Result<SubId, HubError>;
    fn unsubscribe(&mut self, id: SubId);
    fn publish(&mut self, event: u64) -> u64;
    fn poll(&mut self, id: SubId) -> Option<Delivery<u64>>;
    fn last_seq(&self) -> u64;
}

impl Bus for Hub<u64> {
    fn subscribe(&mut self, o: SubscriptionOptions) -> Result<SubId, HubError> {
        Hub::subscribe(self, o)
    }
    fn unsubscribe(&mut self, id: SubId) {
        Hub::unsubscribe(self, id).expect("own id")
    }
    fn publish(&mut self, event: u64) -> u64 {
        Hub::publish(self, event)
    }
    fn poll(&mut self, id: SubId) -> Option<Delivery<u64>> {
        Hub::poll(self, id).expect("own id")
    }
    fn last_seq(&self) -> u64 {
        Hub::last_seq(self)
    }
}

/// The bugs, one per property.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Bug {
    /// Event number 2 is never handed out.
    SkipOne,
    /// Every gap is reported as a gap of one.
    MiscountDrop,
    /// After a gap the newest waiting event comes first.
    NewestFirst,
    /// The note about a gap arrives one event late.
    LateMarker,
    /// A stale id reads whoever holds its place now.
    IgnoreGeneration,
    /// Rings are eight events larger than asked for.
    UnboundedRing,
}

/// The real hub with one [`Bug`] in front of it.
struct Mutant {
    hub: Hub<u64>,
    bug: Bug,
    /// Deliveries taken from the hub early, per subscription.
    early: Vec<(SubId, VecDeque<Delivery<u64>>)>,
    /// Who holds each place, mirroring the hub's "lowest free place first".
    places: Vec<Option<SubId>>,
    /// Every id ever issued and the place it was given.
    issued: Vec<(SubId, usize)>,
}

impl Mutant {
    fn new(limits: HubLimits, bug: Bug) -> Self {
        let max_capacity = limits.max_capacity + 8;
        Mutant {
            hub: Hub::new(
                HubTag(1),
                HubLimits {
                    max_capacity,
                    ..limits
                },
            ),
            bug,
            early: Vec::new(),
            places: Vec::new(),
            issued: Vec::new(),
        }
    }

    fn queue(&mut self, id: SubId) -> &mut VecDeque<Delivery<u64>> {
        let at = self.early.iter().position(|(held, _)| *held == id);
        let at = at.unwrap_or_else(|| {
            self.early.push((id, VecDeque::new()));
            self.early.len() - 1
        });
        &mut self.early[at].1
    }
}

impl Bus for Mutant {
    fn subscribe(&mut self, mut o: SubscriptionOptions) -> Result<SubId, HubError> {
        if self.bug == Bug::UnboundedRing {
            o.capacity += 8;
        }
        let id = self.hub.subscribe(o)?;
        let free = self.places.iter().position(Option::is_none);
        let place = free.unwrap_or(self.places.len());
        if free.is_none() {
            self.places.push(None);
        }
        self.places[place] = Some(id);
        self.issued.push((id, place));
        Ok(id)
    }

    fn unsubscribe(&mut self, id: SubId) {
        self.hub.unsubscribe(id).unwrap();
        for place in &mut self.places {
            if *place == Some(id) {
                *place = None;
            }
        }
    }

    fn publish(&mut self, event: u64) -> u64 {
        self.hub.publish(event)
    }

    fn poll(&mut self, mut id: SubId) -> Option<Delivery<u64>> {
        if self.bug == Bug::IgnoreGeneration {
            let place = self.issued.iter().find(|(held, _)| *held == id);
            if let Some(now) = place.and_then(|&(_, p)| self.places[p]) {
                id = now;
            }
        }
        if let Some(delivery) = self.queue(id).pop_front() {
            return Some(delivery);
        }
        let got = self.hub.poll(id).unwrap()?;
        match (self.bug, got) {
            (Bug::SkipOne, Delivery::Event { seq: 2, .. }) => self.hub.poll(id).unwrap(),
            (Bug::MiscountDrop, Delivery::Lagged { .. }) => Some(Delivery::Lagged { missed: 1 }),
            (Bug::NewestFirst, Delivery::Lagged { missed }) => {
                let mut waiting = Vec::new();
                while let Some(d) = self.hub.poll(id).unwrap() {
                    waiting.push(d);
                }
                self.queue(id).extend(waiting.into_iter().rev());
                Some(Delivery::Lagged { missed })
            }
            (Bug::LateMarker, Delivery::Lagged { missed }) => match self.hub.poll(id).unwrap() {
                Some(next) => {
                    self.queue(id).push_back(Delivery::Lagged { missed });
                    Some(next)
                }
                None => Some(Delivery::Lagged { missed }),
            },
            (_, got) => Some(got),
        }
    }

    fn last_seq(&self) -> u64 {
        self.hub.last_seq()
    }
}

fn take(hub: &mut dyn Bus, w: &mut Watch, faults: &mut Faults) -> bool {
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

/// The hub as shipped, or a mutant of it.
fn bus(limits: HubLimits, bug: Option<Bug>) -> Box<dyn Bus> {
    match bug {
        None => Box::new(Hub::<u64>::new(HubTag(1), limits)),
        Some(bug) => Box::new(Mutant::new(limits, bug)),
    }
}

fn run(ops: &[Op], bug: Option<Bug>) -> Faults {
    let limits = HubLimits {
        max_subscribers: 3,
        max_capacity: 3,
    };
    let mut hub = bus(limits, bug);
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
                        take(hub.as_mut(), w, &mut faults);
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
            if !take(hub.as_mut(), w, &mut faults) {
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

/// A mutant counts as caught only by a real counterexample: a run that merely
/// panicked or evaluated nothing shows nothing.
fn assert_killed(verdict: Verdict) {
    assert!(
        matches!(
            verdict,
            Verdict::Fail {
                failure_id: "property-counterexample",
                ..
            }
        ),
        "the mutant survived or the check broke: {verdict:?}"
    );
}

/// The property holds for the hub as built and fails for the mutant.
fn holds_and_kills(mutant: Bug, broken: fn(&Faults) -> bool) {
    let sound = check(script, move |ops| !broken(&run(ops, None)));
    assert!(matches!(sound, Verdict::Pass), "{sound:?}");
    assert_killed(check(script, move |ops| !broken(&run(ops, Some(mutant)))));
}

/// EH-P1: a subscriber that keeps up gets every event, once, in order.
#[test]
fn eh_p1_keeping_up_loses_nothing() {
    let gen = |rng: &mut SplitMix64| (1 + rng.bounded(3) as u16, 1 + rng.bounded(40));
    let keeps_up = |bug: Option<Bug>, capacity: u16, events: u64| {
        let limits = HubLimits {
            max_subscribers: 1,
            max_capacity: 3,
        };
        let mut hub = bus(limits, bug);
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
    let sound = check(gen, move |&(c, n)| keeps_up(None, c, n));
    assert!(matches!(sound, Verdict::Pass), "{sound:?}");
    assert_killed(check(gen, move |&(c, n)| {
        keeps_up(Some(Bug::SkipOne), c, n)
    }));
}

#[test]
fn eh_p2_delivered_plus_missed_is_published() {
    holds_and_kills(Bug::MiscountDrop, |f| f.accounting);
}

#[test]
fn eh_p3_sequence_numbers_increase() {
    holds_and_kills(Bug::NewestFirst, |f| f.order);
}

#[test]
fn eh_p4_lagged_appears_at_the_gap() {
    holds_and_kills(Bug::LateMarker, |f| f.gap);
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
        let mut hub: Hub<u64> = Hub::new(
            HubTag(1),
            HubLimits {
                max_subscribers: 1,
                max_capacity: 3,
            },
        );
        let mut retained: Retained<u64> = Retained::new();
        // The state is the sum of all events, so a repeat or a loss shows.
        let mut total = 0;
        let mut publish = |hub: &mut Hub<u64>, retained: &mut Retained<u64>| {
            let event = 1 + hub.last_seq();
            total += event;
            let seq = hub.publish(event);
            // The mutant stamps the state one event early.
            retained.set(seq - u64::from(early), total);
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
        while let Some(d) = hub.poll(id).unwrap() {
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
    assert_killed(check(gen, move |c| converges(true, c)));
}

#[test]
fn eh_p6_a_stale_id_reads_nothing() {
    holds_and_kills(Bug::IgnoreGeneration, |f| f.stale_read);
}

#[test]
fn eh_p7_no_ring_outgrows_its_capacity() {
    holds_and_kills(Bug::UnboundedRing, |f| f.over_capacity);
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

/// How a numbering turns the source's proposal into the number used.
#[derive(Clone, Copy, Debug)]
enum Numbering {
    /// The hub's own rule.
    Hub,
    /// Mutant: believe the source outright.
    TrustSource,
    /// Mutant: believe any forward answer, however large (the bug this crate
    /// once had).
    NoCeiling,
}

/// Publishes a script of source faults and says whether numbers only rose and
/// every event arrived under its number.
fn increases(numbering: Numbering, script: &[u64]) -> bool {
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
    let options = SubscriptionOptions {
        capacity: 1,
        overflow: Overflow::DropOldest,
    };
    let source = FaultySeqSource::new(faults);
    // The real hub takes the source. A mutant keeps it to itself and relabels
    // what a plain hub delivers.
    let (mut real, mut mutant) = match numbering {
        Numbering::Hub => (Some(Hub::with_source(HubTag(1), limits, source)), None),
        _ => (None, Some((Hub::<u64>::new(HubTag(1), limits), source))),
    };
    let id = match (&mut real, &mut mutant) {
        (Some(hub), _) => hub.subscribe(options),
        (_, Some((hub, _))) => hub.subscribe(options),
        _ => unreachable!("one of the two exists"),
    }
    .expect("room");
    let mut last = 0;
    script.iter().all(|&n| {
        let (seq, got) = match (&mut real, &mut mutant) {
            (Some(hub), _) => (hub.publish(n), hub.poll(id).unwrap()),
            (_, Some((hub, source))) => {
                let proposed = source.next_seq(last);
                let seq = match numbering {
                    Numbering::NoCeiling if proposed <= last => last.saturating_add(1),
                    _ => proposed,
                };
                hub.publish(n);
                let got = hub.poll(id).unwrap().map(|d| match d {
                    Delivery::Event { event, .. } => Delivery::Event { seq, event },
                    lagged => lagged,
                });
                (seq, got)
            }
            _ => unreachable!("one of the two exists"),
        };
        let fine = seq > last && got == Some(Delivery::Event { seq, event: n });
        last = seq;
        fine
    })
}

/// EH-P8: whatever the source proposes, the largest number included, numbers
/// strictly increase and every event still arrives.
#[test]
fn eh_p8_a_bad_source_cannot_reorder() {
    let gen = |rng: &mut SplitMix64| -> Vec<u64> {
        (0..1 + rng.bounded(20)).map(|_| rng.bounded(10)).collect()
    };
    let sound = check(gen, |s| increases(Numbering::Hub, s));
    assert!(matches!(sound, Verdict::Pass), "{sound:?}");
    assert_killed(check(gen, |s| increases(Numbering::TrustSource, s)));
    assert_killed(check(gen, |s| increases(Numbering::NoCeiling, s)));
}
