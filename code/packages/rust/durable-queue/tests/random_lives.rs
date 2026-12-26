//! Seeded random lives: faults, process crashes, power cuts and rot, one after
//! another on one medium, against a small model of what the caller was told.
//! Nothing told is silently lost, nothing in doubt is offered again by itself,
//! and no id or token from before a loss acts on anything.

mod support;
use durable_queue::*;
use fault_plan::FaultPlan;
use record_log::*;
use std::collections::{BTreeMap, BTreeSet};
use support::*;

/// The default policy: what lapses is held.
struct Cautious;

impl TopicPolicies for Cautious {
    fn settings(&self, topic: &TopicId) -> TopicSettings {
        TopicSettings {
            lapse: LapsePolicy::Hold,
            ..Plain.settings(topic)
        }
    }
    fn policy(&self, topic: &TopicId) -> Box<dyn schedule_policy::OrderingPolicy> {
        Plain.policy(topic)
    }
}

struct R(u64);
impl R {
    fn n(&mut self, n: u64) -> u64 {
        self.0 = self.0.wrapping_add(0x9E3779B97F4A7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58476D1CE4E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D049BB133111EB);
        (z ^ (z >> 31)) % n
    }
}
#[derive(Default)]
struct Model {
    live: BTreeSet<MessageId>, // told published, not ended by us
    ids: BTreeSet<MessageId>,  // every id ever told New
    acked: BTreeSet<MessageId>,
    held: BTreeSet<MessageId>,
    /// Claimed, and neither answered nor released by a person since.
    out: BTreeSet<MessageId>,
    /// Every token ever handed out, across lives.
    old: Vec<ClaimToken>,
    incarnation: u64,
}
type Tally = BTreeMap<String, (u64, u64)>;
fn hit(t: &mut Tally, k: &str, seed: u64) {
    let e = t.entry(k.into()).or_insert((0, seed));
    e.0 += 1;
}

struct Salv<'a>(&'a mut FaultyMedium);
impl<'a> RecordSource for Salv<'a> {
    type Error = MediumError;
    type Store = Log<&'a mut FaultyMedium>;
    fn geometry(&self) -> Geometry {
        GEOMETRY
    }
    fn limits(&self) -> LogLimits {
        LIMITS
    }
    fn replay(
        self,
        v: &mut dyn FnMut(Position, Entry<'_>),
    ) -> Result<(Self::Store, Recovery), LogError<MediumError>> {
        Log::open_salvage(self.0, LIMITS, v)
    }
}

fn plan(r: &mut R) -> FaultPlan<MediumOp, MediumEffect> {
    let mut p = FaultPlan::new();
    if r.n(10) < 8 {
        let op = [
            MediumOp::Append,
            MediumOp::Append,
            MediumOp::Sync,
            MediumOp::Sync,
            MediumOp::Erase,
            MediumOp::Read,
        ][r.n(6) as usize];
        let e = match (r.n(6), op) {
            (0, _) => MediumEffect::CrashBefore,
            (1, _) => MediumEffect::CrashAfter,
            (2, MediumOp::Append) => MediumEffect::TornAppend {
                keep: r.n(100) as u32,
            },
            (3, MediumOp::Sync) => MediumEffect::SyncError,
            (4, MediumOp::Append) => MediumEffect::Full,
            (5, MediumOp::Read) => MediumEffect::ReadError,
            _ => MediumEffect::LoseUnsynced,
        };
        p.queue_after(
            op,
            r.n(if op == MediumOp::Read { 200 } else { 25 }) as u32,
            e,
        );
    }
    p
}

fn dbg() -> bool {
    std::env::var("FUZZ_SEED").is_ok()
}
fn life(seed: u64, rot: bool, t: &mut Tally, ops_done: &mut u64) {
    let mut r = R(seed.wrapping_mul(0x2545F4914F6CDD1D));
    let hand = Hand::default();
    let mut med = FaultyMedium::new(MemoryMedium::new(GEOMETRY), FaultPlan::new());
    let mut m = Model::default();
    let mut n = 0u8;
    let mut loss_ever = false;
    for round in 0..7 {
        let lost;
        {
            let q = match Queue::open(
                &mut med,
                LIMITS,
                config(),
                Box::new(Cautious),
                Box::new(hand.clone()),
                &mut Nonces,
            ) {
                Ok(v) => Some(v),
                Err(QueueError::Log(e @ (LogError::Corrupt { .. } | LogError::Unformatted))) => {
                    if dbg() {
                        println!("round {round} open err {e:?} -> salvage")
                    }
                    match Queue::open_on(
                        Salv(&mut med),
                        config(),
                        Box::new(Cautious),
                        Box::new(hand.clone()),
                        &mut Nonces,
                    ) {
                        Ok(v) => {
                            loss_ever = true;
                            Some(v)
                        }
                        Err(e) => {
                            if dbg() {
                                println!("round {round} salvage err {e:?}")
                            }
                            if !matches!(e, QueueError::Log(LogError::Medium(_))) {
                                hit(t, &format!("salvage failed {e:?}"), seed)
                            };
                            None
                        }
                    }
                }
                Err(e) => {
                    if dbg() {
                        println!("round {round} open err {e:?}")
                    }
                    if !matches!(e, QueueError::Log(LogError::Medium(_))) {
                        hit(t, &format!("open failed {e:?}"), seed)
                    };
                    None
                }
            };
            if dbg() {
                match &q {
                    Some((_, rep)) => println!("round {round} open ok {:?}", rep.recovery),
                    None => println!("round {round} open FAILED"),
                }
            }
            if let Some((mut q, rep)) = q {
                let reported = rep.recovery.tail == Tail::Torn || rep.recovery.salvaged;
                let renewed = q.incarnation() != m.incarnation;
                if reported && !renewed {
                    hit(t, "VIOL loss without a new incarnation", seed)
                }
                // A loss recorded by an open that then failed is not in this
                // report: the record of it, and the new incarnation, say so.
                // (The first incarnation is the queue being made, not a loss.)
                lost = reported || (renewed && m.incarnation != 0);
                if lost {
                    loss_ever = true;
                    if q.losses().next().is_none() {
                        hit(t, "VIOL loss not listed", seed)
                    }
                }
                if renewed {
                    // Ids are renamed; a number that is still there is the same
                    // message unless records were lost.
                    let renamed = |set: &BTreeSet<MessageId>| -> BTreeSet<MessageId> {
                        set.iter().map(|&id| now(&q, id)).collect()
                    };
                    m.live = renamed(&m.live);
                    m.acked = renamed(&m.acked);
                    m.held = renamed(&m.held);
                    m.out = renamed(&m.out);
                    m.incarnation = q.incarnation();
                }
                let views: BTreeMap<_, _> = q.messages(&topic()).map(|v| (v.id, v)).collect();
                if lost {
                    m.out.clear();
                    m.live.retain(|id| views.contains_key(id)); // reported
                    m.held.clear();
                    for v in views.values() {
                        for d in &v.deliveries {
                            if !matches!(
                                d.state,
                                DeliveryState::Acked
                                    | DeliveryState::Superseded
                                    | DeliveryState::Discarded
                            ) {
                                if !d.hold.is_some_and(HoldReason::maybe_delivered) {
                                    hit(t, "VIOL unsettled not held after loss", seed)
                                }
                                if d.subscription.is_some() {
                                    m.held.insert(v.id);
                                }
                            }
                        }
                    }
                } else {
                    for id in &m.live {
                        if !views.contains_key(id) {
                            hit(
                                t,
                                if loss_ever {
                                    "lost, no report at this open (after an earlier loss)"
                                } else {
                                    "VIOL silently lost, no loss ever seen"
                                },
                                seed,
                            );
                        }
                    }
                    m.live.retain(|id| views.contains_key(id));
                    for id in &m.held {
                        if let Some(v) = views.get(id) {
                            for d in &v.deliveries {
                                if !matches!(
                                    d.state,
                                    DeliveryState::Acked
                                        | DeliveryState::Superseded
                                        | DeliveryState::Discarded
                                ) && !d.hold.is_some_and(HoldReason::maybe_delivered)
                                {
                                    hit(t, "VIOL loss hold gone or weakened", seed)
                                }
                            }
                        }
                    }
                }
                let mut tokens: Vec<ClaimToken> = Vec::new();
                for _ in 0..r.n(30) {
                    *ops_done += 1;
                    let pick = |r: &mut R, m: &Model| {
                        m.ids
                            .iter()
                            .nth(r.n(m.ids.len().max(1) as u64) as usize)
                            .copied()
                            .unwrap_or(first(1))
                    };
                    let code = r.n(14);
                    if dbg() {
                        println!("  op {code}")
                    }
                    let res: Result<(), QueueError<MediumError>> = (|| {
                        match code {
                            0 | 1 => {
                                n = n.wrapping_add(1);
                                if let Published::New(id) = try_publish(&mut q, n)? {
                                    if !m.ids.insert(id) {
                                        hit(
                                            t,
                                            if loss_ever {
                                                "id reused after reported loss"
                                            } else {
                                                "VIOL id reused, no loss"
                                            },
                                            seed,
                                        );
                                        m.acked.remove(&id);
                                        m.held.remove(&id);
                                    }
                                    m.live.insert(id);
                                }
                            }
                            2 | 3 => {
                                if let Claim::Message(c) =
                                    q.claim_next(&topic(), &reader(), &ClaimOptions::default())?
                                {
                                    if m.acked.contains(&c.token.id) {
                                        hit(t, "VIOL delivered after told ack", seed)
                                    }
                                    if m.held.contains(&c.token.id) {
                                        hit(t, "VIOL held delivered", seed)
                                    }
                                    if !m.out.insert(c.token.id) {
                                        hit(t, "VIOL in-doubt delivered again", seed)
                                    }
                                    m.old.push(c.token.clone());
                                    tokens.push(c.token)
                                }
                            }
                            4 => {
                                if !tokens.is_empty() {
                                    let k = tokens[r.n(tokens.len() as u64) as usize].clone();
                                    q.ack(&k)?;
                                    m.acked.insert(k.id);
                                    m.live.remove(&k.id);
                                    m.out.remove(&k.id);
                                }
                            }
                            5 => {
                                if !tokens.is_empty() {
                                    let k = tokens[r.n(tokens.len() as u64) as usize].clone();
                                    let h = (r.n(2) == 0).then_some(HoldReason::Backoff);
                                    q.release(&k, h)?;
                                    m.out.remove(&k.id);
                                }
                            }
                            6 => {
                                let id = pick(&mut r, &m);
                                m.held.remove(&id);
                                m.acked.remove(&id);
                                m.out.remove(&id);
                                q.unhold(id, &reader())?;
                            }
                            13 => {
                                if !m.old.is_empty() {
                                    let k = m.old[r.n(m.old.len() as u64) as usize].clone();
                                    let foreign = k.id.incarnation != q.incarnation();
                                    let got = q.ack(&k);
                                    if foreign && got.is_ok() {
                                        hit(t, "VIOL old token obeyed", seed)
                                    }
                                    if got.is_ok() {
                                        m.acked.insert(k.id);
                                        m.live.remove(&k.id);
                                        m.out.remove(&k.id);
                                    }
                                    got?
                                }
                            }
                            7 => {
                                q.maintain()?;
                            }
                            8 => q.compact()?,
                            9 => {
                                hand.0.set(
                                    hand.0.get() + [1, 1_000_000, 40_000_000][r.n(3) as usize],
                                );
                            }
                            10 => {
                                let id = pick(&mut r, &m);
                                let was = m.live.remove(&id);
                                match q.cancel(id) {
                                    Ok(()) => {
                                        m.held.remove(&id);
                                    }
                                    Err(e) => {
                                        if was && !matches!(e, QueueError::Log(_)) {
                                            m.live.insert(id);
                                        }
                                        return Err(e);
                                    }
                                }
                            }
                            11 => {
                                if r.n(2) == 0 {
                                    hand.1.set(hand.1.get().saturating_sub(50))
                                } else {
                                    hand.1.set(hand.1.get() + 50)
                                }
                            }
                            _ => {
                                let id = pick(&mut r, &m);
                                q.discard(id, Some(&reader()))?;
                                m.live.remove(&id);
                                m.held.remove(&id);
                            }
                        }
                        Ok(())
                    })();
                    if dbg() {
                        println!("    -> {res:?} ids={:?}", m.ids)
                    }
                    if let Err(QueueError::Log(e)) = res {
                        if e != LogError::Poisoned && !matches!(e, LogError::Medium(_)) {
                            hit(t, &format!("op log error {e:?}"), seed)
                        }
                        break;
                    }
                }
            }
        }
        // end of life: process crash or power cut, then maybe rot
        let next = plan(&mut r);
        med = if r.n(2) == 0 {
            med.restart(next)
        } else {
            let mut mem = med.reboot_keeping(&mut |_| r.n(3) == 0);
            if dbg() {
                println!("  power cut")
            }
            if rot && round > 0 && r.n(5) == 0 {
                let seg = r.n(GEOMETRY.segments as u64) as u16;
                let used = mem.segment(seg).iter().rposition(|&b| b != 0xFF);
                if dbg() {
                    println!("  rot seg {seg}")
                }
                if let Some(u) = used {
                    mem.flip_bit(seg, r.n(u as u64 + 1) as u32, r.n(8) as u8)
                }
            }
            FaultyMedium::new(mem, next)
        };
    }
}

/// Bounded and seeded: `FUZZ_LIVES` raises the count, `FUZZ_SEED` replays one
/// life with its steps printed.
#[test]
fn random_lives_keep_every_promise() {
    if let Ok(s) = std::env::var("FUZZ_SEED") {
        let mut t = Tally::new();
        let mut o = 0;
        life(s.parse().unwrap(), true, &mut t, &mut o);
        println!("{t:?}");
        return;
    }
    let default = if cfg!(debug_assertions) { 400 } else { 4_000 };
    let total: u64 = std::env::var("FUZZ_LIVES")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(default);
    for rot in [false, true] {
        let mut t = Tally::new();
        let mut ops = 0;
        for seed in 0..total {
            life(seed, rot, &mut t, &mut ops);
        }
        assert!(ops > total * 20, "the lives did something: {ops}");
        let broken: Vec<_> = t
            .iter()
            // A damaged superblock is refused even by salvage: fail closed.
            .filter(|(k, _)| !(rot && k.as_str() == "salvage failed Log(Unformatted)"))
            .collect();
        println!("rot={rot} lives={total} ops={ops} {t:?}");
        assert!(broken.is_empty(), "rot={rot}: {broken:?}");
    }
}
