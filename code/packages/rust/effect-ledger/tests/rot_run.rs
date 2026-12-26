//! One rotted bit anywhere, then a salvage, a person's clearing and a retry: a
//! token kept from before never ends the new attempt. A bit in a segment's
//! header can hide the whole segment, and `record-log` then issues its
//! sequence numbers again (DQ00, "Numbers"), so the token carries a nonce too.

mod support;

use effect_ledger::*;
use record_log::{Log, MemoryMedium};
use support::*;

fn used(medium: &MemoryMedium, segment: u16) -> usize {
    medium
        .segment(segment)
        .iter()
        .rposition(|&b| b != GEOMETRY.erased)
        .map_or(0, |at| at + 1)
}

#[test]
fn no_rotted_bit_lets_an_old_token_end_a_new_attempt() {
    let clocks = Clocks::default();
    clocks.wall.set(Some(1_000));
    let (mut tried, mut numbers_reused) = (0u64, 0u64);
    // Histories of different lengths, with and without a compaction before or
    // after the run that gives the token out.
    for pad in [0, 7, 29, 30, 31, 58] {
        for compact in [0, 1, 2] {
            let mut start = medium();
            for _ in 0..pad {
                drop(open(&mut start, &clocks));
            }
            if compact == 1 {
                open(&mut start, &clocks).compact().unwrap();
            }
            let old = {
                let mut ledger = open(&mut start, &clocks);
                if compact == 2 {
                    ledger.compact().unwrap();
                }
                token(ledger.begin(request(0)).unwrap())
            };
            for segment in 0..GEOMETRY.segments {
                for at in 0..used(&start, segment) {
                    for bit in 0..8 {
                        let mut medium = start.clone();
                        medium.flip_bit(segment, at as u32, bit);
                        let mut quiet = |_, _: record_log::Entry<'_>| {};
                        if Log::open(&mut medium.clone(), LIMITS, &mut quiet).is_err()
                            && Log::open_salvage(&mut medium, LIMITS, &mut quiet).is_err()
                        {
                            continue;
                        }
                        let time = Box::new(clocks.clone());
                        let Ok((mut ledger, _)) =
                            Ledger::open(&mut medium, LIMITS, config(), time, &mut Nonces)
                        else {
                            continue;
                        };
                        ledger.clear_torn_hold().unwrap();
                        ledger.clear_salvage_hold().unwrap();
                        // The entry is in doubt if it survived.
                        let retry = Resolve::Retry(Source::Person);
                        let _ = ledger.resolve(&key(0), retry, None);
                        let Ok(Begun::Token(new)) = ledger.begin(request(0)) else {
                            continue;
                        };
                        tried += 1;
                        numbers_reused += u64::from(new.epoch == old.epoch);
                        assert_eq!(
                            ledger.ended(&old, confirmed()),
                            Err(LedgerError::StaleToken),
                            "pad {pad} compact {compact} at {segment}:{at}:{bit} {old:?} {new:?}"
                        );
                    }
                }
            }
        }
    }
    // Not vacuous: the case this is here for does happen.
    assert!(
        tried > 1_000 && numbers_reused > 0,
        "{tried} {numbers_reused}"
    );
}
