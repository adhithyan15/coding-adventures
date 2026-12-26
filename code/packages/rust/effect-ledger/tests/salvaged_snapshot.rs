//! `record-log` salvage keeps the readable part of a damaged snapshot that has
//! nothing older behind it. Whatever part that is, a message the ledger still
//! shows as finished or live is never begun as a new one (DQ05).

mod support;

use effect_ledger::*;
use record_log::{Log, MemoryMedium};
use support::*;

/// A compacted log: message 0 done, message 1 awaiting.
fn compacted() -> MemoryMedium {
    let mut medium = medium();
    let clocks = Clocks::default();
    let mut ledger = open(&mut medium, &clocks);
    let t = token(ledger.begin(request(0)).unwrap());
    ledger.ended(&t, confirmed()).unwrap();
    let t = token(ledger.begin(request(1)).unwrap());
    ledger.ended(&t, Ended::Sent(Outcome::empty())).unwrap();
    ledger.compact().unwrap();
    drop(ledger);
    medium
}

#[test]
fn a_partly_salvaged_snapshot_never_revives_a_message_it_shows() {
    let start = compacted();
    let mut salvaged = 0;
    for segment in 0..GEOMETRY.segments {
        let used = start
            .segment(segment)
            .iter()
            .rposition(|&b| b != GEOMETRY.erased)
            .map_or(0, |at| at + 1);
        for offset in 0..used {
            let mut medium = start.clone();
            medium.flip_bit(segment, offset as u32, (offset % 8) as u8);
            let clocks = || Box::new(Clocks::default());
            if Ledger::open(&mut medium.clone(), LIMITS, config(), clocks(), &mut Nonces).is_ok() {
                continue;
            }
            if Log::open_salvage(&mut medium, LIMITS, &mut |_, _| {}).is_err() {
                continue;
            }
            let at = format!("{segment}:{offset}");
            let mut ledger = open(&mut medium, &Clocks::default());
            salvaged += 1;
            assert_eq!(ledger.held(), Some(HoldReason::Salvaged), "{at}");
            ledger.clear_salvage_hold().unwrap();
            for n in [0, 1] {
                if ledger.get(&key(n)).is_some() {
                    let begun = ledger.begin(request(n));
                    assert!(!matches!(begun, Ok(Begun::Token(_))), "{at}: {n}");
                }
            }
        }
    }
    assert!(salvaged > 100, "{salvaged}");
}
