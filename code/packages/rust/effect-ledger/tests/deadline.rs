//! `within` is never early (DIO01): a clock reading is the time rounded down,
//! so the deadline gets one extra tick.

mod support;

use effect_ledger::*;
use support::*;

#[test]
fn within_is_never_early() {
    let mut medium = medium();
    let clocks = Clocks::default();
    let mut ledger = open(&mut medium, &clocks);
    let mut begin = request(0);
    begin.within_secs = Some(1);
    token(ledger.begin(begin).unwrap());
    // The begin may have happened just before tick 1, so at tick 1,000,000
    // less than a whole second may have passed.
    clocks.mono.set(1_000_000);
    assert_eq!(ledger.maintain(), Ok(vec![]));
    clocks.mono.set(1_000_001);
    assert_eq!(ledger.maintain(), Ok(vec![Notice::WithinPassed(key(0))]));
}
