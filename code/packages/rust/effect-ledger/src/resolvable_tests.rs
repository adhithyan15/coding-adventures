//! No entry can be wedged: whatever state the ledger can reach, a person or
//! operator can always bring the entry to a terminal state.
//!
//! ```text
//!   Began ──delivered──▶ InDoubt ─┐
//!   Awaiting ─────────────────────┼─ resolve Confirm ─▶ Done
//!   Rearmed ──────────────────────┘          Abandon ─▶ Dead
//! ```
//!
//! and nothing begins for ever: a backend that keeps answering `NotStarted`
//! reaches `Dead` at `max_attempts`, like one that keeps failing.

#![cfg(test)]

extern crate std;

use std::boxed::Box;
use std::format;
use std::vec::Vec;

use coding_adventures_test_bootstrap::pbt::{check_property, PbtOptions};
use coding_adventures_test_bootstrap::prng::SplitMix64;
use coding_adventures_test_bootstrap::verdict::Verdict;
use fault_plan::FaultPlan;
use record_log::{
    FaultyMedium, Geometry, Log, LogLimits, LogMedium, MediumEffect, MediumOp, MemoryMedium,
};

use crate::harness::Nonces;
use crate::state::Switches;
use crate::*;

const GEOMETRY: Geometry = Geometry {
    segments: 41,
    segment_bytes: 1024,
    erased: 0xFF,
    write_unit: 1,
};

const LIMITS: LogLimits = LogLimits {
    max_record: 600,
    reserve_segments: 20,
};

const MESSAGES: u64 = 3;

struct Still;

impl TimeSource for Still {
    fn mono(&mut self) -> Ticks {
        Ticks(0)
    }
    fn wall(&mut self) -> Option<WallSecs> {
        Some(WallSecs(1_000))
    }
}

fn config(max_attempts: u8) -> LedgerConfig {
    LedgerConfig {
        max_entries: 4,
        max_meta: 4,
        max_checkpoint: 8,
        max_attempts,
        max_keys: 12,
        retention_secs: 200,
        max_message_age_secs: 100,
        history: 8,
    }
}

fn open<M: LogMedium>(
    medium: M,
    max_attempts: u8,
    switches: Switches,
) -> Result<Ledger<Log<M>>, LedgerError<M::Error>> {
    Ledger::open_with(
        medium,
        LIMITS,
        config(max_attempts),
        Box::new(Still),
        &mut Nonces,
        switches,
    )
    .map(|(l, _)| l)
}

fn key(n: u64) -> Key {
    Key::new(format!("m{n}").as_bytes()).unwrap()
}

fn begin<M: LogMedium>(l: &mut Ledger<Log<M>>, n: u64) -> Result<Begun, LedgerError<M::Error>> {
    l.begin(Begin {
        message: key(n),
        fingerprint: Fingerprint([0; 32]),
        scope: Scope::new(&[b'a' + n as u8]).unwrap(),
        on_in_doubt: OnInDoubt::Block,
        policy_rev: 1,
        published: Some(WallSecs(1_000)),
        within_secs: None,
        confirm_within: None,
        meta: b"",
    })
}

fn token<M: LogMedium>(l: &mut Ledger<Log<M>>, n: u64) -> Token
where
    M::Error: core::fmt::Debug,
{
    match begin(l, n).unwrap() {
        Begun::Token(t) => t,
        other => panic!("expected a token, got {other:?}"),
    }
}

fn abandon() -> Resolve {
    Resolve::Abandon(Outcome::empty())
}

fn confirm() -> Resolve {
    Resolve::Confirm(Confirmation {
        kind: ConfirmKind::Person,
        evidence: Outcome::empty(),
    })
}

fn not_started() -> Ended {
    Ended::NotStarted(Outcome::empty())
}

// ── NotStarted ──────────────────────────────────────────────────────────────

fn not_started_reaches_dead(switches: Switches) {
    let mut medium = MemoryMedium::new(GEOMETRY);
    let mut l = open(&mut medium, 2, switches).unwrap();
    let first = token(&mut l, 0);
    assert_eq!(l.ended(&first, not_started()), Ok(EntryState::Rearmed));
    let second = token(&mut l, 0);
    assert_eq!(l.ended(&second, not_started()), Ok(EntryState::Dead));
    assert_eq!(l.delivered(&key(0)), Ok(Delivered::Ended(EntryState::Dead)));
    // And it is the record that says so, not this run's limit.
    drop(l);
    let l = open(&mut medium, 200, switches).unwrap();
    assert_eq!(l.get(&key(0)).map(|v| v.state), Some(EntryState::Dead));
}

#[test]
fn a_backend_that_never_starts_ends_dead_at_max_attempts() {
    not_started_reaches_dead(Switches::SOUND);
}

#[test]
#[should_panic]
fn mutant_never_killing_not_started_is_caught() {
    not_started_reaches_dead(Switches {
        not_started_never_dies: true,
        ..Switches::SOUND
    });
}

/// A log written while `NotStarted` could wedge an entry at 255 attempts can
/// still be resolved.
#[test]
fn an_entry_wedged_by_the_old_rule_can_be_resolved() {
    let mut medium = MemoryMedium::new(GEOMETRY);
    let old_rule = Switches {
        not_started_never_dies: true,
        ..Switches::SOUND
    };
    let mut l = open(&mut medium, 255, old_rule).unwrap();
    for _ in 0..255 {
        let t = token(&mut l, 0);
        assert_eq!(l.ended(&t, not_started()), Ok(EntryState::Rearmed));
    }
    assert_eq!(begin(&mut l, 0), Err(LedgerError::Full));
    drop(l);
    let mut l = open(&mut medium, 255, Switches::SOUND).unwrap();
    assert_eq!(
        l.resolve(&key(0), abandon(), None),
        Ok(Resolved::Applied(EntryState::Dead))
    );
}

/// The attempt counter is a byte: a decision that could never take effect is
/// refused, and the entry stays resolvable.
#[test]
fn a_retry_that_could_never_begin_is_refused() {
    let mut medium = MemoryMedium::new(GEOMETRY);
    let mut l = open(&mut medium, 255, Switches::SOUND).unwrap();
    for _ in 0..254 {
        let t = token(&mut l, 0);
        l.ended(&t, not_started()).unwrap();
    }
    let t = token(&mut l, 0);
    assert_eq!(t.attempt, 255);
    l.ended(&t, Ended::Unknown(Outcome::empty())).unwrap();
    assert_eq!(
        l.resolve(&key(0), Resolve::Retry(Source::Person), None),
        Err(LedgerError::NotAllowed {
            state: EntryState::InDoubt
        })
    );
    assert_eq!(
        l.resolve(&key(0), confirm(), None),
        Ok(Resolved::Applied(EntryState::Done))
    );
}

#[test]
fn a_rearmed_entry_can_be_confirmed_or_abandoned_but_not_retried() {
    for (decision, end) in [(confirm(), EntryState::Done), (abandon(), EntryState::Dead)] {
        let mut medium = MemoryMedium::new(GEOMETRY);
        let mut l = open(&mut medium, 3, Switches::SOUND).unwrap();
        let t = token(&mut l, 0);
        l.ended(&t, not_started()).unwrap();
        assert_eq!(
            l.resolve(&key(0), Resolve::Retry(Source::Person), None),
            Err(LedgerError::NotAllowed {
                state: EntryState::Rearmed
            })
        );
        assert_eq!(
            l.resolve(&key(0), decision, None),
            Ok(Resolved::Applied(end))
        );
        // The old token stays dead.
        assert_eq!(l.ended(&t, not_started()), Err(LedgerError::StaleToken));
    }
}

// ── Faults ──────────────────────────────────────────────────────────────────

/// The last `NotStarted` and a person's abandon of a re-armed entry, with a
/// fault at every append and sync: the reopened ledger shows the state before
/// or after, and the entry can still be ended.
#[test]
fn a_fault_while_ending_an_entry_leaves_it_resolvable() {
    let faults = [
        (MediumOp::Append, MediumEffect::CrashBefore),
        (MediumOp::Append, MediumEffect::CrashAfter),
        (MediumOp::Append, MediumEffect::TornAppend { keep: 0 }),
        (MediumOp::Append, MediumEffect::TornAppend { keep: 9 }),
        (MediumOp::Append, MediumEffect::Full),
        (MediumOp::Sync, MediumEffect::CrashBefore),
        (MediumOp::Sync, MediumEffect::CrashAfter),
        (MediumOp::Sync, MediumEffect::LoseUnsynced),
        (MediumOp::Sync, MediumEffect::SyncError),
    ];
    for (op, effect) in faults {
        let mut fired = 0;
        for skip in 0..32 {
            let mut plan = FaultPlan::new();
            plan.queue_after(op, skip, effect);
            let mut medium = FaultyMedium::new(MemoryMedium::new(GEOMETRY), plan);
            if let Ok(mut l) = open(&mut medium, 2, Switches::SOUND) {
                let _ = two_entries(&mut l);
            }
            if medium.faults().pending() > 0 {
                break;
            }
            fired += 1;
            let mut after = medium.reboot_keeping(&mut |unit| unit % 2 == 0);
            let mut l = open(&mut after, 2, Switches::SOUND).unwrap();
            for n in 0..2 {
                assert!(ends(&mut l, n, abandon()), "{op:?} {effect:?} {skip} {n}");
            }
        }
        assert!(fired > 0, "{op:?} {effect:?} never fired");
    }
}

fn two_entries<M: LogMedium>(l: &mut Ledger<Log<M>>) -> Result<(), LedgerError<M::Error>> {
    for n in 0..2 {
        for _ in 0..(n + 1) {
            if let Begun::Token(t) = begin(l, n)? {
                l.ended(&t, not_started())?;
            }
        }
    }
    l.resolve(&key(0), abandon(), None)?;
    Ok(())
}

/// What an operator does with any entry: true if it ends up terminal (or was
/// never there).
fn ends<M: LogMedium>(l: &mut Ledger<Log<M>>, n: u64, decision: Resolve) -> bool {
    let Some(view) = l.get(&key(n)) else {
        return true;
    };
    if view.state.is_terminal() {
        return true;
    }
    if view.state == EntryState::Began && !matches!(l.delivered(&key(n)), Ok(Delivered::InDoubt)) {
        return false;
    }
    matches!(
        l.resolve(&key(n), decision, None),
        Ok(Resolved::Applied(s)) if s.is_terminal()
    )
}

// ── From any reachable state ────────────────────────────────────────────────

#[derive(Clone, Copy, Debug)]
enum Step {
    Begin(u64),
    End(u64, u8),
    Retry(u64),
    Deliver(u64),
    Reopen,
}

fn step(rng: &mut SplitMix64) -> Step {
    let n = rng.bounded(MESSAGES);
    match rng.bounded(12) {
        0..=3 => Step::Begin(n),
        4..=7 => Step::End(n, rng.bounded(5) as u8),
        8 | 9 => Step::Retry(n),
        10 => Step::Deliver(n),
        _ => Step::Reopen,
    }
}

fn resolvable(script: &[Step], last: u64, switches: Switches) -> bool {
    let mut medium = MemoryMedium::new(GEOMETRY);
    let mut tokens: [Option<Token>; MESSAGES as usize] = Default::default();
    let mut script = script.iter();
    loop {
        let mut l = open(&mut medium, 2, switches).unwrap();
        loop {
            let Some(&next) = script.next() else {
                return (0..MESSAGES).all(|n| {
                    let decision = match (last >> n) & 1 {
                        0 => abandon(),
                        _ => confirm(),
                    };
                    ends(&mut l, n, decision)
                });
            };
            match next {
                Step::Begin(n) => {
                    if let Ok(Begun::Token(t)) = begin(&mut l, n) {
                        tokens[n as usize] = Some(t);
                    }
                }
                Step::End(n, how) => {
                    if let Some(t) = &tokens[n as usize] {
                        let ended = match how {
                            0 => Ended::Sent(Outcome::empty()),
                            1 => Ended::Unknown(Outcome::empty()),
                            2 => Ended::Failed {
                                retry: true,
                                reason: Outcome::empty(),
                            },
                            _ => not_started(),
                        };
                        // Stale tokens are part of the script.
                        let _ = l.ended(t, ended);
                    }
                }
                Step::Retry(n) => {
                    let _ = l.resolve(&key(n), Resolve::Retry(Source::Person), None);
                }
                Step::Deliver(n) => {
                    let _ = l.delivered(&key(n));
                }
                Step::Reopen => break,
            }
        }
    }
}

#[test]
fn from_any_reachable_state_an_operator_can_resolve() {
    let verdict = |switches: Switches| -> Verdict {
        let options = PbtOptions {
            num_tests: 600,
            max_retries: 100,
            max_shrink_steps: 100,
            is_ci: true,
        };
        check_property(
            0xEF10_0001,
            &options,
            |rng| {
                let script = (0..24).map(|_| step(rng)).collect::<Vec<_>>();
                Ok((script, rng.next_u64()))
            },
            |(script, last)| resolvable(script, *last, switches),
            |v, _| (v, 0),
        )
    };
    assert_eq!(verdict(Switches::SOUND), Verdict::Pass);
    // Mutant: a re-armed entry takes no decision.
    let mutant = Switches {
        rearmed_unresolvable: true,
        ..Switches::SOUND
    };
    assert_ne!(verdict(mutant), Verdict::Pass);
}
