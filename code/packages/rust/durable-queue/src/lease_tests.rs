//! Leases between two workers, and the queue's configuration on reopening.
//!
//! The judge here is deliberately *not* the reference model of `harness`: it
//! keeps only what a worker can know (the token it was given and when, by its
//! own watch, that lease runs out) and states two safety rules and one
//! liveness rule:
//!
//! ```text
//!   never two owners    a claim hands out a message only if the other worker's
//!                       lease on it is over (acked, released, or run out)
//!   dead means dead     a lease that has run out renews, acks and releases
//!                       nothing, whether or not `maintain` has run
//!   nothing is lost     draining the queue without ever calling `maintain`
//!                       ends every published message
//! ```

#![cfg(test)]

extern crate std;

use crate::harness::Nonces;
use core::time::Duration;
use std::boxed::Box;
use std::cell::Cell;
use std::collections::BTreeMap;
use std::format;
use std::rc::Rc;
use std::vec::Vec;

use coding_adventures_test_bootstrap::pbt::{check_property, PbtOptions};
use coding_adventures_test_bootstrap::prng::SplitMix64;
use coding_adventures_test_bootstrap::verdict::Verdict;
use fault_plan::FaultPlan;
use record_log::{
    FaultyMedium, Geometry, Log, LogLimits, LogMedium, MediumEffect, MediumOp, MemoryMedium,
};

use crate::state::Switches;
use crate::*;

const GEOMETRY: Geometry = Geometry {
    segments: 19,
    segment_bytes: 1024,
    erased: 0xFF,
    write_unit: 1,
};

const LIMITS: LogLimits = LogLimits {
    max_record: 600,
    reserve_segments: 9,
};

const LEASE: u64 = 30;
const MESSAGES: usize = 3;

/// Clocks moved by hand, in seconds.
#[derive(Clone, Default)]
struct Clocks {
    mono: Rc<Cell<u64>>,
    wall: Rc<Cell<u64>>,
}

impl TimeSource for Clocks {
    fn mono(&mut self) -> Ticks {
        Ticks(self.mono.get().saturating_mul(1_000_000))
    }
    fn wall(&mut self) -> Option<WallSecs> {
        Some(WallSecs(self.wall.get()))
    }
}

/// Every topic has the same settings; the test chooses them.
#[derive(Clone, Copy)]
struct Policies {
    max_attempts: u8,
    capacity: u32,
}

const SOUND_POLICIES: Policies = Policies {
    max_attempts: 200,
    capacity: 16,
};

impl TopicPolicies for Policies {
    fn settings(&self, _: &TopicId) -> TopicSettings {
        TopicSettings {
            max_in_flight: 2,
            max_attempts: self.max_attempts,
            backoff: Duration::ZERO,
            lapse: LapsePolicy::Redeliver,
            key_release: KeyRelease::OnAck,
            index: IndexConfig {
                cost_bounds: Vec::new(),
                capacity: self.capacity,
                max_scan: 8,
            },
        }
    }
    fn policy(&self, _: &TopicId) -> Box<dyn OrderingPolicy> {
        Box::new(StrictPriority)
    }
}

fn config() -> QueueConfig {
    QueueConfig {
        max_messages: 8,
        max_topics: 2,
        max_subscriptions: 2,
        max_compact_keys: 2,
        max_meta: 4,
        max_payload: 16,
        lease: Some(Duration::from_secs(LEASE)),
        retention: Retention {
            max_entries: 12,
            max_completed: 8,
            max_age: None,
            min_age: None,
        },
        history: 8,
    }
}

fn open<M: LogMedium>(
    medium: M,
    clocks: &Clocks,
    policies: Policies,
    switches: Switches,
) -> Result<Queue<Log<M>>, QueueError<M::Error>> {
    Queue::open_with(
        medium,
        LIMITS,
        config(),
        Box::new(policies),
        Box::new(clocks.clone()),
        &mut Nonces,
        switches,
    )
    .map(|(q, _)| q)
}

fn topic() -> TopicId {
    TopicId::new(b"t").unwrap()
}

fn name() -> SubscriptionId {
    SubscriptionId::new(b"r").unwrap()
}

fn publish<M: LogMedium>(
    q: &mut Queue<Log<M>>,
    n: usize,
) -> Result<MessageId, QueueError<M::Error>> {
    let key = format!("m{n}");
    let published = q.publish(Publish {
        key: Key::new(key.as_bytes()).unwrap(),
        fingerprint: Fingerprint([0; 32]),
        topic: topic(),
        priority: Priority::default(),
        deadline: None,
        cost: Cost::default(),
        expires: None,
        latest: None,
        meta: b"",
        payload: b"x",
    })?;
    match published {
        Published::New(id) | Published::Duplicate(id, _) => Ok(id),
        other => panic!("{other:?}"),
    }
}

/// A queue holding `messages` messages for the one subscription.
fn seeded<M: LogMedium>(
    medium: M,
    clocks: &Clocks,
    switches: Switches,
) -> (Queue<Log<M>>, Vec<MessageId>)
where
    M::Error: core::fmt::Debug,
{
    let mut q = open(medium, clocks, SOUND_POLICIES, switches).unwrap();
    q.subscribe(&topic(), &name()).unwrap();
    let ids = (0..MESSAGES).map(|n| publish(&mut q, n).unwrap()).collect();
    (q, ids)
}

fn claim<M: LogMedium>(q: &mut Queue<Log<M>>) -> Result<Claim, QueueError<M::Error>> {
    q.claim_next(&topic(), &name(), &ClaimOptions::default())
}

fn token<M: LogMedium>(q: &mut Queue<Log<M>>) -> ClaimToken
where
    M::Error: core::fmt::Debug,
{
    match claim(q).unwrap() {
        Claim::Message(c) => c.token,
        other => panic!("expected a message, got {other:?}"),
    }
}

// ── A lapsed lease ──────────────────────────────────────────────────────────

/// What a lapsed lease can still do, without anybody calling `maintain`.
fn lapsed_lease_is_dead(switches: Switches) {
    let clocks = Clocks::default();
    let mut medium = MemoryMedium::new(GEOMETRY);
    let (mut q, _) = seeded(&mut medium, &clocks, switches);
    let old = token(&mut q);
    // The last instant at which the lease stands.
    clocks.mono.set(LEASE - 1);
    assert_eq!(q.renew(&old), Ok(()));
    // A jump far past the renewed deadline.
    clocks.mono.set(10_000);
    assert_eq!(q.renew(&old), Err(QueueError::StaleClaim));
    assert_eq!(q.ack(&old), Err(QueueError::StaleClaim));
    assert_eq!(q.release(&old, None), Err(QueueError::StaleClaim));
    // `claim_next` alone redelivers it, under a new fence.
    let new = token(&mut q);
    assert_eq!(new.id, old.id);
    assert!(new.fence > old.fence);
    assert_eq!(q.ack(&old), Err(QueueError::StaleClaim));
    assert_eq!(q.ack(&new), Ok(()));
}

#[test]
fn a_lapsed_lease_is_dead_before_maintain_runs() {
    lapsed_lease_is_dead(Switches::SOUND);
}

/// A lease lasts at least its length (the reading it started from was rounded
/// down, so the deadline is one tick later), and then it is over: the same
/// boundary `maintain` uses.
#[test]
fn a_lease_is_over_at_its_deadline_and_a_wall_jump_does_not_end_it() {
    let clocks = Clocks::default();
    let mut medium = MemoryMedium::new(GEOMETRY);
    let (mut q, _) = seeded(&mut medium, &clocks, Switches::SOUND);
    let held = token(&mut q);
    // Leases are counted on the monotonic clock only.
    clocks.wall.set(1 << 40);
    assert_eq!(q.renew(&held), Ok(()));
    clocks.mono.set(LEASE);
    assert_eq!(q.renew(&held), Ok(()), "not a tick early");
    clocks.mono.set(2 * LEASE + 1);
    assert_eq!(q.ack(&held), Err(QueueError::StaleClaim));
}

/// Dead consumers must not hold `max_in_flight` for ever.
#[test]
fn dead_consumers_do_not_keep_the_subscription_at_capacity() {
    let clocks = Clocks::default();
    let mut medium = MemoryMedium::new(GEOMETRY);
    let (mut q, _) = seeded(&mut medium, &clocks, Switches::SOUND);
    let first = token(&mut q);
    token(&mut q);
    assert_eq!(claim(&mut q), Ok(Claim::AtCapacity));
    clocks.mono.set(LEASE + 1);
    assert_eq!(token(&mut q).id, first.id);
}

/// `claim_next` now writes the lapse records itself. A fault at every medium
/// call of that step must leave a queue that reopens with every message and
/// refuses the dead token.
#[test]
fn a_fault_while_claim_next_lapses_leases_loses_nothing() {
    let faults = [
        (MediumOp::Append, MediumEffect::CrashBefore),
        (MediumOp::Append, MediumEffect::CrashAfter),
        (MediumOp::Append, MediumEffect::TornAppend { keep: 0 }),
        (MediumOp::Append, MediumEffect::TornAppend { keep: 9 }),
        (MediumOp::Append, MediumEffect::Full),
        (MediumOp::Sync, MediumEffect::CrashBefore),
        (MediumOp::Sync, MediumEffect::CrashAfter),
        (MediumOp::Sync, MediumEffect::LoseUnsynced),
        (MediumOp::Sync, MediumEffect::SyncError),
    ];
    for (op, effect) in faults {
        let mut skip = 0;
        while fault_one(op, effect, skip) {
            skip += 1;
        }
        // The fault reached the lapsing claim at least once.
        assert!(skip > 0, "{op:?} {effect:?} never fired");
    }
}

/// One run of the scenario with one fault at the `skip`th such call of the
/// reopening and the lapsing claim; `false` once the fault falls beyond them.
fn fault_one(op: MediumOp, effect: MediumEffect, skip: u32) -> bool {
    let clocks = Clocks::default();
    let mut plan = FaultPlan::new();
    // The seeding below runs unfaulted: count its calls of this kind first.
    let seed_calls = {
        let mut probe = FaultyMedium::new(MemoryMedium::new(GEOMETRY), FaultPlan::new());
        two_held(&mut probe, &Clocks::default());
        probe.faults().trace().iter().filter(|t| t.op == op).count() as u32
    };
    plan.queue_after(op, seed_calls + skip, effect);
    let mut medium = FaultyMedium::new(MemoryMedium::new(GEOMETRY), plan);
    let (old, ids) = {
        let (mut q, ids) = seeded(&mut medium, &clocks, Switches::SOUND);
        let old = token(&mut q);
        token(&mut q);
        clocks.mono.set(LEASE + 1);
        // The step under test, in the process that is running.
        let _ = claim(&mut q);
        (old, ids)
    };
    let fired = medium.faults().pending() == 0;
    let mut after = medium.reboot_keeping(&mut |unit| unit % 2 == 0);
    let mut q = open(&mut after, &clocks, SOUND_POLICIES, Switches::SOUND).unwrap();
    let ids: Vec<MessageId> = ids
        .iter()
        .map(|id| MessageId {
            incarnation: q.incarnation(),
            ..*id
        })
        .collect();
    for id in &ids {
        assert!(
            q.get(*id).unwrap().is_some(),
            "{op:?} {effect:?} {skip}: lost"
        );
    }
    // Stale either way: the lease is over, or records were lost.
    assert!(matches!(
        q.ack(&old),
        Err(QueueError::StaleClaim | QueueError::StaleIncarnation)
    ));
    // Lost records hold everything until somebody lifts it; do so.
    let held: Vec<MessageId> = ids
        .iter()
        .copied()
        .filter(|&id| q.get(id).unwrap().unwrap().deliveries[0].hold == Some(HoldReason::Torn))
        .collect();
    if !held.is_empty() {
        assert_eq!(held.len(), ids.len(), "{op:?} {effect:?} {skip}");
        assert_eq!(claim(&mut q).unwrap(), Claim::Empty);
        for id in held {
            q.unhold(id, &name()).unwrap();
        }
    }
    let mut ended = 0;
    while let Claim::Message(c) = claim(&mut q).unwrap() {
        q.ack(&c.token).unwrap();
        ended += 1;
    }
    assert_eq!(ended, MESSAGES, "{op:?} {effect:?} {skip}");
    fired
}

fn two_held<M: LogMedium>(medium: M, clocks: &Clocks)
where
    M::Error: core::fmt::Debug,
{
    let (mut q, _) = seeded(medium, clocks, Switches::SOUND);
    token(&mut q);
    token(&mut q);
}

// ── Two workers ─────────────────────────────────────────────────────────────

#[derive(Clone, Copy, Debug)]
enum Step {
    Claim(usize),
    Ack(usize),
    Renew(usize),
    Release(usize),
    Sleep(u64),
    Maintain,
    Reopen,
}

fn step(rng: &mut SplitMix64) -> Step {
    let w = rng.bounded(2) as usize;
    match rng.bounded(14) {
        0..=3 => Step::Claim(w),
        4 | 5 => Step::Ack(w),
        6 => Step::Renew(w),
        7 => Step::Release(w),
        8..=11 => Step::Sleep(1 + rng.bounded(LEASE + 5)),
        12 => Step::Maintain,
        _ => Step::Reopen,
    }
}

/// Runs a script; `false` if a rule is broken.
fn two_workers(script: &[Step], switches: Switches) -> bool {
    let clocks = Clocks::default();
    let mut medium = MemoryMedium::new(GEOMETRY);
    let ids = seeded(&mut medium, &clocks, switches).1;
    // What each worker holds: the token and, by its own watch, the deadline.
    let mut held: [BTreeMap<MessageId, (ClaimToken, u64)>; 2] = Default::default();
    let mut script = script.iter();
    loop {
        let mut q = open(&mut medium, &clocks, SOUND_POLICIES, switches).unwrap();
        let reopen = loop {
            let Some(&next) = script.next() else {
                break false;
            };
            let now = clocks.mono.get();
            match next {
                Step::Sleep(secs) => clocks.mono.set(now + secs),
                Step::Maintain => {
                    q.maintain().unwrap();
                }
                Step::Reopen => break true,
                Step::Claim(w) => {
                    if let Claim::Message(c) = claim(&mut q).unwrap() {
                        let other = held[1 - w].get(&c.view.id);
                        let own = held[w].get(&c.view.id);
                        // Nobody, this worker included, still stands on it.
                        if other.into_iter().chain(own).any(|h| h.1 != 0 && now <= h.1) {
                            return false;
                        }
                        held[w].insert(c.view.id, (c.token, now + LEASE));
                    }
                }
                Step::Ack(w) | Step::Renew(w) | Step::Release(w) => {
                    let Some((id, (token, until))) = held[w].pop_first() else {
                        continue;
                    };
                    let answer = match next {
                        Step::Ack(_) => q.ack(&token),
                        Step::Renew(_) => q.renew(&token),
                        _ => q.release(&token, None),
                    };
                    // A standing lease is accepted, a lapsed one refused.
                    let expected = match until != 0 && now <= until {
                        true => Ok(()),
                        false => Err(QueueError::StaleClaim),
                    };
                    if answer != expected {
                        return false;
                    }
                    if matches!(next, Step::Renew(_)) && answer.is_ok() {
                        held[w].insert(id, (token, now + LEASE));
                    }
                }
            }
        };
        if reopen {
            // Every lease of the previous run is over.
            for h in held.iter_mut().flat_map(|h| h.values_mut()) {
                h.1 = 0;
            }
            continue;
        }
        // Nothing is lost: drain without `maintain`.
        clocks.mono.set(clocks.mono.get() + LEASE + 1);
        while let Claim::Message(c) = claim(&mut q).unwrap() {
            q.ack(&c.token).unwrap();
        }
        return ids.iter().all(|&id| {
            q.get(id)
                .unwrap()
                .is_some_and(|m| m.state == MessageState::Acked)
        });
    }
}

#[test]
fn two_interleaved_workers_never_both_own_and_nothing_is_lost() {
    let verdict = |switches: Switches| -> Verdict {
        let options = PbtOptions {
            num_tests: 600,
            max_retries: 100,
            max_shrink_steps: 100,
            is_ci: true,
        };
        check_property(
            0xD002_0002,
            &options,
            |rng| Ok((0..40).map(|_| step(rng)).collect::<Vec<_>>()),
            |script| two_workers(script, switches),
            |v, _| (v, 0),
        )
    };
    assert_eq!(verdict(Switches::SOUND), Verdict::Pass);
    // Mutant: a lease is over only once `maintain` says so.
    let mutant = Switches {
        lapse_only_in_maintain: true,
        ..Switches::SOUND
    };
    assert_ne!(verdict(mutant), Verdict::Pass);
}

#[test]
#[should_panic]
fn mutant_lapsing_only_in_maintain_is_caught() {
    lapsed_lease_is_dead(Switches {
        lapse_only_in_maintain: true,
        ..Switches::SOUND
    });
}

// ── A configuration mistake must not destroy data ───────────────────────────

/// Reopening with settings that could not have accepted the messages is
/// refused before anything is written, and the right settings find everything.
#[test]
fn a_bad_topic_setting_is_refused_on_open_and_writes_nothing() {
    let clocks = Clocks::default();
    let mut medium = MemoryMedium::new(GEOMETRY);
    let ids = seeded(&mut medium, &clocks, Switches::SOUND).1;
    let before: Vec<Vec<u8>> = (0..GEOMETRY.segments)
        .map(|s| medium.segment(s).to_vec())
        .collect();
    for bad in [
        Policies {
            max_attempts: 0,
            ..SOUND_POLICIES
        },
        Policies {
            capacity: MESSAGES as u32 - 1,
            ..SOUND_POLICIES
        },
        Policies {
            capacity: 0,
            ..SOUND_POLICIES
        },
    ] {
        let opened = open(&mut medium, &clocks, bad, Switches::SOUND);
        assert_eq!(opened.err(), Some(QueueError::BadConfig));
        for s in 0..GEOMETRY.segments {
            assert_eq!(medium.segment(s), &before[usize::from(s)][..]);
        }
    }
    let q = open(&mut medium, &clocks, SOUND_POLICIES, Switches::SOUND).unwrap();
    assert_eq!(q.dead(&topic()).count(), 0);
    assert!(ids.iter().all(|&id| q.get(id).unwrap().is_some()));
}

// ── Settings that go bad while running, and a log that fills ────────────────

/// Like [`Policies`], but the attempt limit can be changed under the queue.
struct Changing(Rc<Cell<u8>>);

impl TopicPolicies for Changing {
    fn settings(&self, topic: &TopicId) -> TopicSettings {
        Policies {
            max_attempts: self.0.get(),
            ..SOUND_POLICIES
        }
        .settings(topic)
    }
    fn policy(&self, topic: &TopicId) -> Box<dyn OrderingPolicy> {
        SOUND_POLICIES.policy(topic)
    }
}

#[test]
fn settings_that_go_bad_while_running_dead_letter_nothing() {
    let clocks = Clocks::default();
    let limit = Rc::new(Cell::new(3));
    let mut medium = MemoryMedium::new(GEOMETRY);
    let (mut q, _) = Queue::open(
        &mut medium,
        LIMITS,
        config(),
        Box::new(Changing(limit.clone())),
        Box::new(clocks.clone()),
        &mut Nonces,
    )
    .unwrap();
    q.subscribe(&topic(), &name()).unwrap();
    publish(&mut q, 0).unwrap();
    limit.set(0);
    assert_eq!(claim(&mut q), Err(QueueError::BadConfig));
    q.maintain().unwrap();
    assert_eq!(q.dead(&topic()).count(), 0);
    limit.set(3);
    assert!(matches!(claim(&mut q), Ok(Claim::Message(_))));
}

/// `maintain` compacts when less than a segment is free; nothing is lost.
#[test]
fn a_filling_log_is_compacted_and_keeps_what_is_live() {
    let clocks = Clocks::default();
    let mut medium = MemoryMedium::new(GEOMETRY);
    let (mut q, ids) = seeded(&mut medium, &clocks, Switches::SOUND);
    for _ in 0..600 {
        let held = token(&mut q);
        q.release(&held, None).unwrap();
        q.maintain().unwrap();
    }
    drop(q);
    let q = open(&mut medium, &clocks, SOUND_POLICIES, Switches::SOUND).unwrap();
    assert!(ids.iter().all(|&id| q.get(id).unwrap().is_some()));
}
