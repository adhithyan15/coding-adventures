//! A salvage that erases nothing costs one reserved segment, for its mark
//! (DQ00, "What salvage costs"). The space budget leaves that segment over, so
//! a ledger filled until it refused still compacts afterwards.

mod support;

use effect_ledger::*;
use record_log::{Geometry, Log, LogError, LogLimits, MemoryMedium};
use support::*;

/// Twice the reserve and one more: as tight as the ledger accepts.
fn geometry(reserve: u16) -> Geometry {
    Geometry {
        segments: 2 * reserve + 1,
        segment_bytes: 1536,
        erased: 0xFF,
        write_unit: 1,
    }
}

fn erased(medium: &MemoryMedium, geometry: Geometry) -> u16 {
    (0..geometry.segments)
        .filter(|&s| medium.segment(s).iter().all(|&b| b == geometry.erased))
        .count() as u16
}

/// Entries large enough that each needs a segment of its own, so that the
/// budget has nothing to spare.
fn large() -> LedgerConfig {
    LedgerConfig {
        max_entries: 3,
        max_meta: 600,
        max_checkpoint: 400,
        max_attempts: 1,
        max_keys: 3,
        retention_secs: 200,
        max_message_age_secs: 100,
        history: 0,
    }
}

fn limits(reserve: u16) -> LogLimits {
    LogLimits {
        max_record: 1_443,
        reserve_segments: reserve,
    }
}

/// Begins entries of the largest size until the ledger refuses, the last one
/// left in progress, then checkpoints it `appends` times. Returns how many
/// entries it took, or `None` if the limits are refused or there was no room
/// for one.
fn fill(medium: &mut MemoryMedium, reserve: u16, appends: u8, clocks: &Clocks) -> Option<usize> {
    let time = Box::new(clocks.clone());
    let (mut ledger, _) = Ledger::open(medium, limits(reserve), large(), time, &mut Nonces).ok()?;
    let (mut taken, mut last) = (0, None);
    for n in 0..3 {
        let begin = Begin {
            on_in_doubt: OnInDoubt::Continue,
            meta: &[7; 600],
            ..request(n)
        };
        match ledger.begin(begin) {
            Ok(Begun::Token(t)) => {
                ledger.checkpoint(&t, &[8; 400]).unwrap();
                if let Some(earlier) = last.replace(t) {
                    let reason = Outcome::new(&[9; 256]).unwrap();
                    ledger.ended(&earlier, Ended::Unknown(reason)).unwrap();
                }
                taken += 1;
            }
            Err(LedgerError::Full) => break,
            other => panic!("{other:?}"),
        }
    }
    let token = last?;
    for _ in 0..appends {
        ledger.checkpoint(&token, &[8; 400]).unwrap();
    }
    Some(taken)
}

#[test]
fn a_full_ledger_still_compacts_after_a_salvage() {
    let clocks = Clocks::default();
    clocks.wall.set(Some(1_000));
    let (mut tight, mut salvaged_whole) = (0, 0);
    for (reserve, appends) in (2..=8u16).flat_map(|r| (0..40u8).map(move |a| (r, a))) {
        let geometry = geometry(reserve);
        let mut start = MemoryMedium::new(geometry);
        let Some(taken) = fill(&mut start, reserve, appends, &clocks) else {
            continue;
        };
        // The fullest a log gets: nothing erased but the reserve.
        if erased(&start, geometry) != reserve {
            continue;
        }
        tight += 1;
        for segment in 0..geometry.segments {
            let used = start
                .segment(segment)
                .iter()
                .rposition(|&b| b != geometry.erased)
                .map_or(0, |at| at + 1);
            // Record heads and their neighbourhoods, and a sample of the rest.
            for at in (0..used).step_by(37) {
                let mut medium = start.clone();
                medium.flip_bit(segment, at as u32, 0);
                let mut quiet = |_, _: record_log::Entry<'_>| {};
                if Log::open(&mut medium.clone(), limits(reserve), &mut quiet).is_ok()
                    || Log::open_salvage(&mut medium, limits(reserve), &mut quiet).is_err()
                {
                    continue;
                }
                let time = Box::new(clocks.clone());
                let what = format!("reserve {reserve}, {appends} appends, {segment}:{at}");
                let opened = Ledger::open(&mut medium, limits(reserve), large(), time, &mut Nonces);
                let (mut ledger, _) = match opened {
                    Ok(opened) => opened,
                    // Refused as damaged is fine; refused for room is not.
                    Err(e) => {
                        assert_ne!(e, LedgerError::Log(LogError::Full), "{what}");
                        continue;
                    }
                };
                let live = ledger.entries().count();
                salvaged_whole += u32::from(live == taken);
                assert_eq!(ledger.compact(), Ok(()), "{what}: {live} entries");
                // Not poisoned: work goes on.
                assert_eq!(ledger.clear_salvage_hold(), Ok(()), "{what}");
                assert_eq!(ledger.compact(), Ok(()), "{what}");
            }
        }
    }
    assert!(tight > 5 && salvaged_whole > 10, "{tight} {salvaged_whole}");
}
