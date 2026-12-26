//! The point of the crate, under combined faults: **no effect is performed
//! twice, no attempt that began is forgotten in silence, and a hold is never
//! hidden or weakened.**
//!
//! A driver plays the consumer. It asks `delivered`, calls `begin`, "performs"
//! only when it holds a token, and reports how that went. A *life* is one
//! process: open, work, die. Between lives the machine either keeps running
//! (a process crash: unsynced bytes stay readable) or loses power (they are
//! gone), and stored bits may rot.
//!
//! * two faults in a row, at every medium call of each;
//! * every byte rotted after the recovery from one fault;
//! * a seeded campaign of many lives with faults, power cuts, rot, clock
//!   steps, expiry and a person who decides.

mod support;

use std::collections::BTreeSet;

use coding_adventures_test_bootstrap::prng::SplitMix64;
use effect_ledger::*;
use fault_plan::FaultPlan;
use record_log::{FaultyMedium, Log, LogMedium, MediumEffect, MediumOp, MemoryMedium};
use support::*;

const KEYS: usize = 4;
const OPS: [MediumOp; 4] = [
    MediumOp::Read,
    MediumOp::Append,
    MediumOp::Sync,
    MediumOp::Erase,
];
const EFFECTS: [MediumEffect; 6] = [
    MediumEffect::CrashBefore,
    MediumEffect::CrashAfter,
    MediumEffect::LoseUnsynced,
    MediumEffect::TornAppend { keep: 9 },
    MediumEffect::TornAppend { keep: 1_000 },
    MediumEffect::SyncError,
];

fn applies(effect: MediumEffect, op: MediumOp) -> bool {
    match effect {
        MediumEffect::TornAppend { .. } => op == MediumOp::Append,
        MediumEffect::SyncError => op == MediumOp::Sync,
        _ => true,
    }
}

/// What the world outside the ledger knows. It survives every crash.
#[derive(Clone, Default)]
struct World {
    /// How often each effect happened.
    performed: [u32; KEYS],
    /// How often it may happen: once, and once more per retry a person
    /// decided.
    retries: [u32; KEYS],
    /// The driver reported a confirmation for it.
    confirmed: [bool; KEYS],
    /// The strongest hold any successful open has shown and no person has
    /// cleared.
    seen: Option<HoldReason>,
    /// The fake random source. It belongs to the history, not the process, so
    /// that two faults that leave the same past leave the same bytes and are
    /// rotted once.
    nonces: Sequence,
}

#[derive(Clone, Default)]
struct Sequence(u64);

impl NonceSource for Sequence {
    fn nonce(&mut self) -> Option<u64> {
        self.0 += 1;
        Some(self.0)
    }
}

impl World {
    fn check(&self, what: &str) {
        for k in 0..KEYS {
            assert!(
                self.performed[k] <= 1 + self.retries[k],
                "{what}: effect {k} happened {} times",
                self.performed[k]
            );
        }
    }

    /// What every successful open must show.
    fn check_open<M: LogMedium>(&mut self, ledger: &Ledger<Log<M>>, what: &str)
    where
        M::Error: std::fmt::Debug,
    {
        assert!(ledger.held() >= self.seen, "{what}: a hold was weakened");
        self.seen = ledger.held();
        for (k, view) in (0..KEYS).filter_map(|k| Some((k, ledger.get(&key(k as u8))?))) {
            assert!(
                view.state != EntryState::Done || self.confirmed[k],
                "{what}: {k} is done without a confirmation"
            );
        }
    }

    /// A performed effect is never beginnable: it is in doubt, awaiting, over,
    /// or everything is held. (A retry that a person decided is the one way
    /// back.)
    fn check_recovered<M: LogMedium>(&self, ledger: &mut Ledger<Log<M>>, what: &str)
    where
        M::Error: std::fmt::Debug,
    {
        for k in 0..KEYS {
            if self.performed[k] == 0 || self.retries[k] > 0 {
                continue;
            }
            let answer = ledger.delivered(&key(k as u8));
            assert!(
                !matches!(answer, Ok(Delivered::Begin { .. })),
                "{what}: performed effect {k} is beginnable"
            );
        }
    }
}

/// One delivery of message `k`. Stops at the first error, as a crash would.
fn deliver<M: LogMedium>(
    ledger: &mut Ledger<Log<M>>,
    world: &mut World,
    k: usize,
    published: Option<WallSecs>,
) -> Result<(), LedgerError<M::Error>> {
    let n = k as u8;
    if !matches!(ledger.delivered(&key(n))?, Delivered::Begin { .. }) {
        return Ok(());
    }
    let mut begin = request(n);
    begin.published = published;
    begin.on_in_doubt = OnInDoubt::Continue;
    let Begun::Token(token) = ledger.begin(begin)? else {
        return Ok(());
    };
    // Message 3 is refused by its backend the first time: nothing happens.
    if k == 3 && token.attempt == 1 {
        ledger.ended(&token, Ended::NotStarted(Outcome::empty()))?;
        return Ok(());
    }
    // The effect happens here.
    world.performed[k] += 1;
    match k {
        // Reported done.
        0 => {
            world.confirmed[k] = true;
            ledger.ended(&token, confirmed())?;
        }
        // The process never gets as far as a report.
        1 => {}
        _ => {
            ledger.ended(&token, Ended::Sent(Outcome::empty()))?;
        }
    }
    Ok(())
}

/// One whole life: open, deliver everything (message 3 twice), compact half
/// way.
fn life<M: LogMedium>(medium: M, world: &mut World, what: &str)
where
    M::Error: std::fmt::Debug,
{
    let clocks = Box::new(Clocks::default());
    let Ok((mut ledger, _)) = Ledger::open(medium, LIMITS, config(), clocks, &mut world.nonces)
    else {
        return;
    };
    world.check_open(&ledger, what);
    for (step, k) in [0, 1, 2, 3, 3, 0, 1, 2].into_iter().enumerate() {
        if deliver(&mut ledger, world, k, None).is_err() {
            break;
        }
        if step == 1 && ledger.compact().is_err() {
            break;
        }
    }
    world.check(what);
}

/// The last look: opens what is left, without a fault.
fn look(medium: &mut MemoryMedium, world: &mut World, what: &str) {
    let clocks = Box::new(Clocks::default());
    match Ledger::open(&mut *medium, LIMITS, config(), clocks, &mut world.nonces) {
        Ok((mut ledger, _)) => {
            world.check_open(&ledger, what);
            world.check_recovered(&mut ledger, what);
        }
        Err(e) => panic!("{what}: a crash left a ledger that does not open: {e:?}"),
    }
    life(medium, world, what);
}

/// Every fault `(op, skip, effect)` that `run` can meet. `run` reports whether
/// the fault it was given fired.
fn every_fault(run: &mut dyn FnMut(MediumOp, u32, MediumEffect) -> bool) {
    for effect in EFFECTS {
        for op in OPS.into_iter().filter(|&op| applies(effect, op)) {
            for skip in 0.. {
                if !run(op, skip, effect) {
                    break;
                }
            }
        }
    }
}

/// The first life, on an empty medium, under one fault. `None` if there is no
/// such call.
fn first_life(op: MediumOp, skip: u32, effect: MediumEffect) -> Option<(FaultyMedium, World)> {
    let mut faults = FaultPlan::new();
    faults.queue_after(op, skip, effect);
    let mut medium = FaultyMedium::new(MemoryMedium::new(GEOMETRY), faults);
    let mut world = World::default();
    life(&mut medium, &mut world, "first life");
    (medium.faults().pending() == 0).then_some((medium, world))
}

/// A process crash (the cache survives), then in the next life a second fault,
/// then a power cut that loses whatever was never synced. Every pair of calls;
/// reads change nothing, so only every fifth one is tried as the second.
#[test]
fn a_process_crash_then_a_power_cut_never_performs_twice() {
    let mut cases = 0u32;
    every_fault(&mut |op, skip, effect| {
        if first_life(op, skip, effect).is_none() {
            return false;
        }
        // Reads as the first fault: a sample, the states repeat.
        if op == MediumOp::Read && skip % 7 != 0 {
            return true;
        }
        every_fault(&mut |later_op, later, later_effect| {
            let Some((first, mut world)) = first_life(op, skip, effect) else {
                return false;
            };
            let mut faults = FaultPlan::new();
            let at = if later_op == MediumOp::Read {
                later * 5
            } else {
                later
            };
            faults.queue_after(later_op, at, later_effect);
            let mut second = first.restart(faults);
            let what = format!("{op:?} {skip} {effect:?}, {later_op:?} {at} {later_effect:?}");
            life(&mut second, &mut world, &what);
            let fired = second.faults().pending() == 0;
            let mut left = second.reboot_keeping(&mut |_| false);
            look(&mut left, &mut world, &what);
            cases += 1;
            fired
        });
        true
    });
    assert!(cases > 20_000, "{cases}");
}

fn used(medium: &MemoryMedium, segment: u16) -> u32 {
    medium
        .segment(segment)
        .iter()
        .rposition(|&b| b != 0xFF)
        .map_or(0, |at| at as u32 + 1)
}

/// Opens `medium`, salvaging it first if it is refused, as an operator would.
/// A salvaged ledger must be held.
fn operator_opens(medium: &mut MemoryMedium, world: &mut World, what: &str) -> bool {
    let clocks = || Box::new(Clocks::default());
    if Ledger::open(
        &mut medium.clone(),
        LIMITS,
        config(),
        clocks(),
        &mut world.nonces,
    )
    .is_ok()
    {
        return false;
    }
    if Log::open_salvage(&mut *medium, LIMITS, &mut |_, _| {}).is_err() {
        return false;
    }
    let Ok((ledger, _)) = Ledger::open(&mut *medium, LIMITS, config(), clocks(), &mut world.nonces)
    else {
        return false;
    };
    assert_eq!(ledger.held(), Some(HoldReason::Salvaged), "{what}");
    world.check_open(&ledger, what);
    true
}

/// Every byte of what recovery from one fault wrote, rotted in turn.
#[test]
fn rot_after_recovery_never_performs_twice() {
    let (mut cases, mut salvaged) = (0u32, 0u32);
    let mut seen = BTreeSet::new();
    every_fault(&mut |op, skip, effect| {
        let Some((first, mut world)) = first_life(op, skip, effect) else {
            return false;
        };
        let mut recovered = first.reboot();
        life(&mut recovered, &mut world, "recovery");
        // Many faults leave the same bytes; rot each image once.
        let image: Vec<u8> = (0..GEOMETRY.segments)
            .flat_map(|s| recovered.segment(s).to_vec())
            .collect();
        if !seen.insert((image, world.performed)) {
            return true;
        }
        for segment in 0..GEOMETRY.segments {
            for offset in 0..used(&recovered, segment) {
                let mut rotted = recovered.clone();
                rotted.flip_bit(segment, offset, (offset % 8) as u8);
                let what = format!("{op:?} {skip} {effect:?}, rot {segment}:{offset}");
                let mut world = world.clone();
                salvaged += u32::from(operator_opens(&mut rotted, &mut world, &what));
                life(&mut rotted, &mut world, &what);
                cases += 1;
            }
        }
        true
    });
    assert!(cases > 20_000 && salvaged > 1_000, "{cases} {salvaged}");
}

// ── The campaign ────────────────────────────────────────────────────────────

const HISTORIES: u64 = 20_000;
const LIVES: u64 = 4;

fn choose<T: Copy>(rng: &mut SplitMix64, from: &[T]) -> T {
    from[rng.bounded(from.len() as u64) as usize]
}

#[derive(Default)]
struct Tally {
    lives: u32,
    performed: u32,
    held: u32,
    cleared: u32,
    refused_as_old: u32,
}

/// A person looks at the output. Clearing a hold says "I have checked what may
/// be missing", so this one clears only when every effect that happened is
/// still on record.
fn person<M: LogMedium>(
    ledger: &mut Ledger<Log<M>>,
    world: &mut World,
    rng: &mut SplitMix64,
    tally: &mut Tally,
) -> Result<(), LedgerError<M::Error>> {
    let k = rng.bounded(KEYS as u64) as usize;
    let message = key(k as u8);
    let state = ledger.get(&message).map(|v| v.state);
    match rng.bounded(4) {
        0 if state == Some(EntryState::InDoubt) => {
            // Decided before it is written: the reply may be lost.
            world.retries[k] += 1;
            ledger.resolve(&message, Resolve::Retry(Source::Person), None)?;
        }
        1 if state.is_some_and(|s| !s.is_terminal()) => {
            ledger.resolve(&message, Resolve::Abandon(Outcome::empty()), None)?;
        }
        2 => {
            let on_record =
                (0..KEYS).all(|k| world.performed[k] == 0 || ledger.get(&key(k as u8)).is_some());
            if on_record && ledger.held().is_some() {
                tally.cleared += 1;
                // Cleared (or about to be): no longer a downgrade.
                world.seen = None;
                ledger.clear_torn_hold()?;
                ledger.clear_salvage_hold()?;
            }
        }
        _ => {}
    }
    Ok(())
}

#[test]
fn many_lives_with_crashes_power_cuts_rot_and_clocks() {
    let mut tally = Tally::default();
    let mut effects = EFFECTS.to_vec();
    effects.push(MediumEffect::Full);
    for history in 0..HISTORIES {
        let mut rng = SplitMix64::new(0x1ED6_5EED ^ history);
        let mut medium = FaultyMedium::new(MemoryMedium::new(GEOMETRY), FaultPlan::new());
        let mut world = World::default();
        let clocks = Clocks::default();
        let mut time = 1_000;
        let mut published = [None; KEYS];
        for n in 0..LIVES {
            let what = format!("history {history} life {n}");
            tally.lives += 1;
            let effect = choose(&mut rng, &effects);
            let op = match effect {
                MediumEffect::Full => MediumOp::Append,
                _ => loop {
                    let op = choose(&mut rng, &OPS);
                    if applies(effect, op) {
                        break op;
                    }
                },
            };
            let mut faults = FaultPlan::new();
            faults.queue_after(op, rng.bounded(24) as u32, effect);
            medium = medium.restart(faults);
            // The clock may be right, stepped back or missing.
            clocks.wall.set(match rng.bounded(8) {
                0 => None,
                1 => Some(time - 500),
                _ => Some(time),
            });
            let opened = Ledger::open(
                &mut medium,
                LIMITS,
                config(),
                Box::new(clocks.clone()),
                &mut world.nonces,
            );
            if let Ok((mut ledger, _)) = opened {
                world.check_open(&ledger, &what);
                tally.held += u32::from(ledger.held().is_some());
                for _ in 0..rng.bounded(14) {
                    let result = match rng.bounded(10) {
                        0 => person(&mut ledger, &mut world, &mut rng, &mut tally),
                        1 => {
                            time += rng.bounded(120);
                            clocks.wall.set(Some(time));
                            ledger.maintain().map(|_| ())
                        }
                        2 => ledger.compact(),
                        _ => {
                            let k = rng.bounded(KEYS as u64) as usize;
                            // Fixed for ever at first delivery, as a queue
                            // would have it.
                            let at = *published[k].get_or_insert(WallSecs(time));
                            tally.refused_as_old += u32::from(time.saturating_sub(at.0) >= 100);
                            deliver(&mut ledger, &mut world, k, Some(at))
                        }
                    };
                    if result.is_err() {
                        break;
                    }
                }
            }
            world.check(&what);
            // How the life ends.
            if rng.bounded(2) == 0 {
                let pattern = rng.next_u64();
                let mut left = medium.reboot_keeping(&mut |unit| pattern >> (unit % 64) & 1 == 1);
                if rng.bounded(4) == 0 {
                    let segment = rng.bounded(3) as u16;
                    let end = used(&left, segment);
                    if end > 0 {
                        let offset = rng.bounded(u64::from(end)) as u32;
                        left.flip_bit(segment, offset, rng.bounded(8) as u8);
                        operator_opens(&mut left, &mut world, &what);
                    }
                }
                medium = FaultyMedium::new(left, FaultPlan::new());
            }
        }
        tally.performed += world.performed.iter().sum::<u32>();
    }
    let Tally {
        lives,
        performed,
        held,
        cleared,
        refused_as_old,
    } = tally;
    assert_eq!(u64::from(lives), HISTORIES * LIVES);
    // The campaign is vacuous unless all of these happen often.
    assert!(performed > 20_000, "{performed}");
    assert!(held > 1_000 && cleared > 200, "{held} {cleared}");
    assert!(refused_as_old > 1_000, "{refused_as_old}");
}
