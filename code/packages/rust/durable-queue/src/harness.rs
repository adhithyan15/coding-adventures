//! The test harness: a second, obvious implementation of the queue (the
//! *model*), a driver that runs one script against the model and a real queue
//! at once, and the fakes around them.
//!
//! The model is written from the specification (DQ02 revision 2) and shares no
//! code with the crate.

#![cfg(test)]
#![allow(dead_code)]

extern crate std;

use core::time::Duration;
use std::boxed::Box;
use std::cell::Cell;
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::format;
use std::rc::Rc;
use std::string::String;
use std::vec;
use std::vec::Vec;

use coding_adventures_test_bootstrap::prng::SplitMix64;
use durable_queue::*;
use fault_plan::FaultPlan;
use record_log::{
    FaultyMedium, Geometry, Log, LogError, LogLimits, LogMedium, MediumEffect, MediumOp,
    MemoryMedium, RecordStore,
};

pub const GEOMETRY: Geometry = Geometry {
    segments: 19,
    segment_bytes: 1024,
    erased: 0xFF,
    write_unit: 1,
};

pub const LIMITS: LogLimits = LogLimits {
    max_record: 600,
    reserve_segments: 9,
};

pub const TOPICS: u8 = 2;
pub const SUBS: u8 = 2;
pub const KEYS: u8 = 8;
pub const COMPACT: u8 = 3;
const MAX_MESSAGES: usize = 5;
const CAPACITY: usize = 4;
const MAX_COMPACT: usize = 4;
const HISTORY: usize = 4;
const MAX_COMPLETED: usize = 4;
const MAX_AGE: u64 = 200;
const MAX_ATTEMPTS: u8 = 2;
const IN_FLIGHT: usize = 2;
const LEASE: u64 = 30;
const BACKOFF: u64 = 4;

pub fn config() -> QueueConfig {
    QueueConfig {
        max_messages: MAX_MESSAGES as u32,
        max_topics: 2,
        max_subscriptions: 2,
        max_compact_keys: MAX_COMPACT as u32,
        max_meta: 4,
        max_payload: 32,
        lease: Some(Duration::from_secs(LEASE)),
        retention: Retention {
            max_entries: 12,
            max_completed: MAX_COMPLETED as u32,
            max_age: Some(MAX_AGE),
            min_age: None,
        },
        history: HISTORY as u16,
    }
}

/// Topic 0 frees a compact key on `ack`, topic 1 on `complete`.
pub struct Topics;

impl TopicPolicies for Topics {
    fn settings(&self, id: &TopicId) -> TopicSettings {
        TopicSettings {
            max_in_flight: IN_FLIGHT as u16,
            max_attempts: MAX_ATTEMPTS,
            backoff: Duration::from_secs(BACKOFF),
            lapse: match *id == topic(1) {
                true => LapsePolicy::Hold,
                false => LapsePolicy::Redeliver,
            },
            key_release: match *id == topic(1) {
                true => KeyRelease::OnComplete,
                false => KeyRelease::OnAck,
            },
            index: IndexConfig {
                capacity: CAPACITY as u32,
                cost_bounds: vec![],
                max_scan: 8,
            },
        }
    }
    fn policy(&self, _: &TopicId) -> Box<dyn OrderingPolicy> {
        Box::new(StrictPriority)
    }
}

pub fn topic(n: u8) -> TopicId {
    TopicId::new(&[b't', n]).unwrap()
}

pub fn sub(n: u8) -> SubscriptionId {
    SubscriptionId::new(&[b's', n]).unwrap()
}

/// 0 and 1 name a subscription; anything else is "none".
pub fn slot(n: u8) -> Option<SubscriptionId> {
    (n < SUBS).then(|| sub(n))
}

pub fn key(k: u8) -> Key {
    Key::new(&[b'k', k]).unwrap()
}

pub fn fp(f: u8) -> Fingerprint {
    Fingerprint([f; 32])
}

pub fn compact(c: u8) -> CompactKey {
    CompactKey::new(&[b'c', c]).unwrap()
}

pub const OWNER: &[u8] = b"mine";

fn payload(k: u8) -> Vec<u8> {
    vec![k; usize::from(k % 4) * 3]
}

/// Clocks the test moves by hand; `mono` in seconds.
#[derive(Clone, Default)]
pub struct Clocks {
    pub mono: Rc<Cell<u64>>,
    pub wall: Rc<Cell<Option<u64>>>,
}

impl TimeSource for Clocks {
    fn mono(&mut self) -> Ticks {
        Ticks(self.mono.get() * 1_000_000)
    }
    fn wall(&mut self) -> Option<WallSecs> {
        self.wall.get().map(WallSecs)
    }
}

/// What opening gives.
pub type Opening<M, E> = Result<(Queue<Log<M>>, Reopened), QueueError<E>>;

/// How to open a queue: the public way, or a mutant.
pub trait Opener {
    fn open<M: LogMedium>(
        &self,
        medium: M,
        limits: LogLimits,
        config: QueueConfig,
        clocks: Clocks,
    ) -> Opening<M, M::Error>;
}

pub struct Public;

impl Opener for Public {
    fn open<M: LogMedium>(
        &self,
        medium: M,
        limits: LogLimits,
        config: QueueConfig,
        clocks: Clocks,
    ) -> Opening<M, M::Error> {
        Queue::open(
            medium,
            limits,
            config,
            Box::new(Topics),
            Box::new(clocks),
            &mut Nonces,
        )
    }
}

// ── The script ──────────────────────────────────────────────────────────────

/// One step. `n` picks a message id, `t` one of the last four tokens.
#[derive(Clone, Copy, Debug)]
pub enum Act {
    Own,
    Publish {
        k: u8,
        fp: u8,
        topic: u8,
        pri: u8,
        expires: Option<u8>,
        latest: Option<(u8, u8)>,
    },
    Subscribe {
        topic: u8,
        s: u8,
    },
    Claim {
        topic: u8,
        s: u8,
        lease: Option<u8>,
    },
    Renew {
        t: u8,
    },
    Ack {
        t: u8,
    },
    Release {
        t: u8,
        hold: bool,
    },
    Unhold {
        n: u8,
        s: u8,
    },
    Complete {
        n: u8,
        s: u8,
    },
    Cancel {
        n: u8,
    },
    Reprioritize {
        n: u8,
        pri: u8,
        dl: Option<u8>,
    },
    Transfer {
        n: u8,
        topic: u8,
    },
    Replay {
        n: u8,
        s: u8,
        k: u8,
    },
    Discard {
        n: u8,
        s: u8,
    },
    Advance {
        secs: u8,
    },
    Clock {
        present: bool,
    },
    Maintain,
    Compact,
    Restart,
}

/// A random step, weighted so that messages get through their whole life.
pub fn act(rng: &mut SplitMix64) -> Act {
    let small = |rng: &mut SplitMix64, n: u64| rng.bounded(n) as u8;
    let n = small(rng, 10);
    let t = small(rng, 4);
    let s = small(rng, 2);
    let topic = small(rng, 2);
    match rng.bounded(40) {
        0..=7 => Act::Publish {
            k: small(rng, u64::from(KEYS)),
            fp: u8::from(rng.bounded(8) == 0),
            topic,
            pri: small(rng, 3),
            expires: (rng.bounded(4) == 0).then(|| small(rng, 60)),
            latest: (rng.bounded(3) == 0).then(|| (small(rng, u64::from(COMPACT)), small(rng, 4))),
        },
        8 | 9 => Act::Subscribe { topic, s },
        10..=16 => Act::Claim {
            topic,
            s,
            lease: (rng.bounded(3) == 0).then(|| small(rng, 20)),
        },
        17 => Act::Renew { t },
        18..=20 => Act::Ack { t },
        21 => Act::Release {
            t,
            hold: rng.bounded(2) == 0,
        },
        22 => Act::Unhold { n, s },
        23 => Act::Complete { n, s },
        24 => Act::Cancel { n },
        25 => Act::Reprioritize {
            n,
            pri: small(rng, 3),
            dl: (rng.bounded(2) == 0).then(|| small(rng, 60)),
        },
        26 => Act::Transfer { n, topic },
        27 => Act::Replay {
            n,
            s: small(rng, 3),
            k: small(rng, u64::from(KEYS)),
        },
        28 => Act::Discard {
            n,
            s: small(rng, 3),
        },
        29 | 30 => Act::Advance {
            secs: small(rng, 50),
        },
        31 => Act::Clock {
            present: rng.bounded(3) != 0,
        },
        32 | 33 => Act::Maintain,
        34 => Act::Compact,
        35 => Act::Own,
        _ => Act::Restart,
    }
}

pub fn script(rng: &mut SplitMix64, max: u64) -> Vec<Act> {
    let n = 1 + rng.bounded(max);
    (0..n).map(|_| act(rng)).collect()
}

// ── The answers ─────────────────────────────────────────────────────────────

#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Answer {
    Published(Published),
    Claimed(u64, u64),
    Empty,
    NoneEligible,
    AtCapacity,
    Ok,
    Notices(Vec<Notice>),
    NotFound,
    NotAllowed,
    Stale,
    Full,
    OtherOwner,
    Unseen,
}

// ── The model ───────────────────────────────────────────────────────────────

#[derive(Clone, Debug)]
pub struct MDelivery {
    pub state: DeliveryState,
    pub failures: u8,
    pub fence: u64,
    pub hold: Option<HoldReason>,
    /// `(until, length)`; meaningful while leased.
    lease: (u64, u64),
    not_before: u64,
}

fn fresh() -> MDelivery {
    MDelivery {
        state: DeliveryState::Waiting,
        hold: None,
        failures: 0,
        fence: 0,
        lease: (0, 0),
        not_before: 0,
    }
}

#[derive(Clone, Debug)]
pub struct MMessage {
    pub topic: u8,
    pub pri: u8,
    pub deadline: Option<u64>,
    pub expires: Option<u64>,
    pub expired: bool,
    pub latest: Option<(u8, u8)>,
    pub k: u8,
    pub fp: u8,
    pub replay_of: Option<u64>,
    /// Which publish's payload and meta these are.
    body: u8,
    fences: u64,
    /// Keyed by slot: 0, 1, or 2 for "no subscription yet" (listed first).
    pub deliveries: BTreeMap<Option<u8>, MDelivery>,
}

impl MMessage {
    fn maybe_delivered(&self) -> bool {
        self.deliveries.values().any(|d| in_doubt(d.hold))
    }

    fn undelivered(&self) -> bool {
        self.deliveries
            .values()
            .all(|d| d.state == DeliveryState::Waiting)
    }
}

#[derive(Clone, Debug)]
pub struct Past {
    id: u64,
    topic: u8,
    state: MessageState,
    acked: Vec<(Option<u8>, u64)>,
    meta: u8,
}

#[derive(Clone, Debug)]
pub struct MKey {
    fp: u8,
    id: u64,
    /// `(state, time, completion order)`.
    done: Option<(MessageState, Option<u64>, u64)>,
}

#[derive(Clone, Debug)]
pub struct Model {
    pub messages: BTreeMap<u64, MMessage>,
    pub past: VecDeque<Past>,
    pub subs: [BTreeSet<u8>; 2],
    pub latest: BTreeMap<(u8, u8), u8>,
    pub keys: BTreeMap<u8, MKey>,
    pub owned: bool,
    /// A loss has been recorded and nobody has acknowledged it.
    pub unseen_loss: bool,
    pub next_id: u64,
    pub wall: u64,
    pub clock: bool,
    pub mono: u64,
    completions: u64,
    /// `(message, subscription, fence)`, in the order they were given.
    pub tokens: Vec<(u64, u8, u64)>,
}

impl Default for Model {
    fn default() -> Self {
        Model {
            messages: BTreeMap::new(),
            past: VecDeque::new(),
            subs: Default::default(),
            latest: BTreeMap::new(),
            keys: BTreeMap::new(),
            owned: false,
            unseen_loss: false,
            next_id: 1,
            wall: 1_000,
            clock: true,
            mono: 0,
            completions: 0,
            tokens: Vec::new(),
        }
    }
}

/// What a publish carries.
#[derive(Clone, Copy)]
struct New {
    k: u8,
    fp: u8,
    topic: u8,
    pri: u8,
    expires: Option<u64>,
    latest: Option<(u8, u8)>,
    replay_of: Option<u64>,
    body: u8,
    deadline: Option<u64>,
}

fn settled(state: DeliveryState) -> bool {
    matches!(
        state,
        DeliveryState::Acked | DeliveryState::Superseded | DeliveryState::Discarded
    )
}

fn backoff(failures: u8) -> u64 {
    BACKOFF << u32::from(failures.saturating_sub(1).min(6))
}

impl Model {
    pub fn wall_now(&self) -> Option<u64> {
        self.clock.then_some(self.wall)
    }

    /// The id `n` stands for.
    pub fn id(&self, n: u8) -> u64 {
        1 + u64::from(n) % self.next_id
    }

    pub fn token(&self, t: u8) -> Option<(u64, u8, u64)> {
        let n = self.tokens.len();
        (n > 0).then(|| self.tokens[n - 1 - usize::from(t) % n.min(4)])
    }

    /// Where `messages(topic)` says everything is.
    pub fn views(&self, of: u8) -> Vec<MessageView> {
        let mut views: Vec<MessageView> = self
            .messages
            .iter()
            .filter(|(_, m)| m.topic == of)
            .map(|(&id, m)| MessageView {
                id: first(id),
                topic: topic(m.topic),
                state: MessageState::Live,
                priority: Priority(u16::from(m.pri)),
                deadline: m.deadline.map(WallSecs),
                cost: Cost(1),
                expires: m.expires.map(WallSecs),
                expired: m.expired,
                latest: m.latest.map(|(c, s)| (compact(c), u64::from(s))),
                replay_of: m.replay_of.map(first),
                meta: vec![m.body],
                deliveries: m
                    .deliveries
                    .iter()
                    .map(|(&s, d)| DeliveryView {
                        subscription: s.map(sub),
                        state: d.state,
                        failures: d.failures,
                        fence: d.fence,
                        hold: d.hold,
                    })
                    .collect(),
            })
            .collect();
        views.extend(
            self.past
                .iter()
                .filter(|p| p.topic == of)
                .map(|p| MessageView {
                    id: first(p.id),
                    topic: topic(p.topic),
                    state: p.state,
                    priority: Priority::default(),
                    deadline: None,
                    cost: Cost::default(),
                    expires: None,
                    expired: false,
                    latest: None,
                    replay_of: None,
                    meta: vec![p.meta],
                    deliveries: vec![],
                }),
        );
        views.sort_by_key(|v| v.id);
        views
    }

    pub fn dead(&self, of: u8) -> Vec<DeadLetter> {
        let mut out = Vec::new();
        for (&id, m) in self.messages.iter().filter(|(_, m)| m.topic == of) {
            for (&s, d) in &m.deliveries {
                if let DeliveryState::Dead { reason, at } = d.state {
                    out.push(DeadLetter {
                        id: first(id),
                        subscription: s.map(sub),
                        reason,
                        failures: d.failures,
                        at,
                        hold: d.hold,
                    });
                }
            }
        }
        out
    }

    /// What `open` does first when the log says records are gone.
    pub fn held_after_loss(&self) -> Model {
        let mut m = self.clone();
        m.unseen_loss = true;
        for msg in m.messages.values_mut() {
            for d in msg.deliveries.values_mut() {
                if !settled(d.state) {
                    d.hold = Some(HoldReason::Torn);
                }
            }
        }
        m
    }

    /// This state, and each state `open` passes through before its `Open`
    /// record: it gives the leases of a redelivering topic back one record at
    /// a time, so an open may be interrupted between two.
    pub fn part_returned(&self) -> Vec<Model> {
        let mut m = self.clone();
        let leased: Vec<(u64, u8)> = m
            .messages
            .iter()
            .filter(|(_, msg)| msg.topic == 0)
            .flat_map(|(&id, msg)| {
                msg.deliveries
                    .iter()
                    .filter(|(_, d)| d.state == DeliveryState::Leased)
                    .filter_map(move |(&s, _)| Some((id, s?)))
            })
            .collect();
        let mut states = vec![self.clone()];
        for (id, s) in leased {
            m.give_back(id, s, true, false);
            states.push(m.clone());
        }
        states
    }

    /// What `open` does to a queue a process left behind.
    pub fn reopened(&self) -> Model {
        let mut m = self.clone();
        let leased: Vec<(u64, u8)> = m
            .messages
            .iter()
            .flat_map(|(&id, msg)| {
                msg.deliveries
                    .iter()
                    .filter(|(_, d)| d.state == DeliveryState::Leased)
                    .filter_map(move |(&s, _)| Some((id, s?)))
            })
            .collect();
        for (id, s) in leased {
            m.give_back(id, s, true, false);
        }
        let mono = m.mono;
        for msg in m.messages.values_mut() {
            for d in msg.deliveries.values_mut() {
                d.not_before = match d.failures {
                    0 => 0,
                    f => mono + backoff(f),
                };
            }
        }
        m.exhaust(&mut Vec::new(), &mut Vec::new());
        m
    }

    fn outdated(&self, of: u8, latest: Option<(u8, u8)>) -> bool {
        latest.is_some_and(|(c, s)| self.latest.get(&(of, c)).is_some_and(|&h| s < h))
    }

    fn live(&self, id: u64) -> Result<&MMessage, Answer> {
        self.messages
            .get(&id)
            .ok_or_else(|| match self.past.iter().any(|p| p.id == id) {
                true => Answer::NotAllowed,
                false => Answer::NotFound,
            })
    }

    fn delivery(&self, id: u64, s: Option<u8>) -> Result<&MDelivery, Answer> {
        self.live(id)?.deliveries.get(&s).ok_or(Answer::NotFound)
    }

    fn set(&mut self, id: u64, s: Option<u8>, state: DeliveryState) {
        if let Some(d) = self
            .messages
            .get_mut(&id)
            .and_then(|m| m.deliveries.get_mut(&s))
        {
            d.state = state;
            keep_hold(d);
        }
    }

    fn finish(&mut self, id: u64, state: MessageState) {
        let m = self.messages.remove(&id).unwrap();
        self.completions += 1;
        let done = Some((state, self.wall_now(), self.completions));
        self.keys.get_mut(&m.k).unwrap().done = done;
        self.past.push_back(Past {
            id,
            topic: m.topic,
            state,
            acked: m
                .deliveries
                .iter()
                .filter(|(_, d)| d.state == DeliveryState::Acked)
                .map(|(&s, d)| (s, d.fence))
                .collect(),
            meta: m.body,
        });
        while self.past.len() > HISTORY {
            self.past.pop_front();
        }
    }

    fn settle(&mut self, id: u64) {
        let Some(m) = self.messages.get(&id) else {
            return;
        };
        if !m.deliveries.values().all(|d| settled(d.state)) {
            return;
        }
        let any = |x| m.deliveries.values().any(|d| d.state == x);
        let end = if any(DeliveryState::Acked) {
            MessageState::Acked
        } else if any(DeliveryState::Discarded) {
            MessageState::Discarded
        } else {
            MessageState::Superseded
        };
        self.finish(id, end);
    }

    fn give_back(&mut self, id: u64, s: u8, failed: bool, held: bool) {
        let m = &self.messages[&id];
        let outdated = self.outdated(m.topic, m.latest);
        let at = self.wall_now().map(WallSecs);
        let m = self.messages.get_mut(&id).unwrap();
        let expired = m.expired;
        // Topic 1 holds what lapses; topic 0 redelivers.
        let lapse_holds = m.topic == 1;
        let d = m.deliveries.get_mut(&Some(s)).unwrap();
        if failed && lapse_holds {
            d.hold = d.hold.max(Some(HoldReason::Lapsed));
        }
        if held {
            d.hold = Some(HoldReason::Backoff);
        }
        d.failures += u8::from(failed);
        d.state = if expired {
            DeliveryState::Dead {
                reason: DeadReason::Expired,
                at,
            }
        } else if outdated && !in_doubt(d.hold) {
            DeliveryState::Superseded
        } else {
            DeliveryState::Waiting
        };
        keep_hold(d);
        self.settle(id);
    }

    fn advance(&mut self, of: u8, latest: Option<(u8, u8)>) {
        let Some((c, s)) = latest else {
            return;
        };
        self.latest.insert((of, c), s);
        let older: Vec<u64> = self
            .messages
            .iter()
            .filter(|(_, m)| m.topic == of && m.latest.is_some_and(|(k, had)| k == c && had < s))
            .map(|(&id, _)| id)
            .collect();
        for id in older {
            for d in self.messages.get_mut(&id).unwrap().deliveries.values_mut() {
                if d.state == DeliveryState::Waiting && !in_doubt(d.hold) {
                    d.state = DeliveryState::Superseded;
                    keep_hold(d);
                }
            }
            self.settle(id);
        }
    }

    fn fan_out(&self, of: u8) -> BTreeMap<Option<u8>, MDelivery> {
        let subs = &self.subs[usize::from(of)];
        match subs.is_empty() {
            true => [(None, fresh())].into_iter().collect(),
            false => subs.iter().map(|&s| (Some(s), fresh())).collect(),
        }
    }

    fn known(&self, k: u8, fp: u8) -> Option<Published> {
        let had = self.keys.get(&k)?;
        Some(match (had.fp == fp, had.done) {
            (false, _) => Published::Conflict,
            (true, None) => Published::Duplicate(first(had.id), MessageState::Live),
            (true, Some(done)) => Published::Duplicate(first(had.id), done.0),
        })
    }

    fn room(&self, of: u8) -> bool {
        self.messages.values().filter(|m| m.topic == of).count() < CAPACITY
    }

    fn key_room(&self, of: u8, latest: Option<(u8, u8)>) -> bool {
        latest.is_none_or(|(c, _)| {
            self.latest.contains_key(&(of, c)) || self.latest.len() < MAX_COMPACT
        })
    }

    fn store(&mut self, new: New) -> Result<Published, Answer> {
        if self.outdated(new.topic, new.latest) {
            return Ok(Published::Superseded);
        }
        if self.messages.len() >= MAX_MESSAGES
            || !self.room(new.topic)
            || !self.key_room(new.topic, new.latest)
        {
            return Err(Answer::Full);
        }
        let id = self.next_id;
        self.next_id += 1;
        self.keys.insert(
            new.k,
            MKey {
                fp: new.fp,
                id,
                done: None,
            },
        );
        self.advance(new.topic, new.latest);
        let deliveries = self.fan_out(new.topic);
        self.messages.insert(
            id,
            MMessage {
                topic: new.topic,
                pri: new.pri,
                deadline: new.deadline,
                expires: new.expires,
                expired: false,
                latest: new.latest,
                k: new.k,
                fp: new.fp,
                replay_of: new.replay_of,
                body: new.body,
                fences: 0,
                deliveries,
            },
        );
        Ok(Published::New(first(id)))
    }

    /// Expires what is due, one record a message.
    fn expire(&mut self, of: Option<u8>, between: &mut Vec<Model>, notices: &mut Vec<Notice>) {
        let Some(wall) = self.wall_now() else {
            return;
        };
        let due: Vec<u64> = self
            .messages
            .iter()
            .filter(|(_, m)| of.is_none_or(|t| m.topic == t))
            .filter(|(_, m)| !m.expired && m.expires.is_some_and(|by| wall >= by))
            .map(|(&id, _)| id)
            .collect();
        for id in due {
            let m = self.messages.get_mut(&id).unwrap();
            m.expired = true;
            for (&s, d) in &mut m.deliveries {
                if d.state == DeliveryState::Waiting {
                    d.state = DeliveryState::Dead {
                        reason: DeadReason::Expired,
                        at: Some(WallSecs(wall)),
                    };
                    keep_hold(d);
                    notices.push(Notice::DeadLettered(
                        first(id),
                        s.map(sub),
                        DeadReason::Expired,
                    ));
                }
            }
            between.push(self.clone());
        }
    }

    fn exhaust(&mut self, between: &mut Vec<Model>, notices: &mut Vec<Notice>) {
        let mut due = Vec::new();
        for (&id, m) in &self.messages {
            for (&s, d) in &m.deliveries {
                let waiting = d.state == DeliveryState::Waiting;
                if let (Some(s), true) = (s, waiting && d.failures >= MAX_ATTEMPTS) {
                    due.push((id, s));
                }
            }
        }
        let at = self.wall_now().map(WallSecs);
        for (id, s) in due {
            let reason = DeadReason::TooManyAttempts;
            self.set(id, Some(s), DeliveryState::Dead { reason, at });
            notices.push(Notice::DeadLettered(first(id), Some(sub(s)), reason));
            between.push(self.clone());
        }
    }

    fn current(&self, t: (u64, u8, u64)) -> Result<(), Answer> {
        match self.delivery(t.0, Some(t.1)) {
            Ok(d)
                if d.state == DeliveryState::Leased
                    && d.fence == t.2
                    && !over(d.lease, self.mono) =>
            {
                Ok(())
            }
            _ => Err(Answer::Stale),
        }
    }

    /// Applies one step. Returns the answer (`None` if the step calls nothing)
    /// and the states the queue passes through, one per record it writes.
    pub fn step(&mut self, act: Act) -> (Option<Answer>, Vec<Model>) {
        let mut between = Vec::new();
        let answer = match act {
            Act::Advance { secs } => {
                self.mono += u64::from(secs);
                self.wall += u64::from(secs);
                None
            }
            Act::Clock { present } => {
                self.clock = present;
                None
            }
            Act::Restart => None,
            Act::Renew { t } | Act::Ack { t } | Act::Release { t, .. }
                if self.token(t).is_none() =>
            {
                None
            }
            _ => Some(
                self.run(act, &mut between)
                    .unwrap_or_else(|refused| refused),
            ),
        };
        between.push(self.clone());
        (answer, between)
    }

    fn run(&mut self, act: Act, between: &mut Vec<Model>) -> Result<Answer, Answer> {
        Ok(match act {
            Act::Own => {
                if !self.owned {
                    if self.unseen_loss {
                        return Err(Answer::Unseen);
                    }
                    if self.next_id != 1 {
                        return Err(Answer::OtherOwner);
                    }
                    self.owned = true;
                }
                Answer::Ok
            }
            Act::Publish {
                k,
                fp,
                topic,
                pri,
                expires,
                latest,
            } => {
                let expires = expires.map(|in_secs| self.wall + u64::from(in_secs));
                Answer::Published(match self.known(k, fp) {
                    Some(known) => known,
                    None => self.store(New {
                        k,
                        fp,
                        topic,
                        pri,
                        expires,
                        latest,
                        replay_of: None,
                        body: k,
                        deadline: None,
                    })?,
                })
            }
            Act::Subscribe { topic, s } => {
                if self.subs[usize::from(topic)].insert(s) {
                    for m in self.messages.values_mut().filter(|m| m.topic == topic) {
                        let waiting = m
                            .deliveries
                            .get(&None)
                            .is_some_and(|d| d.state == DeliveryState::Waiting);
                        if waiting {
                            let d = m.deliveries.remove(&None).unwrap();
                            m.deliveries.insert(Some(s), d);
                        }
                    }
                }
                Answer::Ok
            }
            Act::Claim { topic, s, lease } => self.claim(topic, s, lease, between)?,
            Act::Renew { t } => {
                let t = self.token(t).unwrap();
                self.current(t)?;
                let mono = self.mono;
                let m = self.messages.get_mut(&t.0).unwrap();
                let d = m.deliveries.get_mut(&Some(t.1)).unwrap();
                d.lease.0 = mono + d.lease.1;
                Answer::Ok
            }
            Act::Ack { t } => {
                let t = self.token(t).unwrap();
                let acked = match self.messages.get(&t.0) {
                    Some(m) => m.deliveries.get(&Some(t.1)).is_some_and(|d| {
                        d.fence == t.2
                            && matches!(d.state, DeliveryState::Acked | DeliveryState::Owned)
                    }),
                    None => self
                        .past
                        .iter()
                        .any(|p| p.id == t.0 && p.acked.contains(&(Some(t.1), t.2))),
                };
                if !acked {
                    self.current(t)?;
                    let m = &self.messages[&t.0];
                    let state = match m.latest.is_some() && m.topic == 1 {
                        true => DeliveryState::Owned,
                        false => DeliveryState::Acked,
                    };
                    self.set(t.0, Some(t.1), state);
                    self.settle(t.0);
                }
                Answer::Ok
            }
            Act::Release { t, hold } => {
                let t = self.token(t).unwrap();
                self.current(t)?;
                self.give_back(t.0, t.1, false, hold);
                Answer::Ok
            }
            Act::Unhold { n, s } => {
                let id = self.id(n);
                let d = self.delivery(id, Some(s))?;
                let (state, hold) = (d.state, d.hold);
                if state != DeliveryState::Waiting || hold.is_some() {
                    if hold.is_none() || settled(state) {
                        return Err(Answer::NotAllowed);
                    }
                    let m = &self.messages[&id];
                    let outdated = self.outdated(m.topic, m.latest);
                    let m = self.messages.get_mut(&id).unwrap();
                    let d = m.deliveries.get_mut(&Some(s)).unwrap();
                    d.hold = None;
                    if outdated && state == DeliveryState::Waiting {
                        d.state = DeliveryState::Superseded;
                    }
                    self.settle(id);
                }
                Answer::Ok
            }
            Act::Complete { n, s } => {
                let id = self.id(n);
                let done = match self.messages.get(&id) {
                    Some(m) => m
                        .deliveries
                        .get(&Some(s))
                        .is_some_and(|d| d.state == DeliveryState::Acked),
                    None => self
                        .past
                        .iter()
                        .any(|p| p.id == id && p.acked.iter().any(|a| a.0 == Some(s))),
                };
                if !done {
                    if self.delivery(id, Some(s))?.state != DeliveryState::Owned {
                        return Err(Answer::NotAllowed);
                    }
                    self.set(id, Some(s), DeliveryState::Acked);
                    self.settle(id);
                }
                Answer::Ok
            }
            Act::Cancel { n } => {
                let id = self.id(n);
                let m = self.live(id)?;
                if !m.undelivered()
                    || m.deliveries
                        .values()
                        .any(|d| d.fence != 0 || in_doubt(d.hold))
                {
                    return Err(Answer::NotAllowed);
                }
                self.finish(id, MessageState::Cancelled);
                Answer::Ok
            }
            Act::Reprioritize { n, pri, dl } => {
                let id = self.id(n);
                let leased = self
                    .live(id)?
                    .deliveries
                    .values()
                    .any(|d| d.state == DeliveryState::Leased);
                if leased {
                    return Err(Answer::NotAllowed);
                }
                let deadline = dl.map(|d| u64::from(d) + 5_000);
                let m = self.messages.get_mut(&id).unwrap();
                m.pri = pri;
                m.deadline = deadline;
                Answer::Ok
            }
            Act::Transfer { n, topic } => {
                let id = self.id(n);
                let m = self.live(id)?;
                let latest = m.latest;
                if !m.undelivered() || m.maybe_delivered() || self.outdated(topic, latest) {
                    return Err(Answer::NotAllowed);
                }
                if m.topic != topic {
                    if !self.key_room(topic, latest) || !self.room(topic) {
                        return Err(Answer::Full);
                    }
                    self.advance(topic, latest);
                    let mut deliveries = self.fan_out(topic);
                    let m = self.messages.get_mut(&id).unwrap();
                    let failures = m.deliveries.values().map(|d| d.failures).max();
                    let hold = m.deliveries.values().filter_map(|d| d.hold).max();
                    let fence = m.deliveries.values().map(|d| d.fence).max();
                    for d in deliveries.values_mut() {
                        d.failures = failures.unwrap_or(0);
                        d.hold = hold;
                        d.fence = fence.unwrap_or(0);
                    }
                    m.topic = topic;
                    m.deliveries = deliveries;
                }
                Answer::Ok
            }
            Act::Replay { n, s, k } => {
                let id = self.id(n);
                let s = (s < SUBS).then_some(s);
                if let Some(known) = self.known(k, 0) {
                    return Ok(Answer::Published(known));
                }
                let d = self.delivery(id, s)?;
                let dead = matches!(d.state, DeliveryState::Dead { .. });
                if !dead || in_doubt(d.hold) {
                    return Err(Answer::NotAllowed);
                }
                let old = &self.messages[&id];
                // The payload goes with the message, not with the new key.
                let new = New {
                    k,
                    fp: 0,
                    topic: old.topic,
                    pri: old.pri,
                    expires: None,
                    latest: old.latest,
                    replay_of: Some(id),
                    body: old.body,
                    deadline: old.deadline,
                };
                let got = self.store(new)?;
                if matches!(got, Published::New(_)) {
                    self.set(id, s, DeliveryState::Discarded);
                    self.settle(id);
                }
                Answer::Published(got)
            }
            Act::Discard { n, s } => {
                let id = self.id(n);
                let s = (s < SUBS).then_some(s);
                if !matches!(self.delivery(id, s)?.state, DeliveryState::Dead { .. }) {
                    return Err(Answer::NotAllowed);
                }
                self.set(id, s, DeliveryState::Discarded);
                self.settle(id);
                Answer::Ok
            }
            Act::Maintain => Answer::Notices(self.maintain(between)),
            Act::Compact => Answer::Ok,
            Act::Advance { .. } | Act::Clock { .. } | Act::Restart => Answer::Ok,
        })
    }

    fn claim(
        &mut self,
        of: u8,
        s: u8,
        lease: Option<u8>,
        between: &mut Vec<Model>,
    ) -> Result<Answer, Answer> {
        if !self.subs[usize::from(of)].contains(&s) {
            return Err(Answer::NotFound);
        }
        let mut ignored = Vec::new();
        self.lapse(Some(of), between, &mut ignored);
        self.expire(Some(of), between, &mut ignored);
        self.exhaust(between, &mut ignored);
        let mut in_flight = 0;
        let mut busy = BTreeSet::new();
        let mut waiting = Vec::new();
        for (&id, m) in self.messages.iter().filter(|(_, m)| m.topic == of) {
            let Some(d) = m.deliveries.get(&Some(s)) else {
                continue;
            };
            in_flight += usize::from(d.state == DeliveryState::Leased);
            let ended = matches!(
                d.state,
                DeliveryState::Acked | DeliveryState::Superseded | DeliveryState::Discarded
            );
            if matches!(d.state, DeliveryState::Leased | DeliveryState::Owned)
                || (in_doubt(d.hold) && !ended)
            {
                busy.extend(m.latest.map(|l| l.0));
            }
            if d.state == DeliveryState::Waiting && d.hold.is_none() && d.failures < MAX_ATTEMPTS {
                waiting.push((u8::MAX - m.pri, id, d.not_before, m.latest));
            }
        }
        if in_flight >= IN_FLIGHT {
            return Ok(Answer::AtCapacity);
        }
        if waiting.is_empty() {
            return Ok(Answer::Empty);
        }
        waiting.sort_by_key(|w| (w.0, w.1));
        let mono = self.mono;
        let Some(&(_, id, ..)) = waiting
            .iter()
            .find(|w| (w.2 == 0 || mono > w.2) && w.3.is_none_or(|l| !busy.contains(&l.0)))
        else {
            return Ok(Answer::NoneEligible);
        };
        let m = self.messages.get_mut(&id).unwrap();
        m.fences += 1;
        let fence = m.fences;
        let length = lease.map_or(LEASE, u64::from);
        let d = m.deliveries.get_mut(&Some(s)).unwrap();
        d.state = DeliveryState::Leased;
        d.fence = fence;
        d.lease = (mono + length, length);
        self.tokens.push((id, s, fence));
        Ok(Answer::Claimed(id, fence))
    }

    fn maintain(&mut self, between: &mut Vec<Model>) -> Vec<Notice> {
        let mut notices = Vec::new();
        self.lapse(None, between, &mut notices);
        self.expire(None, between, &mut notices);
        self.exhaust(between, &mut notices);
        self.forget_keys(between);
        notices
    }

    fn lapse(&mut self, of: Option<u8>, between: &mut Vec<Model>, notices: &mut Vec<Notice>) {
        let mono = self.mono;
        let lapsed: Vec<(u64, u8)> = self
            .messages
            .iter()
            .filter(|(_, m)| of.is_none_or(|t| m.topic == t))
            .flat_map(|(&id, m)| {
                m.deliveries
                    .iter()
                    .filter(|(_, d)| d.state == DeliveryState::Leased && over(d.lease, mono))
                    .filter_map(move |(&s, _)| Some((id, s?)))
            })
            .collect();
        for (id, s) in lapsed {
            self.give_back(id, s, true, false);
            notices.push(Notice::LeaseReturned(first(id), sub(s)));
            if let Some(d) = self
                .messages
                .get_mut(&id)
                .and_then(|m| m.deliveries.get_mut(&Some(s)))
            {
                match d.state {
                    DeliveryState::Waiting => d.not_before = mono + backoff(d.failures),
                    DeliveryState::Dead { reason, .. } => {
                        notices.push(Notice::DeadLettered(first(id), Some(sub(s)), reason))
                    }
                    _ => {}
                }
            }
            between.push(self.clone());
        }
    }

    fn forget_keys(&mut self, between: &mut Vec<Model>) {
        let mut done: Vec<(u64, u8, Option<u64>)> = self
            .keys
            .iter()
            .filter_map(|(&k, e)| e.done.map(|d| (d.2, k, d.1)))
            .collect();
        done.sort_unstable();
        let excess = done.len().saturating_sub(MAX_COMPLETED);
        for (i, (_, k, at)) in done.into_iter().enumerate() {
            let aged = at
                .zip(self.wall_now())
                .is_some_and(|(at, now)| now.saturating_sub(at) > MAX_AGE);
            if i < excess || aged {
                self.keys.remove(&k);
                between.push(self.clone());
            }
        }
    }
}

// Ids carry an incarnation that changes at every loss; the model numbers
// messages only, so what it is compared with is read through these.

/// The model's id of message `number`: it keeps no incarnations.
pub fn first(number: u64) -> MessageId {
    MessageId {
        number,
        incarnation: 0,
    }
}

fn plain_id(id: MessageId) -> MessageId {
    first(id.number)
}

/// `messages(topic t)` with the incarnation left out.
pub fn plain_views<S: RecordStore>(q: &Queue<S>, t: u8) -> Vec<MessageView> {
    q.messages(&topic(t))
        .map(|mut v| {
            v.id = plain_id(v.id);
            v.replay_of = v.replay_of.map(plain_id);
            v
        })
        .collect()
}

/// `dead(topic t)` with the incarnation left out.
pub fn plain_dead<S: RecordStore>(q: &Queue<S>, t: u8) -> Vec<DeadLetter> {
    q.dead(&topic(t))
        .map(|mut d| {
            d.id = plain_id(d.id);
            d
        })
        .collect()
}

fn published(p: Published) -> Answer {
    Answer::Published(match p {
        Published::New(id) => Published::New(plain_id(id)),
        Published::Duplicate(id, state) => Published::Duplicate(plain_id(id), state),
        other => other,
    })
}

fn noticed(notices: Vec<Notice>) -> Answer {
    Answer::Notices(
        notices
            .into_iter()
            .map(|n| match n {
                Notice::LeaseReturned(id, s) => Notice::LeaseReturned(plain_id(id), s),
                Notice::DeadLettered(id, s, why) => Notice::DeadLettered(plain_id(id), s, why),
            })
            .collect(),
    )
}

// ── The driver ──────────────────────────────────────────────────────────────

fn answer<T, E>(
    result: Result<T, QueueError<E>>,
    ok: impl FnOnce(T) -> Answer,
) -> Result<Answer, QueueError<E>> {
    match result {
        Ok(v) => Ok(ok(v)),
        Err(QueueError::NotFound) => Ok(Answer::NotFound),
        Err(QueueError::NotAllowed) => Ok(Answer::NotAllowed),
        Err(QueueError::StaleClaim) => Ok(Answer::Stale),
        Err(QueueError::Full) => Ok(Answer::Full),
        Err(QueueError::OtherOwner) => Ok(Answer::OtherOwner),
        Err(QueueError::LossUnacknowledged) => Ok(Answer::Unseen),
        Err(e) => Err(e),
    }
}

/// Makes the call `act` stands for. `None` if it calls nothing.
pub fn perform<S: RecordStore>(
    q: &mut Queue<S>,
    model: &Model,
    act: Act,
) -> Option<Result<Answer, QueueError<S::Error>>> {
    let incarnation = q.incarnation();
    let current = move |number| MessageId {
        number,
        incarnation,
    };
    let id = |n| current(model.id(n));
    let token = |t| {
        model.token(t).map(|(id, s, fence)| ClaimToken {
            id: current(id),
            subscription: sub(s),
            fence,
        })
    };
    let ok = |()| Answer::Ok;
    Some(match act {
        Act::Advance { .. } | Act::Clock { .. } | Act::Restart => return None,
        Act::Own => answer(q.claim_owner(OWNER), ok),
        Act::Publish {
            k,
            fp: f,
            topic: of,
            pri,
            expires,
            latest,
        } => {
            let body = payload(k);
            let result = q.publish(Publish {
                key: key(k),
                fingerprint: fp(f),
                topic: topic(of),
                priority: Priority(u16::from(pri)),
                deadline: None,
                cost: Cost(1),
                expires: expires.map(|s| WallSecs(model.wall + u64::from(s))),
                latest: latest.map(|(c, s)| (compact(c), u64::from(s))),
                meta: &[k],
                payload: &body,
            });
            answer(result, published)
        }
        Act::Subscribe { topic: of, s } => answer(q.subscribe(&topic(of), &sub(s)), ok),
        Act::Claim {
            topic: of,
            s,
            lease,
        } => {
            let options = ClaimOptions {
                lease: lease.map(|secs| Duration::from_secs(u64::from(secs))),
                ..ClaimOptions::default()
            };
            answer(q.claim_next(&topic(of), &sub(s), &options), |c| match c {
                Claim::Message(c) => Answer::Claimed(c.token.id.number, c.token.fence),
                Claim::Empty => Answer::Empty,
                Claim::NoneEligible { .. } => Answer::NoneEligible,
                Claim::AtCapacity => Answer::AtCapacity,
            })
        }
        Act::Renew { t } => answer(q.renew(&token(t)?), ok),
        Act::Ack { t } => answer(q.ack(&token(t)?), ok),
        Act::Release { t, hold } => {
            let reason = hold.then_some(HoldReason::Backoff);
            answer(q.release(&token(t)?, reason), ok)
        }
        Act::Unhold { n, s } => answer(q.unhold(id(n), &sub(s)), ok),
        Act::Complete { n, s } => answer(q.complete(id(n), &sub(s)), ok),
        Act::Cancel { n } => answer(q.cancel(id(n)), ok),
        Act::Reprioritize { n, pri, dl } => answer(
            q.reprioritize(
                id(n),
                Priority(u16::from(pri)),
                dl.map(|d| WallSecs(u64::from(d) + 5_000)),
            ),
            ok,
        ),
        Act::Transfer { n, topic: of } => answer(q.transfer(id(n), &topic(of)), ok),
        Act::Replay { n, s, k } => {
            let again = Replay {
                key: key(k),
                fingerprint: fp(0),
                expires: None,
            };
            answer(q.replay(id(n), slot(s).as_ref(), again), published)
        }
        Act::Discard { n, s } => answer(q.discard(id(n), slot(s).as_ref()), ok),
        Act::Maintain => answer(q.maintain(), noticed),
        Act::Compact => answer(q.compact(), ok),
    })
}

// ── Invariants, seen from outside ───────────────────────────────────────────

/// Properties checked from the queue's own answers, not from the model.
#[derive(Default)]
pub struct Invariants {
    /// DQ-Q5: how each ended message ended.
    ended: BTreeMap<u64, MessageState>,
    /// DQ-Q16: the last fence given for each message.
    fences: BTreeMap<u64, u64>,
    pub medium_error: Option<String>,
}

impl Invariants {
    pub fn after_crash(&mut self, _recovered: &Model) {
        // An unacknowledged call may not have happened.
        self.ended.clear();
        self.fences.clear();
        self.medium_error = None;
    }

    pub fn check<S: RecordStore>(
        &mut self,
        q: &Queue<S>,
        act: Act,
        answer: &Answer,
        before: &Model,
    ) -> Result<(), &'static str> {
        if let (Act::Claim { s, .. }, &Answer::Claimed(id, fence)) = (act, answer) {
            if self
                .fences
                .insert(id, fence)
                .is_some_and(|had| fence <= had)
            {
                return Err("DQ-Q16: a fence did not rise");
            }
            let held = before
                .messages
                .get(&id)
                .is_some_and(|m| m.deliveries.get(&Some(s)).is_some_and(|d| d.hold.is_some()));
            if held {
                return Err("DQ-Q9: a held delivery was claimed");
            }
        }
        for t in 0..TOPICS {
            let mut out = BTreeSet::new();
            for v in q.messages(&topic(t)) {
                if let Some(had) = self.ended.get(&v.id.number) {
                    if *had != v.state {
                        return Err("DQ-Q5: an ended message changed");
                    }
                }
                if v.state.is_terminal() {
                    self.ended.insert(v.id.number, v.state);
                }
                let Some((c, _)) = v.latest.clone() else {
                    continue;
                };
                for d in &v.deliveries {
                    let busy = matches!(d.state, DeliveryState::Leased | DeliveryState::Owned);
                    if busy && !out.insert((c.clone(), d.subscription.clone())) {
                        return Err("DQ-Q15: two of a compact key are out");
                    }
                }
            }
        }
        Ok(())
    }
}

/// Whether a `(until, length)` lease has ended. Time here moves in whole
/// seconds and the queue's deadline is one tick past `until` (the reading it
/// started from was rounded down), except for a lease of no length.
fn over((until, length): (u64, u64), mono: u64) -> bool {
    mono > until || (length == 0 && mono >= until)
}

fn in_doubt(hold: Option<HoldReason>) -> bool {
    hold.is_some_and(HoldReason::maybe_delivered)
}

/// A back-off hold is about waiting; it ends when the delivery stops waiting.
fn keep_hold(d: &mut MDelivery) {
    if d.hold == Some(HoldReason::Backoff) && d.state != DeliveryState::Waiting {
        d.hold = None;
    }
}

/// Whether the queue shows exactly what the model says.
pub fn shows<S: RecordStore>(q: &mut Queue<S>, model: &Model) -> Result<bool, String>
where
    S::Error: std::fmt::Debug,
{
    if q.owner().is_some() != model.owned {
        return Ok(false);
    }
    // Whether a loss is listed decides what a claim of the owner tag answers.
    if q.losses().next().is_some() != model.unseen_loss {
        return Ok(false);
    }
    for t in 0..TOPICS {
        if plain_views(q, t) != model.views(t) || plain_dead(q, t) != model.dead(t) {
            return Ok(false);
        }
    }
    let live: Vec<u64> = model.messages.keys().copied().collect();
    for id in live {
        let mut got = Vec::new();
        match q.payload(
            MessageId {
                number: id,
                incarnation: q.incarnation(),
            },
            &mut got,
        ) {
            Ok(()) => {}
            Err(QueueError::Log(LogError::Medium(e))) => return Err(format!("Medium({e:?})")),
            Err(_) => return Ok(false),
        }
        if got != payload(model.messages[&id].body) {
            return Ok(false);
        }
    }
    Ok(true)
}

/// Asks the queue about what only its answers can show: publish keys, compact
/// sequences, order and fences. Changes it, so use a throw-away copy.
pub fn remembers<S: RecordStore>(q: &mut Queue<S>, model: &Model, clocks: &Clocks) -> bool {
    let mut model = model.clone();
    let publish = |k, topic, latest| Act::Publish {
        k,
        fp: 0,
        topic,
        pri: 1,
        expires: None,
        latest,
    };
    let mut probes: Vec<Act> = (0..KEYS).map(|k| publish(k, k % 2, None)).collect();
    for n in 0..TOPICS * COMPACT {
        probes.push(publish(20 + n, n % 2, Some((n / 2, 0))));
    }
    probes.push(Act::Advance { secs: 250 });
    for n in 0..8 {
        probes.push(Act::Claim {
            topic: n % 2,
            s: n / 2 % 2,
            lease: None,
        });
    }
    probes.into_iter().all(|act| {
        let before = model.clone();
        let (want, _) = model.step(act);
        clocks.mono.set(model.mono);
        clocks.wall.set(model.wall_now());
        match perform(q, &before, act) {
            None => true,
            Some(got) => got.ok() == want,
        }
    })
}

/// How a run ended.
pub enum End {
    /// The whole script ran and agreed with the model.
    Finished(Box<Model>),
    /// The medium failed; the reopened queue must be one of these (reopened).
    Interrupted(Vec<Model>),
    /// The queue and the model disagreed, or an invariant broke.
    Wrong(&'static str),
}

/// Runs `script` from `model` on `medium`, comparing every answer and view.
pub fn run<O: Opener, M: LogMedium>(
    opener: &O,
    medium: &mut M,
    mut model: Model,
    script: &[Act],
    invariants: &mut Invariants,
) -> End
where
    M::Error: std::fmt::Debug,
{
    let clocks = Clocks::default();
    let mut next = 0;
    loop {
        let set = |model: &Model| {
            clocks.mono.set(model.mono);
            clocks.wall.set(model.wall_now());
        };
        set(&model);
        let opened = opener.open(&mut *medium, LIMITS, config(), clocks.clone());
        let (mut q, reopened) = match opened {
            Ok(opened) => opened,
            Err(QueueError::Log(e)) => {
                invariants.medium_error = Some(format!("{e:?}"));
                // The failed open may have made a torn hold durable.
                let held = model.held_after_loss();
                return End::Interrupted(vec![model, held]);
            }
            Err(_) => return End::Wrong("open refused a queue it wrote"),
        };
        model = after_open(&model, &reopened);
        match shows(&mut q, &model) {
            Ok(true) => {}
            Ok(false) => return End::Wrong("state after open differs"),
            Err(e) => {
                invariants.medium_error = Some(e);
                return End::Interrupted(vec![model]);
            }
        }
        loop {
            let Some(&act) = script.get(next) else {
                return End::Finished(Box::new(model));
            };
            next += 1;
            if matches!(act, Act::Restart) {
                break;
            }
            let before = model.clone();
            let (expected, states) = model.step(act);
            set(&model);
            let got = match perform(&mut q, &before, act) {
                None => continue,
                Some(got) => got,
            };
            let got = match got {
                Ok(a) => a,
                Err(QueueError::Log(LogError::Medium(e))) => {
                    invariants.medium_error = Some(format!("Medium({e:?})"));
                    // `replay` reads the payload before it writes: a failed
                    // read changes nothing and does not poison.
                    let reads_first = matches!(act, Act::Replay { .. });
                    if !matches!(q.compact(), Err(QueueError::Log(LogError::Poisoned)))
                        && !reads_first
                    {
                        return End::Wrong("not poisoned after a medium error");
                    }
                    let mut candidates = vec![before];
                    candidates.extend(states);
                    return End::Interrupted(candidates);
                }
                Err(_) => return End::Wrong("unexpected error"),
            };
            if let Err(broken) = invariants.check(&q, act, &got, &before) {
                return End::Wrong(broken);
            }
            if expected != Some(got) {
                return End::Wrong("answer differs from the model");
            }
            match shows(&mut q, &model) {
                Ok(true) => {}
                Ok(false) => return End::Wrong("state differs from the model"),
                Err(e) => {
                    invariants.medium_error = Some(e);
                    return End::Interrupted(vec![model]);
                }
            }
        }
    }
}

/// What `model` should look like after an open that reported `reopened`.
pub fn after_open(model: &Model, reopened: &Reopened) -> Model {
    let lost = reopened.recovery.tail == record_log::Tail::Torn || reopened.recovery.salvaged;
    match lost {
        true => model.held_after_loss().reopened(),
        false => model.reopened(),
    }
}

/// Reopens what a crash left and finds the candidate it shows, keys included.
pub fn recover<O: Opener>(
    opener: &O,
    medium: &MemoryMedium,
    candidates: &[Model],
) -> Result<Model, &'static str> {
    let clocks_for = |m: &Model| {
        let clocks = Clocks::default();
        clocks.mono.set(m.mono);
        clocks.wall.set(m.wall_now());
        clocks
    };
    for candidate in &candidates
        .iter()
        .flat_map(Model::part_returned)
        .collect::<Vec<_>>()
    {
        let expected = candidate.reopened();
        let mut copy = medium.clone();
        let clocks = clocks_for(&expected);
        let (mut q, reopened) = opener
            .open(&mut copy, LIMITS, config(), clocks.clone())
            .map_err(|_| "open failed after a crash")?;
        // Lost records: everything unsettled must come back held.
        let expected = after_open(candidate, &reopened);
        if shows(&mut q, &expected) == Ok(true) && remembers(&mut q, &expected, &clocks) {
            return Ok(candidate.clone());
        }
    }
    Err("recovered state is neither before nor after")
}

// ── Crashes ─────────────────────────────────────────────────────────────────

/// A medium whose `sync` does nothing.
pub struct NoSync<M>(pub M);

impl<M: LogMedium> LogMedium for NoSync<M> {
    type Error = M::Error;
    fn geometry(&self) -> Geometry {
        self.0.geometry()
    }
    fn read(&mut self, seg: u16, offset: u32, buf: &mut [u8]) -> Result<(), M::Error> {
        self.0.read(seg, offset, buf)
    }
    fn append(&mut self, seg: u16, offset: u32, data: &[u8]) -> Result<(), M::Error> {
        self.0.append(seg, offset, data)
    }
    fn sync(&mut self, _seg: u16) -> Result<(), M::Error> {
        Ok(())
    }
    fn erase(&mut self, seg: u16) -> Result<(), M::Error> {
        self.0.erase(seg)
    }
}

pub const OPS: [MediumOp; 4] = [
    MediumOp::Read,
    MediumOp::Append,
    MediumOp::Sync,
    MediumOp::Erase,
];

/// Every effect but `FlipBit`, which is damage rather than a crash and has its
/// own tests.
pub const EFFECTS: [MediumEffect; 11] = [
    MediumEffect::CrashBefore,
    MediumEffect::CrashAfter,
    MediumEffect::LoseUnsynced,
    MediumEffect::TornAppend { keep: 0 },
    MediumEffect::TornAppend { keep: 1 },
    MediumEffect::TornAppend { keep: 22 },
    MediumEffect::TornAppend { keep: 45 },
    MediumEffect::TornAppend { keep: 100_000 },
    MediumEffect::ReadError,
    MediumEffect::SyncError,
    MediumEffect::Full,
];

pub fn applies(effect: MediumEffect, op: MediumOp) -> bool {
    match effect {
        MediumEffect::TornAppend { .. } | MediumEffect::Full => op == MediumOp::Append,
        MediumEffect::SyncError => op == MediumOp::Sync,
        MediumEffect::ReadError => op == MediumOp::Read,
        _ => true,
    }
}

/// One fault at one call.
#[derive(Clone, Copy, Debug)]
pub struct Fault {
    pub op: MediumOp,
    pub skip: u32,
    pub effect: MediumEffect,
    /// Which unsynced write units reach the medium at the power cut.
    pub pattern: u64,
}

/// What a crash run saw.
pub struct Crashed {
    /// The call the fault waits for happened.
    pub fired: bool,
    /// The medium error the queue reported.
    pub error: Option<String>,
}

/// Runs `script` with one fault, reboots, and checks what is recovered.
pub fn crash<O: Opener>(
    opener: &O,
    script: &[Act],
    fault: Fault,
    sync: bool,
) -> Result<Crashed, &'static str> {
    let mut faults = FaultPlan::new();
    faults.queue_after(fault.op, fault.skip, fault.effect);
    let mut medium = FaultyMedium::new(MemoryMedium::new(GEOMETRY), faults);
    let mut invariants = Invariants::default();
    let end = match sync {
        true => run(
            opener,
            &mut medium,
            Model::default(),
            script,
            &mut invariants,
        ),
        false => run(
            opener,
            &mut NoSync(&mut medium),
            Model::default(),
            script,
            &mut invariants,
        ),
    };
    let fired = medium.faults().pending() == 0;
    let candidates = match end {
        End::Wrong(why) => return Err(why),
        End::Finished(model) => vec![*model],
        End::Interrupted(candidates) => candidates,
    };
    let pattern = fault.pattern;
    let rebooted = medium.reboot_keeping(&mut |unit| pattern >> (unit % 64) & 1 == 1);
    recover(opener, &rebooted, &candidates)?;
    Ok(Crashed {
        fired,
        error: invariants.medium_error,
    })
}

/// The error a fired fault of this kind must surface as, if it surfaces.
pub fn expected_error(effect: MediumEffect) -> &'static str {
    match effect {
        MediumEffect::SyncError => "Medium(SyncFailed)",
        MediumEffect::Full => "Medium(Full)",
        MediumEffect::ReadError => "Medium(ReadFailed)",
        _ => "Medium(Crashed)",
    }
}

pub const PATTERNS: [u64; 4] = [u64::MAX, 0, 0x5555_5555_5555_5555, !1];

/// Each of `effects` at every call of every kind it applies to that `script`
/// makes. Returns how many crash points were tried and the first failure: a
/// wrong recovery, or the wrong typed error.
pub fn every_crash_point<O: Opener>(
    opener: &O,
    script: &[Act],
    effects: &[MediumEffect],
    patterns: &[u64],
) -> (u32, Option<(Fault, &'static str)>) {
    let mut tried = 0;
    for op in OPS {
        for &effect in effects {
            if !applies(effect, op) {
                continue;
            }
            'calls: for skip in 0.. {
                // Reads change nothing: one power-cut pattern is enough.
                let patterns = match op {
                    MediumOp::Read => &patterns[..1],
                    _ => patterns,
                };
                for &pattern in patterns {
                    let fault = Fault {
                        op,
                        skip,
                        effect,
                        pattern,
                    };
                    match crash(opener, script, fault, true) {
                        Ok(c) if !c.fired => break 'calls,
                        Ok(c) => {
                            tried += 1;
                            let wanted = expected_error(effect);
                            // A read error while looking at a payload is
                            // retried and never surfaces.
                            let retried = effect == MediumEffect::ReadError && c.error.is_none();
                            if !retried && c.error.as_deref() != Some(wanted) {
                                return (tried, Some((fault, "wrong typed error")));
                            }
                        }
                        Err(why) => return (tried, Some((fault, why))),
                    }
                }
            }
        }
    }
    (tried, None)
}

/// A script that does everything the queue can do.
pub fn scenario() -> Vec<Act> {
    use Act::*;
    let publish = |k, topic, pri, expires, latest| Publish {
        k,
        fp: 0,
        topic,
        pri,
        expires,
        latest,
    };
    let claim = |topic, s| Claim {
        topic,
        s,
        lease: None,
    };
    // `n` is taken modulo the next id, so `Cancel { n: 2 }` is message 3.
    vec![
        Own,
        publish(0, 0, 1, None, Some((0, 1))),
        Subscribe { topic: 0, s: 0 },
        Subscribe { topic: 1, s: 0 },
        publish(1, 0, 2, None, None),
        publish(2, 1, 0, None, Some((1, 1))),
        publish(3, 0, 0, Some(20), None),
        claim(0, 0),
        Release { t: 0, hold: true },
        Compact,
        Reprioritize {
            n: 0,
            pri: 2,
            dl: Some(1),
        },
        Unhold { n: 1, s: 0 },
        claim(0, 0),
        Renew { t: 0 },
        claim(1, 0),
        Ack { t: 0 },
        publish(4, 1, 1, None, Some((1, 2))),
        claim(1, 0),
        Advance { secs: 31 },
        Maintain,
        Complete { n: 2, s: 0 },
        Compact,
        Restart,
        Advance { secs: 10 },
        claim(0, 0),
        Advance { secs: 31 },
        Maintain,
        Advance { secs: 20 },
        claim(0, 0),
        // Message 1 has now failed twice.
        Restart,
        Replay { n: 0, s: 0, k: 5 },
        Discard { n: 3, s: 0 },
        publish(6, 0, 0, None, None),
        Cancel { n: 5 },
        publish(7, 1, 0, Some(5), None),
        Advance { secs: 6 },
        Maintain,
        Discard { n: 6, s: 0 },
        Subscribe { topic: 0, s: 1 },
        publish(0, 0, 0, None, None),
        Clock { present: false },
        claim(0, 1),
        Restart,
        Clock { present: true },
        Transfer { n: 2, topic: 0 },
        Advance { secs: 40 },
        claim(0, 0),
        Ack { t: 0 },
        claim(1, 0),
        Ack { t: 0 },
        Complete { n: 4, s: 0 },
        Advance { secs: 49 },
        Advance { secs: 49 },
        Advance { secs: 49 },
        Advance { secs: 49 },
        Advance { secs: 49 },
        Maintain,
        Compact,
        Restart,
        publish(1, 1, 0, None, None),
        publish(2, 1, 0, None, None),
        // Whichever of these names a message still undelivered moves it.
        Transfer { n: 7, topic: 0 },
        Transfer { n: 8, topic: 0 },
        Transfer { n: 9, topic: 0 },
        Transfer { n: 10, topic: 0 },
    ]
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
