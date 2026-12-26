//! `record-log` cannot tell rot in its last record from a torn write and
//! drops it. So no record that a token or an `Applied` depends on is ever the
//! last one: each is followed by a small commit record (DQ05).

mod support;

use effect_ledger::*;
use support::*;

#[test]
fn rot_in_the_last_record_after_a_begin_never_makes_it_beginnable() {
    let mut medium = medium();
    let clocks = Clocks::default();
    let mut ledger = open(&mut medium, &clocks);
    token(ledger.begin(request(0)).unwrap());
    // The effect runs; the process dies before it can report.
    drop(ledger);
    rot_last_byte(&mut medium);
    let mut ledger = open(&mut medium, &clocks);
    assert_eq!(ledger.get(&key(0)).unwrap().state, EntryState::InDoubt);
    assert!(!matches!(ledger.begin(request(0)), Ok(Begun::Token(_))));
}

#[test]
fn rot_in_the_last_record_after_a_decision_on_a_rearmed_entry_keeps_it() {
    let mut medium = medium();
    let clocks = Clocks::default();
    let mut ledger = open(&mut medium, &clocks);
    let t = token(ledger.begin(request(0)).unwrap());
    let failed = Ended::Failed {
        retry: true,
        reason: Outcome::empty(),
    };
    assert_eq!(ledger.ended(&t, failed), Ok(EntryState::Rearmed));
    let abandon = Resolve::Abandon(Outcome::empty());
    assert_eq!(
        ledger.resolve(&key(0), abandon, None),
        Ok(Resolved::Applied(EntryState::Dead))
    );
    drop(ledger);
    rot_last_byte(&mut medium);
    let mut ledger = open(&mut medium, &clocks);
    assert_eq!(ledger.get(&key(0)).unwrap().state, EntryState::Dead);
    assert!(!matches!(ledger.begin(request(0)), Ok(Begun::Token(_))));
}
