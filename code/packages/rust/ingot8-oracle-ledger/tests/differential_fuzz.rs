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
//! A failure message prints the run seed, the random-state count (`FUZZ_STATES`), the state
//! index, the byte and the three instruction bytes.  `replay(seed, state, byte, random)` runs
//! exactly that case.  The count matters: states below it are random and the 18 forced corners
//! follow, so a corner's meaning depends on it.  `FUZZ_STATES=n` runs `n` random states instead
//! of the default; a value that is not a number, or above 100 000, is an error.
//!
//! ## What the run must also show (coverage of the *inputs*)
//!
//! A clean comparison is worth little if the inputs never reach the code under test.  Two bugs
//! that an earlier version of this fuzz missed (a zero flag that was never set in any state,
//! and an `INR` that never produced zero) came from exactly that, so the run also asserts:
//! every conditional jump, call and return byte (31 of them, aliases included) is seen both
//! taken and not taken, and every byte that writes the zero flag is seen producing `Z = 1`
//! and `Z = 0`.
//!
//! ## The test of the test
//!
//! A comparison that never fails proves nothing, so the `mutation_controls_*` tests plant one
//! fault of each kind into a real outcome and demand that `compare` reports it, and
//! `planted_fault_*` sends a fault through the *same runner and accounting* the real run uses.

use ingot8_oracle_ledger::fuzz::{
    case_seed, compare, condition_taken, corners, describe, prepare, related, run_case, Class,
    Corner, FlagName, Mutation, Outcome, Plan, SplitMix64, Stats,
};
use ingot8_oracle_ledger::{Flags, GateLevelCpu, Intel8008Error, Simulator};

/// All flags clear: only used to ask *whether* a byte is conditional.
const NO_FLAGS: Flags = Flags {
    carry: false,
    zero: false,
    sign: false,
    parity: false,
};

/// The run seed.  Changing it changes every state; it is printed on failure.
const SEED: u64 = 0x1D60_8008_F022_0001;

/// Random states by default (on top of the forced corners); `FUZZ_STATES` overrides.
const DEFAULT_RANDOM_STATES: usize = 43;

/// The most random states `FUZZ_STATES` may ask for (a typo must not start a day-long run).
const MAX_RANDOM_STATES: usize = 100_000;

/// The known, explicitly asserted disagreements between the oracles: `(byte, field)` pairs,
/// matched **exactly** (`"register[3]"` allows that one register, not `"register"` in general).
///
/// Empty today: the fuzz found none.  If a future run finds one, it is recorded as a finding
/// in ING07 section 3.4 and listed here, so that a change is noticed.  Allowed differences are
/// counted in `Stats::allowed` and never in `Stats::disagreements`.
const KNOWN_DISAGREEMENTS: &[(u8, &str)] = &[];

/// Flag-writing bytes that are allowed to miss `Z = 1` or `Z = 0` in the run, with the reason.
const Z_EXCEPTIONS: &[(u8, &str)] = &[
    (0x97, "SUB A: A - A is always zero"),
    (0xAF, "XRA A: A ^ A is always zero"),
    (0xBF, "CMP A: A - A is always zero"),
];

/// Number of random states this run uses; a bad `FUZZ_STATES` is an error, not a default.
fn random_states() -> usize {
    match std::env::var("FUZZ_STATES") {
        Err(_) => DEFAULT_RANDOM_STATES,
        Ok(text) => {
            let n: usize = text
                .trim()
                .parse()
                .unwrap_or_else(|e| panic!("FUZZ_STATES={text:?} is not a number: {e}"));
            assert!(
                n <= MAX_RANDOM_STATES,
                "FUZZ_STATES={n} is above the cap {MAX_RANDOM_STATES}"
            );
            n
        }
    }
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

/// The instruction under test: the first byte and two operand bytes, biased towards the
/// accumulator and the boundary values so immediates can produce zero and carry.
fn instruction(seed: u64, state: usize, byte: u8, plan: &Plan) -> [u8; 3] {
    let mut rng = SplitMix64::new(case_seed(seed.rotate_left(32), byte, state));
    [byte, related(&mut rng, plan.a), related(&mut rng, plan.a)]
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
    let bytes = instruction(seed, state, byte, &plan);
    let left = run_case(&mut sim, &base_left, bytes);
    let right = run_case(&mut gate, &base_right, bytes);
    (plan, left, right)
}

/// A fault injector: given the first byte, it may damage the gate-level outcome.  The real run
/// uses [`no_fault`]; the controls plant a fault to see it travel through the whole runner.
type Injector = dyn Fn(u8, &mut Outcome) + Sync;

/// The injector of the real run: leave the outcome alone.
fn no_fault(_byte: u8, _outcome: &mut Outcome) {}

/// What one worker found.
struct Found {
    per_byte: Vec<Stats>,
    failures: Vec<String>,
}

/// Run the listed states, every first byte from each, and report.
///
/// A difference is *allowed* only if `(byte, field)` is in `allowed` exactly; everything else is
/// a failure.
fn run_states(
    seed: u64,
    states: &[usize],
    random: usize,
    inject: &Injector,
    allowed: &[(u8, &str)],
) -> Found {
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
            let bytes = instruction(seed, state, byte, &plan);
            let left = run_case(&mut sim.clone(), &base_left, bytes);
            let mut right = run_case(&mut gate.clone(), &base_right, bytes);
            inject(byte, &mut right);
            let diffs = compare(&left, &right);
            // An erroring step (undefined byte, truncated, halted) must leave state unchanged.
            if let Err(e) = &left.result {
                assert_eq!(
                    left.before, left.after,
                    "{e:?} changed state: seed {seed:#X} state {state} byte {byte:#04X}"
                );
            }
            let (ok, unexpected): (Vec<_>, Vec<_>) = diffs
                .into_iter()
                .partition(|d| allowed.iter().any(|(b, f)| *b == byte && d.field == *f));
            found.per_byte[byte as usize].record(byte, &left, &unexpected, ok.len());
            if !unexpected.is_empty() && found.failures.len() < 4 {
                found.failures.push(format!(
                    "FAIL seed {seed:#X} FUZZ_STATES={random} state {state} byte {byte:#04X} instruction {bytes:02X?} (replay(seed, state, byte, random))\nplan: {plan:?}\ndifferences (first 6): {:?}\nsimulator: {:?} / {}\ngatelevel: {:?} / {}",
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

/// Run `total_states` states on `workers` threads and merge the per-byte counters.
fn run_all(
    seed: u64,
    total_states: usize,
    random: usize,
    workers: usize,
    inject: &Injector,
    allowed: &[(u8, &str)],
) -> (Vec<Stats>, Vec<String>) {
    let found: Vec<Found> = std::thread::scope(|scope| {
        let handles: Vec<_> = (0..workers)
            .map(|w| {
                let mine: Vec<usize> = (0..total_states).filter(|s| s % workers == w).collect();
                scope.spawn(move || run_states(seed, &mine, random, inject, allowed))
            })
            .collect();
        handles
            .into_iter()
            .map(|h| h.join().expect("worker panicked"))
            .collect()
    });
    let mut per_byte = vec![Stats::default(); 256];
    let mut failures = Vec::new();
    for f in &found {
        for (total, mine) in per_byte.iter_mut().zip(&f.per_byte) {
            total.add(mine);
        }
        failures.extend(f.failures.iter().cloned());
    }
    (per_byte, failures)
}

/// The accounting every run goes through: no unallowed difference, the right case count, the
/// F8 split into 193 defined and 63 undefined bytes.  Returns the totals, or what is wrong.
fn account(per_byte: &[Stats], failures: &[String], total_states: usize) -> Result<Stats, String> {
    if !failures.is_empty() {
        let bytes: Vec<String> = per_byte
            .iter()
            .enumerate()
            .filter(|(_, s)| s.disagreements + s.error_payload_only > 0)
            .map(|(b, s)| format!("{b:#04X}:{}", s.disagreements + s.error_payload_only))
            .collect();
        let fields: usize = per_byte
            .iter()
            .map(|s| s.disagreements + s.error_payload_only)
            .sum();
        return Err(format!(
            "oracle disagreement(s), seed {SEED:#X}: {fields} differing fields over {} bytes {bytes:?}; first failures:\n{}",
            bytes.len(),
            failures.join("\n\n")
        ));
    }
    let mut totals = Stats::default();
    let (mut defined, mut undefined) = (0, 0);
    for (byte, stats) in per_byte.iter().enumerate() {
        if stats.unknown_opcode > 0 {
            undefined += 1;
            if stats.ok != 0 {
                return Err(format!(
                    "byte {byte:#04X} is sometimes defined, sometimes not"
                ));
            }
        } else {
            defined += 1;
            if stats.ok == 0 {
                return Err(format!("byte {byte:#04X} never executed"));
            }
        }
        totals.add(stats);
    }
    if totals.cases != 256 * total_states {
        return Err(format!(
            "{} cases, expected {}",
            totals.cases,
            256 * total_states
        ));
    }
    // F8: found here by running the bytes, not by a list.
    if (defined, undefined) != (193, 63) {
        return Err(format!(
            "{defined} defined and {undefined} undefined first bytes"
        ));
    }
    // Expected-by-design differences: counted, and none allowed unless listed.
    if totals.error_payload_only != 0 || totals.disagreements != 0 {
        return Err(format!("unallowed differences: {totals:?}"));
    }
    if totals.allowed != 0 && KNOWN_DISAGREEMENTS.is_empty() {
        return Err("allowed differences without an allow-list".into());
    }
    Ok(totals)
}

/// Is `byte` an ALU byte (register, memory or immediate form), whose flags the run must see
/// written with both `Z = 1` and `Z = 0`?
fn is_alu(byte: u8) -> bool {
    (0x80..=0xBF).contains(&byte)
        || [0xC4, 0xCC, 0xD4, 0xDC, 0xE4, 0xEC, 0xF4, 0xFC].contains(&byte)
}

/// The input-coverage assertions of the real run.
fn account_coverage(per_byte: &[Stats], totals: &Stats) -> Result<(), String> {
    let mut missing = Vec::new();
    for byte in 0..=255u8 {
        let s = &per_byte[byte as usize];
        if condition_taken(byte, NO_FLAGS).is_some() && (s.taken == 0 || s.not_taken == 0) {
            missing.push(format!(
                "conditional {byte:#04X}: taken {} / not taken {}",
                s.taken, s.not_taken
            ));
        }
        let writes_z = is_alu(byte) || s.z_changed > 0;
        let excused = Z_EXCEPTIONS.iter().any(|(b, _)| *b == byte);
        if writes_z && !excused && (s.z_set == 0 || s.z_clear == 0) {
            missing.push(format!(
                "flag writer {byte:#04X}: Z=1 in {} cases, Z=0 in {}",
                s.z_set, s.z_clear
            ));
        }
    }
    if !missing.is_empty() {
        return Err(format!(
            "inputs did not reach the code under test:\n{}",
            missing.join("\n")
        ));
    }
    if totals.truncated == 0 {
        return Err("no instruction was ever truncated at the page end (F13)".into());
    }
    if totals.halted != 256 {
        return Err(format!(
            "{} Halted results, expected one per byte",
            totals.halted
        ));
    }
    Ok(())
}

#[test]
fn fuzz_all_256_first_bytes_agree_on_both_oracles() {
    let started = std::time::Instant::now();
    let random = random_states();
    let total_states = random.saturating_add(corners().len());
    let workers = std::thread::available_parallelism()
        .map_or(1, |n| n.get())
        .min(8);
    let (per_byte, failures) = run_all(
        SEED,
        total_states,
        random,
        workers,
        &no_fault,
        KNOWN_DISAGREEMENTS,
    );
    let totals = account(&per_byte, &failures, total_states).unwrap_or_else(|e| panic!("{e}"));
    let conditional: Vec<&Stats> = (0..=255u8)
        .filter(|b| condition_taken(*b, NO_FLAGS).is_some())
        .map(|b| &per_byte[b as usize])
        .collect();
    let writers = (0..=255usize)
        .filter(|b| is_alu(*b as u8) || per_byte[*b].z_changed > 0)
        .count();
    println!(
        "I8-01b: seed {SEED:#X}: {total_states} states ({random} random + {} corners) x 256 first bytes = {} cases on {workers} thread(s) in {:?}\n  {totals:?}\n  {} conditional bytes, min taken {} / min not taken {}; {writers} Z-writing bytes",
        corners().len(),
        totals.cases,
        started.elapsed(),
        conditional.len(),
        conditional.iter().map(|s| s.taken).min().unwrap_or(0),
        conditional.iter().map(|s| s.not_taken).min().unwrap_or(0),
    );
    account_coverage(&per_byte, &totals).unwrap_or_else(|e| panic!("{e}"));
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
    let faults: [(Mutation, &str); 17] = [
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
        (Mutation::TraceAAfter, "result"),
        (Mutation::TraceMnemonic, "result"),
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
    stats.record(0x04, &left, &diffs, 0);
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

/// A planted fault goes through the real runner: the injector damages the gate-level outcome of
/// one byte, and the failure must show in the failure list, in the per-byte counters and in
/// `account`, exactly as a real disagreement would.
#[test]
fn planted_fault_is_caught_by_the_real_runner_and_accounting() {
    let flip_a = |byte: u8, o: &mut Outcome| {
        if byte == 0x80 {
            Mutation::Register { index: 7, bit: 0 }.apply(o);
        }
    };
    let (per_byte, failures) = run_all(SEED, 1, 1, 1, &flip_a, &[]);
    assert_eq!(failures.len(), 1);
    assert!(
        failures[0].contains("byte 0x80") && failures[0].contains("register[7]"),
        "{}",
        failures[0]
    );
    assert_eq!(per_byte[0x80].disagreements, 1);
    assert_eq!(per_byte.iter().map(|s| s.disagreements).sum::<usize>(), 1);
    let verdict = account(&per_byte, &failures, 1);
    assert!(verdict.is_err());
}

/// A trace-only fault (the final state is identical) is caught the same way.
#[test]
fn planted_trace_fault_is_caught_by_the_real_runner() {
    let flip = |byte: u8, o: &mut Outcome| {
        if byte == 0x80 {
            Mutation::TraceMnemonic.apply(o);
        }
    };
    let (per_byte, failures) = run_all(SEED, 1, 1, 1, &flip, &[]);
    assert_eq!(per_byte[0x80].disagreements, 1, "{failures:?}");
    assert!(account(&per_byte, &failures, 1).is_err());
}

/// An allow-listed difference is matched exactly, counted, and never hidden; a near miss on the
/// field name does not mask anything.
#[test]
fn allow_list_is_exact_and_counted() {
    let flip_a = |byte: u8, o: &mut Outcome| {
        if byte == 0x80 {
            Mutation::Register { index: 7, bit: 0 }.apply(o);
        }
    };
    // Exact match: counted as allowed, not as a disagreement.  (`account` still refuses an
    // allowed difference while `KNOWN_DISAGREEMENTS` is empty, which is what keeps this list
    // honest: it must be edited together with the spec.)
    let (per_byte, failures) = run_all(SEED, 1, 1, 1, &flip_a, &[(0x80, "register[7]")]);
    assert!(failures.is_empty());
    assert_eq!(
        (per_byte[0x80].allowed, per_byte[0x80].disagreements),
        (1, 0)
    );
    assert!(account(&per_byte, &failures, 1).is_err());
    // A prefix, or the wrong byte, masks nothing.
    for list in [&[(0x80u8, "register")][..], &[(0x81, "register[7]")][..]] {
        let (per_byte, failures) = run_all(SEED, 1, 1, 1, &flip_a, list);
        assert_eq!(per_byte[0x80].disagreements, 1);
        assert!(!failures.is_empty());
    }
}

/// The clean one-state run passes the same accounting (so the controls above fail because of
/// the fault, not because of the accounting).
#[test]
fn clean_single_state_passes_accounting() {
    let (per_byte, failures) = run_all(SEED, 1, 1, 1, &no_fault, &[]);
    let totals = account(&per_byte, &failures, 1).expect("clean run accounts");
    assert_eq!((totals.disagreements, totals.allowed), (0, 0));
}

/// The input-coverage assertions fail when a state never reaches the code: one state cannot
/// have seen every conditional both ways.
#[test]
fn coverage_assertions_fail_on_too_few_states() {
    let (per_byte, failures) = run_all(SEED, 1, 1, 1, &no_fault, &[]);
    let totals = account(&per_byte, &failures, 1).unwrap();
    assert!(account_coverage(&per_byte, &totals).is_err());
}
