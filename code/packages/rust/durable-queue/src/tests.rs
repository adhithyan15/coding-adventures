//! Behaviour and crash tests of DQ02 revision 2.
//!
//! Crash enumeration without a second model: the scenario is first run on a
//! clean medium, once per prefix, to record what a reopen shows after each
//! step. Then it is run with one fault at one medium call, and the reopened
//! queue must show the state before or after the interrupted step.

#![cfg(test)]
#![allow(non_snake_case)]

extern crate std;

use crate::harness::Nonces;
use core::time::Duration;
use std::boxed::Box;
use std::cell::Cell;
use std::format;
use std::rc::Rc;
use std::string::String;
use std::vec::Vec;

use fault_plan::FaultPlan;
use record_log::{
    FaultyMedium, Geometry, Log, LogError, LogLimits, LogMedium, MediumEffect, MediumOp,
    MemoryMedium,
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

/// Clocks moved by hand; `mono` in microseconds.
#[derive(Clone)]
struct Clocks {
    mono: Rc<Cell<u64>>,
    wall: Rc<Cell<Option<u64>>>,
}

impl Clocks {
    fn new() -> Self {
        Clocks {
            mono: Rc::default(),
            wall: Rc::new(Cell::new(Some(1_000))),
        }
    }
    fn sleep(&self, secs: u64) {
        self.mono.set(self.mono.get() + secs * 1_000_000);
    }
}

impl TimeSource for Clocks {
    fn mono(&mut self) -> Ticks {
        Ticks(self.mono.get())
    }
    fn wall(&mut self) -> Option<WallSecs> {
        self.wall.get().map(WallSecs)
    }
}

/// Topic `done` holds compact keys until `complete`; topic `due` orders by
/// deadline window; the rest by priority.
struct Topics;

impl TopicPolicies for Topics {
    fn settings(&self, topic: &TopicId) -> TopicSettings {
        TopicSettings {
            max_in_flight: 3,
            max_attempts: 2,
            backoff: Duration::from_secs(4),
            lapse: LapsePolicy::Redeliver,
            key_release: match topic.as_bytes() == b"done" {
                true => KeyRelease::OnComplete,
                false => KeyRelease::OnAck,
            },
            index: IndexConfig {
                capacity: 6,
                cost_bounds: std::vec![],
                max_scan: 8,
            },
        }
    }
    fn policy(&self, topic: &TopicId) -> Box<dyn OrderingPolicy> {
        match topic.as_bytes() == b"due" {
            true => Box::new(DueWindow { window_secs: 900 }),
            false => Box::new(StrictPriority),
        }
    }
}

fn config() -> QueueConfig {
    QueueConfig {
        max_messages: 8,
        max_topics: 3,
        max_subscriptions: 2,
        max_compact_keys: 4,
        max_meta: 4,
        max_payload: 32,
        lease: Some(Duration::from_secs(30)),
        retention: Retention {
            max_entries: 12,
            max_completed: 8,
            max_age: None,
            min_age: None,
        },
        history: 4,
    }
}

type Opened<M> = Queue<Log<M>>;

fn open<M: LogMedium>(
    medium: M,
    clocks: &Clocks,
    switches: Switches,
) -> Result<Opened<M>, QueueError<M::Error>> {
    Queue::open_with(
        medium,
        LIMITS,
        config(),
        Box::new(Topics),
        Box::new(clocks.clone()),
        &mut Nonces,
        switches,
    )
    .map(|(q, _)| q)
}

fn topic(name: &str) -> TopicId {
    TopicId::new(name.as_bytes()).unwrap()
}

fn sub(name: &str) -> SubscriptionId {
    SubscriptionId::new(name.as_bytes()).unwrap()
}

fn key(name: &str) -> Key {
    Key::new(name.as_bytes()).unwrap()
}

fn message<'a>(name: &str, to: &str, priority: u16) -> Publish<'a> {
    Publish {
        key: key(name),
        fingerprint: Fingerprint([0; 32]),
        topic: topic(to),
        priority: Priority(priority),
        deadline: None,
        cost: Cost(1),
        expires: None,
        latest: None,
        meta: b"m",
        payload: b"payload",
    }
}

fn keyed<'a>(name: &str, to: &str, compact: &str, sequence: u64) -> Publish<'a> {
    Publish {
        latest: Some((CompactKey::new(compact.as_bytes()).unwrap(), sequence)),
        ..message(name, to, 0)
    }
}

fn published<M: LogMedium>(q: &mut Opened<M>, p: Publish<'_>) -> MessageId
where
    M::Error: std::fmt::Debug,
{
    match q.publish(p) {
        Ok(Published::New(id)) => id,
        other => panic!("{other:?}"),
    }
}

fn claim<M: LogMedium>(q: &mut Opened<M>, t: &str, s: &str) -> Claim
where
    M::Error: std::fmt::Debug,
{
    q.claim_next(&topic(t), &sub(s), &ClaimOptions::default())
        .unwrap()
}

fn taken<M: LogMedium>(q: &mut Opened<M>, t: &str, s: &str) -> ClaimToken
where
    M::Error: std::fmt::Debug,
{
    match claim(q, t, s) {
        Claim::Message(c) => c.token,
        other => panic!("{other:?}"),
    }
}

/// Message `number`, as this queue names it now.
fn now<M: LogMedium>(q: &Opened<M>, number: u64) -> MessageId {
    MessageId {
        number,
        incarnation: q.incarnation(),
    }
}

fn state_of<M: LogMedium>(q: &Opened<M>, id: MessageId) -> MessageState
where
    M::Error: core::fmt::Debug,
{
    q.get(id).unwrap().unwrap().state
}

/// Runs `body` on a fresh queue with `t` subscribed by `r`.
fn with_queue(switches: Switches, body: impl FnOnce(&mut Opened<&mut MemoryMedium>, &Clocks)) {
    let clocks = Clocks::new();
    let mut medium = MemoryMedium::new(GEOMETRY);
    let mut q = open(&mut medium, &clocks, switches).unwrap();
    for t in ["t", "done", "due"] {
        q.subscribe(&topic(t), &sub("r")).unwrap();
    }
    body(&mut q, &clocks);
}

mod Q {
    use super::*;

    const SOUND: Switches = Switches::SOUND;

    #[test]
    fn a_lease_that_expires_mid_work_redelivers() {
        with_queue(SOUND, |q, clocks| {
            let id = published(q, message("a", "t", 0));
            let first = taken(q, "t", "r");
            clocks.sleep(31);
            assert_eq!(
                q.maintain(),
                Ok(std::vec![Notice::LeaseReturned(id, sub("r"))])
            );
            // Backing off first.
            assert_eq!(
                claim(q, "t", "r"),
                Claim::NoneEligible {
                    scan_limited: false
                }
            );
            clocks.sleep(5);
            let second = taken(q, "t", "r");
            assert!(second.fence > first.fence);
        });
    }

    #[test]
    fn a_sleeping_consumer_is_fenced_off() {
        with_queue(SOUND, |q, clocks| {
            published(q, message("a", "t", 0));
            let slept = taken(q, "t", "r");
            clocks.sleep(31);
            q.maintain().unwrap();
            // Stale even before anyone else holds it.
            assert_eq!(q.ack(&slept), Err(QueueError::StaleClaim));
            clocks.sleep(5);
            let holder = taken(q, "t", "r");
            assert_eq!(q.ack(&slept), Err(QueueError::StaleClaim));
            assert_eq!(q.release(&slept, None), Err(QueueError::StaleClaim));
            assert_eq!(q.ack(&holder), Ok(()));
            // A repeat of the accepted fence is the same answer.
            assert_eq!(q.ack(&holder), Ok(()));
            assert_eq!(q.ack(&slept), Err(QueueError::StaleClaim));
        });
    }

    #[test]
    fn a_lost_renewal_is_a_stale_lease_not_a_second_holder() {
        with_queue(SOUND, |q, clocks| {
            published(q, message("a", "t", 0));
            let t = taken(q, "t", "r");
            clocks.sleep(20);
            assert_eq!(q.renew(&t), Ok(()));
            clocks.sleep(29);
            assert_eq!(q.maintain(), Ok(std::vec![]));
            assert_eq!(claim(q, "t", "r"), Claim::Empty);
            clocks.sleep(2);
            q.maintain().unwrap();
            assert_eq!(q.renew(&t), Err(QueueError::StaleClaim));
        });
    }

    #[test]
    fn a_message_that_expires_while_leased_is_settled_by_its_holder() {
        with_queue(SOUND, |q, clocks| {
            let id = published(
                q,
                Publish {
                    expires: Some(WallSecs(1_010)),
                    ..message("a", "t", 0)
                },
            );
            let t = taken(q, "t", "r");
            clocks.wall.set(Some(2_000));
            q.maintain().unwrap();
            assert_eq!(q.ack(&t), Ok(()));
            assert_eq!(state_of(q, id), MessageState::Acked);
        });
    }

    #[test]
    fn expiry_follows_the_queue_hosts_clock() {
        with_queue(SOUND, |q, clocks| {
            let id = published(
                q,
                Publish {
                    expires: Some(WallSecs(1_010)),
                    ..message("a", "t", 0)
                },
            );
            clocks.sleep(1_000_000);
            clocks.wall.set(None);
            assert_eq!(q.maintain(), Ok(std::vec![]));
            clocks.wall.set(Some(1_010));
            assert_eq!(
                q.maintain(),
                Ok(std::vec![Notice::DeadLettered(
                    id,
                    Some(sub("r")),
                    DeadReason::Expired
                )])
            );
            assert_eq!(q.dead(&topic("t")).count(), 1);
            q.discard(id, Some(&sub("r"))).unwrap();
            assert_eq!(state_of(q, id), MessageState::Discarded);
        });
    }

    #[test]
    fn a_poison_message_goes_to_dead_letters_and_the_topic_moves_on() {
        with_queue(SOUND, |q, clocks| {
            let poison = published(q, message("a", "t", 1));
            published(q, message("b", "t", 0));
            for _ in 0..2 {
                assert_eq!(taken(q, "t", "r").id, poison);
                clocks.sleep(31);
                q.maintain().unwrap();
                clocks.sleep(9);
            }
            let dead: Vec<_> = q.dead(&topic("t")).collect();
            assert_eq!(dead.len(), 1);
            assert_eq!(dead[0].reason, DeadReason::TooManyAttempts);
            assert_ne!(taken(q, "t", "r").id, poison);
        });
    }

    #[test]
    fn a_replayed_dead_letter_is_a_new_publish() {
        with_queue(SOUND, |q, clocks| {
            let old = published(
                q,
                Publish {
                    expires: Some(WallSecs(1_001)),
                    ..message("a", "t", 0)
                },
            );
            clocks.wall.set(Some(1_001));
            q.maintain().unwrap();
            let again = Replay {
                key: key("again"),
                fingerprint: Fingerprint([1; 32]),
                expires: None,
            };
            let Ok(Published::New(new)) = q.replay(old, Some(&sub("r")), again.clone()) else {
                panic!("replayed");
            };
            assert_eq!(q.get(new).unwrap().unwrap().replay_of, Some(old));
            assert_eq!(state_of(q, old), MessageState::Discarded);
            assert_eq!(
                q.replay(old, Some(&sub("r")), again),
                Ok(Published::Duplicate(new, MessageState::Live))
            );
            let mut payload = Vec::new();
            q.payload(new, &mut payload).unwrap();
            assert_eq!(payload, b"payload");
        });
    }

    pub(super) fn one_per_key(switches: Switches) {
        with_queue(switches, |q, _| {
            let first = published(q, keyed("a", "t", "k", 1));
            let t = taken(q, "t", "r");
            let second = published(q, keyed("b", "t", "k", 2));
            assert_eq!(
                claim(q, "t", "r"),
                Claim::NoneEligible {
                    scan_limited: false
                }
            );
            q.ack(&t).unwrap();
            assert_eq!(state_of(q, first), MessageState::Acked);
            assert_eq!(taken(q, "t", "r").id, second);
        });
    }

    #[test]
    fn one_message_per_key_is_out_at_a_time() {
        one_per_key(SOUND);
    }

    #[test]
    fn a_key_held_until_complete_blocks_until_complete() {
        with_queue(SOUND, |q, clocks| {
            let first = published(q, keyed("a", "done", "k", 1));
            let t = taken(q, "done", "r");
            q.ack(&t).unwrap();
            published(q, keyed("b", "done", "k", 2));
            clocks.sleep(1_000);
            q.maintain().unwrap();
            assert_eq!(
                claim(q, "done", "r"),
                Claim::NoneEligible {
                    scan_limited: false
                }
            );
            q.complete(first, &sub("r")).unwrap();
            q.complete(first, &sub("r")).unwrap();
            taken(q, "done", "r");
        });
    }

    #[test]
    fn latest_wins_supersedes_only_what_was_never_handed_out() {
        with_queue(SOUND, |q, _| {
            let one = published(q, keyed("a", "t", "k", 1));
            let two = published(q, keyed("b", "t", "k", 2));
            assert_eq!(state_of(q, one), MessageState::Superseded);
            assert_eq!(
                q.publish(keyed("c", "t", "k", 1)),
                Ok(Published::Superseded)
            );
            let t = taken(q, "t", "r");
            assert_eq!(t.id, two);
            published(q, keyed("d", "t", "k", 3));
            assert_eq!(state_of(q, two), MessageState::Live);
            // Given back after its key moved on, it is superseded.
            q.release(&t, None).unwrap();
            assert_eq!(state_of(q, two), MessageState::Superseded);
        });
    }

    #[test]
    fn publisher_side_changes_apply_to_undelivered_messages_only() {
        with_queue(SOUND, |q, _| {
            let a = published(q, message("a", "t", 0));
            let b = published(q, message("b", "t", 0));
            q.reprioritize(b, Priority(9), None).unwrap();
            let t = taken(q, "t", "r");
            assert_eq!(t.id, b);
            assert_eq!(q.cancel(b), Err(QueueError::NotAllowed));
            assert_eq!(q.transfer(b, &topic("due")), Err(QueueError::NotAllowed));
            assert_eq!(
                q.reprioritize(b, Priority(1), None),
                Err(QueueError::NotAllowed)
            );
            q.transfer(a, &topic("done")).unwrap();
            assert_eq!(q.get(a).unwrap().unwrap().topic, topic("done"));
            q.cancel(a).unwrap();
            assert_eq!(state_of(q, a), MessageState::Cancelled);
            assert_eq!(
                q.publish(message("a", "t", 0)),
                Ok(Published::Duplicate(a, MessageState::Cancelled))
            );
        });
    }

    #[test]
    fn a_message_published_before_any_subscriber_waits_for_the_first() {
        with_queue(SOUND, |q, _| {
            let id = published(q, message("a", "later", 0));
            assert_eq!(
                q.claim_next(&topic("later"), &sub("r"), &ClaimOptions::default()),
                Err(QueueError::NotFound)
            );
            q.subscribe(&topic("t"), &sub("s")).unwrap();
            q.cancel(id).unwrap();
            let id = published(q, message("b", "t", 0));
            // Every subscription of a topic gets its own delivery.
            let one = taken(q, "t", "r");
            let two = taken(q, "t", "s");
            assert!(two.fence > one.fence);
            q.ack(&one).unwrap();
            assert_eq!(state_of(q, id), MessageState::Live);
            q.ack(&two).unwrap();
            assert_eq!(state_of(q, id), MessageState::Acked);
        });
    }

    #[test]
    fn order_matches_the_frozen_scenario() {
        // At once, and after the wall clock jumps far enough that `later`
        // becomes urgent.
        for (jump, expected) in [
            (0, ["overdue", "soon", "high", "first", "second", "later"]),
            (
                4_200,
                ["overdue", "soon", "later", "high", "first", "second"],
            ),
        ] {
            with_queue(SOUND, |q, clocks| {
                let now = 1_000_000;
                clocks.wall.set(Some(now));
                let order: &[(&str, u16, Option<u64>)] = &[
                    ("first", 0, None),
                    ("second", 0, None),
                    ("high", 10, None),
                    ("later", 0, Some(now + 5_000)),
                    ("soon", -5_i16 as u16, Some(now + 600)),
                    ("overdue", 0, Some(now - 1)),
                ];
                let mut ids = Vec::new();
                for &(name, priority, deadline) in order {
                    // A signed priority maps to priority + 32768.
                    let priority = (priority as i16 as i32 + 32_768) as u16;
                    ids.push((
                        published(
                            q,
                            Publish {
                                deadline: deadline.map(WallSecs),
                                ..message(name, "due", priority)
                            },
                        ),
                        name,
                    ));
                }
                clocks.wall.set(Some(now + jump));
                let mut got = Vec::new();
                while let Claim::Message(c) = claim(q, "due", "r") {
                    got.push(ids.iter().find(|i| i.0 == c.view.id).unwrap().1);
                    q.ack(&c.token).unwrap();
                }
                assert_eq!(got, expected, "after {jump} s");
            });
        }
    }
}

// ── Mutants: each switch brings back one bug, and a check must see it. ──────

#[test]
#[should_panic]
fn mutant_ignoring_compact_keys_is_caught() {
    Q::one_per_key(Switches {
        ignore_key: true,
        ..Switches::SOUND
    });
}

#[test]
#[should_panic]
fn mutant_accepting_a_stale_fence_is_caught() {
    with_queue(
        Switches {
            accept_stale: true,
            ..Switches::SOUND
        },
        |q, clocks| {
            published(q, message("a", "t", 0));
            let slept = taken(q, "t", "r");
            clocks.sleep(31);
            q.maintain().unwrap();
            clocks.sleep(5);
            taken(q, "t", "r");
            assert_eq!(q.ack(&slept), Err(QueueError::StaleClaim));
        },
    );
}

// ── Crash enumeration ───────────────────────────────────────────────────────

const STEPS: usize = 22;

/// One step, one queue call that writes at most one record (but `open`).
fn step<M: LogMedium>(
    n: usize,
    q: &mut Opened<M>,
    clocks: &Clocks,
    tokens: &mut Vec<ClaimToken>,
) -> Result<(), QueueError<M::Error>>
where
    M::Error: std::fmt::Debug,
{
    let grab = |q: &mut Opened<M>, t: &str, tokens: &mut Vec<ClaimToken>| {
        match q.claim_next(&topic(t), &sub("r"), &ClaimOptions::default())? {
            Claim::Message(c) => tokens.push(c.token),
            other => panic!("step {n}: {other:?}"),
        }
        Ok::<(), QueueError<M::Error>>(())
    };
    match n {
        0 => q.claim_owner(b"mine"),
        1 => q.subscribe(&topic("t"), &sub("r")),
        2 => q.publish(keyed("a", "t", "k", 1)).map(drop),
        3 => q.publish(message("b", "t", 5)).map(drop),
        4 => q.publish(message("c", "done", 0)).map(drop),
        5 => q.subscribe(&topic("done"), &sub("r")),
        6 => grab(q, "t", tokens),
        7 => q.release(&tokens[0], Some(HoldReason::Backoff)),
        8 => q.compact(),
        9 => q.reprioritize(now(q, 1), Priority(7), None),
        10 => q.unhold(now(q, 2), &sub("r")),
        11 => grab(q, "t", tokens),
        12 => {
            clocks.sleep(31);
            q.maintain().map(drop)
        }
        13 => grab(q, "done", tokens),
        14 => q.ack(&tokens[2]),
        15 => q.publish(keyed("d", "t", "j", 1)).map(drop),
        16 => q.compact(),
        17 => q.transfer(now(q, 2), &topic("done")),
        18 => grab(q, "t", tokens),
        19 => {
            // The last second the lease stands.
            clocks.sleep(29);
            q.ack(&tokens[3])
        }
        20 => q.publish(keyed("e", "t", "k", 2)).map(drop),
        _ => q.cancel(now(q, 5)),
    }
}

/// Everything a reopened queue shows.
fn observe<M: LogMedium>(q: &mut Opened<M>) -> String
where
    M::Error: std::fmt::Debug,
{
    let mut out = format!("{:?}", q.owner());
    for t in ["t", "done"] {
        let views: Vec<_> = q.messages(&topic(t)).collect();
        for v in views {
            let mut payload = Vec::new();
            let _ = q.payload(v.id, &mut payload);
            out += &format!("{v:?}{payload:?};");
        }
        out += &format!("{:?};", q.dead(&topic(t)).collect::<Vec<_>>());
    }
    out
}

/// What a reopen shows after the first `i` steps on a clean medium.
fn after(i: usize, switches: Switches) -> String {
    let clocks = Clocks::new();
    let mut medium = MemoryMedium::new(GEOMETRY);
    let mut q = open(&mut medium, &clocks, switches).unwrap();
    let mut tokens = Vec::new();
    for n in 0..i {
        step(n, &mut q, &clocks, &mut tokens).unwrap_or_else(|e| panic!("step {n}: {e:?}"));
    }
    drop(q);
    observe(&mut open(&mut medium, &clocks, switches).unwrap())
}

/// Crashes with `effect` at every call of `op`. Returns how many points were
/// tried and the first wrong recovery.
fn enumerate(
    op: MediumOp,
    effect: MediumEffect,
    states: &[String],
    switches: Switches,
) -> (u32, Option<u32>) {
    for skip in 0.. {
        let mut plan = FaultPlan::new();
        plan.queue_after(op, skip, effect);
        let mut medium = FaultyMedium::new(MemoryMedium::new(GEOMETRY), plan);
        let clocks = Clocks::new();
        // Steps that returned; the next one was interrupted.
        let mut done = 0;
        if let Ok(mut q) = open(&mut medium, &clocks, switches) {
            let mut tokens = Vec::new();
            while done < STEPS {
                match step(done, &mut q, &clocks, &mut tokens) {
                    Ok(()) => done += 1,
                    Err(e) => {
                        assert!(matches!(e, QueueError::Log(_)), "{e:?}");
                        assert_eq!(q.compact(), Err(QueueError::Log(LogError::Poisoned)));
                        break;
                    }
                }
            }
        }
        if medium.faults().pending() > 0 {
            return (skip, None);
        }
        let mut rebooted = medium.reboot_keeping(&mut |unit| unit % 2 == 0);
        let Ok(mut q) = open(&mut rebooted, &clocks, switches) else {
            return (skip, Some(skip));
        };
        let got = observe(&mut q);
        let allowed = [done, (done + 1).min(STEPS)];
        // A wall clock is fixed here, so times in the views agree. After lost
        // records the same state comes back with every delivery held.
        let lost = got.contains("Some(Torn)");
        let plain = |s: &str| match lost {
            true => without_incarnations(s)
                .replace("hold: Some(Torn)", "hold: None")
                .replace("hold: Some(Backoff)", "hold: None"),
            false => without_incarnations(s),
        };
        if !allowed.iter().any(|&i| plain(&states[i]) == plain(&got)) {
            return (skip, Some(skip));
        }
    }
    (0, None)
}

/// A loss draws a new incarnation; the state is otherwise the same.
fn without_incarnations(s: &str) -> String {
    let mut parts = s.split("incarnation: ");
    let mut out = String::from(parts.next().unwrap_or(""));
    for part in parts {
        out.push_str("incarnation: 0");
        out.push_str(part.trim_start_matches(|c: char| c.is_ascii_digit()));
    }
    out
}

fn states(switches: Switches) -> Vec<String> {
    (0..=STEPS).map(|i| after(i, switches)).collect()
}

#[test]
fn every_crash_point_recovers_to_before_or_after_the_step() {
    let states = states(Switches::SOUND);
    let faults = [
        (MediumOp::Append, MediumEffect::CrashBefore),
        (MediumOp::Append, MediumEffect::CrashAfter),
        (MediumOp::Append, MediumEffect::TornAppend { keep: 0 }),
        (MediumOp::Append, MediumEffect::TornAppend { keep: 9 }),
        (MediumOp::Append, MediumEffect::TornAppend { keep: 45 }),
        (MediumOp::Append, MediumEffect::Full),
        (MediumOp::Sync, MediumEffect::CrashBefore),
        (MediumOp::Sync, MediumEffect::CrashAfter),
        (MediumOp::Sync, MediumEffect::LoseUnsynced),
        (MediumOp::Sync, MediumEffect::SyncError),
        (MediumOp::Erase, MediumEffect::CrashBefore),
        (MediumOp::Erase, MediumEffect::CrashAfter),
        (MediumOp::Read, MediumEffect::CrashBefore),
    ];
    let mut tried = 0;
    for (op, effect) in faults {
        let (n, wrong) = enumerate(op, effect, &states, Switches::SOUND);
        assert_eq!(wrong, None, "{op:?} {effect:?}");
        tried += n;
    }
    assert!(tried > 200, "{tried}");
}

/// A snapshot that forgets something shows up as a recovered state that never
/// was.
#[test]
fn compaction_mutants_are_caught() {
    let sound = states(Switches::SOUND);
    let edits: [fn(&mut Switches); 4] = [
        |s| s.snapshot_drops_hold = true,
        |s| s.snapshot_drops_owner = true,
        |s| s.snapshot_drops_priority = true,
        |s| s.snapshot_drops_failures = true,
    ];
    for (n, edit) in edits.into_iter().enumerate() {
        let mut mutant = Switches::SOUND;
        edit(&mut mutant);
        // The mutant's own run differs from the sound one somewhere.
        let caught = std::panic::catch_unwind(|| states(mutant) != sound);
        assert!(!matches!(caught, Ok(false)), "mutant {n} goes unseen");
    }
}

/// Fences only rise (DQ-Q16), across compaction and reopening.
fn fences_rise(switches: Switches) {
    let clocks = Clocks::new();
    let mut medium = MemoryMedium::new(GEOMETRY);
    let mut q = open(&mut medium, &clocks, switches).unwrap();
    q.subscribe(&topic("t"), &sub("r")).unwrap();
    published(&mut q, message("a", "t", 0));
    let first = taken(&mut q, "t", "r");
    q.release(&first, None).unwrap();
    q.compact().unwrap();
    drop(q);
    let mut q = open(&mut medium, &clocks, switches).unwrap();
    assert!(taken(&mut q, "t", "r").fence > first.fence);
    assert_eq!(q.ack(&first), Err(QueueError::StaleClaim));
}

#[test]
fn a_fence_survives_compaction_and_reopening() {
    fences_rise(Switches::SOUND);
}

#[test]
#[should_panic]
fn mutant_resetting_the_fence_is_caught() {
    fences_rise(Switches {
        snapshot_resets_fence: true,
        ..Switches::SOUND
    });
}
