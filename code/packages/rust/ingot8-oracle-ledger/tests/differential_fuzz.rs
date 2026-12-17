//! # I8-01b: the oracle differential fuzz
//!
//! `intel8008-simulator` against `intel8008-gatelevel`, **every one of the 256 first bytes**,
//! from many randomised starting states, one instruction each, everything compared: the
//! `Ok`/`Err` kind and the whole `Trace`, all eight register slots, the flags, all eight stack
//! words and the depth, `halted`, the PC, all 16 384 memory bytes, all input and all output
//! latches (ING07 section 5, "Differential oracles").
//!
//! Evidence rung: **exhaustive over the first byte, sampled over the state**.  A clean run means
//! "no difference in these [`RANDOM_PER_BYTE`] + [`corners`] states per byte", not "none exist".
//!
//! The starting states are built by running a short scaffold of real instructions on both
//! machines (neither oracle has setters); `fuzz.rs` explains how, and which states that can and
//! cannot reach.
//!
//! ## Shape of the run
//!
//! A *state* is built once per oracle (`prepare`) and then each of the 256 first bytes is run
//! from a clone of it, so `STATES` states give `256 * STATES` cases.  The states are divided
//! among worker threads (`std::thread::scope`, no dependency); the result does not depend on
//! how many, because every state's randomness comes from its own seed.
//!
//! ## Reproducing a failure
//!
//! The failure message prints the run seed, the state index and the byte.  Put them in
//! `replay(seed, state, byte)` (below) to run exactly that one case.  `FUZZ_STATES=n` runs `n`
//! random states instead of the default (the 18 forced corners always run).
//!
//! ## The test of the test
//!
//! A comparison that never fails proves nothing, so `mutation_controls_*` plants one fault of
//! each kind into a real outcome and demands that [`compare`] reports it.

use ingot8_oracle_ledger::fuzz::{
    case_seed, compare, corners, describe, prepare, run_case, Class, Corner, FlagName, Mutation,
    Outcome, Plan, SplitMix64, Stats,
};
use ingot8_oracle_ledger::{GateLevelCpu, Intel8008Error, Simulator};

/// The run seed.  Changing it changes every state; it is printed on failure.
const SEED: u64 = 0x1D60_8008_F022_0001;

/// Random states by default (on top of the forced corners); `FUZZ_STATES` overrides.
const DEFAULT_RANDOM_STATES: usize = 43;

/// The known, explicitly asserted disagreements between the oracles: `(byte, field)` pairs.
///
/// Empty today: the fuzz found none.  If a future run finds one, it is recorded as a finding
/// in ING07 section 3.4, listed here so that a change is noticed, and never silently allowed.
const KNOWN_DISAGREEMENTS: &[(u8, &str)] = &[];

/// Number of random states this run uses.
fn random_states() -> usize {
    std::env::var("FUZZ_STATES")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(DEFAULT_RANDOM_STATES)
}

/// State `state` is random below `random`, then each forced corner in turn.
fn state_plan(seed: u64, state: usize, random: usize) -> Plan {
    let corner = if state < random {
        Corner::default()
    } else {
        corners()[state - random]
    };
    Plan::random(&mut SplitMix64::new(case_seed(seed, 0, state)), corner)
}

/// The instruction under test: the first byte and two random operand bytes.
fn instruction(seed: u64, state: usize, byte: u8) -> [u8; 3] {
    let mut rng = SplitMix64::new(case_seed(seed.rotate_left(32), byte, state));
    [byte, rng.byte(), rng.byte()]
}

/// Prepare `state` on both oracles (panicking, with the seed, if either misses the plan).
fn prepare_both(
    seed: u64,
    state: usize,
    plan: &Plan,
    sim: &mut Simulator,
    gate: &mut GateLevelCpu,
) -> (
    ingot8_oracle_ledger::Intel8008State,
    ingot8_oracle_ledger::Intel8008State,
) {
    let left = prepare(sim, plan).unwrap_or_else(|e| panic!("seed {seed:#X} state {state}: {e}"));
    let right = prepare(gate, plan).unwrap_or_else(|e| panic!("seed {seed:#X} state {state}: {e}"));
    (left, right)
}

/// Run one case from scratch on fresh machines: used by the controls and to reproduce.
fn replay(seed: u64, state: usize, byte: u8, random: usize) -> (Plan, Outcome, Outcome) {
    let plan = state_plan(seed, state, random);
    let (mut sim, mut gate) = (Simulator::new(), GateLevelCpu::new());
    let (base_left, base_right) = prepare_both(seed, state, &plan, &mut sim, &mut gate);
    let bytes = instruction(seed, state, byte);
    let left = run_case(&mut sim, &base_left, bytes);
    let right = run_case(&mut gate, &base_right, bytes);
    (plan, left, right)
}

/// What one worker found.
struct Found {
    per_byte: Vec<Stats>,
    failures: Vec<String>,
}

/// Run the listed states, every first byte from each, and report.
fn run_states(seed: u64, states: &[usize], random: usize) -> Found {
    let (mut sim, mut gate) = (Simulator::new(), GateLevelCpu::new());
    let mut found = Found {
        per_byte: vec![Stats::default(); 256],
        failures: Vec::new(),
    };
    for &state in states {
        let plan = state_plan(seed, state, random);
        let (base_left, base_right) = prepare_both(seed, state, &plan, &mut sim, &mut gate);
        assert_eq!(
            base_left, base_right,
            "seed {seed:#X} state {state}: oracles disagree on the prepared state"
        );
        for byte in 0..=255u8 {
            let bytes = instruction(seed, state, byte);
            let left = run_case(&mut sim.clone(), &base_left, bytes);
            let right = run_case(&mut gate.clone(), &base_right, bytes);
            let diffs = compare(&left, &right);
            // An erroring step (undefined byte, truncated, halted) must leave state unchanged.
            if let Err(e) = &left.result {
                assert_eq!(
                    left.before, left.after,
                    "{e:?} changed state: seed {seed:#X} state {state} byte {byte:#04X}"
                );
            }
            found.per_byte[byte as usize].record(&left, &diffs);
            let unexpected: Vec<_> = diffs
                .iter()
                .filter(|d| {
                    !KNOWN_DISAGREEMENTS
                        .iter()
                        .any(|(b, f)| *b == byte && d.field.starts_with(f))
                })
                .collect();
            if !unexpected.is_empty() && found.failures.len() < 4 {
                found.failures.push(format!(
                    "FAIL seed {seed:#X} state {state} byte {byte:#04X} (replay(seed, state, byte))\nplan: {plan:?}\ndifferences (first 6): {:?}\nsimulator: {:?} / {}\ngatelevel: {:?} / {}",
                    &unexpected[..unexpected.len().min(6)],
                    left.result,
                    describe(&left.after),
                    right.result,
                    describe(&right.after),
                ));
            }
        }
        // Undo the harness's own memory writes; the next state needs zeroed memory.
        plan.clean(&mut sim);
        plan.clean(&mut gate);
        assert!(
            sim.snapshot().memory.iter().all(|b| *b == 0),
            "simulator memory not clean after state {state}"
        );
        assert!(
            gate.snapshot().memory.iter().all(|b| *b == 0),
            "gatelevel memory not clean after state {state}"
        );
    }
    found
}

#[test]
fn fuzz_all_256_first_bytes_agree_on_both_oracles() {
    let started = std::time::Instant::now();
    let random = random_states();
    let total_states = random + corners().len();
    let workers = std::thread::available_parallelism()
        .map_or(1, |n| n.get())
        .min(8);
    let found: Vec<Found> = std::thread::scope(|scope| {
        let handles: Vec<_> = (0..workers)
            .map(|w| {
                let mine: Vec<usize> = (0..total_states).filter(|s| s % workers == w).collect();
                scope.spawn(move || run_states(SEED, &mine, random))
            })
            .collect();
        handles
            .into_iter()
            .map(|h| h.join().expect("worker panicked"))
            .collect()
    });

    let mut per_byte = vec![Stats::default(); 256];
    let mut failures: Vec<String> = Vec::new();
    for f in &found {
        for (total, mine) in per_byte.iter_mut().zip(&f.per_byte) {
            total.add(mine);
        }
        failures.extend(f.failures.iter().cloned());
    }
    let mut totals = Stats::default();
    let (mut defined_bytes, mut undefined_bytes) = (0, 0);
    for (byte, stats) in per_byte.iter().enumerate() {
        // An undefined byte is UnknownOpcode in every state (except the halted corner, where the
        // machine refuses first) and never `Ok`; a defined byte executed at least once.
        if stats.unknown_opcode > 0 {
            undefined_bytes += 1;
            assert_eq!(
                stats.ok, 0,
                "byte {byte:#04X} is sometimes defined, sometimes not"
            );
        } else {
            defined_bytes += 1;
            assert!(
                stats.ok > 0 || !failures.is_empty(),
                "byte {byte:#04X} never executed"
            );
        }
        totals.add(stats);
    }

    println!(
        "I8-01b: seed {SEED:#X}: {total_states} states ({random} random + {} corners) x 256 first bytes = {} cases on {workers} thread(s) in {:?}\n  {totals:?}\n  {defined_bytes} defined bytes, {undefined_bytes} undefined",
        corners().len(),
        totals.cases,
        started.elapsed()
    );
    assert!(
        failures.is_empty(),
        "oracle disagreement(s), seed {SEED:#X}:\n{}",
        failures.join("\n\n")
    );
    assert_eq!(totals.cases, 256 * total_states);
    // F8: 193 defined and 63 undefined first bytes, found here by running them, not by a list.
    assert_eq!((defined_bytes, undefined_bytes), (193, 63));
    // Expected-by-design differences: none, and counted rather than assumed.
    assert_eq!(totals.error_payload_only, 0);
    assert_eq!(totals.disagreements, 0);
    // The corners reached what they are for.
    assert!(
        totals.truncated > 0,
        "no instruction was ever truncated at the page end (F13)"
    );
    assert_eq!(
        totals.halted, 256,
        "one halted corner state, so one Halted per byte"
    );
}

/// One real, agreeing pair of outcomes to plant faults into: `MOV M,A` (writes memory and
/// reads `H:L`) on a random state.
fn agreeing_pair() -> (Outcome, Outcome) {
    let (_, left, right) = replay(0xC0FFEE, 0, 0x77, 4);
    assert!(compare(&left, &right).is_empty(), "control pair must agree");
    assert!(left.result.is_ok());
    (left, right)
}

#[test]
fn mutation_controls_every_planted_fault_is_caught() {
    let (left, right) = agreeing_pair();
    let memory_address = 0x0123;
    let faults: [(Mutation, &str); 15] = [
        (Mutation::Register { index: 0, bit: 0 }, "register[0]"),
        (Mutation::Register { index: 7, bit: 7 }, "register[7]"),
        (Mutation::Flag(FlagName::Carry), "flags"),
        (Mutation::Flag(FlagName::Zero), "flags"),
        (Mutation::Flag(FlagName::Sign), "flags"),
        (Mutation::Flag(FlagName::Parity), "flags"),
        (Mutation::StackWord(0), "stack[0]"),
        (Mutation::StackWord(7), "stack[7]"),
        (Mutation::Depth, "depth"),
        (Mutation::MemoryByte(memory_address), "memory[0x0123]"),
        (Mutation::OutputLatch(17), "output[17]"),
        (Mutation::OutputLatch(23), "output[23]"),
        (Mutation::InputLatch(3), "input[3]"),
        (Mutation::Halted, "halted"),
        (Mutation::ResultKind, "result"),
    ];
    for (fault, field) in faults {
        // Planted into either side: the comparison is symmetric.
        for plant_in_left in [false, true] {
            let (mut l, mut r) = (left.clone(), right.clone());
            fault.apply(if plant_in_left { &mut l } else { &mut r });
            let diffs = compare(&l, &r);
            assert!(!diffs.is_empty(), "{fault:?} was NOT caught");
            assert!(
                diffs.iter().any(|d| d.field == field),
                "{fault:?}: expected {field}, got {diffs:?}"
            );
        }
    }
    // The control itself: no fault, no difference.
    assert!(compare(&left, &right).is_empty());
}

#[test]
fn mutation_control_result_kind_works_from_an_error_too() {
    // An undefined byte gives Err on both; flipping one side to Ok must be a disagreement.
    let (_, left, mut right) = replay(1, 0, 0x04, 4);
    assert!(left.result.is_err());
    assert!(compare(&left, &right).is_empty());
    Mutation::ResultKind.apply(&mut right);
    let diffs = compare(&left, &right);
    assert_eq!(diffs.len(), 1);
    assert_eq!(diffs[0].class, Class::Disagreement);
}

#[test]
fn error_payload_only_difference_is_tagged_not_hidden() {
    let (_, left, mut right) = replay(1, 0, 0x04, 4);
    if let Err(ingot8_oracle_ledger::Intel8008Error::UnknownOpcode { address, .. }) =
        &mut right.result
    {
        *address ^= 1;
    } else {
        panic!("0x04 is undefined (F8)");
    }
    let diffs = compare(&left, &right);
    assert_eq!(diffs.len(), 1);
    assert_eq!(diffs[0].class, Class::ErrorPayloadOnly);
    let mut stats = Stats::default();
    stats.record(&left, &diffs);
    assert_eq!((stats.error_payload_only, stats.disagreements), (1, 0));
}

#[test]
fn replay_is_deterministic() {
    let first = replay(SEED, 3, 0x7E, 4);
    // Replaying twice, with nothing shared, must give the identical plan and outcomes.
    let second = replay(SEED, 3, 0x7E, 4);
    assert_eq!(first, second);
    // And a different state gives a different plan (the seed really is used).
    assert_ne!(first.0, replay(SEED, 4, 0x7E, 4).0);
}

#[test]
fn undefined_byte_error_is_the_oracles_own() {
    let (_, left, right) = replay(SEED, 0, 0x04, 4);
    assert!(matches!(
        left.result,
        Err(Intel8008Error::UnknownOpcode { opcode: 0x04, .. })
    ));
    assert_eq!(left.result, right.result);
}
