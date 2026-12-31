use edsac_gatelevel::EdsacGateLevel;
use edsac_simulator::{EdsacError, EdsacSimulator, EdsacState, Length, Opcode, StepTrace};

const SCRS: [usize; 3] = [17, 1022, 1023];
const ACCUMULATORS: [u128; 4] = [0, (1_u128 << 70) - 1, 1_u128 << 70, (1_u128 << 71) - 1];

#[derive(Clone, Copy, Debug)]
struct Case {
    opcode: Opcode,
    scr: usize,
    target: usize,
    accumulator: u128,
}

impl Case {
    fn opcode_code(self) -> u8 {
        match self.opcode {
            Opcode::E => 3,
            Opcode::G => 27,
            _ => unreachable!("only E/G"),
        }
    }
    fn instruction(self) -> u32 {
        (u32::from(self.opcode_code()) << 12) | ((self.target as u32) << 1)
    }
    fn key(self) -> String {
        format!(
            "{:?}@{}->{}:acc={:018x}",
            self.opcode, self.scr, self.target, self.accumulator
        )
    }
    fn takes(self) -> bool {
        let negative = self.accumulator >= (1_u128 << 70);
        match self.opcode {
            Opcode::E => !negative,
            Opcode::G => negative,
            _ => unreachable!("only E/G"),
        }
    }
}

fn cases() -> Vec<Case> {
    let mut rows = Vec::with_capacity(48);
    for opcode in [Opcode::E, Opcode::G] {
        for scr in SCRS {
            for target in [0, scr] {
                for accumulator in ACCUMULATORS {
                    rows.push(Case {
                        opcode,
                        scr,
                        target,
                        accumulator,
                    });
                }
            }
        }
    }
    rows
}

fn tank_digits(value: u128) -> [u16; 5] {
    let shifted = value << 4;
    std::array::from_fn(|index| ((shifted >> ((4 - index) * 15)) & 0x7fff) as u16)
}

fn short_operand(raw: u32) -> [u16; 3] {
    let value = raw & 0x1ffff;
    [(value >> 2) as u16, ((value << 13) & 0x6000) as u16, 0]
}

fn initial_frame(case: Case) -> EdsacState {
    let mut memory = Box::new([0_u32; 1024]);
    for (address, cell) in memory.iter_mut().enumerate() {
        *cell = if address.is_multiple_of(2) {
            0x20020 + address as u32
        } else {
            0x1100 + address as u32
        };
    }
    memory[case.scr] = case.instruction();
    EdsacState {
        memory,
        scr: case.scr,
        order_tank: 0x2aaa,
        accumulator: tank_digits(case.accumulator),
        multiplier: [0x1234, 0x2345, 0x3400],
        multiplicand: [0x4567, 0x1234, 0x2400],
        multiplicand_length: Length::Long,
        input: vec![0x11, 0x12, 0x13],
        input_cursor: 1,
        output: vec![0x1a, 0x1b],
        last_output: 0x1b,
        halted: false,
        loaded_origin: case.scr,
        loaded_words: 1,
    }
}

fn expected_trace(case: Case, pc_after: usize) -> StepTrace {
    let mnemonic = match case.opcode {
        Opcode::E => "E",
        Opcode::G => "G",
        _ => unreachable!("only E/G"),
    };
    StepTrace {
        pc_before: case.scr,
        pc_after,
        instruction: case.instruction(),
        opcode: case.opcode,
        address: case.target,
        length: Length::Short,
        mnemonic: mnemonic.to_owned(),
        description: format!("{mnemonic} {}F", case.target),
        io_code: None,
    }
}

fn expected_retired_frame(initial: &EdsacState, case: Case, pc_after: usize) -> EdsacState {
    let mut expected = initial.clone();
    expected.scr = pc_after;
    expected.order_tank = case.instruction();
    expected.multiplicand = short_operand(initial.memory[case.target]);
    expected.multiplicand_length = Length::Short;
    expected
}

fn first_frame_difference(actual: &EdsacState, expected: &EdsacState) -> Option<&'static str> {
    for index in 0..1024 {
        if actual.memory[index] != expected.memory[index] {
            return Some("memory");
        }
    }
    if actual.scr != expected.scr {
        return Some("scr");
    }
    if actual.order_tank != expected.order_tank {
        return Some("order_tank");
    }
    if actual.accumulator != expected.accumulator {
        return Some("accumulator");
    }
    if actual.multiplier != expected.multiplier {
        return Some("multiplier");
    }
    if actual.multiplicand != expected.multiplicand {
        return Some("multiplicand");
    }
    if actual.multiplicand_length != expected.multiplicand_length {
        return Some("multiplicand_length");
    }
    if actual.input != expected.input {
        return Some("input");
    }
    if actual.input_cursor != expected.input_cursor {
        return Some("input_cursor");
    }
    if actual.output != expected.output {
        return Some("output");
    }
    if actual.last_output != expected.last_output {
        return Some("last_output");
    }
    if actual.halted != expected.halted {
        return Some("halted");
    }
    if actual.loaded_origin != expected.loaded_origin {
        return Some("loaded_origin");
    }
    if actual.loaded_words != expected.loaded_words {
        return Some("loaded_words");
    }
    None
}

fn first_trace_difference(actual: &StepTrace, expected: &StepTrace) -> Option<&'static str> {
    if actual.pc_before != expected.pc_before {
        return Some("trace.pc_before");
    }
    if actual.pc_after != expected.pc_after {
        return Some("trace.pc_after");
    }
    if actual.instruction != expected.instruction {
        return Some("trace.instruction");
    }
    if actual.opcode != expected.opcode {
        return Some("trace.opcode");
    }
    if actual.address != expected.address {
        return Some("trace.address");
    }
    if actual.length != expected.length {
        return Some("trace.length");
    }
    if actual.mnemonic != expected.mnemonic {
        return Some("trace.mnemonic");
    }
    if actual.description != expected.description {
        return Some("trace.description");
    }
    if actual.io_code != expected.io_code {
        return Some("trace.io_code");
    }
    None
}

fn first_observation_difference(
    actual_result: &Result<StepTrace, EdsacError>,
    actual_state: &EdsacState,
    expected_result: &Result<StepTrace, EdsacError>,
    expected_state: &EdsacState,
) -> Option<&'static str> {
    match (actual_result, expected_result) {
        (Ok(actual), Ok(expected)) => {
            if let Some(field) = first_trace_difference(actual, expected) {
                return Some(field);
            }
        }
        (Err(actual), Err(expected)) => {
            if actual != expected {
                return Some("error");
            }
        }
        _ => return Some("result_kind"),
    }
    first_frame_difference(actual_state, expected_state)
}

fn assert_observation(
    case: Case,
    action: &str,
    actual_result: &Result<StepTrace, EdsacError>,
    actual_state: &EdsacState,
    expected_result: &Result<StepTrace, EdsacError>,
    expected_state: &EdsacState,
) {
    assert_eq!(
        first_observation_difference(actual_result, actual_state, expected_result, expected_state),
        None,
        "{action}: replay={} first differing field",
        case.key()
    );
}

#[test]
fn paired_eg_retirement_and_next_fetch_match_literal_full_frames() {
    let mut counts = [0_usize; 5]; // taken, fall-through, overflow, repeated self, outside fetch
    for case in cases() {
        let initial = initial_frame(case);
        let (expected_first, expected_first_frame) = if case.takes() {
            counts[0] += 1;
            (
                Ok(expected_trace(case, case.target)),
                expected_retired_frame(&initial, case, case.target),
            )
        } else if case.scr == 1023 {
            counts[2] += 1;
            (Err(EdsacError::SequenceControlOverflow), initial.clone())
        } else {
            counts[1] += 1;
            (
                Ok(expected_trace(case, case.scr + 1)),
                expected_retired_frame(&initial, case, case.scr + 1),
            )
        };

        let mut functional = EdsacSimulator::new();
        let mut gate = EdsacGateLevel::new();
        functional.restore(&initial).unwrap();
        gate.restore(&initial).unwrap();
        assert_eq!(
            first_frame_difference(&functional.state(), &initial),
            None,
            "pre-step functional {}",
            case.key()
        );
        assert_eq!(
            first_frame_difference(&gate.state(), &initial),
            None,
            "pre-step gate {}",
            case.key()
        );
        let functional_result = functional.step();
        let gate_result = gate.step();
        assert_observation(
            case,
            "first functional step",
            &functional_result,
            &functional.state(),
            &expected_first,
            &expected_first_frame,
        );
        assert_observation(
            case,
            "first gate step",
            &gate_result,
            &gate.state(),
            &expected_first,
            &expected_first_frame,
        );
        assert_eq!(
            functional.state(),
            gate.state(),
            "paired first frames {}",
            case.key()
        );

        if expected_first.is_ok() {
            let post_first = expected_first_frame;
            let expected_next = if case.takes() && case.target == case.scr {
                counts[3] += 1;
                Ok(expected_trace(case, case.scr))
            } else {
                counts[4] += 1;
                Err(EdsacError::FetchOutsideProgram {
                    scr: post_first.scr,
                    origin: case.scr,
                    words: 1,
                })
            };
            let functional_next = functional.step();
            let gate_next = gate.step();
            assert_observation(
                case,
                "next functional step",
                &functional_next,
                &functional.state(),
                &expected_next,
                &post_first,
            );
            assert_observation(
                case,
                "next gate step",
                &gate_next,
                &gate.state(),
                &expected_next,
                &post_first,
            );
            assert_eq!(
                functional.state(),
                gate.state(),
                "paired next frames {}",
                case.key()
            );
        }
    }
    assert_eq!(counts, [24, 16, 8, 12, 28]);
}

#[test]
fn shared_comparator_rejects_rollback_leak_and_false_terminal_overflow() {
    let rollback = Case {
        opcode: Opcode::E,
        scr: 1023,
        target: 0,
        accumulator: 1_u128 << 70,
    };
    let initial = initial_frame(rollback);
    let expected_error = Err(EdsacError::SequenceControlOverflow);
    let mut leaked_order = initial.clone();
    leaked_order.order_tank = rollback.instruction();
    assert_eq!(
        first_observation_difference(&expected_error, &leaked_order, &expected_error, &initial),
        Some("order_tank"),
        "rollback replay={}",
        rollback.key(),
    );

    let taken = Case {
        opcode: Opcode::E,
        scr: 1023,
        target: 0,
        accumulator: 0,
    };
    let taken_initial = initial_frame(taken);
    let expected_result = Ok(expected_trace(taken, 0));
    let expected_frame = expected_retired_frame(&taken_initial, taken, 0);
    let mutant_result = Err(EdsacError::SequenceControlOverflow);
    assert_eq!(
        first_observation_difference(
            &mutant_result,
            &expected_frame,
            &expected_result,
            &expected_frame
        ),
        Some("result_kind"),
        "terminal transfer replay={}",
        taken.key(),
    );
    assert_eq!(
        expected_frame.scr,
        0,
        "terminal transfer frame replay={}",
        taken.key()
    );
}
