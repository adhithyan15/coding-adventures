//! RL-P1 to RL-P9 of DQ00.
//!
//! Each property is a function of a [`Policy`]. It must pass with
//! [`Policy::SOUND`] and fail with the one switch that reintroduces the bug it
//! is there to catch. Crash points are enumerated exhaustively for RL-P1, P2
//! and P6, and sampled by the property engine with a fixed seed.

extern crate std;

use std::format;
use std::vec;
use std::vec::Vec;

use coding_adventures_test_bootstrap::pbt::{check_property, PbtOptions};
use coding_adventures_test_bootstrap::prng::SplitMix64;
use coding_adventures_test_bootstrap::verdict::Verdict;
use fault_plan::FaultPlan;

use crate::fake::{FaultyMedium, MediumEffect, MediumError, MediumOp, MemoryMedium};
use crate::log::{Entry, Log, LogError, LogLimits, Position, RecordReader, SnapshotSource};
use crate::medium::Geometry;
use crate::segment::Policy;

const SEED: u64 = 0x0D00_0001;

type Faults = FaultPlan<MediumOp, MediumEffect>;
type Error = LogError<MediumError>;

/// `(is part of the snapshot, payload)`.
type State = Vec<(bool, Vec<u8>)>;

const LIMITS: LogLimits = LogLimits {
    max_record: 40,
    reserve_segments: 1,
};

/// Small segments, so that a few records force rollover.
fn small(erased: u8, write_unit: u16) -> Geometry {
    Geometry {
        segments: 8,
        segment_bytes: 128,
        erased,
        write_unit,
    }
}

/// One segment large enough for a whole test.
const ROOMY: Geometry = Geometry {
    segments: 4,
    segment_bytes: 1024,
    erased: 0xFF,
    write_unit: 1,
};

const GEOMETRIES: [(u8, u16); 4] = [(0xFF, 1), (0x00, 1), (0xFF, 8), (0x00, 4)];

#[derive(Clone, Copy, Debug)]
enum Step {
    Append(u8),
    /// Keep the live records whose index does not divide by `n`.
    Compact(u8),
}

use Step::{Append, Compact};

/// Rollover, a compaction, more rollover, a second compaction.
const SCENARIO: [Step; 9] = [
    Append(30),
    Append(12),
    Append(40),
    Compact(3),
    Append(0),
    Append(25),
    Compact(2),
    Append(33),
    Append(7),
];

fn payload(id: usize, len: u8) -> Vec<u8> {
    let mut p = vec![id as u8; usize::from(len)];
    if let Some(first) = p.first_mut() {
        *first = 0x40 | id as u8;
    }
    p
}

/// Copies chosen old records into the snapshot, reading them by position.
struct Copier<'a> {
    keep: &'a [Position],
    next: usize,
    placed: Vec<Position>,
}

impl SnapshotSource<MediumError> for Copier<'_> {
    fn next(
        &mut self,
        old: &mut dyn RecordReader<MediumError>,
        out: &mut Vec<u8>,
    ) -> Result<bool, Error> {
        let Some(&at) = self.keep.get(self.next) else {
            return Ok(false);
        };
        self.next += 1;
        old.read(at, out)?;
        Ok(true)
    }

    fn placed(&mut self, at: Position) {
        self.placed.push(at);
    }
}

fn open(medium: &mut MemoryMedium, policy: Policy) -> Result<(State, Vec<Position>), Error> {
    let mut state = Vec::new();
    let mut positions = Vec::new();
    Log::open_with(
        medium,
        LIMITS,
        &mut |at, entry| {
            positions.push(at);
            state.push(match entry {
                Entry::Snapshot(p) => (true, p.to_vec()),
                Entry::Record(p) => (false, p.to_vec()),
            });
        },
        policy,
    )?;
    Ok((state, positions))
}

/// What a run acknowledged before something stopped it.
struct Run {
    medium: FaultyMedium,
    acked: State,
    /// The state if the interrupted operation had completed.
    in_flight: Option<State>,
    /// Every payload ever handed to `append`.
    appended: Vec<Vec<u8>>,
}

fn run(policy: Policy, geometry: Geometry, steps: &[Step], faults: Faults) -> Run {
    let mut medium = FaultyMedium::new(MemoryMedium::new(geometry), faults);
    let mut acked: State = Vec::new();
    let mut in_flight = None;
    let mut appended = Vec::new();
    let mut positions: Vec<Position> = Vec::new();
    if let Ok((mut log, _)) = Log::open_with(&mut medium, LIMITS, &mut |_, _| {}, policy) {
        for (id, &step) in steps.iter().enumerate() {
            let (result, next) = match step {
                Append(len) => {
                    let p = payload(id, len);
                    appended.push(p.clone());
                    let mut next = acked.clone();
                    next.push((false, p.clone()));
                    (log.append(&p).map(|at| positions.push(at)), next)
                }
                Compact(n) => {
                    let chosen: Vec<usize> = (0..positions.len())
                        .filter(|i| i % usize::from(n) != 0)
                        .collect();
                    let keep: Vec<Position> = chosen.iter().map(|&i| positions[i]).collect();
                    let next: State = chosen.iter().map(|&i| (true, acked[i].1.clone())).collect();
                    let mut source = Copier {
                        keep: &keep,
                        next: 0,
                        placed: Vec::new(),
                    };
                    let result = log.compact(&mut source);
                    if result.is_ok() {
                        positions = source.placed;
                    }
                    (result, next)
                }
            };
            match result {
                Ok(()) => acked = next,
                // Refused before anything was written.
                Err(LogError::Full) => {}
                Err(_) => {
                    in_flight = Some(next);
                    break;
                }
            }
        }
    }
    Run {
        medium,
        acked,
        in_flight,
        appended,
    }
}

/// Which write units of an unsynced append survive the power cut.
fn keep_pattern(pattern: u64) -> impl FnMut(usize) -> bool {
    move |unit| pattern >> (unit % 64) & 1 == 1
}

const PATTERNS: [u64; 6] = [
    u64::MAX,
    0,
    1,
    !1,
    0x5555_5555_5555_5555,
    0xAAAA_AAAA_AAAA_AAAA,
];

const CRASHES: [MediumEffect; 10] = [
    MediumEffect::CrashBefore,
    MediumEffect::CrashAfter,
    MediumEffect::LoseUnsynced,
    MediumEffect::SyncError,
    MediumEffect::TornAppend { keep: 0 },
    MediumEffect::TornAppend { keep: 1 },
    MediumEffect::TornAppend { keep: 8 },
    MediumEffect::TornAppend { keep: 20 },
    MediumEffect::TornAppend { keep: 33 },
    MediumEffect::TornAppend { keep: 1000 },
];

const OPS: [MediumOp; 4] = [
    MediumOp::Read,
    MediumOp::Append,
    MediumOp::Sync,
    MediumOp::Erase,
];

/// Which operations an effect means something on.
fn applies(effect: MediumEffect, op: MediumOp) -> bool {
    match effect {
        MediumEffect::TornAppend { .. } => op == MediumOp::Append,
        MediumEffect::SyncError => op == MediumOp::Sync,
        _ => true,
    }
}

fn calls_of(run: &Run, op: MediumOp) -> u32 {
    run.medium
        .faults()
        .trace()
        .iter()
        .filter(|e| e.op == op)
        .count() as u32
}

/// Everything a crash property needs to know about one crash.
struct Crash {
    acked: State,
    in_flight: Option<State>,
    recovered: Result<State, Error>,
    medium: MemoryMedium,
}

fn crash(
    policy: Policy,
    geometry: Geometry,
    steps: &[Step],
    (op, skip, effect): (MediumOp, u32, MediumEffect),
    pattern: u64,
) -> Crash {
    let mut faults = Faults::new();
    faults.queue_after(op, skip, effect);
    let run = run(policy, geometry, steps, faults);
    let mut medium = run.medium.reboot_keeping(&mut keep_pattern(pattern));
    let recovered = open(&mut medium, policy).map(|(state, _)| state);
    Crash {
        acked: run.acked,
        in_flight: run.in_flight,
        recovered,
        medium,
    }
}

/// RL-P1: everything acknowledged is replayed.
fn keeps_acked(c: &Crash) -> bool {
    match &c.recovered {
        Ok(state) => state.starts_with(&c.acked) || c.in_flight.as_ref() == Some(state),
        Err(_) => false,
    }
}

/// RL-P2 and RL-P6: the old state or the new one, nothing else. For an append
/// the new state is the old plus the record in flight.
fn old_or_new(c: &Crash) -> bool {
    match &c.recovered {
        Ok(state) => *state == c.acked || c.in_flight.as_ref() == Some(state),
        Err(_) => false,
    }
}

/// RL-P7: what recovery produced stays, and the log goes on working.
fn reopens_stably(c: &mut Crash, policy: Policy) -> bool {
    let Ok(first) = c.recovered.clone() else {
        return false;
    };
    let extra = b"after".to_vec();
    let appended = match Log::open_with(&mut c.medium, LIMITS, &mut |_, _| {}, policy) {
        Ok((mut log, _)) => log.append(&extra),
        Err(_) => return false,
    };
    let mut expected = first;
    match appended {
        Ok(_) => expected.push((false, extra)),
        Err(LogError::Full) => {}
        Err(_) => return false,
    }
    (0..2).all(|_| matches!(open(&mut c.medium, policy), Ok((s, _)) if s == expected))
}

/// Runs `property` at every crash point of `steps`, for every effect and
/// several power-cut patterns. Returns `(crashes tried, first failure)`.
fn every_crash_point(
    policy: Policy,
    steps: &[Step],
    property: fn(&mut Crash, Policy) -> bool,
) -> (u32, Option<std::string::String>) {
    let mut tried = 0;
    for (erased, unit) in GEOMETRIES {
        let geometry = small(erased, unit);
        let clean = run(policy, geometry, steps, Faults::new());
        for op in OPS {
            for effect in CRASHES.into_iter().filter(|&e| applies(e, op)) {
                for skip in 0..calls_of(&clean, op) {
                    // Reads are many and change nothing: one pattern is enough.
                    let patterns = if op == MediumOp::Read {
                        1
                    } else {
                        PATTERNS.len()
                    };
                    for &pattern in &PATTERNS[..patterns] {
                        let mut c = crash(policy, geometry, steps, (op, skip, effect), pattern);
                        tried += 1;
                        if !property(&mut c, policy) {
                            let what = format!("{op:?} {skip} {effect:?} {pattern:x} {unit}");
                            return (tried, Some(what));
                        }
                    }
                }
            }
        }
    }
    (tried, None)
}

fn check<T, P>(cases: usize, gen: impl Fn(&mut SplitMix64) -> T, prop: P) -> Verdict
where
    T: std::fmt::Debug + Clone + 'static,
    P: Fn(&T) -> bool + std::panic::RefUnwindSafe,
{
    // `is_ci: true`: a failure reports a digest, never the generated input.
    let options = PbtOptions {
        num_tests: cases,
        max_retries: 100,
        max_shrink_steps: 100,
        is_ci: true,
    };
    check_property(SEED, &options, |rng| Ok(gen(rng)), prop, |v, _| (v, 0))
}

/// A random scenario and crash.
#[derive(Clone, Debug)]
struct Case {
    geometry: usize,
    steps: Vec<Step>,
    op: usize,
    effect: usize,
    skip: u32,
    pattern: u64,
}

fn steps(rng: &mut SplitMix64) -> Vec<Step> {
    let n = 1 + rng.bounded(10);
    (0..n)
        .map(|_| match rng.bounded(5) {
            0 => Compact(2 + rng.bounded(3) as u8),
            _ => Append(rng.bounded(41) as u8),
        })
        .collect()
}

fn case(rng: &mut SplitMix64) -> Case {
    let effect = rng.bounded(CRASHES.len() as u64) as usize;
    let op = match CRASHES[effect] {
        MediumEffect::TornAppend { .. } => 1,
        MediumEffect::SyncError => 2,
        _ => 1 + rng.bounded(3) as usize,
    };
    Case {
        geometry: rng.bounded(4) as usize,
        steps: steps(rng),
        op,
        effect,
        skip: rng.bounded(64) as u32,
        pattern: match rng.bounded(3) {
            0 => PATTERNS[rng.bounded(6) as usize],
            _ => rng.next_u64(),
        },
    }
}

/// The case's crash, with the crash point folded into the calls it makes.
fn crash_of(policy: Policy, c: &Case) -> Crash {
    let (erased, unit) = GEOMETRIES[c.geometry];
    let geometry = small(erased, unit);
    let clean = run(policy, geometry, &c.steps, Faults::new());
    let calls = calls_of(&clean, OPS[c.op]).max(1);
    let fault = (OPS[c.op], c.skip % calls, CRASHES[c.effect]);
    crash(policy, geometry, &c.steps, fault, c.pattern)
}

const NO_SYNC: Policy = Policy {
    sync_appends: false,
    ..Policy::SOUND
};

#[test]
fn the_scenario_really_rolls_over_and_compacts() {
    for (erased, unit) in GEOMETRIES {
        let clean = run(Policy::SOUND, small(erased, unit), &SCENARIO, Faults::new());
        assert_eq!(clean.in_flight, None);
        assert_eq!(clean.appended.len(), 7);
        assert!(calls_of(&clean, MediumOp::Append) > 12, "rollover headers");
        assert!(calls_of(&clean, MediumOp::Erase) > 3, "compaction erases");
        assert!(clean.medium.faults().trace().len() < 4096, "trace is whole");
    }
}

#[test]
fn rl_p1_p2_p6_hold_at_every_crash_point() {
    for property in [
        (|c: &mut Crash, _| keeps_acked(c)) as fn(&mut Crash, Policy) -> bool,
        |c, _| old_or_new(c),
        reopens_stably,
    ] {
        let (tried, failure) = every_crash_point(Policy::SOUND, &SCENARIO, property);
        assert_eq!(failure, None);
        assert!(tried > 3_000, "{tried}");
    }
}

#[test]
fn rl_p1_acknowledged_records_survive() {
    let p1 = |policy: Policy| check(1_500, case, move |c| keeps_acked(&crash_of(policy, c)));
    assert_eq!(p1(Policy::SOUND), Verdict::Pass);
    // Mutant: `append` returns before `sync`.
    assert_ne!(p1(NO_SYNC), Verdict::Pass);
    let (_, failure) = every_crash_point(NO_SYNC, &SCENARIO, |c, _| keeps_acked(c));
    assert!(failure.is_some());
}

// ── Damage rather than crashes ──────────────────────────────────────────────

/// A finished log of `lengths.len()` records in one roomy segment.
fn written(policy: Policy, lengths: &[u8]) -> (MemoryMedium, Vec<Vec<u8>>, Vec<Position>) {
    let mut medium = MemoryMedium::new(ROOMY);
    let mut payloads = Vec::new();
    let mut positions = Vec::new();
    if let Ok((mut log, _)) = Log::open_with(&mut medium, LIMITS, &mut |_, _| {}, policy) {
        for (id, &len) in lengths.iter().enumerate() {
            let p = payload(id, len);
            if let Ok(at) = log.append(&p) {
                positions.push(at);
                payloads.push(p);
            }
        }
    }
    (medium, payloads, positions)
}

#[derive(Clone, Debug)]
struct Damage {
    lengths: Vec<u8>,
    /// `(record, byte within it, bit)`.
    flips: Vec<(usize, u32, u8)>,
}

fn damage(rng: &mut SplitMix64, max_flips: u64) -> Damage {
    let n = 2 + rng.bounded(6) as usize;
    let lengths: Vec<u8> = (0..n).map(|_| 1 + rng.bounded(40) as u8).collect();
    let flips = (0..1 + rng.bounded(max_flips))
        .map(|_| {
            let record = rng.bounded(n as u64) as usize;
            let byte = rng.bounded(u64::from(lengths[record]) + 24) as u32;
            (record, byte, rng.bounded(8) as u8)
        })
        .collect();
    Damage { lengths, flips }
}

fn damaged(policy: Policy, d: &Damage) -> (Result<State, Error>, State) {
    let (mut medium, payloads, positions) = written(policy, &d.lengths);
    for &(record, byte, bit) in &d.flips {
        let at = positions[record];
        medium.flip_bit(at.segment, at.offset + byte, bit);
    }
    let original = payloads.into_iter().map(|p| (false, p)).collect();
    let replayed = open(&mut medium, policy).map(|(state, _)| state);
    (replayed, original)
}

#[test]
fn rl_p2_replay_is_a_prefix() {
    let p2 = |policy: Policy| {
        check(
            1_500,
            |rng| (case(rng), damage(rng, 2)),
            move |(c, d)| {
                let (replayed, original) = damaged(policy, d);
                old_or_new(&crash_of(policy, c))
                    && replayed.map_or(true, |state| original.starts_with(&state))
            },
        )
    };
    assert_eq!(p2(Policy::SOUND), Verdict::Pass);
    // Mutant: skips a bad record and continues.
    let skip = Policy {
        stop_at_bad_record: false,
        ..Policy::SOUND
    };
    assert_ne!(p2(skip), Verdict::Pass);
}

#[test]
fn rl_p3_no_replayed_record_differs_from_an_appended_one() {
    let p3 = |policy: Policy| {
        check(
            2_000,
            |rng| damage(rng, 4),
            move |d| {
                let (replayed, original) = damaged(policy, d);
                replayed.map_or(true, |state| state.iter().all(|r| original.contains(r)))
            },
        )
    };
    assert_eq!(p3(Policy::SOUND), Verdict::Pass);
    // Mutant: the body CRC is not checked.
    let unchecked = Policy {
        check_body_crc: false,
        ..Policy::SOUND
    };
    assert_ne!(p3(unchecked), Verdict::Pass);
}

#[test]
fn rl_p4_damage_followed_by_records_is_corrupt() {
    let p4 = |policy: Policy| {
        check(
            2_000,
            |rng| damage(rng, 1),
            move |d| {
                let (replayed, original) = damaged(policy, d);
                if d.flips[0].0 + 1 == original.len() {
                    // The last record: indistinguishable from a torn write.
                    replayed == Ok(original[..original.len() - 1].to_vec())
                } else {
                    matches!(replayed, Err(LogError::Corrupt { segment: 0, .. }))
                }
            },
        )
    };
    assert_eq!(p4(Policy::SOUND), Verdict::Pass);
    // Mutant: every bad record is treated as a torn tail.
    let torn = Policy {
        damage_is_corrupt: false,
        ..Policy::SOUND
    };
    assert_ne!(p4(torn), Verdict::Pass);
}

// ── Sequence numbers ────────────────────────────────────────────────────────

/// RL-P5: LSNs strictly increase across reopen and compaction.
fn lsns_increase(policy: Policy, rounds: &[Vec<Step>]) -> bool {
    let mut medium = MemoryMedium::new(small(0xFF, 1));
    let mut last = 0;
    for round in rounds {
        let mut replayed = Vec::new();
        let Ok((mut log, _)) =
            Log::open_with(&mut medium, LIMITS, &mut |at, _| replayed.push(at), policy)
        else {
            return false;
        };
        let mut positions = replayed;
        for &step in round {
            match step {
                Append(len) => match log.append(&payload(0, len)) {
                    Ok(at) if at.lsn.0 > last => {
                        last = at.lsn.0;
                        positions.push(at);
                    }
                    Err(LogError::Full) => {}
                    _ => return false,
                },
                Compact(n) => {
                    let keep: Vec<Position> =
                        positions.iter().copied().skip(usize::from(n)).collect();
                    let mut source = Copier {
                        keep: &keep,
                        next: 0,
                        placed: Vec::new(),
                    };
                    match log.compact(&mut source) {
                        Ok(()) => {}
                        // Out of space part-way poisons; reopen next round.
                        Err(LogError::Full) => break,
                        Err(_) => return false,
                    }
                    for at in &source.placed {
                        if at.lsn.0 <= last {
                            return false;
                        }
                        last = at.lsn.0;
                    }
                    positions = source.placed;
                }
            }
        }
    }
    true
}

#[test]
fn rl_p5_lsns_strictly_increase() {
    let p5 = |policy: Policy| {
        check(
            1_000,
            |rng| {
                (0..2 + rng.bounded(3))
                    .map(|_| steps(rng))
                    .collect::<Vec<_>>()
            },
            move |rounds| lsns_increase(policy, rounds),
        )
    };
    assert_eq!(p5(Policy::SOUND), Verdict::Pass);
    // Mutant: the counter restarts on reopen.
    let restart = Policy {
        resume_lsn: false,
        ..Policy::SOUND
    };
    assert_ne!(p5(restart), Verdict::Pass);
}

#[test]
fn rl_p6_compaction_is_atomic() {
    let p6 = |policy: Policy| {
        check(1_500, case, move |c| {
            let mut c = c.clone();
            c.steps.push(Compact(2));
            old_or_new(&crash_of(policy, &c))
        })
    };
    assert_eq!(p6(Policy::SOUND), Verdict::Pass);
    // Mutant: old segments are erased before `SNAP_END` is durable.
    let early = Policy {
        erase_after_snapshot_end: false,
        ..Policy::SOUND
    };
    assert_ne!(p6(early), Verdict::Pass);
    let (_, failure) = every_crash_point(early, &SCENARIO, |c, _| old_or_new(c));
    assert!(failure.is_some());
}

#[test]
fn rl_p7_reopening_is_idempotent() {
    let p7 = |policy: Policy| {
        check(1_500, case, move |c| {
            reopens_stably(&mut crash_of(policy, c), policy)
        })
    };
    assert_eq!(p7(Policy::SOUND), Verdict::Pass);
    // Mutant: recovery goes on appending into a torn segment.
    let reuse = Policy {
        leave_torn_segment: false,
        ..Policy::SOUND
    };
    assert_ne!(p7(reuse), Verdict::Pass);
}

/// RL-P8: once a sync has failed, every later call is refused.
fn poisons(policy: Policy, lengths: &[u8], failing_sync: u32) -> bool {
    let mut faults = Faults::new();
    faults.queue_after(MediumOp::Sync, failing_sync, MediumEffect::SyncError);
    let mut medium = FaultyMedium::new(MemoryMedium::new(ROOMY), faults);
    let Ok((mut log, _)) = Log::open_with(&mut medium, LIMITS, &mut |_, _| {}, policy) else {
        return false;
    };
    let mut failed = false;
    let mut first = None;
    for &len in lengths {
        match log.append(&payload(1, len)) {
            Ok(at) if !failed => {
                first.get_or_insert(at);
            }
            Err(LogError::Medium(MediumError::SyncFailed)) if !failed => failed = true,
            Err(LogError::Poisoned) if failed => {}
            _ => return false,
        }
    }
    if !failed {
        return true;
    }
    let mut out = Vec::new();
    let read = first.map(|at| log.read(at, &mut out));
    let mut source = Copier {
        keep: &[],
        next: 0,
        placed: Vec::new(),
    };
    matches!(read, None | Some(Err(LogError::Poisoned)))
        && log.compact(&mut source) == Err(LogError::Poisoned)
        && log.append(b"x") == Err(LogError::Poisoned)
}

#[test]
fn rl_p8_a_failed_sync_poisons_the_log() {
    let p8 = |policy: Policy| {
        check(
            500,
            |rng| {
                let n = 1 + rng.bounded(6);
                let lengths: Vec<u8> = (0..n).map(|_| rng.bounded(41) as u8).collect();
                (lengths, rng.bounded(n + 1) as u32)
            },
            move |(lengths, at)| poisons(policy, lengths, *at),
        )
    };
    assert_eq!(p8(Policy::SOUND), Verdict::Pass);
    // Mutant: carries on after the error.
    let carry_on = Policy {
        poison_on_error: false,
        ..Policy::SOUND
    };
    assert_ne!(p8(carry_on), Verdict::Pass);
}

/// RL-P9: a record left over from another generation is never replayed. A
/// valid record is copied from a later generation of a second log to just past
/// the end of the first.
fn ignores_stale_bytes(policy: Policy, len: u8) -> bool {
    let (mut target, original, positions) = written(policy, &[9, 9]);
    let (mut donor, _, _) = written(policy, &[9, 9]);
    let stale = {
        let Ok((mut log, _)) = Log::open_with(&mut donor, LIMITS, &mut |_, _| {}, policy) else {
            return false;
        };
        let mut source = Copier {
            keep: &[],
            next: 0,
            placed: Vec::new(),
        };
        if log.compact(&mut source).is_err() {
            return false;
        }
        match log.append(&payload(7, len)) {
            Ok(at) => at,
            Err(_) => return false,
        }
    };
    let bytes =
        donor.segment(stale.segment)[stale.offset as usize..][..usize::from(len) + 24].to_vec();
    let last = positions[1];
    target.overwrite(last.segment, last.offset + 9 + 24, &bytes);
    let expected: State = original.into_iter().map(|p| (false, p)).collect();
    open(&mut target, policy).map(|(s, _)| s) == Ok(expected)
}

#[test]
fn rl_p9_stale_bytes_never_validate() {
    let p9 = |policy: Policy| {
        check(
            200,
            |rng| rng.bounded(41) as u8,
            move |&len| ignores_stale_bytes(policy, len),
        )
    };
    assert_eq!(p9(Policy::SOUND), Verdict::Pass);
    // Mutant: the generation is left out of the checksum.
    let no_generation = Policy {
        generation_in_crc: false,
        ..Policy::SOUND
    };
    assert_ne!(p9(no_generation), Verdict::Pass);
}
