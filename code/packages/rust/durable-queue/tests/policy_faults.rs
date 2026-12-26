//! Faults in the injected ordering policy: one that panics while the queue is
//! being indexed, and one whose re-ranking never finishes.

mod support;

use std::cell::Cell;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::rc::Rc;

use durable_queue::*;
use record_log::{LogError, MemoryMedium};
use schedule_policy::{ItemOrder, Rank, Ranked};
use support::*;

/// What the policy does next.
#[derive(Clone, Copy, PartialEq)]
enum Mood {
    Sound,
    PanicOnRank,
}

struct Moody(Rc<Cell<Mood>>);

impl OrderingPolicy for Moody {
    fn rank(&self, item: &ItemOrder, now: WallSecs) -> Ranked {
        assert!(self.0.get() != Mood::PanicOnRank, "injected");
        // Wants to be ranked again at 200.
        let _ = item;
        Ranked {
            rank: Rank(0),
            changes_at: (now < WallSecs(200)).then_some(WallSecs(200)),
        }
    }
}

struct Injected(Rc<Cell<Mood>>);

impl TopicPolicies for Injected {
    fn settings(&self, topic: &TopicId) -> TopicSettings {
        Plain.settings(topic)
    }
    fn policy(&self, _: &TopicId) -> Box<dyn OrderingPolicy> {
        Box::new(Moody(self.0.clone()))
    }
}

struct Wall(Rc<Cell<u64>>);

impl TimeSource for Wall {
    fn mono(&mut self) -> Ticks {
        Ticks(0)
    }
    fn wall(&mut self) -> Option<WallSecs> {
        Some(WallSecs(self.0.get()))
    }
}

fn open<'a>(
    medium: &'a mut MemoryMedium,
    mood: &Rc<Cell<Mood>>,
    wall: &Rc<Cell<u64>>,
) -> Q<&'a mut MemoryMedium> {
    let policies = Box::new(Injected(mood.clone()));
    let time = Box::new(Wall(wall.clone()));
    Queue::open(medium, LIMITS, config(), policies, time, &mut Nonces)
        .unwrap()
        .0
}

/// The record is durable but the index was left half built: the queue must not
/// go on quietly leaving that message out. Reopening recovers it.
#[test]
fn a_policy_that_panics_while_indexing_poisons_the_queue() {
    let (mood, wall) = (Rc::new(Cell::new(Mood::Sound)), Rc::new(Cell::new(100)));
    let mut medium = MemoryMedium::new(GEOMETRY);
    let mut q = open(&mut medium, &mood, &wall);
    q.subscribe(&topic(), &reader()).unwrap();
    mood.set(Mood::PanicOnRank);
    assert!(catch_unwind(AssertUnwindSafe(|| try_publish(&mut q, 1))).is_err());
    mood.set(Mood::Sound);
    assert_eq!(
        try_publish(&mut q, 2),
        Err(QueueError::Log(LogError::Poisoned))
    );
    drop(q);
    let mut q = open(&mut medium, &mood, &wall);
    assert!(matches!(claim(&mut q), Claim::Message(_)));
}

/// A re-ranking that panics twice is set aside by the index. The message is
/// still offered, and the queue names it.
#[test]
fn a_message_whose_reranking_never_finishes_is_named_and_still_offered() {
    let (mood, wall) = (Rc::new(Cell::new(Mood::Sound)), Rc::new(Cell::new(100)));
    let mut medium = MemoryMedium::new(GEOMETRY);
    let mut q = open(&mut medium, &mood, &wall);
    q.subscribe(&topic(), &reader()).unwrap();
    let id = publish(&mut q, 1);
    assert_eq!(q.stuck(&topic(), &reader()), None);
    wall.set(200);
    mood.set(Mood::PanicOnRank);
    for _ in 0..2 {
        assert!(catch_unwind(AssertUnwindSafe(|| claim(&mut q))).is_err());
    }
    // A claim that accepts nothing, to look before the message is taken.
    let none = |_: &MessageView| false;
    let options = ClaimOptions {
        accept: Some(&none),
        ..ClaimOptions::default()
    };
    let refused = q.claim_next(&topic(), &reader(), &options);
    assert!(matches!(refused, Ok(Claim::NoneEligible { .. })));
    assert_eq!(q.stuck(&topic(), &reader()), Some(id));
    let got = claim(&mut q);
    assert!(matches!(got, Claim::Message(c) if c.view.id == id));
    assert_eq!(
        q.stuck(&topic(), &SubscriptionId::new(b"none").unwrap()),
        None
    );
}
