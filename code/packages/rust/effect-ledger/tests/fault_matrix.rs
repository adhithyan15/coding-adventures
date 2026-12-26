//! One test per fault `FaultyMedium` can inject.
//!
//! For each crash-like fault, **at every medium call index** of a script that
//! does everything the ledger can do, the test
//!
//! 1. injects the fault,
//! 2. asserts the typed error the ledger answers with, and that it is then
//!    poisoned, and
//! 3. reboots, reopens and asserts that the state is exactly the reference
//!    model's state before or after the interrupted call (between, for the
//!    calls that write several records), keys and event keys included, and
//!    that acknowledged work is all there.

#[path = "../src/harness.rs"]
mod common;

use common::*;
use fault_plan::FaultPlan;
use record_log::{
    FaultyMedium, LogError, LogMedium, MediumEffect, MediumError, MediumOp, MemoryMedium,
};

use effect_ledger::{EntryView, HoldReason, LedgerError, Token};

/// Runs the whole script fault-free and says how often each call is made.
fn calls() -> [u32; 4] {
    let mut medium = FaultyMedium::new(MemoryMedium::new(GEOMETRY), FaultPlan::new());
    let end = run(
        &Public,
        &mut medium,
        Model::default(),
        &scenario(),
        &mut Invariants::default(),
    );
    assert!(matches!(end, End::Finished(_)));
    OPS.map(|op| {
        medium
            .faults()
            .trace()
            .iter()
            .filter(|e| e.op == op)
            .count() as u32
    })
}

#[test]
fn the_scenario_reaches_every_operation_and_compacts() {
    let [reads, appends, syncs, erases] = calls();
    assert!(reads > 0 && appends > 40 && syncs > 40, "{reads} {appends}");
    assert!(erases > 0, "a compaction erases");
}

fn check(effects: &[MediumEffect], at_least: u32) {
    let (tried, failure) = every_crash_point(&Public, &scenario(), effects, &PATTERNS);
    assert!(failure.is_none(), "{failure:?}");
    assert!(tried >= at_least, "only {tried} crash points");
}

#[test]
fn crash_before_every_call() {
    check(&[MediumEffect::CrashBefore], 500);
}

#[test]
fn crash_after_every_call() {
    check(&[MediumEffect::CrashAfter], 500);
}

#[test]
fn lost_unsynced_tail_at_every_call() {
    check(&[MediumEffect::LoseUnsynced], 500);
}

#[test]
fn torn_append_of_every_length_at_every_append() {
    let torn = [0, 1, 8, 20, 22, 45, 100_000].map(|keep| MediumEffect::TornAppend { keep });
    check(&torn, 1_500);
}

#[test]
fn sync_error_at_every_sync() {
    check(&[MediumEffect::SyncError], 200);
}

#[test]
fn medium_full_at_every_append() {
    check(&[MediumEffect::Full], 200);
}

/// A failed read poisons only when it happens inside `open` or a compaction;
/// while reading a payload the ledger stays usable.
#[test]
fn read_error_at_every_read() {
    check(&[MediumEffect::ReadError], 20);
}

/// One attempt checkpointed until the log runs out of space and must be
/// compacted: by the append that finds no room, or (with `tidy`) by
/// `maintain` shortly before.
fn churn(tidy: bool) -> Vec<Act> {
    let mut script = scenario()[..2].to_vec();
    for n in 0..600u32 {
        script.push(Act::Checkpoint {
            t: 0,
            c: (n % 7) as u8,
        });
        if tidy && n % 8 == 7 {
            script.push(Act::Maintain);
        }
    }
    script
}

fn calls_of(script: &[Act]) -> [u32; 4] {
    let mut medium = FaultyMedium::new(MemoryMedium::new(GEOMETRY), FaultPlan::new());
    let end = run(
        &Public,
        &mut medium,
        Model::default(),
        script,
        &mut Invariants::default(),
    );
    assert!(matches!(end, End::Finished(_)));
    OPS.map(|op| {
        medium
            .faults()
            .trace()
            .iter()
            .filter(|e| e.op == op)
            .count() as u32
    })
}

/// Every effect at every call of the step that compacts.
#[test]
fn crash_at_every_call_of_an_automatic_compaction() {
    for tidy in [false, true] {
        let script = churn(tidy);
        // The first step that erases.
        let at = (1..=script.len())
            .find(|&n| calls_of(&script[..n])[3] > 0)
            .expect("the log fills and is compacted");
        let before = calls_of(&script[..at - 1]);
        let after = calls_of(&script[..at]);
        let script = &script[..at + 2];
        let mut tried = 0;
        for (i, op) in OPS.into_iter().enumerate() {
            for effect in EFFECTS.into_iter().filter(|&e| applies(e, op)) {
                for skip in before[i]..after[i] {
                    let patterns = match op {
                        MediumOp::Read => &PATTERNS[..1],
                        _ => &PATTERNS[..],
                    };
                    for &pattern in patterns {
                        let fault = Fault {
                            op,
                            skip,
                            effect,
                            pattern,
                        };
                        let outcome = crash(&Public, script, fault, true);
                        let crashed = outcome.unwrap_or_else(|why| panic!("{fault:?}: {why}"));
                        assert!(crashed.fired);
                        // A read error while looking at a payload is retried
                        // and never surfaces.
                        if effect != MediumEffect::ReadError || crashed.error.is_some() {
                            assert_eq!(
                                crashed.error.as_deref(),
                                Some(expected_error(effect)),
                                "{fault:?}"
                            );
                        }
                        tried += 1;
                    }
                }
            }
        }
        assert!(tried > 100, "{tried}");
    }
}

/// Power fails again while the ledger is recovering from a torn write.
#[test]
fn second_crash_during_recovery() {
    let script = scenario();
    let mut tried = 0;
    for skip in (0..calls()[1]).step_by(3) {
        let mut faults = FaultPlan::new();
        faults.queue_after(MediumOp::Append, skip, MediumEffect::TornAppend { keep: 9 });
        let mut medium = FaultyMedium::new(MemoryMedium::new(GEOMETRY), faults);
        let mut invariants = Invariants::default();
        let End::Interrupted(candidates) = run(
            &Public,
            &mut medium,
            Model::default(),
            &script,
            &mut invariants,
        ) else {
            panic!("the append happens");
        };
        let torn = medium.reboot();
        for op in OPS {
            for effect in [MediumEffect::CrashBefore, MediumEffect::CrashAfter] {
                for at in 0.. {
                    let mut faults = FaultPlan::new();
                    faults.queue_after(op, at, effect);
                    let mut medium = FaultyMedium::new(torn.clone(), faults);
                    let clocks = Clocks::default();
                    clocks.wall.set(Some(candidates[0].wall));
                    let opened = Public.open(&mut medium, LIMITS, config(), clocks);
                    let failed = opened.is_err();
                    drop(opened);
                    if medium.faults().pending() > 0 {
                        break;
                    }
                    assert!(failed);
                    tried += 1;
                    // Reopened once by the failed attempt or not at all.
                    let mut reopened: Vec<Model> = candidates.clone();
                    reopened.extend(candidates.iter().map(Model::reopened));
                    // Or the failed attempt got as far as taking the hold.
                    reopened.extend(
                        candidates
                            .iter()
                            .map(|c| c.reopened().lost(HoldReason::Torn)),
                    );
                    recover(&Public, &medium.reboot(), &reopened).expect("recovers");
                }
            }
        }
    }
    assert!(tried > 100, "{tried}");
}

fn is_damage(e: &LedgerError<MediumError>) -> bool {
    matches!(
        e,
        LedgerError::BadRecord
            | LedgerError::UnknownRecord
            // A bit flipped in erased space: the next append there is refused.
            | LedgerError::Log(LogError::Medium(MediumError::NotErased))
            | LedgerError::Log(
                LogError::Corrupt { .. }
                    | LogError::Unformatted
                    | LogError::VersionUnsupported(_)
                    | LogError::Poisoned
            )
    )
}

/// What one bit flip under a running ledger led to.
#[derive(Default)]
struct Flips {
    fired: u32,
    detected: u32,
}

type Durable = (Vec<EntryView>, Vec<u8>, Vec<u8>);

/// What of a model is on the medium, for telling records apart.
fn durable(m: &Model) -> Durable {
    (
        m.views(),
        m.keys.keys().copied().collect(),
        m.events.keys().copied().collect(),
    )
}

/// Runs the script; a bit flips at the given call. Every answer before an
/// error must still be the model's, an error must name the damage, and the
/// reopened ledger must refuse or show a state it really had.
fn flip(op: MediumOp, skip: u32, offset: u32, tally: &mut Flips) -> bool {
    let mut faults = FaultPlan::new();
    let effect = MediumEffect::FlipBit {
        offset,
        bit: (offset % 8) as u8,
    };
    faults.queue_after(op, skip, effect);
    let mut medium = FaultyMedium::new(MemoryMedium::new(GEOMETRY), faults);
    let clocks = Clocks::default();
    let mut history = vec![Model::default()];
    let mut model = Model::default();
    let mut tokens: Vec<Token> = Vec::new();
    let script = scenario();
    let mut next = 0;
    let mut detected = false;
    'lives: loop {
        clocks.mono.set(model.mono);
        clocks.wall.set(model.clock.then_some(model.wall));
        let (mut q, found) = match Public.open(&mut medium, LIMITS, config(), clocks.clone()) {
            Ok(opened) => opened,
            Err(e) => {
                assert!(is_damage(&e), "{e:?}");
                detected = true;
                break;
            }
        };
        // A flip in the last record reads as a torn tail, and is held.
        model = model.recovered(&found);
        if q.held() != model.held || shows(&mut q, &model) != Ok(true) {
            // The one thing a flip can cost without a word: the very last
            // record, which cannot be told from a torn write (DQ00).
            let dropped = history
                .iter()
                .rev()
                .take(3)
                .any(|m| shows(&mut q, &m.recovered(&found)) == Ok(true));
            assert!(dropped, "{op:?} {skip} {offset}: a state that never was");
            break;
        }
        history.push(model.clone());
        loop {
            let Some(&act) = script.get(next) else {
                break 'lives;
            };
            next += 1;
            if matches!(act, Act::Restart) {
                break;
            }
            let before = model.clone();
            let (expected, states) = model.step(act);
            for state in states {
                // One entry per distinct durable state.
                if history
                    .last()
                    .is_none_or(|last| durable(last) != durable(&state))
                {
                    history.push(state);
                }
            }
            clocks.mono.set(model.mono);
            clocks.wall.set(model.clock.then_some(model.wall));
            match perform(&mut q, &before, &mut tokens, act) {
                None => {}
                Some(Ok(answer)) => assert_eq!(Some(answer), expected),
                Some(Err(e)) => {
                    assert!(is_damage(&e), "{e:?}");
                    detected = true;
                    break 'lives;
                }
            }
        }
    }
    if medium.faults().pending() > 0 {
        return false;
    }
    let mut rebooted = medium.reboot();
    let clocks = Clocks::default();
    clocks.wall.set(Some(model.wall));
    match Public.open(&mut rebooted, LIMITS, config(), clocks) {
        Err(e) => {
            assert!(is_damage(&e), "{e:?}");
            detected = true;
        }
        Ok((mut q, found)) => {
            let real = history
                .iter()
                .rev()
                .any(|m| shows(&mut q, &m.recovered(&found)) == Ok(true));
            assert!(real, "{op:?} {skip} {offset}: a state that never was");
        }
    }
    tally.fired += 1;
    tally.detected += u32::from(detected);
    true
}

/// `FlipBit` at every call of every kind, at several places in the segment
/// being touched.
#[test]
fn bit_flip_at_every_call() {
    let mut tally = Flips::default();
    for op in OPS {
        for offset in [5, 33, 60, 95, 140, 301, 640] {
            for skip in 0.. {
                if !flip(op, skip, offset, &mut tally) {
                    break;
                }
            }
        }
    }
    assert!(tally.fired > 500, "{}", tally.fired);
    assert!(tally.detected > 100, "{}", tally.detected);
}

/// Every byte of a finished log, one bit each.
#[test]
fn bit_flip_at_rest_in_every_byte() {
    let mut medium = MemoryMedium::new(GEOMETRY);
    let script = scenario();
    let finished = |medium: &mut MemoryMedium, script: &[Act]| {
        let End::Finished(model) = run(
            &Public,
            medium,
            Model::default(),
            script,
            &mut Invariants::default(),
        ) else {
            panic!("fault-free");
        };
        *model
    };
    let last = finished(&mut medium, &script);
    // The script ends with a submit. Only its last record, the commit, may be
    // dropped, or the whole submit if that was damaged with it.
    let without_last = finished(
        &mut MemoryMedium::new(GEOMETRY),
        &script[..script.len() - 1],
    );
    let states = [last, without_last];
    let geometry = medium.geometry();
    let (mut refused, mut tried) = (0, 0);
    for segment in 0..geometry.segments {
        let used = medium
            .segment(segment)
            .iter()
            .rposition(|&b| b != 0xFF)
            .map_or(0, |p| p as u32 + 1);
        for offset in 0..used {
            let mut damaged = medium.clone();
            damaged.flip_bit(segment, offset, (offset % 8) as u8);
            let clocks = Clocks::default();
            clocks.wall.set(Some(states[0].wall));
            tried += 1;
            match Public.open(&mut damaged, LIMITS, config(), clocks) {
                Err(e) => {
                    assert!(is_damage(&e), "{e:?}");
                    refused += 1;
                }
                Ok((mut q, found)) => assert!(
                    states
                        .iter()
                        .any(|m| shows(&mut q, &m.recovered(&found)) == Ok(true)),
                    "{segment}:{offset}"
                ),
            }
        }
    }
    assert!(tried > 500 && refused > tried / 2, "{refused}/{tried}");
}
