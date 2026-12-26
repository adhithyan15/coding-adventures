//! After a torn or salvaged open an absent record proves nothing: every
//! unsettled effect is held, visibly, until a person clears the hold (DQ05).

mod support;

use effect_ledger::*;
use fault_plan::FaultPlan;
use record_log::{FaultyMedium, Log, MediumEffect, MediumOp, MemoryMedium};
use support::*;

/// Message 0 failed and is re-armed, message 1 is awaiting confirmation; then
/// the process dies half way through a write (a torn append).
fn torn_medium() -> MemoryMedium {
    let clocks = Clocks::default();
    let mut faults = FaultPlan::new();
    faults.queue_after(MediumOp::Append, 8, MediumEffect::TornAppend { keep: 9 });
    let mut medium = FaultyMedium::new(medium(), faults);
    let mut ledger = open(&mut medium, &clocks);
    let t = token(ledger.begin(request(0)).unwrap());
    ledger.ended(&t, not_started()).unwrap();
    let t = token(ledger.begin(request(1)).unwrap());
    ledger.ended(&t, Ended::Sent(Outcome::empty())).unwrap();
    assert!(ledger.begin(request(2)).is_err());
    drop(ledger);
    assert_eq!(medium.faults().pending(), 0);
    medium.reboot()
}

fn not_started() -> Ended {
    Ended::NotStarted(Outcome::empty())
}

/// The log damaged in the middle and salvaged by the operator.
fn salvaged_medium() -> MemoryMedium {
    let clocks = Clocks::default();
    let mut medium = medium();
    let mut ledger = open(&mut medium, &clocks);
    let t = token(ledger.begin(request(0)).unwrap());
    ledger.ended(&t, not_started()).unwrap();
    token(ledger.begin(request(1)).unwrap());
    let t = token(ledger.begin(request(2)).unwrap());
    ledger.ended(&t, confirmed()).unwrap();
    drop(ledger);
    // Rot well before the end: everything after it is lost.
    let used = medium
        .segment(0)
        .iter()
        .rposition(|&b| b != GEOMETRY.erased)
        .unwrap();
    medium.flip_bit(0, (used / 2) as u32, 0);
    assert!(Ledger::open(
        &mut medium,
        LIMITS,
        config(),
        Box::new(clocks.clone()),
        &mut Nonces
    )
    .is_err());
    Log::open_salvage(&mut medium, LIMITS, &mut |_, _| {}).unwrap();
    medium
}

fn assert_nothing_begins<M: record_log::LogMedium>(ledger: &mut Ledger<Log<M>>)
where
    M::Error: std::fmt::Debug,
{
    for n in 0..4 {
        assert!(
            !matches!(ledger.begin(request(n)), Ok(Begun::Token(_))),
            "{n}"
        );
    }
}

#[test]
fn nothing_begins_after_a_torn_open() {
    let mut medium = torn_medium();
    let mut ledger = open(&mut medium, &Clocks::default());
    assert_nothing_begins(&mut ledger);
}

#[test]
fn nothing_begins_after_a_salvaged_open() {
    let mut medium = salvaged_medium();
    let mut ledger = open(&mut medium, &Clocks::default());
    assert_nothing_begins(&mut ledger);
}

#[test]
fn a_hold_is_visible_and_every_unsettled_effect_is_listed() {
    let mut medium = torn_medium();
    let clocks = Clocks::default();
    let (ledger, found) =
        Ledger::open(&mut medium, LIMITS, config(), Box::new(clocks), &mut Nonces).unwrap();
    assert_eq!(ledger.held(), Some(HoldReason::Torn));
    // The re-armed message is now in doubt; the awaiting one still awaits.
    assert_eq!(found.in_doubt, vec![key(0)]);
    assert_eq!(ledger.get(&key(0)).unwrap().state, EntryState::InDoubt);
    assert_eq!(ledger.get(&key(1)).unwrap().state, EntryState::Awaiting);
}

#[test]
fn a_hold_survives_reopen_and_compaction_and_only_its_own_clear_releases_it() {
    let clocks = Clocks::default();
    let mut medium = salvaged_medium();
    let mut ledger = open(&mut medium, &clocks);
    assert_eq!(ledger.held(), Some(HoldReason::Salvaged));
    assert_eq!(ledger.delivered(&key(3)), Ok(Delivered::Held));
    assert_eq!(ledger.begin(request(3)), Ok(Begun::Held));
    ledger.compact().unwrap();
    drop(ledger);
    let mut ledger = open(&mut medium, &clocks);
    assert_eq!(ledger.clear_torn_hold(), Ok(()));
    assert_eq!(ledger.held(), Some(HoldReason::Salvaged));
    // A person may retry while held; nothing begins until the hold is cleared,
    // and compaction does not undo the decision.
    let doubted: Vec<Key> = ledger
        .entries()
        .filter(|v| v.state == EntryState::InDoubt)
        .map(|v| v.message)
        .collect();
    assert!(!doubted.is_empty());
    for message in &doubted {
        let retry = Resolve::Retry(Source::Person);
        ledger.resolve(message, retry, None).unwrap();
        assert_eq!(ledger.delivered(message), Ok(Delivered::Held));
    }
    ledger.compact().unwrap();
    drop(ledger);
    let mut ledger = open(&mut medium, &clocks);
    assert_eq!(ledger.get(&doubted[0]).unwrap().state, EntryState::Rearmed);
    ledger.clear_salvage_hold().unwrap();
    assert_eq!(ledger.held(), None);
    drop(ledger);
    // Recovery: after the person's decision, work goes on.
    let mut ledger = open(&mut medium, &clocks);
    assert_eq!(ledger.held(), None);
    token(ledger.begin(request(3)).unwrap());
}

/// The open that takes the hold dies at every medium call. What it leaves is
/// seen by a process restart (the cache survives) and after a power cut. No
/// later open is ever unheld, and a salvage never reads as a torn tail.
#[test]
fn a_crash_while_taking_a_hold_never_loses_it() {
    let effects = [
        MediumEffect::CrashBefore,
        MediumEffect::CrashAfter,
        MediumEffect::LoseUnsynced,
        MediumEffect::TornAppend { keep: 9 },
        MediumEffect::TornAppend { keep: 1_000 },
    ];
    let ops = [
        MediumOp::Read,
        MediumOp::Append,
        MediumOp::Sync,
        MediumOp::Erase,
    ];
    let mut cases = 0;
    for (start, cause) in [
        (torn_medium(), HoldReason::Torn),
        (salvaged_medium(), HoldReason::Salvaged),
    ] {
        for effect in effects {
            for op in ops {
                if matches!(effect, MediumEffect::TornAppend { .. }) && op != MediumOp::Append {
                    continue;
                }
                for skip in 0.. {
                    let interrupted = || {
                        let mut faults = FaultPlan::new();
                        faults.queue_after(op, skip, effect);
                        let mut first = FaultyMedium::new(start.clone(), faults);
                        let clocks = Box::new(Clocks::default());
                        let _ = Ledger::open(&mut first, LIMITS, config(), clocks, &mut Nonces);
                        first
                    };
                    if interrupted().faults().pending() > 0 {
                        break;
                    }
                    cases += 1;
                    for power_cut in [false, true] {
                        let first = interrupted();
                        let mut left = match power_cut {
                            true => first.reboot_keeping(&mut |_| false),
                            false => first.reboot(),
                        };
                        let mut ledger = open(&mut left, &Clocks::default());
                        let held = ledger.held();
                        assert_eq!(held, Some(cause), "{op:?} {skip} {effect:?} {power_cut}");
                        assert_nothing_begins(&mut ledger);
                    }
                }
            }
        }
    }
    assert!(cases > 40, "{cases}");
}

/// The outcomes of `effect-machine` (PRN32) in ledger terms: what was never
/// performed is `NotStarted` or a final `Failed`; a torn step's effect is
/// `Unknown` so that a person, not a redelivery, decides; a late second report
/// is refused and changes nothing.
#[test]
fn effect_machine_outcomes_have_a_place() {
    let mut medium = medium();
    let clocks = Clocks::default();
    let mut ledger = open(&mut medium, &clocks);
    let cancelled = Ended::Failed {
        retry: false,
        reason: Outcome::new(b"cancelled").unwrap(),
    };
    let t = token(ledger.begin(request(0)).unwrap());
    assert_eq!(ledger.ended(&t, cancelled), Ok(EntryState::Dead));
    let abandoned = Ended::Unknown(Outcome::new(b"abandoned").unwrap());
    let t = token(ledger.begin(request(1)).unwrap());
    assert_eq!(ledger.ended(&t, abandoned.clone()), Ok(EntryState::InDoubt));
    // A torn `Done` is reported again as in doubt, after it was recorded.
    let t = token(ledger.begin(request(2)).unwrap());
    assert_eq!(ledger.ended(&t, confirmed()), Ok(EntryState::Done));
    assert_eq!(ledger.ended(&t, abandoned), Err(LedgerError::StaleToken));
    assert_eq!(ledger.get(&key(2)).unwrap().state, EntryState::Done);
}
