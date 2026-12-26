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
    Ledger::open(medium, LIMITS, config(), time, &mut Nonces)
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
        assert_eq!(
            ledger.ended(&first, confirmed()),
            Err(LedgerError::StaleToken)
        );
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
                    Err(LedgerError::StaleToken),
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

/// A source that offers nothing usable starts no run; one that repeats the last
/// run's number, or a live attempt's, is passed over; and the sequence number
/// refuses an old token by itself.
#[test]
fn a_poor_nonce_source_is_refused_or_covered_by_the_sequence_number() {
    let clocks = Clocks::default();
    let mut medium = medium();
    let open_with = |medium: &mut MemoryMedium, offers: &[u64]| {
        let mut source = Offers(offers.to_vec());
        let time = Box::new(clocks.clone());
        Ledger::open(medium, LIMITS, config(), time, &mut source).map(|_| ())
    };
    // Nothing, zeros only: no run.
    for offers in [&[][..], &[0, 0, 0, 0]] {
        assert_eq!(open_with(&mut medium, offers), Err(LedgerError::NoNonce));
    }
    assert_eq!(open_with(&mut medium, &[0, 5]), Ok(()));
    // The last run's number again: passed over, and refused if nothing else.
    assert_eq!(
        open_with(&mut medium, &[5, 5, 5, 5]),
        Err(LedgerError::NoNonce)
    );
    assert_eq!(open_with(&mut medium, &[5, 6]), Ok(()));
    // Also after a compaction, which keeps it.
    let time = Box::new(clocks.clone());
    let (mut ledger, _) =
        Ledger::open(&mut medium, LIMITS, config(), time, &mut Offers(vec![7])).unwrap();
    ledger.compact().unwrap();
    drop(ledger);
    assert_eq!(
        open_with(&mut medium, &[7, 7, 7, 7]),
        Err(LedgerError::NoNonce)
    );

    // The same number from two runs, which only records lost outright allow
    // (stood in for here by another medium with a longer past): the token is
    // still refused, by the sequence number.
    let begin_under = |medium: &mut MemoryMedium| {
        let time = Box::new(clocks.clone());
        let (mut ledger, _) =
            Ledger::open(medium, LIMITS, config(), time, &mut Offers(vec![1])).unwrap();
        token(ledger.begin(request(0)).unwrap())
    };
    let old = begin_under(&mut support::medium());
    let mut longer = support::medium();
    assert_eq!(open_with(&mut longer, &[2]), Ok(()));
    let time = Box::new(clocks.clone());
    let (mut ledger, _) =
        Ledger::open(&mut longer, LIMITS, config(), time, &mut Offers(vec![1])).unwrap();
    let new = token(ledger.begin(request(0)).unwrap());
    assert_eq!((old.nonce, old.attempt), (new.nonce, new.attempt));
    assert_ne!(old.epoch, new.epoch);
    assert_eq!(
        ledger.ended(&old, confirmed()),
        Err(LedgerError::StaleToken)
    );
    ledger.ended(&new, confirmed()).unwrap();
}

/// 0 is refused also once the last run's number is something else.
#[test]
fn zero_is_never_a_run_number() {
    let clocks = Clocks::default();
    let mut medium = medium();
    let open_with = |medium: &mut MemoryMedium, offers: &[u64]| {
        let time = Box::new(clocks.clone());
        let mut source = Offers(offers.to_vec());
        Ledger::open(medium, LIMITS, config(), time, &mut source).map(|_| ())
    };
    assert_eq!(open_with(&mut medium, &[5]), Ok(()));
    assert_eq!(
        open_with(&mut medium, &[0, 0, 0, 0]),
        Err(LedgerError::NoNonce)
    );
    assert_eq!(open_with(&mut medium, &[0, 6]), Ok(()));
}

/// A number an older, still live attempt carries is refused, though it is no
/// longer the last run's.
#[test]
fn a_live_attempts_number_is_never_used_again() {
    let clocks = Clocks::default();
    let mut medium = medium();
    let open_with = |medium: &mut MemoryMedium, offers: &[u64]| {
        let time = Box::new(clocks.clone());
        let mut source = Offers(offers.to_vec());
        Ledger::open(medium, LIMITS, config(), time, &mut source).map(|_| ())
    };
    let time = Box::new(clocks.clone());
    let (mut ledger, _) =
        Ledger::open(&mut medium, LIMITS, config(), time, &mut Offers(vec![5])).unwrap();
    token(ledger.begin(request(0)).unwrap());
    drop(ledger);
    // The next run's number replaces 5 as the last one.
    assert_eq!(open_with(&mut medium, &[6]), Ok(()));
    assert_eq!(
        open_with(&mut medium, &[5, 5, 5, 5]),
        Err(LedgerError::NoNonce)
    );
    assert_eq!(open_with(&mut medium, &[5, 7]), Ok(()));
}

/// No nonce after a loss: the hold is already durable, and no run starts.
#[test]
fn no_nonce_after_a_torn_write_keeps_the_hold() {
    let clocks = Clocks::default();
    let mut medium = medium();
    token(open(&mut medium, &clocks).begin(request(0)).unwrap());
    rot_last_byte(&mut medium);
    let time = Box::new(clocks.clone());
    let failed = Ledger::open(&mut medium, LIMITS, config(), time, &mut Offers(vec![])).map(|_| ());
    assert_eq!(failed, Err(LedgerError::NoNonce));
    // Recovery: a working source opens, still held until a person clears it.
    let mut ledger = open(&mut medium, &clocks);
    assert_eq!(ledger.held(), Some(HoldReason::Torn));
    ledger.clear_torn_hold().unwrap();
    token(ledger.begin(request(1)).unwrap());
}

/// Offers its numbers in order, then nothing.
struct Offers(Vec<u64>);

impl NonceSource for Offers {
    fn nonce(&mut self) -> Option<u64> {
        (!self.0.is_empty()).then(|| self.0.remove(0))
    }
}
