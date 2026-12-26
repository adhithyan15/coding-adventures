//! A token is good for the run that gave it out, and no other (DQ05, "Run
//! numbers"): also when a salvage has cut away the records that run was built
//! on, twice over.

mod support;

use effect_ledger::*;
use record_log::{Log, MemoryMedium};
use support::*;

/// Flips a bit at `at`, salvages if the log no longer opens by itself, and
/// opens the ledger. `None` if the damage left nothing to open.
fn damaged<'a>(
    medium: &'a mut MemoryMedium,
    at: usize,
    clocks: &Clocks,
) -> Option<Ledger<Log<&'a mut MemoryMedium>>> {
    medium.flip_bit(0, at as u32, 0);
    let needs_salvage = {
        let mut copy = medium.clone();
        Log::open(&mut copy, LIMITS, &mut |_, _| {}).is_err()
    };
    if needs_salvage {
        Log::open_salvage(&mut *medium, LIMITS, &mut |_, _| {}).ok()?;
    }
    let time = Box::new(clocks.clone());
    Ledger::open(medium, LIMITS, config(), time)
        .ok()
        .map(|(ledger, _)| ledger)
}

fn written(medium: &MemoryMedium) -> usize {
    medium
        .segment(0)
        .iter()
        .rposition(|&b| b != GEOMETRY.erased)
        .map_or(0, |at| at + 1)
}

/// A person clears every hold and the message is begun if it can be.
fn begin_again<S: record_log::RecordStore>(ledger: &mut Ledger<S>) -> Option<Token>
where
    S::Error: std::fmt::Debug,
{
    ledger.clear_torn_hold().unwrap();
    ledger.clear_salvage_hold().unwrap();
    match ledger.begin(request(0)).unwrap() {
        Begun::Token(token) => Some(token),
        _ => None,
    }
}

#[test]
fn no_token_of_an_earlier_run_is_ever_accepted() {
    let clocks = Clocks::default();
    let mut start = medium();
    let first = token(open(&mut start, &clocks).begin(request(0)).unwrap());
    let (mut second_runs, mut third_runs) = (0, 0);
    for one in 0..written(&start) {
        let mut medium = start.clone();
        let Some(mut ledger) = damaged(&mut medium, one, &clocks) else {
            continue;
        };
        let Some(second) = begin_again(&mut ledger) else {
            continue;
        };
        second_runs += 1;
        assert_eq!(ledger.ended(&first, confirmed()), Err(LedgerError::Stale));
        drop(ledger);
        for two in 0..written(&medium) {
            let mut medium = medium.clone();
            let Some(mut ledger) = damaged(&mut medium, two, &clocks) else {
                continue;
            };
            let Some(third) = begin_again(&mut ledger) else {
                continue;
            };
            third_runs += 1;
            assert_eq!((first.attempt, second.attempt, third.attempt), (1, 1, 1));
            for old in [&first, &second] {
                assert_eq!(
                    ledger.ended(old, confirmed()),
                    Err(LedgerError::Stale),
                    "{one} {two}: {old:?} {third:?}"
                );
            }
            ledger.ended(&third, confirmed()).unwrap();
        }
    }
    assert!(
        second_runs > 20 && third_runs > 1_000,
        "{second_runs} {third_runs}"
    );
}
