use edsac_gatelevel::EdsacGateLevel;
use edsac_simulator::{EdsacSimulator, EdsacState, Length, Opcode, StepTrace, MEMORY_CELLS};

const O_101: u32 = 0x90ca;
const EVEN_SET_F_102: u32 = 0x110cc;
const EVEN_CLEAR_F_102: u32 = 0x110cc;
const ODD_F_103: u32 = 0x110ce;
const OUTPUT_FIELD: u32 = 0x1f000;

#[derive(Clone, Copy, Debug)]
struct Destination {
    address: usize,
    initial: u32,
    instruction: u32,
}

fn destinations() -> [Destination; 3] {
    [
        Destination {
            address: 102,
            initial: 0x2a005,
            instruction: EVEN_SET_F_102,
        },
        Destination {
            address: 102,
            initial: 0x0a005,
            instruction: EVEN_CLEAR_F_102,
        },
        Destination {
            address: 103,
            initial: 0x0a005,
            instruction: ODD_F_103,
        },
    ]
}

fn expected_initial(code: u8, destination: Destination) -> EdsacState {
    let mut memory = Box::new([0_u32; MEMORY_CELLS]);
    memory[0] = O_101;
    memory[1] = destination.instruction;
    memory[101] = u32::from(code) << 12;
    memory[destination.address] = destination.initial;
    EdsacState {
        memory,
        scr: 0,
        order_tank: 0,
        accumulator: [0; 5],
        multiplier: [0; 3],
        multiplicand: [0; 3],
        multiplicand_length: Length::Short,
        input: Vec::new(),
        input_cursor: 0,
        output: Vec::new(),
        last_output: 0,
        halted: false,
        loaded_origin: 0,
        loaded_words: 2,
    }
}

fn short_multiplicand(raw: u32) -> [u16; 3] {
    let value = u128::from(raw & 0x1ffff) << 28;
    [
        ((value >> 30) & 0x7fff) as u16,
        ((value >> 15) & 0x7fff) as u16,
        (value & 0x7fff) as u16,
    ]
}

fn expected_output_frame(initial: &EdsacState, code: u8) -> EdsacState {
    let mut expected = initial.clone();
    expected.scr = 1;
    expected.order_tank = O_101;
    expected.multiplicand = short_multiplicand(initial.memory[101]);
    expected.output.push(code);
    expected.last_output = code;
    expected
}

fn expected_final_frame(initial: &EdsacState, code: u8, destination: Destination) -> EdsacState {
    let mut expected = expected_output_frame(initial, code);
    expected.scr = 2;
    expected.order_tank = destination.instruction;
    expected.multiplicand = short_multiplicand(destination.initial);
    expected.memory[destination.address] =
        (destination.initial & !OUTPUT_FIELD) | (u32::from(code) << 12);
    expected
}

fn expected_o_trace(code: u8) -> StepTrace {
    StepTrace {
        pc_before: 0,
        pc_after: 1,
        instruction: O_101,
        opcode: Opcode::O,
        address: 101,
        length: Length::Short,
        mnemonic: "O".into(),
        description: "O 101F".into(),
        io_code: Some(code),
    }
}

fn expected_f_trace(code: u8, destination: Destination) -> StepTrace {
    StepTrace {
        pc_before: 1,
        pc_after: 2,
        instruction: destination.instruction,
        opcode: Opcode::F,
        address: destination.address,
        length: Length::Short,
        mnemonic: "F".into(),
        description: format!("F {}F", destination.address),
        io_code: Some(code),
    }
}

fn first_difference(actual: &EdsacState, expected: &EdsacState) -> Option<String> {
    for address in 0..MEMORY_CELLS {
        if actual.memory[address] != expected.memory[address] {
            return Some(format!("memory[{address}]"));
        }
    }
    if actual.scr != expected.scr {
        return Some("scr".into());
    }
    if actual.order_tank != expected.order_tank {
        return Some("order_tank".into());
    }
    if actual.accumulator != expected.accumulator {
        return Some("accumulator".into());
    }
    if actual.multiplier != expected.multiplier {
        return Some("multiplier".into());
    }
    if actual.multiplicand != expected.multiplicand {
        return Some("multiplicand".into());
    }
    if actual.multiplicand_length != expected.multiplicand_length {
        return Some("multiplicand_length".into());
    }
    if actual.input != expected.input {
        return Some("input".into());
    }
    if actual.input_cursor != expected.input_cursor {
        return Some("input_cursor".into());
    }
    if actual.output != expected.output {
        return Some("output".into());
    }
    if actual.last_output != expected.last_output {
        return Some("last_output".into());
    }
    if actual.halted != expected.halted {
        return Some("halted".into());
    }
    if actual.loaded_origin != expected.loaded_origin {
        return Some("loaded_origin".into());
    }
    if actual.loaded_words != expected.loaded_words {
        return Some("loaded_words".into());
    }
    None
}

#[test]
fn output_then_function_preserves_the_independent_destination_frame_for_96_cases() {
    let mut case_count = 0;
    for code in 0..32_u8 {
        for destination in destinations() {
            case_count += 1;
            let initial = expected_initial(code, destination);
            let mut functional = EdsacSimulator::new();
            let mut gate = EdsacGateLevel::new();
            let orders = [O_101, destination.instruction];
            functional.load_words(&orders, 0).unwrap();
            gate.load_words(&orders, 0).unwrap();
            functional.write_memory(101, u32::from(code) << 12).unwrap();
            gate.write_memory(101, u32::from(code) << 12).unwrap();
            functional
                .write_memory(destination.address, destination.initial)
                .unwrap();
            gate.write_memory(destination.address, destination.initial)
                .unwrap();
            assert_eq!(
                functional.state(),
                initial,
                "functional input frame for {code}/{destination:?}"
            );
            assert_eq!(
                gate.state(),
                initial,
                "gate input frame for {code}/{destination:?}"
            );

            let after_o = expected_output_frame(&initial, code);
            assert_eq!(functional.step().unwrap(), expected_o_trace(code));
            assert_eq!(gate.step().unwrap(), expected_o_trace(code));
            assert_eq!(
                functional.state(),
                after_o,
                "functional O frame for {code}/{destination:?}"
            );
            assert_eq!(
                gate.state(),
                after_o,
                "gate O frame for {code}/{destination:?}"
            );

            let expected = expected_final_frame(&initial, code, destination);
            assert_eq!(
                functional.step().unwrap(),
                expected_f_trace(code, destination)
            );
            assert_eq!(gate.step().unwrap(), expected_f_trace(code, destination));
            let functional_state = functional.state();
            let gate_state = gate.state();
            assert_eq!(
                first_difference(&functional_state, &expected),
                None,
                "functional final frame for {code}/{destination:?}"
            );
            assert_eq!(
                first_difference(&gate_state, &expected),
                None,
                "gate final frame for {code}/{destination:?}"
            );

            if code == 27 && destination.address == 102 && destination.initial & (1 << 17) != 0 {
                let mut lost_sandwich = expected.clone();
                lost_sandwich.memory[destination.address] &= !(1 << 17);
                assert_eq!(
                    first_difference(&functional_state, &lost_sandwich).as_deref(),
                    Some("memory[102]")
                );
                assert_eq!(
                    first_difference(&gate_state, &lost_sandwich).as_deref(),
                    Some("memory[102]")
                );

                let mut wrong_output = expected.clone();
                wrong_output.output[0] = code - 1;
                wrong_output.last_output = code - 1;
                assert_eq!(
                    first_difference(&functional_state, &wrong_output).as_deref(),
                    Some("output")
                );
                assert_eq!(
                    first_difference(&gate_state, &wrong_output).as_deref(),
                    Some("output")
                );
            }
        }
    }
    assert_eq!(case_count, 96);
}
