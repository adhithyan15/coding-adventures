//! The DQ-Q invariants of the queue (DQ02 revision 2), by random scripts with
//! crashes.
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
use crate::{Queue, QueueConfig};

const SEED: u64 = 0xD002_0001;

struct Mutant(Switches);

impl Opener for Mutant {
    fn open<M: LogMedium>(
        &self,
        medium: M,
        limits: LogLimits,
        config: QueueConfig,
        clocks: Clocks,
    ) -> Opening<M, M::Error> {
        Queue::open_with(
            medium,
            limits,
            config,
            Box::new(Topics),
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
    // The opening alone, unbroken, already separates the two.
    assert_eq!(
        holds(Switches::SOUND, true, 600, opening.clone(), more),
        Verdict::Pass
    );
    assert_ne!(holds(mutant, sync, 600, opening, more), Verdict::Pass);
}

const fn publish(k: u8, topic: u8, pri: u8) -> Act {
    Act::Publish {
        k,
        fp: 0,
        topic,
        pri,
        expires: None,
        latest: None,
    }
}

const fn keyed(k: u8, seq: u8) -> Act {
    Act::Publish {
        k,
        fp: 0,
        topic: 0,
        pri: 0,
        expires: None,
        latest: Some((0, seq)),
    }
}

const SUBSCRIBE: Act = Act::Subscribe { topic: 0, s: 0 };
const CLAIM: Act = Act::Claim {
    topic: 0,
    s: 0,
    lease: None,
};

#[test]
fn dq_q1_an_acknowledged_publish_is_never_lost() {
    // Mutant: acknowledged without a sync.
    let opening = vec![publish(0, 0, 0), publish(1, 1, 0)];
    property(Switches::SOUND, false, opening, 6);
}

#[test]
fn dq_q2_at_most_one_message_per_publish_key() {
    let opening = vec![publish(0, 0, 0), publish(0, 0, 0)];
    // Mutant: the key in a record of its own.
    property(with(|s| s.split_key = true), true, opening, 4);
}

#[test]
fn dq_q3_recovery_is_the_state_before_or_after_the_call() {
    let opening = vec![SUBSCRIBE, publish(0, 0, 0), CLAIM, Act::Ack { t: 0 }];
    // Mutant: one transition as two records.
    property(with(|s| s.split_ack = true), true, opening, 4);
}

#[test]
fn dq_q5_a_stale_token_changes_nothing() {
    let opening = vec![
        SUBSCRIBE,
        publish(0, 0, 0),
        CLAIM,
        Act::Advance { secs: 31 },
        Act::Maintain,
        Act::Advance { secs: 5 },
        CLAIM,
        Act::Ack { t: 1 },
    ];
    // Mutant: a late `ack` is accepted with an old fence.
    property(with(|s| s.accept_stale = true), true, opening, 4);
}

const REPRIORITIZE: Act = Act::Reprioritize {
    n: 0,
    pri: 2,
    dl: Some(7),
};

#[test]
fn dq_q7_priority_and_deadline_change_together() {
    let opening = vec![publish(0, 0, 0), REPRIORITIZE];
    // Mutant: two records.
    property(with(|s| s.split_reprioritize = true), true, opening, 4);
}

#[test]
fn dq_q8_claim_order_after_reopening_follows_recovered_values() {
    let opening = vec![
        SUBSCRIBE,
        publish(0, 0, 0),
        publish(1, 0, 1),
        REPRIORITIZE,
        Act::Restart,
        CLAIM,
    ];
    // Mutant: the index keeps the priority first published.
    property(with(|s| s.index_from_publish = true), true, opening, 4);
}

#[test]
fn dq_q9_a_held_delivery_is_never_claimed() {
    let opening = vec![
        SUBSCRIBE,
        publish(0, 0, 0),
        CLAIM,
        Act::Release { t: 0, hold: true },
        Act::Compact,
        Act::Restart,
        CLAIM,
    ];
    // Mutant: the snapshot drops the hold.
    property(with(|s| s.snapshot_drops_hold = true), true, opening, 6);
}

#[test]
fn dq_q10_compaction_preserves_state_and_order() {
    let opening = vec![publish(0, 0, 2), Act::Compact, Act::Restart];
    // Mutant: the snapshot drops the priority.
    property(with(|s| s.snapshot_drops_priority = true), true, opening, 6);
}

#[test]
fn dq_q13_the_owner_tag_survives() {
    let opening = vec![Act::Own, publish(0, 0, 0), Act::Compact, Act::Restart];
    // Mutant: the snapshot drops the tag.
    property(with(|s| s.snapshot_drops_owner = true), true, opening, 6);
}

#[test]
fn dq_q14_failed_attempts_survive_and_poison_dies() {
    let opening = vec![
        SUBSCRIBE,
        publish(0, 0, 0),
        CLAIM,
        Act::Restart,
        Act::Compact,
        Act::Restart,
    ];
    // Mutant: the snapshot drops the count.
    property(with(|s| s.snapshot_drops_failures = true), true, opening, 6);
}

#[test]
fn dq_q15_one_message_per_compact_key_is_out() {
    let opening = vec![SUBSCRIBE, keyed(0, 1), CLAIM, keyed(1, 2), CLAIM];
    // Mutant: claim ignores the key.
    property(with(|s| s.ignore_key = true), true, opening, 4);
}

#[test]
fn dq_q16_fences_only_rise() {
    let opening = vec![
        SUBSCRIBE,
        publish(0, 0, 0),
        CLAIM,
        Act::Release { t: 0, hold: false },
        Act::Compact,
        Act::Restart,
        CLAIM,
    ];
    // Mutant: the snapshot resets the fence.
    property(with(|s| s.snapshot_resets_fence = true), true, opening, 6);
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
    // The same script without its last record.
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
        Ok((mut q, reopened)) => [*model, *before]
            .iter()
            .any(|m| shows(&mut q, &after_open(m, &reopened)) == Ok(true)),
    }
}

#[test]
fn dq_q6_damage_is_detected_not_applied() {
    let gen = |rng: &mut SplitMix64| {
        let script = vec![
            SUBSCRIBE,
            publish(0, 0, 0),
            publish(1, 1, 2),
            publish(2, 0, rng.bounded(3) as u8),
            CLAIM,
            Act::Ack { t: 0 },
            // End on a step that writes exactly one record.
            publish(7, 0, 0),
        ];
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
    assert_ne!(q6(with(|s| s.salvage = true)), Verdict::Pass);
}

// ── Properties without crashes ──────────────────────────────────────────────

/// The model agreement over long fault-free scripts, which also covers
/// expiry, dead letters and replay.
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
