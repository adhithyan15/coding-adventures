//! Interrupted, incomplete, and repaired loads around a wrapped Baby fetch.
//!
//! This test deliberately uses literal machine words and state expectations.
//! It does not use the package's instruction encoder or derive its oracle from
//! either simulator implementation.

use manchester_baby_gatelevel::{BabyError, BabyState, ManchesterBabyGateLevel};
use manchester_baby_simulator::{BabyError as FunctionalBabyError, BabySimulator};

const fn initial_image() -> [u32; 32] {
    let mut store = [0; 32];
    store[0] = 0x001c; // indirect JMP 28
    store[28] = 0xffff_fffd; // low five bits select line 29
    store[29] = 0xffff_2000; // LDN source, negates to 0x0000_e000
    store[30] = 0x401d; // LDN 29
    store[31] = 0x601b; // original STO 27, replaced by STO 0
    store
}

const INITIAL: [u32; 32] = initial_image();
const PATCH: [u8; 8] = [0x00, 0x60, 0x00, 0x00, 0xef, 0xbe, 0xad, 0xde];

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct ExpectedTrace {
    before: u8,
    after: u8,
    instruction: u32,
    mnemonic: &'static str,
    description: &'static str,
}

const TRACE: [ExpectedTrace; 4] = [
    ExpectedTrace {
        before: 31,
        after: 29,
        instruction: 0x001c,
        mnemonic: "JMP 28",
        description: "JMP 28 @ line 0",
    },
    ExpectedTrace {
        before: 29,
        after: 30,
        instruction: 0x401d,
        mnemonic: "LDN 29",
        description: "LDN 29 @ line 30",
    },
    ExpectedTrace {
        before: 30,
        after: 31,
        instruction: 0x6000,
        mnemonic: "STO 0",
        description: "STO 0 @ line 31",
    },
    ExpectedTrace {
        before: 31,
        after: 0,
        instruction: 0xe000,
        mnemonic: "STP",
        description: "STP @ line 0",
    },
];

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct Snapshot {
    store: [u32; 32],
    accumulator: u32,
    ci: u8,
    halted: bool,
}

fn initial_state() -> Snapshot {
    Snapshot {
        store: INITIAL,
        accumulator: 0,
        ci: 31,
        halted: false,
    }
}

fn expected_state(retired: usize, patched: bool) -> Snapshot {
    let mut state = initial_state();
    if patched {
        state.store[31] = 0x6000;
    }
    if retired >= 1 {
        state.ci = 29;
    }
    if retired >= 2 {
        state.ci = 30;
        state.accumulator = 0xe000;
    }
    if retired >= 3 {
        state.ci = 31;
        state.store[0] = 0xe000;
    }
    if retired >= 4 {
        state.ci = 0;
        state.halted = true;
    }
    state
}

fn view(state: &BabyState) -> Snapshot {
    Snapshot {
        store: state.store,
        accumulator: state.accumulator,
        ci: state.ci,
        halted: state.halted,
    }
}

fn view_functional(state: &manchester_baby_simulator::BabyState) -> Snapshot {
    Snapshot {
        store: state.store,
        accumulator: state.accumulator,
        ci: state.ci,
        halted: state.halted,
    }
}

fn load_initial(machine: &mut ManchesterBabyGateLevel) {
    let bytes: Vec<u8> = INITIAL.iter().flat_map(|word| word.to_le_bytes()).collect();
    assert_eq!(machine.load(&bytes, 0), Ok(32));
}

fn assert_state(machine: &ManchesterBabyGateLevel, retired: usize, patched: bool, key: &str) {
    assert_eq!(
        view(&machine.get_state()),
        expected_state(retired, patched),
        "{key}"
    );
}

fn assert_traces(
    traces: &[manchester_baby_gatelevel::StepTrace],
    expected: &[ExpectedTrace],
    key: &str,
) {
    assert_eq!(traces.len(), expected.len(), "{key}: trace count");
    for (index, (actual, wanted)) in traces.iter().zip(expected).enumerate() {
        assert_eq!(
            actual.pc_before, wanted.before,
            "{key}: trace {index} pc_before"
        );
        assert_eq!(
            actual.pc_after, wanted.after,
            "{key}: trace {index} pc_after"
        );
        assert_eq!(
            actual.instruction, wanted.instruction,
            "{key}: trace {index} instruction"
        );
        assert_eq!(
            actual.mnemonic, wanted.mnemonic,
            "{key}: trace {index} mnemonic"
        );
        assert_eq!(
            actual.description, wanted.description,
            "{key}: trace {index} description"
        );
    }
}

fn assert_functional_traces(
    traces: &[manchester_baby_simulator::StepTrace],
    expected: &[ExpectedTrace],
    key: &str,
) {
    assert_eq!(
        traces.len(),
        expected.len(),
        "{key}: functional trace count"
    );
    for (index, (actual, wanted)) in traces.iter().zip(expected).enumerate() {
        assert_eq!(
            actual.pc_before, wanted.before,
            "{key}: functional trace {index} pc_before"
        );
        assert_eq!(
            actual.pc_after, wanted.after,
            "{key}: functional trace {index} pc_after"
        );
        assert_eq!(
            actual.instruction, wanted.instruction,
            "{key}: functional trace {index} instruction"
        );
        assert_eq!(
            actual.mnemonic, wanted.mnemonic,
            "{key}: functional trace {index} mnemonic"
        );
        assert_eq!(
            actual.description, wanted.description,
            "{key}: functional trace {index} description"
        );
    }
}

fn run_to(
    machine: &mut ManchesterBabyGateLevel,
    retired: &mut usize,
    target: usize,
    patched: bool,
    key: &str,
) {
    if target == *retired {
        return;
    }
    let delta = target - *retired;
    let result = machine.run(delta);
    if target == 4 {
        let result = result.expect("STP must be reached at the fourth retirement");
        assert_eq!(result.steps, delta, "{key}: completion step count");
        assert_eq!(
            view(&result.final_state),
            expected_state(4, true),
            "{key}: completion state"
        );
        assert_traces(&result.traces, &TRACE[*retired..4], key);
    } else {
        assert_eq!(
            result,
            Err(BabyError::MaxStepsExceeded { max_steps: delta }),
            "{key}: boundary error"
        );
        assert_state(machine, target, patched, key);
    }
    *retired = target;
}

fn run_functional_to(
    machine: &mut BabySimulator,
    retired: &mut usize,
    target: usize,
    patched: bool,
    key: &str,
) {
    if target == *retired {
        return;
    }
    let delta = target - *retired;
    let result = machine.run(delta);
    if target == 4 {
        let result = result.expect("functional STP must be reached at the fourth retirement");
        assert_eq!(
            result.steps, delta,
            "{key}: functional completion step count"
        );
        assert_eq!(
            view_functional(&result.final_state),
            expected_state(4, true),
            "{key}: functional completion state"
        );
        assert_functional_traces(&result.traces, &TRACE[*retired..4], key);
    } else {
        assert!(
            matches!(result, Err(FunctionalBabyError::MaxStepsExceeded { max_steps }) if max_steps == delta),
            "{key}: functional boundary error"
        );
        assert_eq!(
            view_functional(&machine.get_state()),
            expected_state(target, patched),
            "{key}: functional committed prefix"
        );
    }
    *retired = target;
}

#[test]
fn incomplete_patch_and_interrupted_runs_preserve_committed_prefix_then_replay_exactly() {
    // Independent uninterrupted executions check the literal trace records.
    let mut full = ManchesterBabyGateLevel::new();
    load_initial(&mut full);
    assert_eq!(full.load(&PATCH, 31), Ok(1));
    let complete = full.run(4).unwrap();
    assert_traces(&complete.traces, &TRACE, "uninterrupted reference");
    assert_eq!(
        view(&complete.final_state),
        expected_state(4, true),
        "uninterrupted state"
    );
    let mut full_functional = BabySimulator::new();
    let initial_bytes: Vec<u8> = INITIAL.iter().flat_map(|word| word.to_le_bytes()).collect();
    assert_eq!(full_functional.load(&initial_bytes, 0), Ok(32));
    assert_eq!(full_functional.load(&PATCH, 31), Ok(1));
    let functional_complete = full_functional.run(4).unwrap();
    assert_functional_traces(
        &functional_complete.traces,
        &TRACE,
        "functional uninterrupted reference",
    );
    assert_eq!(
        view_functional(&functional_complete.final_state),
        expected_state(4, true)
    );

    // Both mandatory boundaries, all optional-cut masks, all nonempty
    // incomplete prefixes, and both zero-budget/load orderings: 48 schedules.
    let mut schedules = 0;
    for mandatory in [1usize, 2] {
        for mask in 0u8..4 {
            for prefix_len in 1usize..=3 {
                for load_first in [false, true] {
                    let key = format!("mandatory={mandatory},mask={mask},prefix={prefix_len},load_first={load_first}");
                    let mut machine = ManchesterBabyGateLevel::new();
                    load_initial(&mut machine);
                    let mut functional = BabySimulator::new();
                    let initial_bytes: Vec<u8> =
                        INITIAL.iter().flat_map(|word| word.to_le_bytes()).collect();
                    assert_eq!(functional.load(&initial_bytes, 0), Ok(32));
                    let mut selected = vec![mandatory];
                    let other_cuts: Vec<usize> = (1..=3).filter(|cut| *cut != mandatory).collect();
                    for (bit, cut) in other_cuts.iter().enumerate() {
                        if mask & (1 << bit) != 0 {
                            selected.push(*cut);
                        }
                    }
                    selected.sort_unstable();
                    let mut retired = 0;
                    let mut functional_retired = 0;
                    for cut in selected.iter().copied().filter(|cut| *cut <= mandatory) {
                        run_to(&mut machine, &mut retired, cut, false, &key);
                        run_functional_to(
                            &mut functional,
                            &mut functional_retired,
                            cut,
                            false,
                            &key,
                        );
                    }
                    assert_eq!(
                        view_functional(&functional.get_state()),
                        expected_state(mandatory, false),
                        "{key}: functional mandatory prefix"
                    );

                    let before_incomplete = machine.get_state();
                    let functional_before_incomplete = functional.get_state();
                    let prefix = &PATCH[..prefix_len];
                    if load_first {
                        assert_eq!(machine.load(prefix, 31), Ok(0), "{key}: incomplete load");
                        assert_eq!(
                            functional.load(prefix, 31),
                            Ok(0),
                            "{key}: functional incomplete load"
                        );
                        assert_eq!(
                            machine.get_state(),
                            before_incomplete,
                            "{key}: incomplete load mutated state"
                        );
                        assert_eq!(
                            functional.get_state(),
                            functional_before_incomplete,
                            "{key}: functional incomplete load mutated state"
                        );
                        assert_eq!(
                            machine.run(0),
                            Err(BabyError::MaxStepsExceeded { max_steps: 0 }),
                            "{key}: zero run"
                        );
                        assert!(
                            matches!(
                                functional.run(0),
                                Err(FunctionalBabyError::MaxStepsExceeded { max_steps: 0 })
                            ),
                            "{key}: functional zero run"
                        );
                    } else {
                        assert_eq!(
                            machine.run(0),
                            Err(BabyError::MaxStepsExceeded { max_steps: 0 }),
                            "{key}: zero run"
                        );
                        assert!(
                            matches!(
                                functional.run(0),
                                Err(FunctionalBabyError::MaxStepsExceeded { max_steps: 0 })
                            ),
                            "{key}: functional zero run"
                        );
                        assert_eq!(machine.load(prefix, 31), Ok(0), "{key}: incomplete load");
                        assert_eq!(
                            functional.load(prefix, 31),
                            Ok(0),
                            "{key}: functional incomplete load"
                        );
                        assert_eq!(
                            machine.get_state(),
                            before_incomplete,
                            "{key}: incomplete load mutated state"
                        );
                        assert_eq!(
                            functional.get_state(),
                            functional_before_incomplete,
                            "{key}: functional incomplete load mutated state"
                        );
                    }
                    assert_eq!(
                        view(&machine.get_state()),
                        expected_state(mandatory, false),
                        "{key}: mandatory prefix"
                    );

                    assert_eq!(machine.load(&PATCH, 31), Ok(1), "{key}: complete repair");
                    assert_eq!(
                        functional.load(&PATCH, 31),
                        Ok(1),
                        "{key}: functional complete repair"
                    );
                    assert_state(&machine, mandatory, true, &key);
                    assert_eq!(
                        view_functional(&functional.get_state()),
                        expected_state(mandatory, true),
                        "{key}: functional repair state"
                    );
                    assert_eq!(
                        machine.get_state().store[0],
                        expected_state(mandatory, true).store[0],
                        "{key}: poison did not spill"
                    );

                    for cut in selected.iter().copied().filter(|cut| *cut > mandatory) {
                        run_to(&mut machine, &mut retired, cut, true, &key);
                        run_functional_to(
                            &mut functional,
                            &mut functional_retired,
                            cut,
                            true,
                            &key,
                        );
                    }
                    run_to(&mut machine, &mut retired, 4, true, &key);
                    run_functional_to(&mut functional, &mut functional_retired, 4, true, &key);
                    assert_eq!(
                        machine.get_state(),
                        complete.final_state,
                        "{key}: final replay differs from independent run"
                    );
                    assert_eq!(
                        functional.get_state(),
                        functional_complete.final_state,
                        "{key}: functional replay differs from independent run"
                    );
                    schedules += 1;
                }
            }
        }
    }
    assert_eq!(schedules, 48);
}

#[test]
fn incomplete_load_and_stale_instruction_controls_are_discriminating() {
    let mut machine = ManchesterBabyGateLevel::new();
    load_initial(&mut machine);
    let mut functional = BabySimulator::new();
    let initial_bytes: Vec<u8> = INITIAL.iter().flat_map(|word| word.to_le_bytes()).collect();
    assert_eq!(functional.load(&initial_bytes, 0), Ok(32));
    assert_eq!(
        machine.run(1),
        Err(BabyError::MaxStepsExceeded { max_steps: 1 })
    );
    assert!(matches!(
        functional.run(1),
        Err(FunctionalBabyError::MaxStepsExceeded { max_steps: 1 })
    ));
    assert_eq!(machine.load(&PATCH[..1], 31), Ok(0));
    assert_eq!(functional.load(&PATCH[..1], 31), Ok(0));
    assert_eq!(
        machine.get_state().store[31],
        0x601b,
        "incomplete input must not replace the line"
    );
    assert_eq!(
        functional.get_state().store[31],
        0x601b,
        "functional incomplete input must not replace the line"
    );
    assert_eq!(
        machine.get_state().store[0],
        0x001c,
        "poison must not spill to wrapped line zero"
    );
    assert_eq!(machine.load(&PATCH, 31), Ok(1));
    assert_eq!(functional.load(&PATCH, 31), Ok(1));
    let result = machine.run(3).unwrap();
    let functional_result = functional.run(3).unwrap();
    assert_traces(&result.traces, &TRACE[1..], "repaired continuation");
    assert_functional_traces(
        &functional_result.traces,
        &TRACE[1..],
        "functional repaired continuation",
    );
    assert_eq!(result.final_state.store[0], 0xe000);
    assert_eq!(functional_result.final_state.store[0], 0xe000);

    // A stale fetch can retain the same final state, so the trace oracle must
    // distinguish it explicitly rather than relying on final-state equality.
    let mut stale = TRACE[0];
    stale.after = 30;
    let mut observed = TRACE;
    observed[0] = stale;
    assert_ne!(
        observed, TRACE,
        "stale target control must differ from literal trace"
    );
    assert_eq!(
        TRACE[0].after, 29,
        "indirect JMP 28 must fetch line 29 next"
    );
}
