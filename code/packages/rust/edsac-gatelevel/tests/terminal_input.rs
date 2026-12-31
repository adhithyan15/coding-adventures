//! Terminal input exhaustion, refill, and sequence-control overflow at the
//! public machine boundary. Expected frames are built from literals rather
//! than from either simulator's output.

use edsac_gatelevel::EdsacGateLevel;
use edsac_simulator::{
    EdsacError, EdsacSimulator, EdsacState, Length, Opcode, StepTrace, MEMORY_CELLS,
};

const FIRST_PC: usize = 1_022;
const TERMINAL_PC: usize = 1_023;
const CASES_PER_ENGINE: usize = 96;
const INPUT_BASES: [(usize, u32); 3] = [(100, 0x34560), (100, 0x14560), (101, 0x14560)];

#[derive(Clone, Copy, Debug)]
struct Case {
    code: u8,
    address: usize,
    base: u32,
}

impl Case {
    fn destination_before(self) -> u32 {
        self.base + (31 - u32::from(self.code))
    }

    fn raw_order(self) -> u32 {
        0x8000 + 2 * self.address as u32
    }

    fn refill_code(self) -> u8 {
        31 - self.code
    }

    fn key(self) -> String {
        format!(
            "I@{}:code={:02x}:base={:05x}",
            self.address, self.code, self.base
        )
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
enum Outcome {
    Step(StepTrace),
    Error(EdsacError),
    RunReturnedSuccess,
    LifecycleChange,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
struct Counts {
    first_step_successes: usize,
    run_input_exhaustions: usize,
    step_input_exhaustions: usize,
    terminal_overflows: usize,
}

fn sentinel_word(address: usize) -> u32 {
    let mask = if address.is_multiple_of(2) {
        0x3ffff
    } else {
        0x1ffff
    };
    ((address as u32 * 0x131 + 0x1234) & mask) | 1
}

fn initial_frame(case: Case) -> EdsacState {
    let mut memory = Box::new([0; MEMORY_CELLS]);
    for (address, word) in memory.iter_mut().enumerate() {
        *word = sentinel_word(address);
    }
    memory[FIRST_PC] = case.raw_order();
    memory[TERMINAL_PC] = case.raw_order();
    memory[case.address] = case.destination_before();

    EdsacState {
        memory,
        scr: FIRST_PC,
        order_tank: 0x4321,
        accumulator: [0x1234, 0x2345, 0x3456, 0x4567, 0x5670],
        multiplier: [0x1111, 0x2222, 0x3400],
        multiplicand: [0x2aaa, 0x1555, 0x4000],
        multiplicand_length: Length::Long,
        input: vec![case.code],
        input_cursor: 0,
        output: vec![3, 7],
        last_output: 7,
        halted: false,
        loaded_origin: FIRST_PC,
        loaded_words: 2,
    }
}

fn split_short_operand(pre_write_word: u32) -> [u16; 3] {
    // The 17-bit short operand occupies the high end of the 35-bit tank.
    // Three 15-bit digits expose it as a 45-bit packed value; the low ten
    // physical padding bits stay zero.
    let packed = u64::from(pre_write_word & 0x1ffff) << 28;
    [
        ((packed >> 30) & 0x7fff) as u16,
        ((packed >> 15) & 0x7fff) as u16,
        (packed & 0x7fff) as u16,
    ]
}

fn after_first_input(case: Case, initial: &EdsacState) -> (EdsacState, StepTrace) {
    let mut expected = initial.clone();
    expected.memory[case.address] = case.base + u32::from(case.code);
    expected.scr = TERMINAL_PC;
    expected.order_tank = case.raw_order();
    expected.multiplicand = split_short_operand(case.destination_before());
    expected.multiplicand_length = Length::Short;
    expected.input_cursor = 1;

    let trace = StepTrace {
        pc_before: FIRST_PC,
        pc_after: TERMINAL_PC,
        instruction: case.raw_order(),
        opcode: Opcode::I,
        address: case.address,
        length: Length::Short,
        mnemonic: "I".to_string(),
        description: format!("I {}F", case.address),
        io_code: Some(case.code),
    };
    (expected, trace)
}

fn after_refill(case: Case, after_first: &EdsacState) -> EdsacState {
    let mut expected = after_first.clone();
    expected.input = vec![case.refill_code()];
    expected.input_cursor = 0;
    expected
}

fn frame_difference(expected: &EdsacState, observed: &EdsacState) -> Option<String> {
    if expected.memory.as_ref() != observed.memory.as_ref() {
        let address = expected
            .memory
            .iter()
            .zip(observed.memory.iter())
            .position(|(left, right)| left != right)
            .expect("different arrays have a differing cell");
        return Some(format!("memory[{address}]"));
    }
    if expected.scr != observed.scr {
        return Some("scr".to_string());
    }
    if expected.order_tank != observed.order_tank {
        return Some("order_tank".to_string());
    }
    if expected.accumulator != observed.accumulator {
        return Some("accumulator".to_string());
    }
    if expected.multiplier != observed.multiplier {
        return Some("multiplier".to_string());
    }
    if expected.multiplicand != observed.multiplicand {
        return Some("multiplicand".to_string());
    }
    if expected.multiplicand_length != observed.multiplicand_length {
        return Some("multiplicand_length".to_string());
    }
    if expected.input != observed.input {
        return Some("input".to_string());
    }
    if expected.input_cursor != observed.input_cursor {
        return Some("input_cursor".to_string());
    }
    if expected.output != observed.output {
        return Some("output".to_string());
    }
    if expected.last_output != observed.last_output {
        return Some("last_output".to_string());
    }
    if expected.halted != observed.halted {
        return Some("halted".to_string());
    }
    if expected.loaded_origin != observed.loaded_origin {
        return Some("loaded_origin".to_string());
    }
    if expected.loaded_words != observed.loaded_words {
        return Some("loaded_words".to_string());
    }
    None
}

fn trace_difference(expected: &StepTrace, observed: &StepTrace) -> Option<String> {
    if expected.pc_before != observed.pc_before {
        return Some("pc_before".to_string());
    }
    if expected.pc_after != observed.pc_after {
        return Some("pc_after".to_string());
    }
    if expected.instruction != observed.instruction {
        return Some("instruction".to_string());
    }
    if expected.opcode != observed.opcode {
        return Some("opcode".to_string());
    }
    if expected.address != observed.address {
        return Some("address".to_string());
    }
    if expected.length != observed.length {
        return Some("length".to_string());
    }
    if expected.mnemonic != observed.mnemonic {
        return Some("mnemonic".to_string());
    }
    if expected.description != observed.description {
        return Some("description".to_string());
    }
    if expected.io_code != observed.io_code {
        return Some("io_code".to_string());
    }
    None
}

fn observation_difference(
    expected_outcome: &Outcome,
    expected_frame: &EdsacState,
    observed_outcome: &Outcome,
    observed_frame: &EdsacState,
) -> Option<String> {
    match (expected_outcome, observed_outcome) {
        (Outcome::Step(expected), Outcome::Step(observed)) => {
            if let Some(field) = trace_difference(expected, observed) {
                return Some(field);
            }
        }
        (Outcome::Error(expected), Outcome::Error(observed)) if expected == observed => {}
        (Outcome::Error(_), Outcome::Error(_)) => return Some("error_value".to_string()),
        (left, right) if std::mem::discriminant(left) != std::mem::discriminant(right) => {
            return Some("result_kind".to_string());
        }
        _ => {}
    }
    frame_difference(expected_frame, observed_frame)
}

fn step_outcome(result: Result<StepTrace, EdsacError>) -> Outcome {
    match result {
        Ok(trace) => Outcome::Step(trace),
        Err(error) => Outcome::Error(error),
    }
}

fn run_outcome(result: Result<edsac_simulator::ExecutionResult, EdsacError>) -> Outcome {
    match result {
        Ok(_) => Outcome::RunReturnedSuccess,
        Err(error) => Outcome::Error(error),
    }
}

#[track_caller]
fn assert_observation(
    key: &str,
    expected_outcome: &Outcome,
    expected_frame: &EdsacState,
    observed_outcome: &Outcome,
    observed_frame: &EdsacState,
) {
    if let Some(field) = observation_difference(
        expected_outcome,
        expected_frame,
        observed_outcome,
        observed_frame,
    ) {
        panic!(
            "{key}: first differing field/action {field}: expected {expected_outcome:?}, observed {observed_outcome:?}"
        );
    }
}

#[test]
fn paired_terminal_input_exhaustion_refill_matrix_matches_literal_frames_for_96_cases() {
    let mut functional_counts = Counts::default();
    let mut gate_counts = Counts::default();

    for (address, base) in INPUT_BASES {
        for code in 0..=31 {
            let case = Case {
                code,
                address,
                base,
            };
            assert_ne!(case.code, case.refill_code(), "{}", case.key());
            let initial = initial_frame(case);
            let (after_first, expected_trace) = after_first_input(case, &initial);

            let mut functional = EdsacSimulator::new();
            let mut gate = EdsacGateLevel::new();
            functional.restore(&initial).unwrap();
            gate.restore(&initial).unwrap();
            assert_eq!(
                functional.state(),
                initial,
                "{} initial functional",
                case.key()
            );
            assert_eq!(gate.state(), initial, "{} initial gate", case.key());

            let expected_run = Outcome::Error(EdsacError::InputExhausted);
            let functional_run = run_outcome(functional.run(2));
            let gate_run = run_outcome(gate.run(2));
            assert_observation(
                &format!("{} run(2) functional", case.key()),
                &expected_run,
                &initial,
                &functional_run,
                &functional.state(),
            );
            assert_observation(
                &format!("{} run(2) gate", case.key()),
                &expected_run,
                &initial,
                &gate_run,
                &gate.state(),
            );
            assert_eq!(functional_run, gate_run, "{} run outcome", case.key());
            assert_eq!(functional.state(), gate.state(), "{} run frame", case.key());
            functional_counts.run_input_exhaustions += 1;
            gate_counts.run_input_exhaustions += 1;

            let expected_first = Outcome::Step(expected_trace.clone());
            let functional_first = step_outcome(functional.step());
            let gate_first = step_outcome(gate.step());
            assert_observation(
                &format!("{} first I functional", case.key()),
                &expected_first,
                &after_first,
                &functional_first,
                &functional.state(),
            );
            assert_observation(
                &format!("{} first I gate", case.key()),
                &expected_first,
                &after_first,
                &gate_first,
                &gate.state(),
            );
            assert_eq!(functional_first, gate_first, "{} first I trace", case.key());
            assert_eq!(
                functional.state(),
                gate.state(),
                "{} first I frame",
                case.key()
            );
            functional_counts.first_step_successes += 1;
            gate_counts.first_step_successes += 1;

            let expected_exhaustion = Outcome::Error(EdsacError::InputExhausted);
            let functional_exhaustion = step_outcome(functional.step());
            let gate_exhaustion = step_outcome(gate.step());
            assert_observation(
                &format!("{} empty terminal I functional", case.key()),
                &expected_exhaustion,
                &after_first,
                &functional_exhaustion,
                &functional.state(),
            );
            assert_observation(
                &format!("{} empty terminal I gate", case.key()),
                &expected_exhaustion,
                &after_first,
                &gate_exhaustion,
                &gate.state(),
            );
            assert_eq!(
                functional_exhaustion,
                gate_exhaustion,
                "{} exhausted trace",
                case.key()
            );
            assert_eq!(
                functional.state(),
                gate.state(),
                "{} exhausted frame",
                case.key()
            );
            functional_counts.step_input_exhaustions += 1;
            gate_counts.step_input_exhaustions += 1;

            let expected_refill = after_refill(case, &after_first);
            functional.set_input(&[case.refill_code()]).unwrap();
            gate.set_input(&[case.refill_code()]).unwrap();
            assert_observation(
                &format!("{} refill functional", case.key()),
                &Outcome::LifecycleChange,
                &expected_refill,
                &Outcome::LifecycleChange,
                &functional.state(),
            );
            assert_observation(
                &format!("{} refill gate", case.key()),
                &Outcome::LifecycleChange,
                &expected_refill,
                &Outcome::LifecycleChange,
                &gate.state(),
            );
            assert_eq!(
                functional.state(),
                gate.state(),
                "{} refill frame",
                case.key()
            );

            let expected_overflow = Outcome::Error(EdsacError::SequenceControlOverflow);
            let functional_overflow = step_outcome(functional.step());
            let gate_overflow = step_outcome(gate.step());
            assert_observation(
                &format!("{} terminal overflow functional", case.key()),
                &expected_overflow,
                &expected_refill,
                &functional_overflow,
                &functional.state(),
            );
            assert_observation(
                &format!("{} terminal overflow gate", case.key()),
                &expected_overflow,
                &expected_refill,
                &gate_overflow,
                &gate.state(),
            );
            assert_eq!(
                functional_overflow,
                gate_overflow,
                "{} overflow result",
                case.key()
            );
            assert_eq!(
                functional.state(),
                gate.state(),
                "{} overflow frame",
                case.key()
            );
            functional_counts.terminal_overflows += 1;
            gate_counts.terminal_overflows += 1;
        }
    }

    assert_eq!(functional_counts.first_step_successes, CASES_PER_ENGINE);
    assert_eq!(functional_counts.run_input_exhaustions, CASES_PER_ENGINE);
    assert_eq!(functional_counts.step_input_exhaustions, CASES_PER_ENGINE);
    assert_eq!(functional_counts.terminal_overflows, CASES_PER_ENGINE);
    assert_eq!(gate_counts, functional_counts);
}

#[test]
fn terminal_input_negative_controls_localize_cursor_store_priority_and_sandwich() {
    let case = Case {
        code: 9,
        address: 100,
        base: 0x34560,
    };
    let initial = initial_frame(case);
    let (after_first, trace) = after_first_input(case, &initial);
    let success = Outcome::Step(trace);
    let terminal_error = Outcome::Error(EdsacError::SequenceControlOverflow);
    let exhausted_error = Outcome::Error(EdsacError::InputExhausted);

    let expected_refill = after_refill(case, &after_first);
    let mut leaked_cursor = expected_refill.clone();
    leaked_cursor.input_cursor = 1;
    assert_eq!(
        observation_difference(
            &terminal_error,
            &expected_refill,
            &terminal_error,
            &leaked_cursor
        )
        .as_deref(),
        Some("input_cursor"),
        "{} terminal cursor mutant",
        case.key()
    );

    let mut leaked_run_write = initial.clone();
    leaked_run_write.memory[case.address] = after_first.memory[case.address];
    assert_eq!(
        observation_difference(
            &exhausted_error,
            &initial,
            &exhausted_error,
            &leaked_run_write,
        )
        .as_deref(),
        Some("memory[100]"),
        "{} run-write mutant",
        case.key()
    );

    let mut leaked_refill_write = expected_refill.clone();
    leaked_refill_write.memory[case.address] = case.base + u32::from(case.refill_code());
    assert_ne!(
        expected_refill.memory[case.address],
        leaked_refill_write.memory[case.address],
        "{} refill code must discriminate its write",
        case.key()
    );
    assert_eq!(
        observation_difference(
            &terminal_error,
            &expected_refill,
            &terminal_error,
            &leaked_refill_write,
        )
        .as_deref(),
        Some("memory[100]"),
        "{} terminal refill-write mutant",
        case.key()
    );

    assert_eq!(
        observation_difference(
            &exhausted_error,
            &after_first,
            &terminal_error,
            &after_first
        )
        .as_deref(),
        Some("error_value"),
        "{} error-priority mutant",
        case.key()
    );

    let mut dropped_sandwich = after_first.clone();
    dropped_sandwich.memory[case.address] &= !0x20000;
    assert_ne!(after_first.memory[case.address] & 0x20000, 0);
    assert_eq!(
        observation_difference(&success, &after_first, &success, &dropped_sandwich).as_deref(),
        Some("memory[100]"),
        "{} even sandwich mutant",
        case.key()
    );
}
