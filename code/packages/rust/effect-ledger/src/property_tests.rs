//! The DQ-Q invariants the ledger keeps (DQ05): Q1 to Q6 and Q9 to
//! Q12, moved from `durable-queue` with their crash enumeration.
//!
//! The judge is the reference model in `harness`: a second implementation
//! written from the specification. Each property runs random scripts biased
//! towards what it is about, with a fault at a random medium call, and must
//! pass with [`Switches::SOUND`] and fail with the one switch that brings back
//! the bug it is there to catch.

extern crate std;

use std::boxed::Box;
use std::vec;
use std::vec::Vec;

use coding_adventures_test_bootstrap::pbt::{check_property, PbtOptions};
use coding_adventures_test_bootstrap::prng::SplitMix64;
use coding_adventures_test_bootstrap::verdict::Verdict;
use record_log::{LogLimits, LogMedium, MemoryMedium};

use crate::harness::{self as common, *};
use crate::state::Switches;
use crate::{Ledger, LedgerConfig};

const SEED: u64 = 0x1ED6_0001;

struct Mutant(Switches);

impl Opener for Mutant {
    fn open<M: LogMedium>(
        &self,
        medium: M,
        limits: LogLimits,
        config: LedgerConfig,
        clocks: Clocks,
    ) -> Opening<M, M::Error> {
        Ledger::open_with(
            medium,
            limits,
            config,
            Box::new(clocks),
            &mut Nonces,
            self.0,
        )
    }
}

fn with(edit: impl FnOnce(&mut Switches)) -> Switches {
    let mut s = Switches::SOUND;
    edit(&mut s);
    s
}

fn check<T, P>(cases: usize, gen: impl Fn(&mut SplitMix64) -> T, prop: P) -> Verdict
where
    T: std::fmt::Debug + Clone + 'static,
    P: Fn(&T) -> bool + std::panic::RefUnwindSafe,
{
    // `is_ci: true`: a failure reports a digest, never the generated input.
    let options = PbtOptions {
        num_tests: cases,
        max_retries: 100,
        max_shrink_steps: 100,
        is_ci: true,
    };
    check_property(SEED, &options, |rng| Ok(gen(rng)), prop, |v, _| (v, 0))
}

#[derive(Clone, Debug)]
struct Case {
    script: Vec<Act>,
    fault: Fault,
}

/// A fault somewhere in the first few dozen calls of its kind, or (one case in
/// four) none.
fn fault(rng: &mut SplitMix64) -> Fault {
    let effect = EFFECTS[rng.bounded(EFFECTS.len() as u64) as usize];
    let op = loop {
        let op = OPS[rng.bounded(4) as usize];
        if applies(effect, op) {
            break op;
        }
    };
    Fault {
        op,
        skip: match rng.bounded(4) {
            0 => u32::MAX,
            _ => rng.bounded(20) as u32,
        },
        effect,
        pattern: rng.next_u64(),
    }
}

/// `opening` followed by random steps.
fn case(rng: &mut SplitMix64, opening: &[Act], more: u64) -> Case {
    let mut script = opening.to_vec();
    script.extend(common::script(rng, more));
    Case {
        script,
        fault: fault(rng),
    }
}

/// The property: with `switches`, every random case agrees with the model,
/// keeps the invariants and recovers.
fn holds(switches: Switches, sync: bool, cases: usize, opening: Vec<Act>, more: u64) -> Verdict {
    check(
        cases,
        move |rng| case(rng, &opening, more),
        move |c| crash(&Mutant(switches), &c.script, c.fault, sync).is_ok(),
    )
}

/// Passes when sound; fails with the mutant.
fn property(mutant: Switches, sync: bool, opening: Vec<Act>, more: u64) {
    assert_eq!(
        holds(Switches::SOUND, true, 600, opening.clone(), more),
        Verdict::Pass
    );
    assert_ne!(holds(mutant, sync, 600, opening, more), Verdict::Pass);
}

fn begin(k: u8, scope: u8) -> Act {
    Act::Begin {
        k,
        fp: 0,
        scope,
        block: true,
        within: None,
        confirm: None,
        rev: 1,
    }
}

fn ended(how: u8) -> Act {
    Act::Ended { t: 0, how }
}

#[test]
fn dq_q1_an_acknowledged_begin_is_never_lost() {
    // Mutant: acknowledged without a sync.
    let opening = vec![begin(0, 0), begin(1, 1)];
    property(Switches::SOUND, false, opening, 6);
}

#[test]
fn dq_q2_at_most_one_entry_per_message() {
    let opening = vec![begin(0, 0), ended(0), begin(0, 0)];
    // Mutant: the key in a record of its own.
    property(with(|s| s.split_key = true), true, opening, 6);
}

#[test]
fn dq_q3_recovery_is_the_state_before_or_after_the_call() {
    let opening = vec![begin(0, 0), ended(0)];
    // Mutant: one transition as two records.
    property(with(|s| s.split_confirm = true), true, opening, 4);
}

#[test]
fn dq_q4_an_attempt_that_began_is_not_begun_again() {
    let opening = vec![begin(0, 0), Act::Restart, begin(0, 0)];
    // Mutant: `Began` recovers as if nothing happened.
    property(with(|s| s.began_recovers_rearmed = true), true, opening, 8);
}

#[test]
fn dq_q5_terminal_states_never_regress() {
    let opening = vec![begin(0, 0), ended(0), ended(5)];
    // Mutant: a late report with a stale token is accepted.
    property(with(|s| s.accept_stale = true), true, opening, 6);
}

#[test]
fn dq_q9_nothing_begins_in_a_blocked_scope() {
    let opening = vec![
        begin(0, 0),
        ended(5),
        Act::Compact,
        Act::Restart,
        begin(1, 0),
    ];
    // Mutant: the snapshot forgets that the doubt blocks.
    property(with(|s| s.snapshot_drops_block = true), true, opening, 8);
}

#[test]
fn dq_q10_compaction_preserves_everything() {
    let opening = vec![
        begin(0, 0),
        Act::Checkpoint { t: 0, c: 3 },
        Act::Compact,
        Act::Restart,
    ];
    // Mutant: the snapshot omits checkpoints.
    property(
        with(|s| s.snapshot_drops_checkpoint = true),
        true,
        opening,
        8,
    );
}

#[test]
fn dq_q11_done_only_with_a_confirmation() {
    let opening = vec![begin(0, 0), ended(1)];
    // Mutant: `Sent` recorded as `Done`.
    property(with(|s| s.sent_is_done = true), true, opening, 6);
}

#[test]
fn dq_q12_an_event_applies_exactly_once() {
    let retry = Act::Resolve {
        k: 0,
        how: 1,
        event: Some((0, 0)),
    };
    let opening = vec![begin(0, 0), ended(5), retry, begin(0, 0), ended(5), retry];
    // Mutant: the event key in a second record.
    property(with(|s| s.split_event = true), true, opening, 3);
}

// ── DQ-Q6: damage ───────────────────────────────────────────────────────────

/// Runs the script fault-free, then flips one bit of the finished log. The
/// open must refuse, or show the final state, or the state without the very
/// last record (which cannot be told from a torn write).
fn damage_is_detected(switches: Switches, script: &[Act], at: (u16, u32, u8)) -> bool {
    let mut medium = MemoryMedium::new(GEOMETRY);
    let End::Finished(model) = run(
        &Mutant(switches),
        &mut medium,
        Model::default(),
        script,
        &mut Invariants::default(),
    ) else {
        return false;
    };
    // The states of the last two records.
    let mut without_last = MemoryMedium::new(GEOMETRY);
    let End::Finished(before) = run(
        &Mutant(switches),
        &mut without_last,
        Model::default(),
        &script[..script.len() - 1],
        &mut Invariants::default(),
    ) else {
        return false;
    };
    let used: u32 = (0..GEOMETRY.segments)
        .map(|s| {
            medium
                .segment(s)
                .iter()
                .rposition(|&b| b != 0xFF)
                .map_or(0, |p| p as u32 + 1)
        })
        .sum();
    let mut target = at.1 % used.max(1);
    let mut segment = 0;
    loop {
        let len = medium
            .segment(segment)
            .iter()
            .rposition(|&b| b != 0xFF)
            .map_or(0, |p| p as u32 + 1);
        if target < len {
            break;
        }
        target -= len;
        segment += 1;
    }
    medium.flip_bit(segment, target, at.2);
    let clocks = Clocks::default();
    clocks.wall.set(Some(model.wall));
    let opened = Mutant(switches).open(&mut medium, LIMITS, config(), clocks);
    match opened {
        Err(_) => true,
        Ok((mut q, found)) => [*model, *before]
            .iter()
            .any(|m| shows(&mut q, &m.recovered(&found)) == Ok(true)),
    }
}

#[test]
fn dq_q6_damage_is_detected_not_applied() {
    let gen = |rng: &mut SplitMix64| {
        let mut script: Vec<Act> = (0..4).map(|k| begin(k, k % 2)).collect();
        script.push(ended(0));
        // End on a step that certainly writes exactly one record.
        script.push(Act::Resolve {
            k: 9,
            how: 0,
            event: None,
        });
        script.push(Act::Deliver { k: 0 });
        let at = (0, rng.next_u64() as u32, rng.bounded(8) as u8);
        (script, at)
    };
    let q6 = |s| {
        check(1_500, gen, move |(script, at)| {
            damage_is_detected(s, script, *at)
        })
    };
    assert_eq!(q6(Switches::SOUND), Verdict::Pass);
    // Mutant: a damaged log is salvaged silently.
    let silent = with(|s| {
        s.salvage = true;
        s.ignore_loss = true;
    });
    assert_ne!(q6(silent), Verdict::Pass);
}

// ── Properties without crashes ──────────────────────────────────────────────

/// The model agreement over long fault-free scripts, which also covers
/// blocking and `max_attempts`.
#[test]
fn long_scripts_agree_with_the_model() {
    let gen = |rng: &mut SplitMix64| common::script(rng, 120);
    let verdict = check(1_500, gen, |script| {
        let mut medium = MemoryMedium::new(GEOMETRY);
        let end = run(
            &Public,
            &mut medium,
            Model::default(),
            script,
            &mut Invariants::default(),
        );
        match end {
            End::Finished(model) => recover(&Public, &medium, &[*model]).is_ok(),
            _ => false,
        }
    });
    assert_eq!(verdict, Verdict::Pass);
}

/// Begins one message, loses the last byte of the log, and says whether the
/// message still cannot be begun. With `decide`, the attempt first fails and a
/// person abandons it, so the last records are the decision's.
fn survives_losing_the_last_record(switches: Switches, decide: bool) -> bool {
    let mut medium = MemoryMedium::new(GEOMETRY);
    let mut script = vec![begin(0, 0)];
    if decide {
        script.push(ended(2));
        script.push(Act::Resolve {
            k: 0,
            how: 2,
            event: None,
        });
    }
    let end = run(
        &Mutant(switches),
        &mut medium,
        Model::default(),
        &script,
        &mut Invariants::default(),
    );
    assert!(matches!(end, End::Finished(_)));
    let at = medium.segment(0).iter().rposition(|&b| b != 0xFF).unwrap();
    medium.flip_bit(0, at as u32, 0);
    let clocks = Clocks::default();
    clocks.wall.set(Some(1_000));
    let Ok((q, _)) = Mutant(switches).open(&mut medium, LIMITS, config(), clocks) else {
        return true;
    };
    let still = q.get(&key(0)).map(|v| v.state);
    match decide {
        false => still == Some(crate::EntryState::InDoubt),
        true => still == Some(crate::EntryState::Dead),
    }
}

#[test]
fn dq_q21_losing_the_last_record_never_lets_an_attempt_run_again() {
    // Mutant: the token is returned before `BeganCommit`.
    for decide in [false, true] {
        assert!(survives_losing_the_last_record(Switches::SOUND, decide));
        let mutant = with(|s| s.no_commit = true);
        assert!(!survives_losing_the_last_record(mutant, decide));
    }
}

// ── DQ-Q20: the hold ────────────────────────────────────────────────────────

/// Salvages a damaged log, opens, then opens again: is it still held?
fn held_after_a_second_open(switches: Switches) -> bool {
    let mut medium = MemoryMedium::new(GEOMETRY);
    let script = vec![begin(0, 0), ended(0), begin(1, 1)];
    run(
        &Mutant(switches),
        &mut medium,
        Model::default(),
        &script,
        &mut Invariants::default(),
    );
    let used = medium.segment(0).iter().rposition(|&b| b != 0xFF).unwrap();
    medium.flip_bit(0, (used / 2) as u32, 0);
    record_log::Log::open_salvage(&mut medium, LIMITS, &mut |_, _| {}).unwrap();
    (0..2).all(|_| {
        let clocks = Clocks::default();
        clocks.wall.set(Some(1_000));
        let (q, _) = Mutant(switches)
            .open(&mut medium, LIMITS, config(), clocks)
            .unwrap();
        q.held() == Some(crate::HoldReason::Salvaged)
    })
}

#[test]
fn dq_q20_a_hold_lasts_until_a_person_clears_it() {
    assert!(held_after_a_second_open(Switches::SOUND));
    // Mutant: the hold is kept only in memory.
    assert!(!held_after_a_second_open(with(|s| s.hold_in_memory = true)));
}

// ── DQ-Q19, Q22, Q23: forgetting ────────────────────────────────────────────

struct Tuned(Switches, u64);

impl Tuned {
    fn open<'a>(
        &self,
        medium: &'a mut MemoryMedium,
        clocks: &Clocks,
    ) -> Option<Ledger<record_log::Log<&'a mut MemoryMedium>>> {
        let config = LedgerConfig {
            retention_secs: self.1,
            ..config()
        };
        Ledger::open_with(
            medium,
            LIMITS,
            config,
            Box::new(clocks.clone()),
            &mut Nonces,
            self.0,
        )
        .ok()
        .map(|(l, _)| l)
    }
}

fn published<'a>(k: u8, at: u64) -> crate::Begin<'a> {
    crate::Begin {
        message: key(k),
        fingerprint: fp(0),
        scope: scope(0),
        on_in_doubt: crate::OnInDoubt::Continue,
        policy_rev: 0,
        published: Some(crate::WallSecs(at)),
        within_secs: None,
        confirm_within: None,
        meta: b"",
    }
}

/// Finishes message 0 at time 1,000, finishes `others` more, forgets what may
/// be forgotten at `later`, then offers message 0 again with the clock at
/// `then`. `answer` says what counts as holding.
fn after_forgetting(
    tuned: &Tuned,
    others: u8,
    later: u64,
    then: u64,
    answer: impl FnOnce(&mut Ledger<record_log::Log<&mut MemoryMedium>>) -> bool,
) -> bool {
    let mut medium = MemoryMedium::new(GEOMETRY);
    let clocks = Clocks::default();
    clocks.wall.set(Some(1_000));
    let Some(mut q) = tuned.open(&mut medium, &clocks) else {
        // Refusing to open begins nothing.
        return true;
    };
    for k in 0..=others {
        let Ok(crate::Begun::Token(t)) = q.begin(published(k, 1_000)) else {
            panic!("fresh");
        };
        q.ended(
            &t,
            crate::Ended::Failed {
                retry: false,
                reason: crate::Outcome::empty(),
            },
        )
        .unwrap();
    }
    clocks.wall.set(Some(later));
    q.maintain().unwrap();
    drop(q);
    clocks.wall.set(Some(then));
    let mut q = tuned.open(&mut medium, &clocks).unwrap();
    answer(&mut q)
}

/// A redelivery inside the queue's window is still answered "ended".
fn still_remembered(tuned: &Tuned, others: u8, later: u64) -> bool {
    after_forgetting(tuned, others, later, later, |q| {
        q.delivered(&key(0)) == Ok(crate::Delivered::Ended(crate::EntryState::Dead))
    })
}

#[test]
fn dq_q19_nothing_the_queue_can_still_deliver_is_forgotten() {
    // Retention shorter than the 100 seconds the queue may redeliver.
    assert!(still_remembered(&Tuned(Switches::SOUND, 50), 0, 1_060));
    let mutant = with(|s| s.accept_short_retention = true);
    assert!(!still_remembered(&Tuned(mutant, 50), 0, 1_060));
}

#[test]
fn dq_q22_a_stepped_back_clock_never_revives_a_message() {
    let not_begun = |switches| {
        after_forgetting(&Tuned(switches, 200), 0, 1_200, 1_000, |q| {
            !matches!(q.begin(published(0, 1_000)), Ok(crate::Begun::Token(_)))
        })
    };
    assert!(not_begun(Switches::SOUND));
    // Mutant: forgetting does not raise the forgotten mark.
    assert!(!not_begun(with(|s| s.unmarked_forget = true)));
}

#[test]
fn dq_q23_nothing_is_forgotten_by_count() {
    assert!(still_remembered(&Tuned(Switches::SOUND, 200), 5, 1_001));
    let mutant = with(|s| s.evict_by_count = true);
    assert!(!still_remembered(&Tuned(mutant, 200), 5, 1_001));
}

// ── DQ-Q24: whatever the clock does, at most one perform per key ────────────

/// Six messages, each with the publication time it keeps for ever, under a
/// wall clock that is missing, behind, right, ahead or absurdly ahead from one
/// step to the next. Nothing is ever retried. Returns the number of tokens
/// given for each message, and how many were refused as too old.
fn under_any_clock(switches: Switches, case: u64) -> ([u32; 6], u32) {
    let mut rng = SplitMix64::new(0xC10C_0000 ^ case);
    let tuned = Tuned(switches, 200);
    let mut medium = MemoryMedium::new(GEOMETRY);
    let clocks = Clocks::default();
    let (mut given, mut too_old) = ([0u32; 6], 0);
    let mut time = 1_000u64;
    let mut token: Option<crate::Token> = None;
    for _life in 0..8 {
        let Some(mut q) = tuned.open(&mut medium, &clocks) else {
            panic!("opens");
        };
        for _step in 0..30 {
            match rng.bounded(12) {
                0 => clocks.wall.set(None),
                1 => clocks.wall.set(Some(time.saturating_sub(600))),
                2 => clocks.wall.set(Some(time + 500)),
                3 => clocks.wall.set(Some(4_000_000_000)),
                4 => {
                    time += rng.bounded(90);
                    clocks.wall.set(Some(time));
                }
                5..=7 => {
                    let k = rng.bounded(6) as u8;
                    let at = 1_000 + u64::from(k) * 40;
                    if at > time {
                        continue;
                    }
                    match q.begin(published(k, at)) {
                        Ok(crate::Begun::Token(t)) => {
                            given[usize::from(k)] += 1;
                            token = Some(t);
                        }
                        Ok(crate::Begun::TooOld) => too_old += 1,
                        _ => {}
                    }
                }
                8 | 9 => {
                    if let Some(t) = &token {
                        let _ = q.ended(
                            t,
                            crate::Ended::Failed {
                                retry: false,
                                reason: crate::Outcome::empty(),
                            },
                        );
                    }
                }
                10 => {
                    q.maintain().unwrap();
                }
                _ => q.compact().unwrap(),
            }
        }
    }
    (given, too_old)
}

#[test]
fn dq_q24_no_clock_sequence_gives_a_message_two_tokens() {
    let twice = |switches: Switches| {
        (0..3_000).any(|case| under_any_clock(switches, case).0.iter().any(|&n| n > 1))
    };
    assert!(!twice(Switches::SOUND));
    // Mutants: a completion may be earlier than its publication; forgetting
    // does not raise the mark.
    assert!(twice(with(|s| s.ignore_published = true)));
    assert!(twice(with(|s| s.unmarked_forget = true)));
    // Not vacuous.
    let (mut given, mut old) = (0, 0);
    for case in 0..3_000 {
        let (g, o) = under_any_clock(Switches::SOUND, case);
        given += g.iter().sum::<u32>();
        old += o;
    }
    assert!(given > 6_000 && old > 1_000, "{given} {old}");
}
