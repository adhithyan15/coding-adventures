//! # I8-01b: the oracle differential fuzz
//!
//! `intel8008-simulator` against `intel8008-gatelevel`, **every one of the 256 first bytes**,
//! from many starting states, one instruction each, everything compared: the `Ok`/`Err` kind
//! and the whole `Trace`, all eight register slots, the flags, all eight stack words and the
//! depth, `halted`, the PC, all 16 384 memory bytes, all input and all output latches (ING07
//! section 5, "Differential oracles").
//!
//! Evidence rung: **exhaustive over the first byte, sampled over the state**.  A clean run means
//! "no difference in these states", not "none exist".
//!
//! The starting states are built by running a short scaffold of real instructions on both
//! machines (neither oracle has setters); `fuzz.rs` explains how, and which states that can and
//! cannot reach.
//!
//! ## Shape of the run
//!
//! A *state* is built once per oracle (`prepare`) and then each of the 256 first bytes is run
//! from a clone of it, so `STATES` states give `256 * STATES` cases.  The states are the
//! `FUZZ_STATES` random ones (default 8) followed by the 102 forced corners of `fuzz::corners`
//! (four stack shapes and depths 1 to 5 crossed with the reachable flag states, the four
//! page-end PCs crossed with all ten flag states, and `H`-high and halted states).  The states are divided among worker threads (`std::thread::scope`, no
//! dependency); the result does not depend on how many, because every state's randomness comes
//! from its own seed, and a corner's seed does not depend on `FUZZ_STATES` either.
//!
//! ## Reproducing a failure
//!
//! A failure message prints the run seed, the random-state count (`FUZZ_STATES`), the state
//! index, the byte and the three instruction bytes.  `replay(seed, state, byte, random)` runs
//! exactly that case; a state index that does not fit the count is reported as such.
//! `FUZZ_STATES=n` runs `n` random states instead of the default (`0` is allowed: the corners
//! alone satisfy every coverage assertion); a value that is not a number, or above 100 000, is
//! an error.
//!
//! ## What the run must also show (coverage of the *inputs*)
//!
//! A clean comparison is worth little if the inputs never reach the code under test.  Bugs that
//! earlier versions of this fuzz missed (a zero flag never set in any state; an `INR` that never
//! produced zero; a conditional return at stack depth 0 that does not shift the stack) came
//! from exactly that, so the run also asserts, with a targeted negative control for each:
//!
//! * every conditional jump, call and return byte (31, aliases included) is seen both taken and
//!   not taken **at stack depth 0 and at stack depth 7**, in cases that really executed;
//! * every byte that writes the zero flag (the 72 ALU bytes and the 16 `INR`/`DCR` bytes) is seen
//!   with `Z = 1` and with `Z = 0`, except `SUB A`, `XRA A` and `CMP A`, which always give zero
//!   and are asserted to be seen with `Z = 1` only.
//!
//! ## The test of the test
//!
//! A comparison that never fails proves nothing, so the `mutation_controls_*` tests plant one
//! fault of each kind (registers, flags, stack, depth, memory, latches, `halted`, result kind,
//! and two trace-content faults) into a real outcome and demand that `compare` reports it, and
//! `planted_fault_*` and the allow-list tests send a fault through the *same runner and
//! accounting* the real run uses.

use ingot8_oracle_ledger::fuzz::{
    case_seed, compare, condition_taken, corner_seed_index, corners, describe, prepare, related,
    run_case, Class, Corner, FlagName, Mutation, Outcome, Plan, SplitMix64, Stats,
};
use ingot8_oracle_ledger::{Flags, GateLevelCpu, Intel8008Error, Simulator};

/// All flags clear: only used to ask *whether* a byte is conditional.
const NO_FLAGS: Flags = Flags {
    carry: false,
    zero: false,
    sign: false,
    parity: false,
};

/// The run seed.  Changing it changes every random state; it is printed on failure.
const SEED: u64 = 0x1D60_8008_F022_0001;

/// Random states by default (on top of the 64 forced corners); `FUZZ_STATES` overrides.
const DEFAULT_RANDOM_STATES: usize = 8;

/// The most random states `FUZZ_STATES` may ask for (a typo must not start a day-long run).
const MAX_RANDOM_STATES: usize = 100_000;

/// A known, explicitly asserted disagreement between the oracles.
///
/// It matches a difference only if **all four** fields are equal: the first byte, the field
/// (`"register[3]"`, not `"register"`), and the simulator and gate-level values.  An entry that
/// never fires in a run fails the run, so the list cannot go stale.
struct Known {
    byte: u8,
    field: &'static str,
    left: &'static str,
    right: &'static str,
}

/// Empty today: the fuzz found no disagreement.  If a future run finds one, it is recorded as a
/// finding in ING07 section 3.4 and listed here with its values.  Allowed differences are
/// counted in `Stats::allowed` and never in `Stats::disagreements`.
const KNOWN_DISAGREEMENTS: &[Known] = &[];

/// Flag-writing bytes that always give zero, so they are asserted to be seen with `Z = 1` and
/// never with `Z = 0`: the reason is the value.
const ALWAYS_ZERO: &[(u8, &str)] = &[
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

/// State `state` is random below `random`, then each forced corner in turn.  Its seed is
/// `corner_seed_index`, so a corner is the same state whatever `random` is.
fn state_plan(seed: u64, state: usize, random: usize) -> Plan {
    let index = corner_seed_index(state, random);
    let corner = if state < random {
        Corner::default()
    } else {
        corners()[state - random]
    };
    Plan::random(&mut SplitMix64::new(case_seed(seed, 0, index)), corner)
}

/// The instruction under test: the first byte and two operand bytes, biased towards the
/// accumulator and the boundary values so immediates can produce zero and carry.
fn instruction(seed: u64, state: usize, random: usize, byte: u8, plan: &Plan) -> [u8; 3] {
    let index = corner_seed_index(state, random);
    let mut rng = SplitMix64::new(case_seed(seed.rotate_left(32), byte, index));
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
    let bytes = instruction(seed, state, random, byte, &plan);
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
    /// How many differences each allow-list entry matched.
    fired: Vec<usize>,
}

/// Run the listed states, every first byte from each, and report.
fn run_states(
    seed: u64,
    states: &[usize],
    random: usize,
    inject: &Injector,
    allowed: &[Known],
) -> Found {
    let (mut sim, mut gate) = (Simulator::new(), GateLevelCpu::new());
    let mut found = Found {
        per_byte: vec![Stats::default(); 256],
        failures: Vec::new(),
        fired: vec![0; allowed.len()],
    };
    for &state in states {
        let plan = state_plan(seed, state, random);
        let (base_left, base_right) = prepare_both(seed, state, &plan, &mut sim, &mut gate);
        assert_eq!(
            base_left, base_right,
            "seed {seed:#X} state {state}: oracles disagree on the prepared state"
        );
        for byte in 0..=255u8 {
            let bytes = instruction(seed, state, random, byte, &plan);
            let left = run_case(&mut sim.clone(), &base_left, bytes);
            let mut right = run_case(&mut gate.clone(), &base_right, bytes);
            inject(byte, &mut right);
            // An erroring step (undefined byte, truncated, halted) must leave state unchanged.
            if let Err(e) = &left.result {
                assert_eq!(
                    left.before, left.after,
                    "{e:?} changed state: seed {seed:#X} state {state} byte {byte:#04X}"
                );
            }
            let mut unexpected = Vec::new();
            let mut allowed_count = 0;
            for d in compare(&left, &right) {
                let hit = allowed.iter().position(|k| {
                    k.byte == byte && k.field == d.field && k.left == d.left && k.right == d.right
                });
                match hit {
                    Some(i) => {
                        found.fired[i] += 1;
                        allowed_count += 1;
                    }
                    None => unexpected.push(d),
                }
            }
            found.per_byte[byte as usize].record(byte, &left, &unexpected, allowed_count);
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

/// Everything a finished run reports.
struct Report {
    per_byte: Vec<Stats>,
    failures: Vec<String>,
    fired: Vec<usize>,
}

/// Run `total_states` states on `workers` threads and merge the counters.
fn run_all(
    seed: u64,
    total_states: usize,
    random: usize,
    workers: usize,
    inject: &Injector,
    allowed: &[Known],
) -> Report {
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
    let mut report = Report {
        per_byte: vec![Stats::default(); 256],
        failures: Vec::new(),
        fired: vec![0; allowed.len()],
    };
    for f in &found {
        for (total, mine) in report.per_byte.iter_mut().zip(&f.per_byte) {
            total.add(mine);
        }
        report.failures.extend(f.failures.iter().cloned());
        for (total, mine) in report.fired.iter_mut().zip(&f.fired) {
            *total += mine;
        }
    }
    report
}

/// The accounting every run goes through: no unallowed difference, every allow-list entry used,
/// the right case count, the F8 split into 193 defined and 63 undefined bytes.  Returns the
/// totals, or what is wrong.
fn account(
    seed: u64,
    report: &Report,
    allowed: &[Known],
    total_states: usize,
) -> Result<Stats, String> {
    let per_byte = &report.per_byte;
    if !report.failures.is_empty() {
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
            "oracle disagreement(s), seed {seed:#X}: {fields} differing fields over {} bytes {bytes:?}; first failures:\n{}",
            bytes.len(),
            report.failures.join("\n\n")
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
    // Expected-by-design differences: counted, and none unallowed.
    if totals.error_payload_only != 0 || totals.disagreements != 0 {
        return Err(format!("unallowed differences: {totals:?}"));
    }
    for (entry, fired) in allowed.iter().zip(&report.fired) {
        if *fired == 0 {
            return Err(format!(
                "allow-list entry {:#04X} {} ({} vs {}) never fired: remove it or look at the oracles",
                entry.byte, entry.field, entry.left, entry.right
            ));
        }
    }
    if totals.allowed != report.fired.iter().sum::<usize>() {
        return Err("allowed-difference counters disagree with the allow-list".into());
    }
    Ok(totals)
}

/// Is `byte` an ALU byte (register, memory or immediate form)?
fn is_alu(byte: u8) -> bool {
    (0x80..=0xBF).contains(&byte)
        || [0xC4, 0xCC, 0xD4, 0xDC, 0xE4, 0xEC, 0xF4, 0xFC].contains(&byte)
}

/// Is `byte` one of the 16 `INR` / `DCR` bytes (`00 DDD 00x`)?
fn is_inr_dcr(byte: u8) -> bool {
    byte >> 6 == 0 && byte & 7 < 2
}

/// A readable name for a stack shape of `fuzz::shape`.
fn shape_name(shape: usize) -> String {
    format!("depth {shape}")
}

/// The input-coverage assertions of the real run (each has a negative control below).
fn account_coverage(per_byte: &[Stats], totals: &Stats) -> Result<(), String> {
    let mut missing = Vec::new();
    for byte in 0..=255u8 {
        let s = &per_byte[byte as usize];
        if condition_taken(byte, NO_FLAGS).is_some() {
            if s.taken == 0 {
                missing.push(format!("conditional {byte:#04X}: never taken"));
            }
            if s.not_taken == 0 {
                missing.push(format!("conditional {byte:#04X}: never not taken"));
            }
            for shape in 0..8 {
                let name = shape_name(shape);
                if s.taken_in[shape] == 0 {
                    missing.push(format!("conditional {byte:#04X}: never taken at {name}"));
                }
                if s.not_taken_in[shape] == 0 {
                    missing.push(format!(
                        "conditional {byte:#04X}: never not taken at {name}"
                    ));
                }
            }
            // At the page end: a 3-byte jump or call must run at 0x3FFD (the last place it
            // is not truncated, so its return address and fall-through wrap), and a return
            // (one byte) at some page-end PC.
            let (taken_pe, not_taken_pe) = if byte >> 6 == 1 {
                (s.taken_pe[1], s.not_taken_pe[1])
            } else {
                (s.taken_pe.iter().sum(), s.not_taken_pe.iter().sum())
            };
            let place = if byte >> 6 == 1 {
                "PC 0x3FFD"
            } else {
                "a page-end PC"
            };
            if taken_pe == 0 {
                missing.push(format!("conditional {byte:#04X}: never taken at {place}"));
            }
            if not_taken_pe == 0 {
                missing.push(format!(
                    "conditional {byte:#04X}: never not taken at {place}"
                ));
            }
        }
        if is_alu(byte) || is_inr_dcr(byte) {
            if ALWAYS_ZERO.iter().any(|(b, _)| *b == byte) {
                if s.z_set == 0 || s.z_clear != 0 {
                    missing.push(format!(
                        "always-zero byte {byte:#04X}: Z=1 in {} cases, Z=0 in {} (expected only Z=1)",
                        s.z_set, s.z_clear
                    ));
                }
            } else if s.z_set == 0 || s.z_clear == 0 {
                missing.push(format!(
                    "flag writer {byte:#04X}: Z=1 in {} cases, Z=0 in {}",
                    s.z_set, s.z_clear
                ));
            }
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
    let report = run_all(
        SEED,
        total_states,
        random,
        workers,
        &no_fault,
        KNOWN_DISAGREEMENTS,
    );
    let totals =
        account(SEED, &report, KNOWN_DISAGREEMENTS, total_states).unwrap_or_else(|e| panic!("{e}"));
    let conditional: Vec<&Stats> = (0..=255u8)
        .filter(|b| condition_taken(*b, NO_FLAGS).is_some())
        .map(|b| &report.per_byte[b as usize])
        .collect();
    let min = |f: &dyn Fn(&Stats) -> usize| conditional.iter().map(|s| f(s)).min().unwrap_or(0);
    let writers = (0..=255u8).filter(|b| is_alu(*b) || is_inr_dcr(*b)).count();
    println!(
        "I8-01b: seed {SEED:#X}: {total_states} states ({random} random + {} corners) x 256 first bytes = {} cases on {workers} thread(s) in {:?}\n  {totals:?}\n  {} conditional bytes; minimum taken / not taken: overall {} / {}, over every stack shape {} / {}, at PC 0x3FFD (jumps and calls) {} / {}; {writers} Z-writing bytes",
        corners().len(),
        totals.cases,
        started.elapsed(),
        conditional.len(),
        min(&|s| s.taken),
        min(&|s| s.not_taken),
        min(&|s| *s.taken_in.iter().min().unwrap()),
        min(&|s| *s.not_taken_in.iter().min().unwrap()),
        (0..=255u8)
            .filter(|b| *b >> 6 == 1 && condition_taken(*b, NO_FLAGS).is_some())
            .map(|b| report.per_byte[b as usize].taken_pe[1])
            .min()
            .unwrap_or(0),
        (0..=255u8)
            .filter(|b| *b >> 6 == 1 && condition_taken(*b, NO_FLAGS).is_some())
            .map(|b| report.per_byte[b as usize].not_taken_pe[1])
            .min()
            .unwrap_or(0),
    );
    account_coverage(&report.per_byte, &totals).unwrap_or_else(|e| panic!("{e}"));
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
    let report = run_all(SEED, 1, 1, 1, &flip_a, &[]);
    assert_eq!(report.failures.len(), 1);
    assert!(
        report.failures[0].contains("byte 0x80") && report.failures[0].contains("register[7]"),
        "{}",
        report.failures[0]
    );
    assert_eq!(report.per_byte[0x80].disagreements, 1);
    assert_eq!(
        report
            .per_byte
            .iter()
            .map(|s| s.disagreements)
            .sum::<usize>(),
        1
    );
    let verdict = account(SEED, &report, &[], 1).unwrap_err();
    assert!(verdict.contains("oracle disagreement"), "{verdict}");
}

/// A trace-only fault (the final state is identical) is caught the same way.
#[test]
fn planted_trace_fault_is_caught_by_the_real_runner() {
    let flip = |byte: u8, o: &mut Outcome| {
        if byte == 0x80 {
            Mutation::TraceMnemonic.apply(o);
        }
    };
    let report = run_all(SEED, 1, 1, 1, &flip, &[]);
    assert_eq!(
        report.per_byte[0x80].disagreements, 1,
        "{:?}",
        report.failures
    );
    assert!(account(SEED, &report, &[], 1)
        .unwrap_err()
        .contains("oracle disagreement"));
}

/// An allow-listed difference matches on byte, field **and both values**, is counted and never
/// hidden, and an entry that does not fire fails the run.
#[test]
fn allow_list_is_exact_counted_and_must_fire() {
    let flip_a = |byte: u8, o: &mut Outcome| {
        if byte == 0x80 {
            Mutation::Register { index: 7, bit: 0 }.apply(o);
        }
    };
    // The values the fault produces: A before the flip, and A with its low bit flipped.
    let (_, left, _) = replay(SEED, 0, 0x80, 1);
    let a = left.after.registers[7];
    let leak = |v: u8| -> &'static str { Box::leak(v.to_string().into_boxed_str()) };
    let entry = |byte: u8, field: &'static str, l: u8, r: u8| Known {
        byte,
        field,
        left: leak(l),
        right: leak(r),
    };

    // Exact entry: counted as allowed, not as a disagreement, and the run accounts cleanly.
    let exact = [entry(0x80, "register[7]", a, a ^ 1)];
    let report = run_all(SEED, 1, 1, 1, &flip_a, &exact);
    assert!(report.failures.is_empty(), "{:?}", report.failures);
    assert_eq!(report.fired, vec![1]);
    assert_eq!(
        (
            report.per_byte[0x80].allowed,
            report.per_byte[0x80].disagreements
        ),
        (1, 0)
    );
    let totals = account(SEED, &report, &exact, 1).expect("an exact, used entry is accepted");
    assert_eq!(totals.allowed, 1);

    // An entry that never fires fails the run, with that specific error (and not through some
    // other check: the 0x80 fault is itself allowed).
    let with_unused = [
        entry(0x80, "register[7]", a, a ^ 1),
        entry(0x81, "register[7]", 0, 1),
    ];
    let report = run_all(SEED, 1, 1, 1, &flip_a, &with_unused);
    assert_eq!(report.fired, vec![1, 0]);
    let verdict = account(SEED, &report, &with_unused, 1).unwrap_err();
    assert!(
        verdict.contains("never fired") && verdict.contains("0x81"),
        "{verdict}"
    );

    // Near misses mask nothing: a field prefix, another byte, or a different value.
    for list in [
        [entry(0x80, "register", a, a ^ 1)],
        [entry(0x81, "register[7]", a, a ^ 1)],
        [entry(0x80, "register[7]", a, a ^ 2)],
        [entry(0x80, "register[7]", a ^ 1, a)],
    ] {
        let report = run_all(SEED, 1, 1, 1, &flip_a, &list);
        assert_eq!(report.per_byte[0x80].disagreements, 1);
        assert!(!report.failures.is_empty());
        assert_eq!(report.fired, vec![0]);
    }
}

/// The clean one-state run passes the same accounting (so the controls above fail because of
/// the fault, not because of the accounting).
#[test]
fn clean_single_state_passes_accounting() {
    let report = run_all(SEED, 1, 1, 1, &no_fault, &[]);
    let totals = account(SEED, &report, &[], 1).expect("clean run accounts");
    assert_eq!((totals.disagreements, totals.allowed), (0, 0));
}

/// A corner state is the same state for any random-state count; a wrong count is a clear error.
#[test]
fn corner_states_do_not_depend_on_the_random_count() {
    assert_eq!(state_plan(SEED, 10 + 5, 10), state_plan(SEED, 3 + 5, 3));
    assert_eq!(state_plan(SEED, 5, 5), state_plan(SEED, 0, 0));
    assert_ne!(state_plan(SEED, 10 + 5, 10), state_plan(SEED, 10 + 6, 10));
}

#[test]
#[should_panic(expected = "wrong FUZZ_STATES")]
fn replay_with_a_wrong_random_count_says_so() {
    let _ = state_plan(SEED, 1000, 10);
}

/// A flag class outside `0..=4` has no byte, so the rejection loop could never end; the guard
/// turns that into a named panic instead of a hang.
#[test]
#[should_panic(expected = "flag class 5 is not one of the five classes")]
fn flag_class_outside_the_five_panics_instead_of_hanging() {
    let _ = ingot8_oracle_ledger::fuzz::flag_value_of_class(&mut SplitMix64::new(1), 5);
}

/// Every one of the five classes yields a byte of that class.
#[test]
fn every_flag_class_yields_a_byte_of_that_class() {
    let mut rng = SplitMix64::new(7);
    assert_eq!(
        ingot8_oracle_ledger::fuzz::flag_value_of_class(&mut rng, 0),
        0
    );
    for class in 1..=4u64 {
        let v = ingot8_oracle_ledger::fuzz::flag_value_of_class(&mut rng, class);
        let (sign, odd) = (v & 0x80 != 0, v.count_ones() & 1 == 1);
        assert_ne!(v, 0);
        assert_eq!(
            u64::from(sign) * 2 + u64::from(odd) + 1,
            class,
            "byte {v:#04X}"
        );
    }
}

// ---- negative controls for the input-coverage assertions -------------------------------------

/// Hand-built counters that satisfy every coverage assertion, to knock one hole in at a time.
fn complete_stats() -> (Vec<Stats>, Stats) {
    let mut per_byte = vec![Stats::default(); 256];
    for byte in 0..=255u8 {
        let s = &mut per_byte[byte as usize];
        if condition_taken(byte, NO_FLAGS).is_some() {
            s.taken = 8;
            s.not_taken = 8;
            s.taken_in = [1; 8];
            s.not_taken_in = [1; 8];
            s.taken_pe = [1; 4];
            s.not_taken_pe = [1; 4];
        }
        if is_alu(byte) || is_inr_dcr(byte) {
            s.z_set = 1;
            s.z_clear = usize::from(!ALWAYS_ZERO.iter().any(|(b, _)| *b == byte));
        }
    }
    let totals = Stats {
        truncated: 1,
        halted: 256,
        ..Stats::default()
    };
    (per_byte, totals)
}

/// Knock one hole in the complete counters and return the coverage error.
fn gap(edit: impl FnOnce(&mut Vec<Stats>, &mut Stats)) -> String {
    let (mut per_byte, mut totals) = complete_stats();
    edit(&mut per_byte, &mut totals);
    account_coverage(&per_byte, &totals).expect_err("a deliberate gap must be reported")
}

#[test]
fn coverage_control_complete_counters_pass() {
    let (per_byte, totals) = complete_stats();
    assert_eq!(account_coverage(&per_byte, &totals), Ok(()));
}

#[test]
fn coverage_control_conditional_never_taken() {
    let e = gap(|p, _| {
        p[0x4C].taken = 0;
        p[0x4C].taken_in = [0; 8];
    });
    assert!(
        e.contains("0x4C: never taken\n") || e.ends_with("0x4C: never taken"),
        "{e}"
    );
    assert!(e.contains("0x4C: never taken at depth 0"), "{e}");
}

#[test]
fn coverage_control_conditional_never_taken_at_depth_7_only() {
    let e = gap(|p, _| p[0x4E].taken_in[7] = 0);
    assert_eq!(e.lines().count(), 2, "{e}");
    assert!(e.contains("0x4E: never taken at depth 7"), "{e}");
}

#[test]
fn coverage_control_conditional_never_not_taken_at_depth_0_only() {
    let e = gap(|p, _| p[0x0F].not_taken_in[0] = 0);
    assert_eq!(e.lines().count(), 2, "{e}");
    assert!(e.contains("0x0F: never not taken at depth 0"), "{e}");
}

#[test]
fn coverage_control_alias_return_is_checked_too() {
    let e = gap(|p, _| p[0x2F].taken_in[0] = 0);
    assert!(e.contains("0x2F: never taken at depth 0"), "{e}");
}

#[test]
fn coverage_control_flag_writer_never_zero() {
    let e = gap(|p, _| p[0x84].z_set = 0);
    assert!(e.contains("flag writer 0x84: Z=1 in 0 cases"), "{e}");
}

#[test]
fn coverage_control_inr_never_zero_even_without_z_changes() {
    // INR B (0x00): the check must not depend on having been seen changing Z.
    let e = gap(|p, _| {
        p[0x00].z_set = 0;
        p[0x00].z_changed = 0;
    });
    assert!(e.contains("flag writer 0x00"), "{e}");
}

#[test]
fn coverage_control_flag_writer_never_nonzero() {
    let e = gap(|p, _| p[0xFC].z_clear = 0);
    assert!(
        e.contains("flag writer 0xFC: Z=1 in 1 cases, Z=0 in 0"),
        "{e}"
    );
}

#[test]
fn coverage_control_always_zero_byte_must_not_show_nonzero() {
    let e = gap(|p, _| p[0xAF].z_clear = 1);
    assert!(e.contains("always-zero byte 0xAF"), "{e}");
    let e = gap(|p, _| p[0x97].z_set = 0);
    assert!(e.contains("always-zero byte 0x97"), "{e}");
}

#[test]
fn coverage_control_page_end_and_halted() {
    assert!(gap(|_, t| t.truncated = 0).contains("truncated"));
    assert!(gap(|_, t| t.halted = 255).contains("255 Halted"));
}

#[test]
fn coverage_control_every_stack_shape_is_required() {
    // Every depth is required, middle depths included.
    let e = gap(|p, _| p[0x56].not_taken_in[4] = 0);
    assert_eq!(e.lines().count(), 2, "{e}");
    assert!(e.contains("0x56: never not taken at depth 4"), "{e}");
    let e = gap(|p, _| p[0x5E].taken_in[2] = 0);
    assert!(e.contains("0x5E: never taken at depth 2"), "{e}");
}

#[test]
fn coverage_control_page_end_is_required() {
    // A 3-byte conditional must be seen both ways at PC 0x3FFD, not just anywhere at the end.
    let e = gap(|p, _| p[0x46].taken_pe[1] = 0);
    assert_eq!(e.lines().count(), 2, "{e}");
    assert!(e.contains("0x46: never taken at PC 0x3FFD"), "{e}");
    let e = gap(|p, _| p[0x40].not_taken_pe[1] = 0);
    assert!(e.contains("0x40: never not taken at PC 0x3FFD"), "{e}");
    // Other page-end PCs do not make up for it.
    let e = gap(|p, _| p[0x4A].taken_pe = [5, 0, 5, 5]);
    assert!(e.contains("0x4A: never taken at PC 0x3FFD"), "{e}");
    // A return needs some page-end PC, any of the four.
    let e = gap(|p, _| p[0x0F].not_taken_pe = [0; 4]);
    assert!(e.contains("0x0F: never not taken at a page-end PC"), "{e}");
    let (mut per_byte, totals) = complete_stats();
    per_byte[0x0F].taken_pe = [0, 0, 0, 1];
    assert_eq!(account_coverage(&per_byte, &totals), Ok(()));
}
