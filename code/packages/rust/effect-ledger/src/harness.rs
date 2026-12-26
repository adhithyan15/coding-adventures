//! The test harness: a second, obvious implementation of the ledger (the
//! *model*), a driver that runs one script against the model and a real ledger
//! at once, and the fakes around them. Moved from `durable-queue`.
//!
//! The model is written from the specification (DQ05) and shares no
//! code with the crate.

#![cfg(test)]
#![allow(dead_code)]

extern crate std;

use std::boxed::Box;
use std::cell::Cell;
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::format;
use std::rc::Rc;
use std::string::String;
use std::vec;
use std::vec::Vec;

use coding_adventures_test_bootstrap::prng::SplitMix64;
use effect_ledger::*;
use fault_plan::FaultPlan;
use record_log::{
    FaultyMedium, Geometry, Log, LogError, LogLimits, LogMedium, MediumEffect, MediumOp,
    MemoryMedium, RecordStore, Tail,
};

pub const GEOMETRY: Geometry = Geometry {
    segments: 21,
    segment_bytes: 1024,
    erased: 0xFF,
    write_unit: 1,
};

pub const LIMITS: LogLimits = LogLimits {
    max_record: 600,
    reserve_segments: 10,
};

pub const HISTORY: usize = 4;
pub const MAX_ENTRIES: usize = 4;
pub const MAX_KEYS: u32 = 10;
pub const MAX_AGE: u64 = 200;
pub const MAX_MESSAGE_AGE: u64 = 100;
pub const MAX_ATTEMPTS: u8 = 2;
pub const KEYS: u8 = 8;
pub const EVENTS: u8 = 4;
pub const SCOPES: u8 = 2;

pub fn config() -> LedgerConfig {
    LedgerConfig {
        max_entries: MAX_ENTRIES as u32,
        max_meta: 4,
        max_checkpoint: 8,
        max_attempts: MAX_ATTEMPTS,
        max_keys: MAX_KEYS,
        retention_secs: MAX_AGE,
        max_message_age_secs: MAX_MESSAGE_AGE,
        history: HISTORY as u16,
    }
}

pub fn scope(n: u8) -> Scope {
    Scope::new(&[b'a' + n]).unwrap()
}

/// Clocks the test moves by hand.
#[derive(Clone, Default)]
pub struct Clocks {
    pub mono: Rc<Cell<u64>>,
    pub wall: Rc<Cell<Option<u64>>>,
}

impl TimeSource for Clocks {
    fn mono(&mut self) -> Ticks {
        Ticks(self.mono.get())
    }
    fn wall(&mut self) -> Option<WallSecs> {
        self.wall.get().map(WallSecs)
    }
}

/// Fake run numbers: never the same twice in one test process.
pub struct Nonces;

impl NonceSource for Nonces {
    fn nonce(&mut self) -> Option<u64> {
        use std::sync::atomic::{AtomicU64, Ordering};
        static NEXT: AtomicU64 = AtomicU64::new(1);
        Some(NEXT.fetch_add(1, Ordering::Relaxed))
    }
}

/// What opening gives.
pub type Opening<M, E> = Result<(Ledger<Log<M>>, Reopened), LedgerError<E>>;

/// How to open a ledger: the public way, or a mutant.
pub trait Opener {
    fn open<M: LogMedium>(
        &self,
        medium: M,
        limits: LogLimits,
        config: LedgerConfig,
        clocks: Clocks,
    ) -> Opening<M, M::Error>;
}

pub struct Public;

impl Opener for Public {
    fn open<M: LogMedium>(
        &self,
        medium: M,
        limits: LogLimits,
        config: LedgerConfig,
        clocks: Clocks,
    ) -> Opening<M, M::Error> {
        Ledger::open(medium, limits, config, Box::new(clocks), &mut Nonces)
    }
}

// ── The script ──────────────────────────────────────────────────────────────

#[derive(Clone, Copy, Debug)]
pub enum Act {
    Deliver {
        k: u8,
    },
    Begin {
        k: u8,
        fp: u8,
        scope: u8,
        block: bool,
        within: Option<u8>,
        confirm: Option<u8>,
        rev: u8,
    },
    Renew {
        t: u8,
    },
    Checkpoint {
        t: u8,
        c: u8,
    },
    /// 0 confirmed, 1 sent, 2 failed (retry), 3 failed, 4 not started,
    /// 5 unknown.
    Ended {
        t: u8,
        how: u8,
    },
    /// 0 confirm, 1 retry, 2 abandon.
    Resolve {
        k: u8,
        how: u8,
        event: Option<(u8, u8)>,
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

/// A random step, weighted so that effects get through their whole life.
pub fn act(rng: &mut SplitMix64) -> Act {
    let small = |rng: &mut SplitMix64, n: u64| rng.bounded(n) as u8;
    let maybe = |rng: &mut SplitMix64, n: u64| (rng.bounded(2) == 0).then(|| rng.bounded(n) as u8);
    let t = small(rng, 4);
    let k = small(rng, u64::from(KEYS));
    match rng.bounded(32) {
        0..=2 => Act::Deliver { k },
        3..=10 => Act::Begin {
            k,
            fp: u8::from(rng.bounded(8) == 0),
            scope: small(rng, u64::from(SCOPES)),
            block: rng.bounded(3) != 0,
            within: maybe(rng, 40),
            confirm: maybe(rng, 20),
            rev: small(rng, 3),
        },
        11 => Act::Renew { t },
        12 => Act::Checkpoint {
            t,
            c: small(rng, 8),
        },
        13..=18 => Act::Ended {
            t,
            how: small(rng, 6),
        },
        19..=22 => Act::Resolve {
            k,
            how: small(rng, 3),
            event: (rng.bounded(2) == 0)
                .then(|| (small(rng, u64::from(EVENTS)), u8::from(rng.bounded(6) == 0))),
        },
        23 => Act::Advance {
            secs: small(rng, 25),
        },
        24 => Act::Clock {
            present: rng.bounded(3) != 0,
        },
        25 | 26 => Act::Maintain,
        27 => Act::Compact,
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
    Delivered(Delivered),
    Begun(u8),
    Blocked(u8),
    NotBeginnable(EntryState),
    Conflict,
    Held,
    TooOld,
    Ok,
    State(EntryState),
    Resolved(Resolved),
    Notices(Vec<Notice>),
    NotFound,
    NotAllowed(EntryState),
    Stale,
    Full,
}

pub fn key(k: u8) -> Key {
    Key::new(&[b'k', k]).unwrap()
}

pub fn fp(f: u8) -> Fingerprint {
    Fingerprint([f; 32])
}

pub fn event(e: u8, f: u8) -> EventKey {
    EventKey {
        key: Key::new(&[b'e', e]).unwrap(),
        fingerprint: fp(f),
    }
}

fn seen() -> Confirmation {
    Confirmation {
        kind: ConfirmKind::Observation,
        evidence: Outcome::new(b"ev").unwrap(),
    }
}

fn reason(r: &str) -> Outcome {
    Outcome::new(r.as_bytes()).unwrap()
}

fn source(k: u8) -> Source {
    match k % 2 {
        0 => Source::Person,
        _ => Source::Policy,
    }
}

// ── The model ───────────────────────────────────────────────────────────────

#[derive(Clone, PartialEq, Debug)]
pub struct MEntry {
    pub fp: u8,
    pub scope: u8,
    pub block: bool,
    pub state: EntryState,
    pub attempt: u8,
    pub rev: u64,
    pub retried: Option<Source>,
    pub within: Option<u8>,
    pub confirm: Option<u8>,
    pub confirm_by: Option<u64>,
    pub reason: Vec<u8>,
    pub checkpoint: Vec<u8>,
    /// When the publisher says the message was published.
    pub published: u64,
    deadline: Option<u64>,
}

#[derive(Clone, PartialEq, Debug)]
pub struct Past {
    pub k: u8,
    pub scope: u8,
    pub state: EntryState,
    pub attempt: u8,
    pub rev: u64,
    pub confirmation: Option<ConfirmKind>,
    pub reason: Vec<u8>,
}

#[derive(Clone, PartialEq, Debug)]
pub struct MKey {
    pub fp: u8,
    /// The message an event was for.
    pub k: u8,
    /// `(state, time, completion order)`.
    pub done: Option<(EntryState, Option<u64>, u64)>,
}

#[derive(Clone, Debug)]
pub struct Model {
    pub entries: BTreeMap<u8, MEntry>,
    pub past: VecDeque<Past>,
    pub keys: BTreeMap<u8, MKey>,
    pub events: BTreeMap<u8, MKey>,
    pub epoch: u64,
    pub wall: u64,
    pub clock: bool,
    pub mono: u64,
    pub held: Option<HoldReason>,
    /// The latest completion time of any forgotten message key.
    pub forgotten: Option<u64>,
    completions: u64,
    /// `(epoch, message, attempt)`, in the order the driver got them.
    tokens: Vec<(u64, u8, u8)>,
}

impl Default for Model {
    fn default() -> Self {
        Model {
            entries: BTreeMap::new(),
            past: VecDeque::new(),
            keys: BTreeMap::new(),
            events: BTreeMap::new(),
            epoch: 0,
            wall: 1_000,
            clock: true,
            mono: 0,
            held: None,
            forgotten: None,
            completions: 0,
            tokens: Vec::new(),
        }
    }
}

fn view_of(k: u8, e: &MEntry) -> EntryView {
    EntryView {
        message: key(k),
        scope: scope(e.scope),
        state: e.state,
        attempt: e.attempt,
        policy_rev: e.rev,
        retried_by: e.retried,
        confirm_by: e.confirm_by.map(WallSecs),
        confirmation: None,
        reason: Outcome::new(&e.reason).unwrap(),
        meta: vec![k],
        checkpoint: e.checkpoint.clone(),
    }
}

impl Model {
    pub fn wall_now(&self) -> Option<u64> {
        self.clock.then_some(self.wall)
    }

    /// Where `entries()` says everything is.
    pub fn views(&self) -> Vec<EntryView> {
        let live = self.entries.iter().map(|(&k, e)| view_of(k, e));
        live.chain(self.past.iter().map(|p| EntryView {
            message: key(p.k),
            scope: scope(p.scope),
            state: p.state,
            attempt: p.attempt,
            policy_rev: p.rev,
            retried_by: None,
            confirm_by: None,
            confirmation: p.confirmation,
            reason: Outcome::new(&p.reason).unwrap(),
            meta: vec![p.k],
            checkpoint: Vec::new(),
        }))
        .collect()
    }

    /// What `open` does to a ledger a process left behind.
    pub fn reopened(&self) -> Model {
        let mut m = self.clone();
        m.epoch += 1;
        for e in m.entries.values_mut() {
            if e.state == EntryState::Began {
                e.state = EntryState::InDoubt;
            }
            e.deadline = None;
        }
        m
    }

    /// What a torn or salvaged open does on top.
    pub fn lost(mut self, cause: HoldReason) -> Model {
        for e in self.entries.values_mut() {
            if matches!(e.state, EntryState::Began | EntryState::Rearmed) {
                e.state = EntryState::InDoubt;
                e.confirm_by = None;
                e.deadline = None;
            }
        }
        if self.held != Some(HoldReason::Salvaged) {
            self.held = Some(cause);
        }
        self
    }

    /// `reopened`, plus whatever `found` says was lost.
    pub fn recovered(&self, found: &Reopened) -> Model {
        let m = self.reopened();
        if found.recovery.salvaged {
            m.lost(HoldReason::Salvaged)
        } else if found.recovery.tail == Tail::Torn {
            m.lost(HoldReason::Torn)
        } else {
            m
        }
    }

    fn live(&self, k: u8) -> Result<&MEntry, Answer> {
        self.entries
            .get(&k)
            .ok_or_else(|| match self.past.iter().rev().find(|p| p.k == k) {
                Some(p) => Answer::NotAllowed(p.state),
                None => Answer::NotFound,
            })
    }

    fn finish(&mut self, k: u8, state: EntryState, conf: Option<ConfirmKind>, r: &[u8]) {
        let e = self.entries.remove(&k).unwrap();
        self.completions += 1;
        // Never before the message was published.
        let at = self.wall_now().max(Some(e.published));
        let done = Some((state, at, self.completions));
        self.keys.get_mut(&k).unwrap().done = done;
        self.past.push_back(Past {
            k,
            scope: e.scope,
            state,
            attempt: e.attempt,
            rev: e.rev,
            confirmation: conf,
            reason: r.to_vec(),
        });
        while self.past.len() > HISTORY {
            self.past.pop_front();
        }
    }

    fn expired(&self, table: &BTreeMap<u8, MKey>) -> Vec<u8> {
        let mut done: Vec<(u64, u8, Option<u64>)> = table
            .iter()
            .filter_map(|(&k, e)| e.done.map(|d| (d.2, k, d.1)))
            .collect();
        done.sort_unstable();
        done.iter()
            .filter(|&&(_, _, at)| {
                at.zip(self.wall_now())
                    .is_some_and(|(at, now)| now.saturating_sub(at) >= MAX_AGE)
            })
            .map(|&(_, k, _)| k)
            .collect()
    }

    fn token(&self, t: u8) -> Option<(usize, u8, u8)> {
        let n = self.tokens.len();
        (n > 0).then(|| {
            let i = n - 1 - usize::from(t) % n.min(4);
            (i, self.tokens[i].1, self.tokens[i].2)
        })
    }

    fn valid(&self, t: u8) -> Result<u8, Answer> {
        let (i, k, attempt) = self.token(t).ok_or(Answer::Stale)?;
        match self.entries.get(&k) {
            Some(e)
                if self.tokens[i].0 == self.epoch
                    && e.attempt == attempt
                    && e.state == EntryState::Began =>
            {
                Ok(k)
            }
            _ => Err(Answer::Stale),
        }
    }

    /// Applies one step. Returns the answer (`None` if the step calls nothing)
    /// and the states the ledger passes through, one per record it writes.
    pub fn step(&mut self, act: Act) -> (Option<Answer>, Vec<Model>) {
        match act {
            Act::Advance { secs } => {
                self.wall += u64::from(secs);
                self.mono += u64::from(secs) * 1_000_000;
                return (None, vec![]);
            }
            Act::Clock { present } => {
                self.clock = present;
                return (None, vec![]);
            }
            Act::Restart => {
                *self = self.reopened();
                return (None, vec![]);
            }
            Act::Renew { t } | Act::Checkpoint { t, .. } | Act::Ended { t, .. }
                if self.token(t).is_none() =>
            {
                return (None, vec![]);
            }
            _ => {}
        }
        let mut between = Vec::new();
        let answer = match self.run(act, &mut between) {
            Ok(a) | Err(a) => a,
        };
        between.push(self.clone());
        (Some(answer), between)
    }

    fn run(&mut self, act: Act, between: &mut Vec<Model>) -> Result<Answer, Answer> {
        use EntryState::*;
        // Never early: one tick more than asked, unless nothing was asked.
        let deadline = |w: Option<u8>, mono: u64| {
            w.map(|w| mono + u64::from(w) * 1_000_000 + u64::from(w > 0))
        };
        match act {
            Act::Deliver { k } => {
                let d = match self.entries.get_mut(&k) {
                    Some(e) => match e.state {
                        Began => {
                            e.state = InDoubt;
                            e.deadline = None;
                            Delivered::InDoubt
                        }
                        InDoubt => Delivered::InDoubt,
                        Awaiting => Delivered::Awaiting,
                        _ if self.held.is_some() => Delivered::Held,
                        _ => Delivered::Begin {
                            attempt: e.attempt + 1,
                        },
                    },
                    None => match self.keys.get(&k).and_then(|x| x.done) {
                        Some((state, ..)) => Delivered::Ended(state),
                        None if self.held.is_some() => Delivered::Held,
                        None => Delivered::Begin { attempt: 1 },
                    },
                };
                Ok(Answer::Delivered(d))
            }
            Act::Begin {
                k,
                fp,
                scope,
                block,
                within,
                confirm,
                rev,
            } => {
                if self.held.is_some() {
                    return Ok(Answer::Held);
                }
                let attempt = match self.entries.get(&k) {
                    Some(e) if e.fp != fp => return Ok(Answer::Conflict),
                    Some(e) if e.state != Rearmed => return Ok(Answer::NotBeginnable(e.state)),
                    Some(e) => e.attempt + 1,
                    None => match self.keys.get(&k) {
                        Some(x) if x.fp != fp => return Ok(Answer::Conflict),
                        Some(x) => return Ok(Answer::NotBeginnable(x.done.unwrap().0)),
                        None => 1,
                    },
                };
                let blocker = self
                    .entries
                    .iter()
                    .find(|(_, e)| e.state == InDoubt && e.block && e.scope == scope);
                if let Some((&by, _)) = blocker {
                    return Ok(Answer::Blocked(by));
                }
                let retried = self.entries.get(&k).and_then(|e| e.retried);
                // The publisher stamps every delivery, whatever clock the
                // ledger has; a later attempt never lowers the stamp.
                let published = self
                    .entries
                    .get(&k)
                    .map_or(self.wall, |e| e.published.max(self.wall));
                if !self.entries.contains_key(&k) {
                    if self.entries.len() >= MAX_ENTRIES {
                        return Err(Answer::Full);
                    }
                    self.keys.insert(k, MKey { fp, k, done: None });
                }
                let e = MEntry {
                    fp,
                    scope,
                    block,
                    state: Began,
                    attempt,
                    rev: u64::from(rev),
                    retried,
                    within,
                    confirm,
                    confirm_by: None,
                    reason: Vec::new(),
                    checkpoint: Vec::new(),
                    published,
                    deadline: deadline(within, self.mono),
                };
                self.entries.insert(k, e);
                self.tokens.push((self.epoch, k, attempt));
                Ok(Answer::Begun(attempt))
            }
            Act::Renew { t } => {
                let k = self.valid(t)?;
                let mono = self.mono;
                let e = self.entries.get_mut(&k).unwrap();
                e.deadline = deadline(e.within, mono);
                Ok(Answer::Ok)
            }
            Act::Checkpoint { t, c } => {
                let k = self.valid(t)?;
                self.entries.get_mut(&k).unwrap().checkpoint = vec![c; usize::from(c)];
                Ok(Answer::Ok)
            }
            Act::Ended { t, how } => {
                let k = self.valid(t)?;
                let wall = self.wall_now();
                let e = self.entries.get_mut(&k).unwrap();
                e.deadline = None;
                let state = match how {
                    0 => Done,
                    1 => Awaiting,
                    2 if e.attempt < MAX_ATTEMPTS => Rearmed,
                    2 | 3 => Dead,
                    4 if e.attempt < MAX_ATTEMPTS => Rearmed,
                    4 => Dead,
                    _ => InDoubt,
                };
                e.state = state;
                match state {
                    Done => self.finish(k, Done, Some(ConfirmKind::Observation), b"ev"),
                    Dead => self.finish(k, Dead, None, if how == 4 { b"ns" } else { b"no" }),
                    Awaiting => {
                        e.confirm_by = wall.zip(e.confirm).map(|(w, s)| w + u64::from(s));
                        e.reason = b"sent".to_vec();
                    }
                    Rearmed => {
                        e.reason = if how == 4 {
                            b"ns".to_vec()
                        } else {
                            b"no".to_vec()
                        };
                    }
                    _ => e.reason = b"?".to_vec(),
                }
                Ok(Answer::State(state))
            }
            Act::Resolve { k, how, event } => {
                if let Some((ev, f)) = event {
                    if let Some(had) = self.events.get(&ev) {
                        let r = match had.fp == f && had.k == k {
                            true => Resolved::AlreadyApplied(had.done.unwrap().0),
                            false => Resolved::Conflict,
                        };
                        return Ok(Answer::Resolved(r));
                    }
                }
                let e = self.live(k)?;
                let decidable =
                    matches!(e.state, Awaiting | InDoubt) || (e.state == Rearmed && how != 1);
                if !decidable {
                    return Err(Answer::NotAllowed(e.state));
                }
                let next = [Done, Rearmed, Dead][usize::from(how)];
                if let Some((ev, f)) = event {
                    self.completions += 1;
                    let done = Some((next, self.wall_now(), self.completions));
                    self.events.insert(ev, MKey { fp: f, k, done });
                }
                match next {
                    Done => self.finish(k, Done, Some(ConfirmKind::Observation), b"ev"),
                    Dead => self.finish(k, Dead, None, b"gone"),
                    _ => {
                        let e = self.entries.get_mut(&k).unwrap();
                        e.state = Rearmed;
                        e.retried = Some(source(k));
                        e.confirm_by = None;
                    }
                }
                Ok(Answer::Resolved(Resolved::Applied(next)))
            }
            Act::Maintain => Ok(Answer::Notices(self.maintain(between))),
            Act::Compact => Ok(Answer::Ok),
            Act::Advance { .. } | Act::Clock { .. } | Act::Restart => unreachable!(),
        }
    }

    fn maintain(&mut self, between: &mut Vec<Model>) -> Vec<Notice> {
        use EntryState::*;
        let mut notices = Vec::new();
        let mono = self.mono;
        let lapsed: Vec<u8> = self
            .entries
            .iter()
            .filter(|(_, e)| e.deadline.is_some_and(|d| mono >= d))
            .map(|(&k, _)| k)
            .collect();
        for k in lapsed {
            let e = self.entries.get_mut(&k).unwrap();
            e.state = InDoubt;
            e.deadline = None;
            notices.push(Notice::WithinPassed(key(k)));
            between.push(self.clone());
        }
        for (&k, e) in &self.entries {
            let overdue = e
                .confirm_by
                .zip(self.wall_now())
                .is_some_and(|(by, now)| now >= by);
            if overdue && e.state == Awaiting {
                notices.push(Notice::ConfirmationOverdue(key(k)));
            }
        }
        for k in self.expired(&self.keys) {
            let done = self.keys.remove(&k).and_then(|x| x.done);
            self.forgotten = self.forgotten.max(done.and_then(|d| d.1));
            between.push(self.clone());
        }
        for e in self.expired(&self.events) {
            if self.entries.contains_key(&self.events[&e].k) {
                continue;
            }
            self.events.remove(&e);
            between.push(self.clone());
        }
        notices
    }
}

// ── The driver ──────────────────────────────────────────────────────────────

fn answer<T, E: std::fmt::Debug>(
    result: Result<T, LedgerError<E>>,
    ok: impl FnOnce(T) -> Answer,
) -> Result<Answer, LedgerError<E>> {
    match result {
        Ok(v) => Ok(ok(v)),
        Err(LedgerError::NotFound) => Ok(Answer::NotFound),
        Err(LedgerError::NotAllowed { state }) => Ok(Answer::NotAllowed(state)),
        Err(LedgerError::StaleToken) => Ok(Answer::Stale),
        Err(LedgerError::Full) => Ok(Answer::Full),
        Err(e) => Err(e),
    }
}

/// Makes the call `act` stands for. `None` if it calls nothing.
pub fn perform<S: RecordStore>(
    q: &mut Ledger<S>,
    model: &Model,
    tokens: &mut Vec<Token>,
    act: Act,
) -> Option<Result<Answer, LedgerError<S::Error>>>
where
    S::Error: std::fmt::Debug,
{
    let token = |t: u8, tokens: &[Token]| model.token(t).and_then(|x| tokens.get(x.0).cloned());
    Some(match act {
        Act::Advance { .. } | Act::Clock { .. } | Act::Restart => return None,
        Act::Deliver { k } => answer(q.delivered(&key(k)), Answer::Delivered),
        Act::Begin {
            k,
            fp: f,
            scope: s,
            block,
            within,
            confirm,
            rev,
        } => {
            let meta = [k];
            let b = Begin {
                message: key(k),
                fingerprint: fp(f),
                scope: scope(s),
                on_in_doubt: if block {
                    OnInDoubt::Block
                } else {
                    OnInDoubt::Continue
                },
                policy_rev: u64::from(rev),
                published: Some(WallSecs(model.wall)),
                within_secs: within.map(u32::from),
                confirm_within: confirm.map(u32::from),
                meta: &meta,
            };
            answer(q.begin(b), |b| match b {
                Begun::Token(t) => {
                    let attempt = t.attempt;
                    tokens.push(t);
                    Answer::Begun(attempt)
                }
                Begun::Blocked { by } => Answer::Blocked(by.as_bytes()[1]),
                Begun::NotBeginnable(s) => Answer::NotBeginnable(s),
                Begun::Conflict => Answer::Conflict,
                Begun::Held => Answer::Held,
                // The driver publishes everything "now".
                Begun::TooOld => Answer::TooOld,
            })
        }
        Act::Renew { t } => answer(q.renew(&token(t, tokens)?), |()| Answer::Ok),
        Act::Checkpoint { t, c } => {
            let bytes = vec![c; usize::from(c)];
            answer(q.checkpoint(&token(t, tokens)?, &bytes), |()| Answer::Ok)
        }
        Act::Ended { t, how } => {
            let ended = match how {
                0 => Ended::Confirmed(seen()),
                1 => Ended::Sent(reason("sent")),
                2 | 3 => Ended::Failed {
                    retry: how == 2,
                    reason: reason("no"),
                },
                4 => Ended::NotStarted(reason("ns")),
                _ => Ended::Unknown(reason("?")),
            };
            answer(q.ended(&token(t, tokens)?, ended), Answer::State)
        }
        Act::Resolve { k, how, event: e } => {
            let resolve = match how {
                0 => Resolve::Confirm(seen()),
                1 => Resolve::Retry(source(k)),
                _ => Resolve::Abandon(reason("gone")),
            };
            let e = e.map(|(e, f)| event(e, f));
            answer(q.resolve(&key(k), resolve, e.as_ref()), Answer::Resolved)
        }
        Act::Maintain => answer(q.maintain(), Answer::Notices),
        Act::Compact => answer(q.compact(), |()| Answer::Ok),
    })
}

/// Invariants checked on the real ledger itself, whatever the model says.
#[derive(Default)]
pub struct Invariants {
    /// DQ-Q4: an acknowledged `begin` that nothing has re-armed.
    begun: BTreeSet<u8>,
    /// DQ-Q5: terminal entries and how they ended.
    ended: BTreeMap<(u8, u8, u64), EntryState>,
    /// DQ-Q9: what each message's doubt would block.
    blocks: BTreeMap<u8, u8>,
    /// The medium error the ledger reported, if any.
    pub medium_error: Option<String>,
}

impl Invariants {
    /// After a crash the recovered model says which unacknowledged changes
    /// landed.
    pub fn after_crash(&mut self, recovered: &Model) {
        let now = recovered.reopened();
        self.begun.retain(|k| {
            now.entries
                .get(k)
                .is_none_or(|e| e.state != EntryState::Rearmed)
        });
        self.ended.clear();
        self.blocks = now
            .entries
            .iter()
            .filter(|(_, e)| e.block)
            .map(|(&k, e)| (k, e.scope))
            .collect();
        self.medium_error = None;
    }

    pub fn check<S: RecordStore>(
        &mut self,
        q: &Ledger<S>,
        act: Act,
        answer: &Answer,
        tokens: &[Token],
        model: &Model,
    ) -> Result<(), &'static str> {
        match (act, answer) {
            (
                Act::Begin {
                    k, scope: s, block, ..
                },
                Answer::Begun(_),
            ) => {
                if self.begun.contains(&k) {
                    return Err("DQ-Q4: begun again without being re-armed");
                }
                let blocked = q
                    .in_doubt(&scope(s))
                    .any(|v| self.blocks.get(&v.message.as_bytes()[1]) == Some(&s));
                if blocked {
                    return Err("DQ-Q9: begun in a blocked scope");
                }
                self.begun.insert(k);
                match block {
                    true => self.blocks.insert(k, s),
                    false => self.blocks.remove(&k),
                };
                self.ended.retain(|&(had, ..), _| had != k);
            }
            (Act::Ended { t, .. }, Answer::State(EntryState::Rearmed)) => {
                if let Some(x) = model.token(t).and_then(|x| tokens.get(x.0)) {
                    self.begun.remove(&x.message.as_bytes()[1]);
                }
            }
            (Act::Resolve { k, .. }, Answer::Resolved(Resolved::Applied(EntryState::Rearmed))) => {
                self.begun.remove(&k);
            }
            (Act::Deliver { k }, Answer::Delivered(Delivered::Begin { attempt: 1 })) => {
                // Forgotten by retention: it is a new message.
                self.begun.remove(&k);
            }
            (Act::Maintain, _) => self.ended.clear(),
            _ => {}
        }
        for v in q.entries() {
            let id = (v.message.as_bytes()[1], v.attempt, v.policy_rev);
            if v.state == EntryState::Done && v.confirmation.is_none() {
                return Err("DQ-Q11: done without a confirmation");
            }
            if v.state.is_terminal() {
                if self.ended.get(&id).is_some_and(|&was| was != v.state) {
                    return Err("DQ-Q5: a terminal state changed");
                }
                self.ended.insert(id, v.state);
                self.begun.remove(&id.0);
            }
        }
        Ok(())
    }
}

/// Whether the ledger shows exactly what the model holds.
pub fn shows<S: RecordStore>(q: &mut Ledger<S>, model: &Model) -> Result<bool, String>
where
    S::Error: std::fmt::Debug,
{
    let views = model.views();
    if q.entries().collect::<Vec<_>>() != views {
        return Ok(false);
    }
    for n in 0..SCOPES {
        let got: Vec<Key> = q.in_doubt(&scope(n)).map(|v| v.message).collect();
        let want: Vec<Key> = views
            .iter()
            .filter(|v| v.state == EntryState::InDoubt && v.scope == scope(n))
            .map(|v| v.message.clone())
            .collect();
        if got != want {
            return Ok(false);
        }
    }
    let got: Vec<_> = q.awaiting().map(|v| (v.confirm_by, v.message)).collect();
    let mut want: Vec<_> = views
        .iter()
        .filter(|v| v.state == EntryState::Awaiting)
        .map(|v| (v.confirm_by, v.message.clone()))
        .collect();
    want.sort_by_key(|(by, m)| (by.is_none(), *by, m.clone()));
    Ok(got == want)
}

/// Asks the ledger about every message and event key. Changes a ledger with
/// begun attempts, so use it on a throw-away copy just opened.
pub fn remembers<S: RecordStore>(q: &mut Ledger<S>, model: &Model) -> bool
where
    S::Error: std::fmt::Debug,
{
    let events_fine = (0..EVENTS).all(|e| match model.events.get(&e) {
        Some(had) => {
            let got = q.resolve(
                &key(had.k),
                Resolve::Retry(Source::Person),
                Some(&event(e, had.fp)),
            );
            matches!(got, Ok(Resolved::AlreadyApplied(s)) if s == had.done.unwrap().0)
        }
        None => matches!(
            q.resolve(&key(99), Resolve::Retry(Source::Person), Some(&event(e, 0))),
            Err(LedgerError::NotFound)
        ),
    });
    let messages_fine = (0..KEYS).all(|k| {
        let want = model.clone().step(Act::Deliver { k }).0;
        matches!(q.delivered(&key(k)), Ok(d) if want == Some(Answer::Delivered(d)))
    });
    events_fine && messages_fine
}

/// How a run ended.
pub enum End {
    /// The whole script ran and agreed with the model.
    Finished(Box<Model>),
    /// The medium failed; the reopened ledger must be one of these (reopened).
    Interrupted(Vec<Model>),
    /// The ledger and the model disagreed, or an invariant broke.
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
    let mut tokens: Vec<Token> = Vec::new();
    // Tokens from before are stale: stand-ins keep the two lists in step.
    // Epoch 0 is never current.
    for &(_, k, attempt) in &model.tokens {
        tokens.push(Token {
            message: key(k),
            epoch: 0,
            nonce: 0,
            attempt,
        });
    }
    loop {
        let set = |model: &Model| {
            clocks.mono.set(model.mono);
            clocks.wall.set(model.wall_now());
        };
        set(&model);
        let opened = opener.open(&mut *medium, LIMITS, config(), clocks.clone());
        let (mut q, found) = match opened {
            Ok(opened) => opened,
            Err(LedgerError::Log(e)) => {
                invariants.medium_error = Some(format!("{e:?}"));
                return End::Interrupted(vec![model]);
            }
            Err(_) => return End::Wrong("open refused a ledger it wrote"),
        };
        model = model.recovered(&found);
        if q.held() != model.held {
            return End::Wrong("hold after open differs");
        }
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
            let got = match perform(&mut q, &before, &mut tokens, act) {
                None => continue,
                Some(got) => got,
            };
            let got = match got {
                Ok(a) => a,
                Err(LedgerError::Log(LogError::Medium(e))) => {
                    invariants.medium_error = Some(format!("Medium({e:?})"));
                    if !matches!(q.compact(), Err(LedgerError::Log(LogError::Poisoned))) {
                        return End::Wrong("not poisoned after a medium error");
                    }
                    let mut candidates = vec![before];
                    candidates.extend(states);
                    return End::Interrupted(candidates);
                }
                Err(_) => return End::Wrong("unexpected error"),
            };
            if let Err(broken) = invariants.check(&q, act, &got, &tokens, &before) {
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

/// Reopens what a crash left and finds the candidate it shows, keys included.
/// Returns that state as the next process will find it, hold and all.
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
    for candidate in candidates {
        let clocked = candidate.reopened();
        let mut copy = medium.clone();
        let (mut q, found) = opener
            .open(&mut copy, LIMITS, config(), clocks_for(&clocked))
            .map_err(|_| "open failed after a crash")?;
        let expected = candidate.recovered(&found);
        if q.held() == expected.held
            && shows(&mut q, &expected) == Ok(true)
            && remembers(&mut q, &expected)
        {
            return Ok(expected);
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
    /// The medium error the ledger reported.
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

/// A script that does everything the ledger can do.
pub fn scenario() -> Vec<Act> {
    use Act::*;
    let begin = |k, scope, within, confirm| Begin {
        k,
        fp: 0,
        scope,
        block: true,
        within,
        confirm,
        rev: 1,
    };
    let ended = |how| Ended { t: 0, how };
    let resolve = |k, how, event| Resolve { k, how, event };
    vec![
        Deliver { k: 0 },
        begin(0, 0, None, Some(5)),
        Checkpoint { t: 0, c: 3 },
        ended(1),
        begin(1, 1, Some(20), None),
        Renew { t: 0 },
        ended(0),
        begin(2, 1, None, None),
        ended(4),
        Compact,
        Deliver { k: 2 },
        begin(2, 1, None, None),
        ended(2),
        begin(3, 0, Some(10), Some(8)),
        Checkpoint { t: 0, c: 2 },
        begin(4, 1, None, None),
        Restart,
        // Doubt blocks its scope.
        begin(5, 0, None, None),
        resolve(3, 0, Some((0, 0))),
        resolve(3, 0, Some((0, 0))),
        resolve(4, 1, Some((1, 0))),
        resolve(0, 0, None),
        begin(4, 1, Some(30), None),
        Advance { secs: 24 },
        Advance { secs: 8 },
        Maintain,
        Deliver { k: 4 },
        resolve(4, 2, None),
        begin(5, 0, None, None),
        Deliver { k: 5 },
        resolve(5, 1, None),
        begin(5, 0, None, None),
        ended(3),
        begin(6, 0, None, Some(1)),
        ended(5),
        resolve(6, 1, None),
        begin(6, 0, None, Some(1)),
        ended(1),
        Advance { secs: 24 },
        Maintain,
        Clock { present: false },
        begin(7, 1, Some(5), None),
        Advance { secs: 24 },
        Maintain,
        Clock { present: true },
        Advance { secs: 24 },
        Advance { secs: 24 },
        Advance { secs: 24 },
        Advance { secs: 24 },
        Advance { secs: 24 },
        Advance { secs: 24 },
        Advance { secs: 24 },
        Advance { secs: 24 },
        Advance { secs: 24 },
        Maintain,
        Deliver { k: 0 },
        Restart,
        Compact,
        begin(0, 0, None, None),
    ]
}
