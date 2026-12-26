//! ID-P1 to ID-P9 of IDM00.
//!
//! Each property is a function of [`Switches`] (or of the medium). It must
//! pass with [`Switches::SOUND`] and fail with the one switch that
//! reintroduces the bug it is there to catch.

extern crate std;

use std::collections::btree_map::{BTreeMap, Entry};
use std::format;
use std::string::String;
use std::vec;
use std::vec::Vec;

use coding_adventures_test_bootstrap::pbt::{check_property, PbtOptions};
use coding_adventures_test_bootstrap::prng::SplitMix64;
use coding_adventures_test_bootstrap::verdict::Verdict;
use fault_plan::FaultPlan;
use record_log::{
    FaultyMedium, Geometry, Log, LogLimits, LogMedium, MediumEffect, MediumOp, MemoryMedium,
};

use crate::codec::{decode_op, decode_op_lenient, encode_op, OpError, MAX_OP_LEN};
use crate::store::{Store, StoreError};
use crate::table::{IdemError, Op, Retention, Switches, Table};
use crate::types::{Begin, Fingerprint, HoldCause, Key, Note, Outcome};

const SEED: u64 = 0x1D00_0001;

const GEOMETRY: Geometry = Geometry {
    segments: 5,
    segment_bytes: 1024,
    erased: 0xFF,
    write_unit: 1,
};

const LIMITS: LogLimits = LogLimits {
    max_record: 400,
    reserve_segments: 2,
};

const RETENTION: Retention = Retention {
    max_entries: 4,
    max_completed: 2,
    max_age: Some(10),
    min_age: None,
};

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

fn key(k: u8) -> Key {
    Key::new(&[b'k', k]).unwrap()
}

fn fp(f: u8) -> Fingerprint {
    Fingerprint([f; 32])
}

fn outcome(o: u8) -> Outcome {
    Outcome::new(&vec![o; usize::from(o) * 3]).unwrap()
}

/// One call on a store.
#[derive(Clone, Copy, Debug)]
enum Call {
    Begin(u8, u8),
    Complete(u8, u8, u8),
    Abandon(u8),
    /// Advance the wall clock, then expire.
    Expire(u8),
    Compact,
}

fn call(rng: &mut SplitMix64) -> Call {
    let k = rng.bounded(6) as u8;
    let f = rng.bounded(2) as u8;
    match rng.bounded(12) {
        0..=4 => Call::Begin(k, f),
        5..=7 => Call::Complete(k, f, rng.bounded(3) as u8),
        8 => Call::Abandon(k),
        9 | 10 => Call::Expire(rng.bounded(8) as u8),
        _ => Call::Compact,
    }
}

fn calls(rng: &mut SplitMix64) -> Vec<Call> {
    let n = 1 + rng.bounded(30);
    (0..n).map(|_| call(rng)).collect()
}

// ── The reference model ─────────────────────────────────────────────────────

#[derive(Clone, PartialEq, Eq, Debug)]
struct ModelEntry {
    fp: u8,
    /// `(outcome, time)` once completed.
    done: Option<(u8, u64)>,
}

/// A table written the obvious way: a map and a list of completions.
#[derive(Clone, PartialEq, Eq, Debug, Default)]
struct Model {
    entries: BTreeMap<u8, ModelEntry>,
    order: Vec<u8>,
    now: u64,
}

impl Model {
    fn decide(&self, k: u8, f: u8) -> Begin {
        match self.entries.get(&k) {
            None => Begin::Fresh,
            Some(e) if e.fp != f => Begin::Conflict,
            Some(ModelEntry { done: None, .. }) => Begin::InProgress(note(k)),
            Some(ModelEntry {
                done: Some((o, _)), ..
            }) => Begin::Replay(outcome(*o)),
        }
    }

    /// Returns whether the call is accepted.
    fn run(&mut self, c: Call) -> bool {
        let full = self.entries.len() >= RETENTION.max_entries as usize;
        match c {
            Call::Begin(k, f) => {
                if let Entry::Vacant(slot) = self.entries.entry(k) {
                    if full {
                        return false;
                    }
                    slot.insert(ModelEntry { fp: f, done: None });
                }
                true
            }
            Call::Complete(k, f, o) => {
                match self.entries.get(&k) {
                    None if full => return false,
                    Some(e) if e.fp != f => return false,
                    Some(ModelEntry {
                        done: Some((old, _)),
                        ..
                    }) => return *old == o,
                    _ => {}
                }
                let done = Some((o, self.now));
                self.entries.insert(k, ModelEntry { fp: f, done });
                self.order.push(k);
                true
            }
            Call::Abandon(k) => match self.entries.get(&k) {
                Some(ModelEntry { done: None, .. }) => {
                    self.entries.remove(&k);
                    true
                }
                _ => false,
            },
            Call::Expire(by) => {
                self.now += u64::from(by);
                let excess = self
                    .order
                    .len()
                    .saturating_sub(RETENTION.max_completed as usize);
                let gone: Vec<u8> = self
                    .order
                    .iter()
                    .enumerate()
                    .filter(|&(i, k)| {
                        let at = self.entries[k].done.map_or(0, |d| d.1);
                        i < excess || self.now.saturating_sub(at) > 10
                    })
                    .map(|(_, &k)| k)
                    .collect();
                for k in gone {
                    self.entries.remove(&k);
                    self.order.retain(|&x| x != k);
                }
                true
            }
            Call::Compact => true,
        }
    }

    /// The table this model describes.
    fn table(&self) -> Vec<(u8, u8, Begin)> {
        self.entries
            .iter()
            .map(|(&k, e)| (k, e.fp, self.decide(k, e.fp)))
            .collect()
    }
}

fn note(k: u8) -> Note {
    Note::new(&[k]).unwrap()
}

/// The same view of a real table.
fn view(table: &Table) -> Vec<(u8, u8, Begin)> {
    let mut out = Vec::new();
    for k in 0..6 {
        for f in 0..2 {
            match table.decide(&key(k), &fp(f)) {
                // Both mean "no entry".
                Begin::Fresh | Begin::Held | Begin::Conflict => {}
                other => out.push((k, f, other)),
            }
        }
    }
    out
}

type TestStore<'a, M> = Store<Log<&'a mut M>>;

/// Runs one call. `Ok(true)` accepted, `Ok(false)` refused.
fn perform<M: LogMedium>(
    store: &mut TestStore<'_, M>,
    now: &mut u64,
    c: Call,
) -> Result<bool, StoreError<M::Error>> {
    let result = match c {
        Call::Begin(k, f) => store.begin(&key(k), &fp(f), note(k)).map(|_| ()),
        Call::Complete(k, f, o) => store.complete(&key(k), &fp(f), outcome(o), Some(*now)),
        Call::Abandon(k) => store.abandon(&key(k)),
        Call::Expire(by) => {
            *now += u64::from(by);
            store.expire(Some(*now)).map(|_| ())
        }
        Call::Compact => store.compact(),
    };
    match result {
        Ok(()) => Ok(true),
        Err(StoreError::Idem(_)) => Ok(false),
        Err(e) => Err(e),
    }
}

/// Runs the calls against the model, checking every answer, then reopens.
fn agrees_with_model(switches: Switches, script: &[Call]) -> bool {
    let mut medium = MemoryMedium::new(GEOMETRY);
    let mut model = Model::default();
    let mut now = 0;
    {
        let Ok(mut store) = Store::open_with(&mut medium, LIMITS, RETENTION, switches) else {
            return false;
        };
        for &c in script {
            if let Call::Begin(k, f) = c {
                let expected = model.decide(k, f);
                match store.begin(&key(k), &fp(f), note(k)) {
                    Ok(got) if got == expected => {}
                    // Refused for lack of room.
                    Err(StoreError::Idem(IdemError::Full)) if expected == Begin::Fresh => {}
                    _ => return false,
                }
                model.run(c);
            } else {
                let accepted = model.run(c);
                match perform(&mut store, &mut now, c) {
                    Ok(got) if got == accepted => {}
                    _ => return false,
                }
            }
            if view(store.table().unwrap()) != model.table() {
                return false;
            }
        }
    }
    Store::open_with(&mut medium, LIMITS, RETENTION, switches)
        .is_ok_and(|s| view(s.table().unwrap()) == model.table())
}

/// Every answer, the table after every call, and the table after a reopen.
#[test]
fn the_store_agrees_with_the_model() {
    let p = |s| check(3_000, calls, move |c| agrees_with_model(s, c));
    assert_eq!(p(Switches::SOUND), Verdict::Pass);
}

// ── ID-P1, P2, P3, P7: the table under random calls ─────────────────────────

/// ID-P1: between a `Fresh` and the abandoning or expiry of the key, no second
/// `Fresh` for the same request.
fn one_fresh(switches: Switches, script: &[Call]) -> bool {
    let mut medium = MemoryMedium::new(GEOMETRY);
    let mut store = Store::open_with(&mut medium, LIMITS, RETENTION, switches).unwrap();
    let mut live = Vec::new();
    let mut now = 0;
    for &c in script {
        if let Call::Begin(k, f) = c {
            if store.begin(&key(k), &fp(f), note(k)) == Ok(Begin::Fresh) {
                if live.contains(&k) {
                    return false;
                }
                live.push(k);
            }
            continue;
        }
        let before = view(store.table().unwrap());
        if let (Call::Complete(k, ..), Ok(true)) = (c, perform(&mut store, &mut now, c)) {
            live.push(k);
        }
        // Keys that left the table may be fresh again.
        let after = view(store.table().unwrap());
        live.retain(|k| !before.iter().any(|e| e.0 == *k) || after.iter().any(|e| e.0 == *k));
    }
    true
}

#[test]
fn id_p1_at_most_one_fresh() {
    let p1 = |s| check(2_000, calls, move |c| one_fresh(s, c));
    assert_eq!(p1(Switches::SOUND), Verdict::Pass);
    // Mutant: the entry is not recorded before `Fresh` is returned.
    let mutant = Switches {
        record_begin: false,
        ..Switches::SOUND
    };
    assert_ne!(p1(mutant), Verdict::Pass);
}

#[test]
fn id_p2_another_fingerprint_is_a_conflict() {
    let p2 = |switches: Switches| {
        check(2_000, calls, move |script| {
            let mut table = Table::new(RETENTION);
            table.switches = switches;
            script.iter().all(|&c| {
                let (k, f) = match c {
                    Call::Begin(k, f) | Call::Complete(k, f, _) => (k, f),
                    _ => return true,
                };
                let _ = table.apply(&Op::Begin {
                    key: key(k),
                    fp: fp(f),
                    note: note(k),
                });
                !table.contains(&key(k)) || table.decide(&key(k), &fp(f ^ 7)) == Begin::Conflict
            })
        })
    };
    assert_eq!(p2(Switches::SOUND), Verdict::Pass);
    // Mutant: compares keys only.
    let mutant = Switches {
        compare_fingerprint: false,
        ..Switches::SOUND
    };
    assert_ne!(p2(mutant), Verdict::Pass);
}

#[test]
fn id_p3_entries_in_progress_never_expire() {
    let p3 = |switches: Switches| {
        check(2_000, calls, move |script| {
            let mut medium = MemoryMedium::new(GEOMETRY);
            let mut store = Store::open_with(&mut medium, LIMITS, RETENTION, switches).unwrap();
            let mut now = 0;
            let open = |t: &Table| -> Vec<u8> {
                view(t)
                    .iter()
                    .filter(|e| matches!(e.2, Begin::InProgress(_)))
                    .map(|e| e.0)
                    .collect()
            };
            script.iter().all(|&c| {
                let before = open(store.table().unwrap());
                let _ = perform(&mut store, &mut now, c);
                // A huge age, too.
                let ops = store
                    .table()
                    .unwrap()
                    .expire_ops(Some(u64::MAX), usize::MAX);
                let offered = before.iter().any(|&k| {
                    let still = open(store.table().unwrap()).contains(&k);
                    still && ops.contains(&Op::Expire { key: key(k) })
                });
                let lost = matches!(c, Call::Expire(_))
                    && before
                        .iter()
                        .any(|k| !open(store.table().unwrap()).contains(k));
                !offered && !lost
            })
        })
    };
    assert_eq!(p3(Switches::SOUND), Verdict::Pass);
    // Mutant: age applies to entries in progress.
    let mutant = Switches {
        in_progress_never_expires: false,
        ..Switches::SOUND
    };
    assert_ne!(p3(mutant), Verdict::Pass);
}

#[test]
fn id_p4_replaying_the_ops_reproduces_the_table() {
    let p4 = |switches: Switches| {
        check(2_000, calls, move |script| {
            let mut table = Table::new(RETENTION);
            table.switches = switches;
            let mut applied = Vec::new();
            let mut now = 0u64;
            for &c in script {
                let ops = match c {
                    Call::Begin(k, f) => {
                        table.decide(&key(k), &fp(f));
                        vec![Op::Begin {
                            key: key(k),
                            fp: fp(f),
                            note: note(k),
                        }]
                    }
                    Call::Complete(k, f, o) => vec![Op::Complete {
                        key: key(k),
                        fp: fp(f),
                        outcome: outcome(o),
                        at: Some(now),
                    }],
                    Call::Abandon(k) => vec![Op::Abandon { key: key(k) }],
                    Call::Expire(by) => {
                        now += u64::from(by);
                        table.expire_ops(Some(now), usize::MAX)
                    }
                    Call::Compact => Vec::new(),
                };
                for op in ops {
                    if table.apply(&op).is_ok() {
                        applied.push(op);
                    }
                }
            }
            let rebuild = |ops: Vec<Op>| {
                let mut other = Table::new(RETENTION);
                other.switches = switches;
                for op in &ops {
                    other.replay(op).unwrap();
                }
                other.snapshot_ops().collect::<Vec<_>>()
            };
            let now_is: Vec<Op> = table.snapshot_ops().collect();
            rebuild(applied) == now_is && rebuild(now_is.clone()) == now_is
        })
    };
    assert_eq!(p4(Switches::SOUND), Verdict::Pass);
    // Mutant: `apply` consults state that is not in the ops.
    let mutant = Switches {
        ops_only_state: false,
        ..Switches::SOUND
    };
    assert_ne!(p4(mutant), Verdict::Pass);
}

#[test]
fn id_p7_the_limits_are_never_exceeded() {
    let p7 = |switches: Switches| {
        check(2_000, calls, move |script| {
            let mut medium = MemoryMedium::new(GEOMETRY);
            let mut store = Store::open_with(&mut medium, LIMITS, RETENTION, switches).unwrap();
            let mut now = 0;
            let mut live: Vec<u8> = Vec::new();
            script.iter().all(|&c| {
                let _ = perform(&mut store, &mut now, c);
                let after: Vec<u8> = view(store.table().unwrap()).iter().map(|e| e.0).collect();
                // Nothing left the table that was not asked to.
                let evicted = matches!(c, Call::Begin(..) | Call::Complete(..))
                    && live.iter().any(|k| !after.contains(k));
                live = after;
                !evicted && store.table().unwrap().len() <= RETENTION.max_entries as usize
            })
        })
    };
    assert_eq!(p7(Switches::SOUND), Verdict::Pass);
    // Mutant: evicts an entry in progress to admit a new one.
    let mutant = Switches {
        refuse_when_full: false,
        ..Switches::SOUND
    };
    assert_ne!(p7(mutant), Verdict::Pass);
}

// ── ID-P5: the codec ────────────────────────────────────────────────────────

fn any_op(rng: &mut SplitMix64) -> Op {
    let bytes = |rng: &mut SplitMix64, min: u64, max: u64| -> Vec<u8> {
        let n = min + rng.bounded(max - min + 1);
        (0..n).map(|_| rng.next_u64() as u8).collect()
    };
    let key = Key::new(&bytes(rng, 1, 64)).unwrap();
    let fp = Fingerprint([rng.next_u64() as u8; 32]);
    match rng.bounded(6) {
        0 => Op::Begin {
            key,
            fp,
            note: Note::new(&bytes(rng, 0, 64)).unwrap(),
        },
        1 => Op::Complete {
            key,
            fp,
            outcome: Outcome::new(&bytes(rng, 0, 256)).unwrap(),
            at: (rng.bounded(2) == 0).then(|| rng.next_u64()),
        },
        2 => Op::Abandon { key },
        3 => Op::Expire { key },
        4 => Op::Commit { key },
        _ => Op::Hold {
            cause: match rng.bounded(2) {
                0 => HoldCause::Torn,
                _ => HoldCause::Salvaged,
            },
            set: rng.bounded(2) == 0,
        },
    }
}

fn round_trips(decode: fn(&[u8]) -> Result<Op, OpError>, op: &Op) -> bool {
    let mut bytes = Vec::new();
    encode_op(op, &mut bytes);
    let mut longer = bytes.clone();
    longer.push(0);
    bytes.len() <= MAX_OP_LEN
        && decode(&bytes).as_ref() == Ok(op)
        && (0..bytes.len()).all(|n| decode(&bytes[..n]).is_err())
        && decode(&longer).is_err()
}

#[test]
fn id_p5_the_codec_is_strict_and_round_trips() {
    let p5 = |d: fn(&[u8]) -> Result<Op, OpError>| check(1_000, any_op, move |o| round_trips(d, o));
    assert_eq!(p5(decode_op), Verdict::Pass);
    // Mutant: a missing length check reads what is not there.
    assert_ne!(p5(decode_op_lenient), Verdict::Pass);
}

// ── ID-P6: crashes ──────────────────────────────────────────────────────────

/// A medium whose `sync` does nothing: the mutant of ID-P6.
struct NoSync<M>(M);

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

/// Runs `script` until something fails. Returns the model of what was
/// acknowledged and, if a call was interrupted, of what it would have made.
fn run<M: LogMedium>(mut medium: M, script: &[Call]) -> (Model, Option<Model>) {
    let mut model = Model::default();
    let mut now = 0;
    let Ok(mut store) = Store::open(&mut medium, LIMITS, RETENTION) else {
        return (model, None);
    };
    for &c in script {
        let mut next = model.clone();
        next.run(c);
        match perform(&mut store, &mut now, c) {
            Ok(_) => model = next,
            Err(_) => return (model, Some(next)),
        }
    }
    (model, None)
}

/// The recovered table is the model before or after the interrupted call.
/// `expire` is several records, so it may also be part way.
fn recovered_is_consistent(
    medium: &mut MemoryMedium,
    before: &Model,
    after: Option<&Model>,
) -> bool {
    let Ok(store) = Store::open(medium, LIMITS, RETENTION) else {
        return false;
    };
    let got = view(store.table().unwrap());
    let between = after.is_some_and(|after| {
        after.table().iter().all(|e| got.contains(e))
            && got.iter().all(|e| before.table().contains(e))
    });
    got == before.table() || after.is_some_and(|a| got == a.table()) || between
}

/// Every kind of record, a compaction, and reuse of an expired key.
const SCENARIO: [Call; 16] = [
    Call::Begin(0, 0),
    Call::Begin(1, 1),
    Call::Complete(0, 0, 2),
    Call::Complete(2, 0, 1),
    Call::Compact,
    Call::Begin(3, 0),
    Call::Abandon(3),
    Call::Complete(1, 1, 0),
    Call::Expire(1),
    Call::Begin(0, 1),
    Call::Compact,
    Call::Complete(0, 1, 1),
    Call::Expire(20),
    Call::Begin(1, 0),
    Call::Begin(4, 0),
    Call::Complete(4, 0, 2),
];

const EFFECTS: [MediumEffect; 9] = [
    MediumEffect::CrashBefore,
    MediumEffect::CrashAfter,
    MediumEffect::LoseUnsynced,
    MediumEffect::SyncError,
    MediumEffect::Full,
    MediumEffect::TornAppend { keep: 0 },
    MediumEffect::TornAppend { keep: 1 },
    MediumEffect::TornAppend { keep: 22 },
    MediumEffect::TornAppend { keep: 1000 },
];

const PATTERNS: [u64; 4] = [u64::MAX, 0, 0x5555_5555_5555_5555, !1];

/// `(cases tried, first failure)`.
fn every_crash_point(sync: bool) -> (u32, Option<String>) {
    let ops = [
        MediumOp::Read,
        MediumOp::Append,
        MediumOp::Sync,
        MediumOp::Erase,
    ];
    let mut tried = 0;
    for op in ops {
        for effect in EFFECTS {
            let applies = match effect {
                MediumEffect::TornAppend { .. } | MediumEffect::Full => op == MediumOp::Append,
                MediumEffect::SyncError => op == MediumOp::Sync,
                _ => true,
            };
            if !applies {
                continue;
            }
            // Until the fault no longer fires: every call index of this kind.
            for skip in 0.. {
                let mut fired = true;
                for pattern in PATTERNS {
                    let mut faults = FaultPlan::new();
                    faults.queue_after(op, skip, effect);
                    let mut medium = FaultyMedium::new(MemoryMedium::new(GEOMETRY), faults);
                    let (before, after) = match sync {
                        true => run(&mut medium, &SCENARIO),
                        false => run(NoSync(&mut medium), &SCENARIO),
                    };
                    if medium.faults().pending() > 0 {
                        fired = false;
                        break;
                    }
                    tried += 1;
                    let mut rebooted = medium.reboot_keeping(&mut |u| pattern >> (u % 64) & 1 == 1);
                    if !recovered_is_consistent(&mut rebooted, &before, after.as_ref()) {
                        let what = format!("{op:?} {skip} {effect:?} {pattern:x}");
                        return (tried, Some(what));
                    }
                }
                if !fired {
                    break;
                }
            }
        }
    }
    (tried, None)
}

#[test]
fn id_p6_acknowledged_changes_survive_every_crash_point() {
    let (tried, failure) = every_crash_point(true);
    assert_eq!(failure, None);
    assert!(tried > 1_000, "{tried}");
    // Mutant: acknowledged before (that is, without) a sync.
    assert!(every_crash_point(false).1.is_some());
}

#[derive(Clone, Debug)]
struct Crash {
    script: Vec<Call>,
    op: usize,
    effect: usize,
    skip: u32,
    pattern: u64,
}

/// The same property on random scripts.
#[test]
fn id_p6_holds_on_random_scripts() {
    let gen = |rng: &mut SplitMix64| Crash {
        script: calls(rng),
        op: 1 + rng.bounded(3) as usize,
        effect: rng.bounded(EFFECTS.len() as u64) as usize,
        skip: rng.bounded(30) as u32,
        pattern: rng.next_u64(),
    };
    let property = |c: &Crash| {
        let op = [
            MediumOp::Read,
            MediumOp::Append,
            MediumOp::Sync,
            MediumOp::Erase,
        ][c.op];
        let effect = EFFECTS[c.effect];
        let mut faults = FaultPlan::new();
        faults.queue_after(op, c.skip, effect);
        let mut medium = FaultyMedium::new(MemoryMedium::new(GEOMETRY), faults);
        let (before, after) = run(&mut medium, &c.script);
        let mut rebooted = medium.reboot_keeping(&mut |u| c.pattern >> (u % 64) & 1 == 1);
        recovered_is_consistent(&mut rebooted, &before, after.as_ref())
    };
    assert_eq!(check(3_000, gen, property), Verdict::Pass);
}

// ── Exhaustive: the table on a small domain ─────────────────────────────────

/// Every sequence of up to four ops over two keys, two digests and two
/// outcomes, against the model.
#[test]
fn every_short_op_sequence_matches_the_model() {
    let mut ops = Vec::new();
    for k in 0..2 {
        for f in 0..2 {
            ops.push(Call::Begin(k, f));
            ops.push(Call::Complete(k, f, 0));
            ops.push(Call::Complete(k, f, 1));
        }
        ops.push(Call::Abandon(k));
    }
    let apply = |table: &mut Table, c: Call| match c {
        Call::Begin(k, f) => match table.decide(&key(k), &fp(f)) {
            Begin::Fresh => table
                .apply(&Op::Begin {
                    key: key(k),
                    fp: fp(f),
                    note: note(k),
                })
                .is_ok(),
            _ => true,
        },
        Call::Complete(k, f, o) => table
            .apply(&Op::Complete {
                key: key(k),
                fp: fp(f),
                outcome: outcome(o),
                at: Some(0),
            })
            .is_ok(),
        Call::Abandon(k) => table.apply(&Op::Abandon { key: key(k) }).is_ok(),
        _ => true,
    };
    let n = ops.len();
    for code in 0..n.pow(4) {
        let mut table = Table::new(RETENTION);
        let mut model = Model::default();
        let mut rest = code;
        for _ in 0..4 {
            let c = ops[rest % n];
            rest /= n;
            assert_eq!(apply(&mut table, c), model.run(c), "sequence {code}");
            assert_eq!(view(&table), model.table(), "sequence {code}");
        }
    }
}

// ── ID-P8: the last record is never the only trace of an answer ─────────────

/// Does the acknowledged key survive (or the log get refused) when any one
/// used byte rots?
fn survives_rot(switches: Switches) -> bool {
    let mut medium = MemoryMedium::new(GEOMETRY);
    let mut store = Store::open_with(&mut medium, LIMITS, RETENTION, switches).unwrap();
    assert_eq!(store.begin(&key(0), &fp(0), note(0)), Ok(Begin::Fresh));
    drop(store);
    (0..GEOMETRY.segments).all(|segment| {
        let used = medium.segment(segment).iter().rposition(|&b| b != 0xFF);
        (0..used.map_or(0, |u| u as u32 + 1)).all(|offset| {
            let mut damaged = medium.clone();
            damaged.flip_bit(segment, offset, (offset % 8) as u8);
            Store::open_with(&mut damaged, LIMITS, RETENTION, switches)
                // Still the same entry, not merely "not fresh": the hold of a
                // torn open would hide a missing commit.
                .map_or(true, |s| {
                    s.table().unwrap().decide(&key(0), &fp(0)) == Begin::InProgress(note(0))
                })
        })
    })
}

#[test]
fn id_p8_the_last_record_is_never_the_only_trace() {
    assert!(survives_rot(Switches::SOUND));
    assert!(!survives_rot(Switches {
        commit: false,
        ..Switches::SOUND
    }));
}

// ── ID-P9: after a salvage nothing absent is fresh ──────────────────────────

/// Rots the first key's entry, salvages, and asks for that key again.
fn salvage_holds(switches: Switches) -> bool {
    let mut medium = MemoryMedium::new(GEOMETRY);
    let mut store = Store::open_with(&mut medium, LIMITS, RETENTION, switches).unwrap();
    assert_eq!(store.begin(&key(0), &fp(0), note(0)), Ok(Begin::Fresh));
    drop(store);
    // The first byte after the segment header: records follow, so this is
    // damage and not a torn tail.
    medium.flip_bit(0, 40, 0);
    Log::open_salvage(&mut medium, LIMITS, &mut |_, _| {}).unwrap();
    let mut store = Store::open_with(&mut medium, LIMITS, RETENTION, switches).unwrap();
    store.begin(&key(0), &fp(0), note(0)) == Ok(Begin::Held)
}

#[test]
fn id_p9_after_a_salvage_nothing_absent_is_fresh() {
    assert!(salvage_holds(Switches::SOUND));
    assert!(!salvage_holds(Switches {
        honour_loss: false,
        ..Switches::SOUND
    }));
}
