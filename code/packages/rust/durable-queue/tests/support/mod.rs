//! The smallest queue the recovery tests need: one topic, one reader, hand-moved
//! clocks, and the two ways of opening a medium.

#![allow(dead_code)]

use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

use durable_queue::*;
use record_log::{
    Entry, Geometry, Log, LogError, LogLimits, LogMedium, MemoryMedium, Position, RecordSource,
    Recovery,
};

pub const GEOMETRY: Geometry = Geometry {
    segments: 25,
    segment_bytes: 1024,
    erased: 0xFF,
    write_unit: 1,
};

pub const LIMITS: LogLimits = LogLimits {
    max_record: 600,
    reserve_segments: 10,
};

pub fn config() -> QueueConfig {
    QueueConfig {
        max_messages: 6,
        max_topics: 1,
        max_subscriptions: 1,
        max_compact_keys: 2,
        max_meta: 4,
        max_payload: 32,
        lease: Some(Duration::from_secs(30)),
        retention: Retention {
            max_entries: 12,
            max_completed: 6,
            max_age: None,
            min_age: None,
        },
        history: 4,
    }
}

/// Monotonic microseconds and wall seconds, moved by hand.
#[derive(Clone)]
pub struct Hand(pub Rc<Cell<u64>>, pub Rc<Cell<u64>>);

impl Default for Hand {
    fn default() -> Self {
        Hand(Rc::default(), Rc::new(Cell::new(100)))
    }
}

impl TimeSource for Hand {
    fn mono(&mut self) -> Ticks {
        Ticks(self.0.get())
    }
    fn wall(&mut self) -> Option<WallSecs> {
        Some(WallSecs(self.1.get()))
    }
}

/// Fake incarnation numbers: never the same twice in one test process.
pub struct Nonces;

impl NonceSource for Nonces {
    fn nonce(&mut self) -> Option<u64> {
        use std::sync::atomic::{AtomicU64, Ordering};
        static NEXT: AtomicU64 = AtomicU64::new(1);
        Some(NEXT.fetch_add(1, Ordering::Relaxed))
    }
}

/// Message `number`, to be read through [`now`]: every queue's ids carry its
/// incarnation.
pub fn first(number: u64) -> MessageId {
    MessageId {
        number,
        incarnation: 0,
    }
}

/// The id the queue uses now for a message an earlier life was told about.
pub fn now<S: record_log::RecordStore>(q: &Queue<S>, id: MessageId) -> MessageId {
    MessageId {
        incarnation: q.incarnation(),
        ..id
    }
}

pub struct Plain;

impl TopicPolicies for Plain {
    fn settings(&self, _: &TopicId) -> TopicSettings {
        TopicSettings {
            max_in_flight: 4,
            max_attempts: 3,
            backoff: Duration::ZERO,
            lapse: LapsePolicy::Redeliver,
            key_release: KeyRelease::OnAck,
            index: IndexConfig {
                capacity: 8,
                cost_bounds: vec![],
                max_scan: 8,
            },
        }
    }
    fn policy(&self, _: &TopicId) -> Box<dyn OrderingPolicy> {
        Box::new(Fifo)
    }
}

pub fn topic() -> TopicId {
    TopicId::new(b"t").unwrap()
}

pub fn reader() -> SubscriptionId {
    SubscriptionId::new(b"r").unwrap()
}

pub type Q<M> = Queue<Log<M>>;

pub fn try_open<M: LogMedium>(medium: M) -> Result<(Q<M>, Reopened), QueueError<M::Error>> {
    Queue::open(
        medium,
        LIMITS,
        config(),
        Box::new(Plain),
        Box::new(Hand::default()),
        &mut Nonces,
    )
}

pub fn open<M: LogMedium>(medium: M) -> Q<M>
where
    M::Error: std::fmt::Debug,
{
    try_open(medium).unwrap().0
}

/// The operator's way back into a damaged log.
pub struct Salvage<M: LogMedium>(pub M);

impl<M: LogMedium> RecordSource for Salvage<M> {
    type Error = M::Error;
    type Store = Log<M>;
    fn geometry(&self) -> Geometry {
        self.0.geometry()
    }
    fn limits(&self) -> LogLimits {
        LIMITS
    }
    fn replay(
        self,
        visit: &mut dyn FnMut(Position, Entry<'_>),
    ) -> Result<(Log<M>, Recovery), LogError<M::Error>> {
        Log::open_salvage(self.0, LIMITS, visit)
    }
}

pub fn salvage<M: LogMedium>(medium: M) -> Result<(Q<M>, Reopened), QueueError<M::Error>> {
    Queue::open_on(
        Salvage(medium),
        config(),
        Box::new(Plain),
        Box::new(Hand::default()),
        &mut Nonces,
    )
}

pub fn try_publish<S: record_log::RecordStore>(
    q: &mut Queue<S>,
    n: u8,
) -> Result<Published, QueueError<S::Error>> {
    let payload = format!("payload-{n}");
    q.publish(Publish {
        key: Key::new(&[b'k', n]).unwrap(),
        fingerprint: Fingerprint([n; 32]),
        topic: topic(),
        priority: Priority(0),
        deadline: None,
        cost: Cost(1),
        expires: None,
        latest: None,
        meta: b"",
        payload: payload.as_bytes(),
    })
}

pub fn publish<S: record_log::RecordStore>(q: &mut Queue<S>, n: u8) -> MessageId
where
    S::Error: std::fmt::Debug,
{
    match try_publish(q, n).unwrap() {
        Published::New(id) => id,
        other => panic!("{other:?}"),
    }
}

pub fn claim<S: record_log::RecordStore>(q: &mut Queue<S>) -> Claim
where
    S::Error: std::fmt::Debug,
{
    q.claim_next(&topic(), &reader(), &ClaimOptions::default())
        .unwrap()
}

/// Flips one bit inside the first place `needle` is stored.
pub fn flip_in(medium: &mut MemoryMedium, needle: &[u8]) {
    for seg in 0..GEOMETRY.segments {
        let found = medium
            .segment(seg)
            .windows(needle.len())
            .position(|w| w == needle);
        if let Some(at) = found {
            medium.flip_bit(seg, at as u32, 0);
            return;
        }
    }
    panic!("not stored");
}
