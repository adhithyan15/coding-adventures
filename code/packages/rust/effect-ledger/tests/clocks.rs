//! What a wrong wall clock may and may not do (DQ05, "Retention and
//! redelivery").

mod support;

use effect_ledger::*;
use fault_plan::FaultPlan;
use record_log::{FaultyMedium, MediumEffect, MediumOp};
use support::*;

/// No fault at all: a clock that is absent, then behind, then right.
#[test]
fn a_clock_that_was_behind_and_is_corrected_never_revives_a_message() {
    let mut medium = medium();
    let clocks = Clocks::default();
    let mut ledger = open(&mut medium, &clocks);
    let t = token(ledger.begin(request(0)).unwrap()); // published 1000
    clocks.wall.set(Some(600)); // the clock comes up behind
    ledger.ended(&t, confirmed()).unwrap();
    clocks.wall.set(Some(1_030)); // time sync
    ledger.maintain().unwrap();
    assert!(!matches!(ledger.begin(request(0)), Ok(Begun::Token(_))));
    assert_eq!(
        ledger.delivered(&key(0)),
        Ok(Delivered::Ended(EntryState::Done))
    );
}

/// One reading far ahead must not make every later message too old for ever.
#[test]
fn a_single_reading_far_ahead_does_not_wedge_the_ledger() {
    let mut medium = medium();
    let clocks = Clocks::default();
    clocks.wall.set(Some(4_000_000_000));
    drop(open(&mut medium, &clocks));
    clocks.wall.set(Some(1_000));
    let mut ledger = open(&mut medium, &clocks);
    let begin = Begin {
        published: Some(WallSecs(1_000)),
        ..request(0)
    };
    token(ledger.begin(begin).unwrap());
}

/// A clock that stayed far ahead long enough to forget what it had stamped
/// leaves the mark above every real publication. Only a person lowers it, and
/// doing so holds everything until that person is satisfied.
#[test]
fn only_a_person_resets_a_mark_left_far_ahead_and_it_takes_a_hold() {
    const FAR: u64 = 4_000_000_000;
    let at = |n, published| Begin {
        published: Some(WallSecs(published)),
        ..request(n)
    };
    let mut medium = medium();
    let clocks = Clocks::default();
    let mut ledger = open(&mut medium, &clocks);
    // Without a mark there is nothing to reset and nothing is held.
    ledger.reset_forgotten_mark().unwrap();
    assert_eq!(ledger.held(), None);
    clocks.wall.set(Some(FAR));
    let t = token(ledger.begin(at(0, FAR)).unwrap());
    ledger.ended(&t, confirmed()).unwrap();
    clocks.wall.set(Some(FAR + 200));
    ledger.maintain().unwrap();
    clocks.wall.set(Some(1_000));
    assert_eq!(ledger.begin(at(1, 1_000)), Ok(Begun::TooOld));
    // Nothing the ledger does by itself lowers the mark.
    ledger.maintain().unwrap();
    ledger.compact().unwrap();
    drop(ledger);
    let mut ledger = open(&mut medium, &clocks);
    assert_eq!(ledger.begin(at(1, 1_000)), Ok(Begun::TooOld));

    ledger.reset_forgotten_mark().unwrap();
    assert_eq!(ledger.held(), Some(HoldReason::MarkReset));
    assert_eq!(ledger.begin(at(1, 1_000)), Ok(Begun::Held));
    ledger.compact().unwrap();
    drop(ledger);
    let mut ledger = open(&mut medium, &clocks);
    ledger.clear_torn_hold().unwrap();
    ledger.clear_salvage_hold().unwrap();
    assert_eq!(ledger.held(), Some(HoldReason::MarkReset));
    ledger.clear_mark_reset_hold().unwrap();
    assert_eq!(ledger.held(), None);
    token(ledger.begin(at(1, 1_000)).unwrap());
}

/// The reset is two appends, the hold first. Whatever medium call dies, after
/// a process restart or a power cut, the mark is never lowered without the
/// hold; and a person who repeats the reset gets there.
#[test]
fn a_crash_during_a_reset_never_lowers_the_mark_unheld() {
    let fresh = Begin {
        published: Some(WallSecs(1_000)),
        ..request(1)
    };
    let mut start = medium();
    let clocks = Clocks::default();
    clocks.wall.set(Some(4_000_000_000));
    let mut ledger = open(&mut start, &clocks);
    let t = token(
        ledger
            .begin(Begin {
                published: Some(WallSecs(4_000_000_000)),
                ..request(0)
            })
            .unwrap(),
    );
    ledger.ended(&t, confirmed()).unwrap();
    clocks.wall.set(Some(4_000_000_200));
    ledger.maintain().unwrap();
    drop(ledger);
    clocks.wall.set(Some(1_000));
    let mut cases = 0;
    for effect in [
        MediumEffect::CrashBefore,
        MediumEffect::CrashAfter,
        MediumEffect::LoseUnsynced,
        MediumEffect::TornAppend { keep: 3 },
    ] {
        for op in [MediumOp::Append, MediumOp::Sync] {
            for skip in 0..4 {
                if matches!(effect, MediumEffect::TornAppend { .. }) && op != MediumOp::Append {
                    continue;
                }
                for power_cut in [false, true] {
                    let mut faults = FaultPlan::new();
                    faults.queue_after(op, skip, effect);
                    let mut first = FaultyMedium::new(start.clone(), faults);
                    let failed = match Ledger::open(
                        &mut first,
                        LIMITS,
                        config(),
                        Box::new(clocks.clone()),
                        &mut Nonces,
                    ) {
                        Ok((mut ledger, _)) => ledger.reset_forgotten_mark().is_err(),
                        Err(_) => true,
                    };
                    cases += u32::from(failed);
                    let mut left = match power_cut {
                        true => first.reboot_keeping(&mut |_| false),
                        false => first.reboot(),
                    };
                    let mut ledger = open(&mut left, &clocks);
                    let answer = ledger.begin(fresh.clone()).unwrap();
                    assert!(
                        matches!(answer, Begun::TooOld | Begun::Held),
                        "{effect:?} {op:?} {skip} {power_cut}: {answer:?}"
                    );
                    // Recovery: the person resets again and clears.
                    ledger.reset_forgotten_mark().unwrap();
                    ledger.clear_torn_hold().unwrap();
                    ledger.clear_mark_reset_hold().unwrap();
                    token(ledger.begin(fresh.clone()).unwrap());
                }
            }
        }
    }
    assert!(cases > 10, "{cases}");
}
