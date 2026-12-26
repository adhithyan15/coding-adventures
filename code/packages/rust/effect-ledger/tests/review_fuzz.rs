//! An adversarial campaign (from the security review): many lives with faults,
//! power cuts, rot of the tail, salvage, decisions, event keys, tokens kept
//! from earlier runs, and a wall clock that is missing, behind, or jumps far
//! ahead. Seeded and bounded. No effect is performed more often than was
//! allowed, no token of an earlier run is accepted, and no hold is lost.

mod support;
use coding_adventures_test_bootstrap::prng::SplitMix64;
use effect_ledger::*;
use fault_plan::FaultPlan;
use record_log::{FaultyMedium, Log, LogMedium, MediumEffect as E, MediumOp as O, MemoryMedium};
use std::collections::BTreeMap;
use support::*;

const K: usize = 7;
const CASES: u64 = if cfg!(debug_assertions) {
    20_000
} else {
    80_000
};
/// What the wall clock says when true time is `time`.
fn wall(rng: &mut SplitMix64, time: u64) -> Option<u64> {
    match rng.bounded(16) {
        0 => None,
        1 => Some(time.saturating_sub(400)),
        2 => Some(time + 100_000),
        3 => Some(4_000_000_000),
        _ => Some(time),
    }
}

#[derive(Default)]
struct World {
    performed: [u32; K],
    allowed: [u32; K], // extra performs a person authorised
    torn: bool,
    salv: bool,
    old: Vec<Token>,
    viol: BTreeMap<&'static str, (u64, u64)>,
    case: u64,
}
impl World {
    fn v(&mut self, what: &'static str) {
        let c = self.case;
        let e = self.viol.entry(what).or_insert((0, c));
        e.0 += 1;
    }
    fn check_open<M: LogMedium>(&mut self, l: &Ledger<Log<M>>) {
        let h = l.held();
        if self.salv && h != Some(HoldReason::Salvaged) {
            self.v("salvage cause lost/downgraded");
        }
        if self.torn && h.is_none() {
            self.v("torn hold lost");
        }
        self.salv = h == Some(HoldReason::Salvaged);
        self.torn |= h == Some(HoldReason::Torn);
        if l.entries().any(|e| e.state == EntryState::Began) {
            self.v("Began survives open");
        }
    }
}
fn run<M: LogMedium>(
    l: &mut Ledger<Log<M>>,
    w: &mut World,
    rng: &mut SplitMix64,
    clocks: &Clocks,
    time: &mut u64,
    published: &mut [Option<u64>; K],
) {
    let mut toks: Vec<(usize, Token)> = Vec::new();
    for _ in 0..rng.bounded(16) {
        let k = rng.bounded(K as u64) as usize;
        let m = key(k as u8);
        let r: Result<(), LedgerError<M::Error>> = (|| {
            match rng.bounded(12) {
                0 => {
                    *time += rng.bounded(90);
                    clocks.wall.set(wall(rng, *time));
                    clocks
                        .mono
                        .set(clocks.mono.get() + rng.bounded(20) * 1_000_000_000);
                    l.maintain()?;
                }
                1 => l.compact()?,
                2 => {
                    let how = match rng.bounded(3) {
                        0 => Resolve::Retry(Source::Person),
                        1 => Resolve::Abandon(Outcome::empty()),
                        _ => Resolve::Confirm(Confirmation {
                            kind: ConfirmKind::Person,
                            evidence: Outcome::empty(),
                        }),
                    };
                    let retry = matches!(how, Resolve::Retry(_));
                    if l.get(&m).is_some() {
                        if retry {
                            w.allowed[k] += 1;
                        }
                        let ev = EventKey {
                            key: key(100 + rng.bounded(6) as u8),
                            fingerprint: Fingerprint([1; 32]),
                        };
                        let ev = (rng.bounded(3) == 0).then_some(&ev);
                        match l.resolve(&m, how, ev) {
                            Ok(Resolved::Applied(_)) => {}
                            Ok(_)
                            | Err(
                                LedgerError::NotFound
                                | LedgerError::NotAllowed { .. }
                                | LedgerError::KeyTableFull,
                            ) => {
                                if retry {
                                    w.allowed[k] -= 1;
                                }
                            }
                            Err(e) => return Err(e),
                        }
                    }
                }
                3 => {
                    if rng.bounded(2) == 0 && l.held().is_some() {
                        for j in 0..K {
                            if w.performed[j] > 0 && l.delivered(&key(j as u8))? == Delivered::Held
                            {
                                w.allowed[j] += 1;
                            }
                        }
                        if rng.bounded(2) == 0 {
                            w.torn = false;
                            l.clear_torn_hold()?;
                        }
                        w.salv = false;
                        l.clear_salvage_hold()?;
                        if l.held().is_none() {
                            w.torn = false;
                        }
                    }
                }
                4 => {
                    if let Some(t) = w
                        .old
                        .get(rng.bounded(w.old.len().max(1) as u64) as usize)
                        .cloned()
                    {
                        match l.ended(&t, confirmed()) {
                            Ok(_) => w.v("token of an earlier run accepted"),
                            Err(LedgerError::StaleToken) => {}
                            Err(e) => return Err(e),
                        }
                    }
                }
                5 | 6 if !toks.is_empty() => {
                    let (_, t) = toks[rng.bounded(toks.len() as u64) as usize].clone();
                    let how = match rng.bounded(6) {
                        0 => confirmed(),
                        1 => Ended::Sent(Outcome::empty()),
                        2 => Ended::Unknown(Outcome::empty()),
                        3 => {
                            l.checkpoint(&t, b"c").or_else(|e| {
                                if matches!(e, LedgerError::StaleToken) {
                                    Ok(())
                                } else {
                                    Err(e)
                                }
                            })?;
                            return Ok(());
                        }
                        4 => Ended::Failed {
                            retry: rng.bounded(2) == 0,
                            reason: Outcome::empty(),
                        },
                        _ => Ended::NotStarted(Outcome::empty()),
                    };
                    // NotStarted/Failed assert that nothing happened
                    let none = matches!(how, Ended::Failed { .. } | Ended::NotStarted(_));
                    let j = toks.iter().find(|x| x.1 == t).unwrap().0;
                    if none {
                        w.allowed[j] += 1;
                    }
                    match l.ended(&t, how) {
                        Ok(_) => {}
                        Err(LedgerError::StaleToken) => {
                            if none {
                                w.allowed[j] -= 1;
                            }
                        }
                        Err(e) => return Err(e),
                    }
                }
                _ => {
                    let at = *published[k].get_or_insert(*time);
                    match l.delivered(&m)? {
                        Delivered::Begin { .. } => {}
                        _ => return Ok(()),
                    }
                    let mut b = request(k as u8);
                    b.published = Some(WallSecs(at));
                    b.on_in_doubt = OnInDoubt::Continue;
                    b.within_secs = (rng.bounded(3) == 0).then_some(5);
                    match l.begin(b) {
                        Ok(Begun::Token(t)) => {
                            if l.held().is_some() {
                                w.v("token while held");
                            }
                            w.performed[k] += 1;
                            if w.performed[k] > 1 + w.allowed[k] {
                                w.v("performed twice");
                                w.allowed[k] = w.performed[k];
                            }
                            toks.push((k, t));
                        }
                        Ok(_) | Err(LedgerError::Full) => {}
                        Err(e) => return Err(e),
                    }
                }
            }
            Ok(())
        })();
        if r.is_err() {
            break;
        }
    }
    w.old.extend(toks.into_iter().map(|x| x.1));
    if w.old.len() > 12 {
        w.old.drain(..w.old.len() - 12);
    }
}
fn used(m: &MemoryMedium, s: u16) -> u32 {
    m.segment(s)
        .iter()
        .rposition(|&b| b != 0xFF)
        .map_or(0, |a| a as u32 + 1)
}
#[test]
fn no_violation_under_an_adversarial_campaign() {
    let mut w;
    let mut total = BTreeMap::<&'static str, (u64, u64)>::new();
    let (mut lives, mut held, mut salvages, mut performed) = (0u64, 0u64, 0u64, 0u64);
    for case in 0..CASES {
        let mut rng = SplitMix64::new(0x5EC0_0017 ^ case);
        let rot = case % 2 == 1;
        w = World {
            case,
            viol: std::mem::take(&mut total),
            ..Default::default()
        };
        let clocks = Clocks::default();
        let mut time = 1000u64;
        let mut published = [None; K];
        let mut medium = FaultyMedium::new(MemoryMedium::new(GEOMETRY), FaultPlan::new());
        for _ in 0..3 + rng.bounded(5) {
            lives += 1;
            let mut f = FaultPlan::new();
            if rng.bounded(5) != 0 {
                let (o, e) = match rng.bounded(9) {
                    0 => (O::Append, E::CrashBefore),
                    1 => (O::Append, E::CrashAfter),
                    2 => (O::Sync, E::CrashBefore),
                    3 => (O::Sync, E::SyncError),
                    4 => (
                        O::Append,
                        E::TornAppend {
                            keep: rng.bounded(60) as u32,
                        },
                    ),
                    5 => (O::Append, E::LoseUnsynced),
                    6 => (O::Erase, E::CrashAfter),
                    7 => (O::Append, E::Full),
                    _ => (O::Erase, E::CrashBefore),
                };
                let skip = if o == O::Erase {
                    rng.bounded(3)
                } else {
                    rng.bounded(30)
                };
                f.queue_after(o, skip as u32, e);
            }
            medium = medium.restart(f);
            clocks.wall.set(wall(&mut rng, time));
            if let Ok((mut l, _)) = Ledger::open(
                &mut medium,
                LIMITS,
                config(),
                Box::new(clocks.clone()),
                &mut Nonces,
            ) {
                w.check_open(&l);
                held += u64::from(l.held().is_some());
                run(&mut l, &mut w, &mut rng, &clocks, &mut time, &mut published);
            }
            let how = rng.bounded(3);
            if how != 0 {
                let pat = rng.next_u64();
                let mut left = medium.reboot_keeping(&mut |u| how == 1 || pat >> (u % 64) & 1 == 1);
                if rot && rng.bounded(2) == 0 {
                    for _ in 0..1 + rng.bounded(2) {
                        let seg = rng.bounded(u64::from(GEOMETRY.segments)) as u16;
                        let seg = (0..GEOMETRY.segments)
                            .map(|i| (seg + i) % GEOMETRY.segments)
                            .find(|&s| used(&left, s) > 0);
                        if let Some(s) = seg {
                            let end = u64::from(used(&left, s));
                            // favour the tail
                            let off = if rng.bounded(2) == 0 {
                                end - 1 - rng.bounded(end.min(60))
                            } else {
                                rng.bounded(end)
                            };
                            left.flip_bit(s, off as u32, rng.bounded(8) as u8);
                        }
                    }
                    if Ledger::open(
                        &mut left.clone(),
                        LIMITS,
                        config(),
                        Box::new(clocks.clone()),
                        &mut Nonces,
                    )
                    .is_err()
                    {
                        // If nothing is left that could be read, it stays refused.
                        if Log::open_salvage(&mut left, LIMITS, &mut |_, _| {}).is_ok() {
                            salvages += 1;
                            w.salv = true;
                            w.torn = false;
                        }
                    }
                }
                medium = FaultyMedium::new(left, FaultPlan::new());
            }
        }
        // A final look, no faults, cache kept.
        let mut left = medium.reboot();
        let time = Box::new(clocks.clone());
        if let Ok((l, _)) = Ledger::open(&mut left, LIMITS, config(), time, &mut Nonces) {
            w.check_open(&l);
        }
        performed += w.performed.iter().map(|&x| u64::from(x)).sum::<u64>();
        total = std::mem::take(&mut w.viol);
    }
    assert!(total.is_empty(), "kind -> (count, first case): {total:?}");
    // Not vacuous.
    assert!(
        lives > CASES * 3 && performed > CASES && held > CASES / 2 && salvages > CASES / 10,
        "{lives} {performed} {held} {salvages}"
    );
}
