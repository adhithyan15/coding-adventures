//! A crash, then a power cut, then rot: no delivery is lost, none that was
//! acknowledged is offered again, and every one in doubt is held in sight.
//!
//! A consumer publishes, claims, acknowledges and gives back, and remembers
//! what the queue **told** it. Then, for every medium call of that run:
//!
//! ```text
//!   1. the first process is faulted at call i
//!   2a. the machine loses power (unsynced bytes mostly gone), or
//!   2b. only the process dies (the cache survives); the next one is faulted
//!       at call j of its recovery, and then the power goes
//!   3. a last open on a healthy medium is judged
//!   4. one bit of every used byte of that medium rots, and it is judged again
//! ```
//!
//! "Judged" means: nothing told is gone, nothing acknowledged is offered,
//! and after a torn tail or a salvage nothing unsettled is offered at all
//! until `unhold`. Without such a loss the queue is at least once: a lease the
//! crash ended is offered again.

mod support;

use std::collections::BTreeSet;

use durable_queue::*;
use fault_plan::FaultPlan;
use record_log::{
    FaultyMedium, LogError, LogMedium, MediumEffect, MediumError, MediumOp, MemoryMedium, Tail,
};
use support::*;

/// What the consumer was told before the lights went out.
#[derive(Clone, Default)]
struct Told {
    published: BTreeSet<MessageId>,
    acked: BTreeSet<MessageId>,
    withdrawn: BTreeSet<MessageId>,
}

/// The scripted life. Stops at the first error.
fn live<M: LogMedium>(q: &mut Q<M>, told: &mut Told) -> Result<(), QueueError<M::Error>> {
    let name = reader();
    let publish = |q: &mut Q<M>, n: u8, told: &mut Told| {
        if let Published::New(id) = try_publish(q, n)? {
            told.published.insert(id);
        }
        Ok::<(), QueueError<M::Error>>(())
    };
    let grab = |q: &mut Q<M>| {
        Ok::<_, QueueError<M::Error>>(
            match q.claim_next(&topic(), &reader(), &ClaimOptions::default())? {
                Claim::Message(c) => c.token,
                other => panic!("nothing to claim: {other:?}"),
            },
        )
    };
    q.subscribe(&topic(), &name)?;
    for n in 1..=3 {
        publish(q, n, told)?;
    }
    let first = grab(q)?;
    q.ack(&first)?;
    told.acked.insert(first.id);
    let second = grab(q)?;
    q.release(&second, Some(HoldReason::Backoff))?;
    let third = grab(q)?;
    q.compact()?;
    publish(q, 4, told)?;
    q.ack(&third)?;
    told.acked.insert(third.id);
    q.unhold(second.id, &name)?;
    let _left_out = grab(q)?;
    let fourth = now(q, support::first(4));
    q.cancel(fourth)?;
    told.withdrawn.insert(fourth);
    Ok(())
}

/// What a whole run saw, so that an empty sweep cannot pass.
#[derive(Default)]
struct Tally {
    judged: u32,
    lost_records: u32,
    refused: u32,
    salvaged: u32,
}

fn lossy(reopened: &Reopened) -> bool {
    reopened.recovery.tail == Tail::Torn || reopened.recovery.salvaged
}

fn unsettled(view: &MessageView) -> impl Iterator<Item = &DeliveryView> {
    view.deliveries.iter().filter(|d| !d.state.is_settled())
}

fn views<M: LogMedium>(q: &Q<M>) -> Vec<MessageView> {
    q.messages(&topic()).collect()
}

/// What is on offer; nothing if the crash came before the subscription.
fn offer<M: LogMedium>(q: &mut Q<M>) -> Claim
where
    M::Error: std::fmt::Debug,
{
    match q.claim_next(&topic(), &reader(), &ClaimOptions::default()) {
        Ok(claim) => claim,
        Err(QueueError::NotFound) => Claim::Empty,
        Err(e) => panic!("{e:?}"),
    }
}

/// Claims and acknowledges everything on offer; each id at most once.
fn drain<M: LogMedium>(q: &mut Q<M>) -> BTreeSet<MessageId>
where
    M::Error: std::fmt::Debug,
{
    let mut got = BTreeSet::new();
    loop {
        match offer(q) {
            Claim::Message(c) => {
                assert!(got.insert(c.view.id), "offered twice: {:?}", c.view.id);
                q.ack(&c.token).unwrap();
            }
            Claim::Empty => return got,
            other => panic!("{other:?}"),
        }
    }
}

/// The first process: faulted at the `skip`th call of `op`. The last value
/// says whether the run got that far.
fn first_life((op, skip, effect): (MediumOp, u32, MediumEffect)) -> (FaultyMedium, Told, bool) {
    let mut plan = FaultPlan::new();
    plan.queue_after(op, skip, effect);
    let mut medium = FaultyMedium::new(MemoryMedium::new(GEOMETRY), plan);
    let mut told = Told::default();
    if let Ok((mut q, _)) = try_open(&mut medium) {
        let _ = live(&mut q, &mut told);
    }
    let fired = medium.faults().pending() == 0;
    (medium, told, fired)
}

/// The verdict on a recovered queue, then its recovery: lift every hold,
/// drain it, and reopen to see that it stays drained.
fn judge(medium: &mut MemoryMedium, told: &Told, what: &str, tally: &mut Tally) {
    tally.judged += 1;
    let (mut q, reopened) = try_open(&mut *medium).unwrap_or_else(|e| panic!("{what}: {e:?}"));
    let lost = lossy(&reopened);
    tally.lost_records += u32::from(lost);
    let before = views(&q);
    // Nothing told is gone.
    for &id in &told.published {
        let id = now(&q, id);
        assert!(q.get(id).unwrap().is_some(), "{what}: {id:?} is lost");
    }
    for &id in &told.acked {
        let id = now(&q, id);
        assert_eq!(
            q.get(id).unwrap().unwrap().state,
            MessageState::Acked,
            "{what}"
        );
    }
    for &id in &told.withdrawn {
        let id = now(&q, id);
        assert_eq!(
            q.get(id).unwrap().unwrap().state,
            MessageState::Cancelled,
            "{what}"
        );
    }
    if lost {
        // Everything in doubt is held, visibly, and nothing is offered.
        for view in &before {
            for d in unsettled(view) {
                assert_eq!(d.hold, Some(HoldReason::Torn), "{what}: {view:?}");
            }
        }
        assert_eq!(offer(&mut q), Claim::Empty, "{what}");
    }
    let live: BTreeSet<MessageId> = before
        .iter()
        .filter(|v| unsettled(v).next().is_some())
        .map(|v| v.id)
        .collect();
    for view in &before {
        for d in unsettled(view) {
            if d.hold.is_some() {
                q.unhold(view.id, &reader()).unwrap();
            }
        }
    }
    let got = drain(&mut q);
    assert!(got.is_disjoint(&told.acked), "{what}: redelivered");
    // Everything unsettled was still deliverable: held, never dropped.
    assert_eq!(got, live, "{what}");
    drop(q);
    let (mut q, _) = try_open(&mut *medium).unwrap();
    assert_eq!(offer(&mut q), Claim::Empty, "{what}: came back");
}

fn power_cut(medium: FaultyMedium, pattern: u64) -> MemoryMedium {
    medium.reboot_keeping(&mut |unit| pattern >> (unit % 64) & 1 == 1)
}

const OPS: [MediumOp; 4] = [
    MediumOp::Read,
    MediumOp::Append,
    MediumOp::Sync,
    MediumOp::Erase,
];

const EFFECTS: [MediumEffect; 7] = [
    MediumEffect::CrashBefore,
    MediumEffect::CrashAfter,
    MediumEffect::LoseUnsynced,
    MediumEffect::TornAppend { keep: 0 },
    MediumEffect::TornAppend { keep: 9 },
    MediumEffect::SyncError,
    MediumEffect::Full,
];

fn applies(effect: MediumEffect, op: MediumOp) -> bool {
    match effect {
        MediumEffect::TornAppend { .. } | MediumEffect::Full => op == MediumOp::Append,
        MediumEffect::SyncError => op == MediumOp::Sync,
        _ => true,
    }
}

#[test]
fn a_crash_then_a_power_cut_loses_nothing_and_repeats_nothing_acknowledged() {
    let mut tally = Tally::default();
    for op in OPS {
        for effect in EFFECTS {
            if !applies(effect, op) || (op == MediumOp::Read && effect != EFFECTS[0]) {
                continue;
            }
            for skip in 0.. {
                let fault = (op, skip, effect);
                let (medium, _, fired) = first_life(fault);
                drop(medium);
                if !fired {
                    break;
                }
                let what = format!("{op:?} {skip} {effect:?}");
                // The power goes at once.
                for pattern in [0, u64::MAX, 0x5555_5555_5555_5555] {
                    let (medium, told, _) = first_life(fault);
                    let mut after = power_cut(medium, pattern);
                    judge(&mut after, &told, &what, &mut tally);
                }
                // Only the process dies; the next one crashes too, somewhere
                // in its recovery, and then the power goes.
                for second in [MediumOp::Append, MediumOp::Sync, MediumOp::Erase] {
                    for at in 0.. {
                        let (medium, told, _) = first_life(fault);
                        let mut plan = FaultPlan::new();
                        plan.queue_after(second, at, MediumEffect::CrashAfter);
                        let mut next = medium.restart(plan);
                        let opened = try_open(&mut next).map(drop);
                        if next.faults().pending() > 0 {
                            break;
                        }
                        assert!(opened.is_err(), "{what}");
                        let mut after = power_cut(next, 0);
                        judge(&mut after, &told, &what, &mut tally);
                    }
                }
                // Only the process dies, and nothing else goes wrong.
                let (medium, told, _) = first_life(fault);
                let mut next = medium.restart(FaultPlan::new());
                drop(try_open(&mut next).unwrap_or_else(|e| panic!("{what}: {e:?}")));
                let mut after = power_cut(next, 0);
                judge(&mut after, &told, &what, &mut tally);
            }
        }
    }
    assert!(tally.judged > 500, "{}", tally.judged);
    assert!(tally.lost_records > 20, "{}", tally.lost_records);
}

/// Rot after recovery: every used byte of each recovered medium.
#[test]
fn rot_after_recovery_is_refused_or_held() {
    let mut tally = Tally::default();
    // A finished life, a life cut by a torn write and a recovered one.
    let mut whole = MemoryMedium::new(GEOMETRY);
    let mut told = Told::default();
    live(&mut open(&mut whole), &mut told).unwrap();
    let mut plan = FaultPlan::new();
    plan.queue_after(MediumOp::Append, 14, MediumEffect::TornAppend { keep: 9 });
    let mut faulty = FaultyMedium::new(MemoryMedium::new(GEOMETRY), plan);
    let mut told_torn = Told::default();
    assert!(live(&mut open(&mut faulty), &mut told_torn).is_err());
    let mut recovered = power_cut(faulty, u64::MAX);
    drop(open(&mut recovered));
    for (medium, told) in [(whole, told), (recovered, told_torn)] {
        rot(&medium, &told, &mut tally);
    }
    assert!(tally.refused > 0 && tally.salvaged > 0, "{}", tally.refused);
    assert!(tally.lost_records > 0);
}

/// What each delivery of `q` may be offered as, right now.
fn offerable(views: &[MessageView]) -> BTreeSet<MessageId> {
    views
        .iter()
        .filter(|v| unsettled(v).any(|d| d.state == DeliveryState::Waiting && d.hold.is_none()))
        .map(|v| v.id)
        .collect()
}

fn is_damage(e: &QueueError<MediumError>) -> bool {
    matches!(
        e,
        QueueError::Log(LogError::Corrupt { .. } | LogError::Unformatted)
            | QueueError::Log(LogError::VersionUnsupported(_))
    )
}

fn rot(medium: &MemoryMedium, told: &Told, tally: &mut Tally) {
    let mut sound = medium.clone();
    let before = views(&open(&mut sound));
    for segment in 0..GEOMETRY.segments {
        let used = medium
            .segment(segment)
            .iter()
            .rposition(|&b| b != 0xFF)
            .map_or(0, |p| p as u32 + 1);
        for offset in 0..used {
            let mut damaged = medium.clone();
            damaged.flip_bit(segment, offset, (offset % 8) as u8);
            let what = format!("rot {segment}:{offset}");
            match try_open(&mut damaged.clone()) {
                Ok((q, reopened)) => {
                    let now = views(&q);
                    if lossy(&reopened) {
                        tally.lost_records += 1;
                        assert!(offerable(&now).is_empty(), "{what}");
                    } else {
                        // Silent only if nothing changed.
                        assert_eq!(offerable(&now), offerable(&before), "{what}");
                        assert_eq!(now.len(), before.len(), "{what}");
                        for &id in &told.acked {
                            assert_eq!(
                                q.get(support::now(&q, id)).unwrap().unwrap().state,
                                MessageState::Acked
                            );
                        }
                    }
                }
                Err(e) => {
                    assert!(is_damage(&e), "{what}: {e:?}");
                    tally.refused += 1;
                    // The way back is salvage, which loses records and says
                    // so: nothing it kept is offered.
                    if let Ok((mut q, reopened)) = salvage(&mut damaged) {
                        assert!(lossy(&reopened), "{what}: silent salvage");
                        tally.salvaged += 1;
                        assert_eq!(offer(&mut q), Claim::Empty, "{what}");
                        for view in views(&q) {
                            for d in unsettled(&view) {
                                assert!(d.hold.is_some_and(HoldReason::maybe_delivered), "{what}");
                            }
                        }
                    }
                }
            }
        }
    }
}
