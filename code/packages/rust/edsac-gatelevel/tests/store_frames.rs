use edsac_gatelevel::EdsacGateLevel;
use edsac_simulator::{EdsacSimulator, EdsacState, Length, Opcode, StepTrace};

const ORIGIN: usize = 17;
const ADDRESSES: [usize; 6] = [0, 1, 510, 511, 1022, 1023];
const ACCUMULATORS: [u128; 4] = [
    1,
    1_u128 << 53,
    (1_u128 << 70) | (1_u128 << 36) | 1,
    (1_u128 << 71) - 1,
];

#[derive(Clone, Copy, Debug)]
struct Case {
    opcode: Opcode,
    code: u8,
    length: Length,
    length_bit: u8,
    address: usize,
    accumulator: u128,
}

fn cases() -> Vec<Case> {
    let mut cases = Vec::with_capacity(96);
    for (opcode, code) in [(Opcode::T, 5), (Opcode::U, 7)] {
        for (length, length_bit) in [(Length::Short, 0), (Length::Long, 1)] {
            for address in ADDRESSES {
                for accumulator in ACCUMULATORS {
                    cases.push(Case {
                        opcode,
                        code,
                        length,
                        length_bit,
                        address,
                        accumulator,
                    });
                }
            }
        }
    }
    cases
}

fn split_digits(value: u128, count: usize) -> Vec<u16> {
    (0..count)
        .map(|index| ((value >> ((count - index - 1) * 15)) & 0x7fff) as u16)
        .collect()
}

fn accumulator_digits(value: u128) -> [u16; 5] {
    split_digits(value << 4, 5).try_into().unwrap()
}

fn initial_frame(case: Case) -> EdsacState {
    let mut memory = Box::new([0_u32; 1024]);
    for (address, cell) in memory.iter_mut().enumerate() {
        *cell = if address % 2 == 0 {
            0x20020 + address as u32
        } else {
            0x1100 + address as u32
        };
    }
    let raw = u32::from(case.code) * 4096 + (case.address as u32) * 2 + u32::from(case.length_bit);
    memory[ORIGIN] = raw;
    EdsacState {
        memory,
        scr: ORIGIN,
        order_tank: 0x2aaa,
        accumulator: accumulator_digits(case.accumulator),
        multiplier: [0x1234, 0x2345, 0x3400],
        multiplicand: [0x4567, 0x1234, 0x2400],
        multiplicand_length: match case.length {
            Length::Short => Length::Long,
            Length::Long => Length::Short,
        },
        input: vec![0x11, 0x12, 0x13],
        input_cursor: 1,
        output: vec![0x1a, 0x1b],
        last_output: 0x1b,
        halted: false,
        loaded_origin: ORIGIN,
        loaded_words: 2,
    }
}

fn multiplicand_before_store(initial: &EdsacState, case: Case) -> [u16; 3] {
    let operand = match case.length {
        Length::Short => u128::from(initial.memory[case.address] & 0x1ffff) << 18,
        Length::Long => {
            let even = case.address & !1;
            (u128::from(initial.memory[even + 1]) << 18) + u128::from(initial.memory[even])
        }
    };
    split_digits(operand << 10, 3).try_into().unwrap()
}

fn expected_frame(initial: &EdsacState, case: Case) -> EdsacState {
    let mut expected = initial.clone();
    expected.scr = ORIGIN + 1;
    expected.order_tank =
        u32::from(case.code) * 4096 + (case.address as u32) * 2 + u32::from(case.length_bit);
    expected.multiplicand = multiplicand_before_store(initial, case);
    expected.multiplicand_length = case.length;
    match case.length {
        Length::Short => expected.memory[case.address] = (case.accumulator >> 54) as u32,
        Length::Long => {
            let even = case.address & !1;
            expected.memory[even] = ((case.accumulator >> 36) & 0x3ffff) as u32;
            expected.memory[even + 1] = (case.accumulator >> 54) as u32;
        }
    }
    if case.opcode == Opcode::T {
        expected.accumulator = [0; 5];
    }
    expected
}

fn first_difference(actual: &EdsacState, expected: &EdsacState) -> Option<String> {
    for index in 0..actual.memory.len() {
        if actual.memory[index] != expected.memory[index] {
            return Some(format!("memory[{index}]"));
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

fn expected_trace(case: Case) -> StepTrace {
    let suffix = if case.length == Length::Short {
        'F'
    } else {
        'D'
    };
    let mnemonic = if case.opcode == Opcode::T { "T" } else { "U" };
    StepTrace {
        pc_before: ORIGIN,
        pc_after: ORIGIN + 1,
        instruction: u32::from(case.code) * 4096
            + (case.address as u32) * 2
            + u32::from(case.length_bit),
        opcode: case.opcode,
        address: case.address,
        length: case.length,
        mnemonic: mnemonic.into(),
        description: format!("{mnemonic} {}{suffix}", case.address),
        io_code: None,
    }
}

#[test]
fn paired_t_u_store_matrix_matches_independent_full_state_and_trace_oracle() {
    let all_cases = cases();
    assert_eq!(all_cases.len(), 96);
    let mut counts = [[0_usize; 2]; 2];
    for case in all_cases {
        let opcode_index = usize::from(case.opcode == Opcode::U);
        let length_index = usize::from(case.length == Length::Long);
        counts[opcode_index][length_index] += 1;
        let initial = initial_frame(case);
        let expected_trace = expected_trace(case);
        let expected = expected_frame(&initial, case);

        let mut functional = EdsacSimulator::new();
        let mut gate = EdsacGateLevel::new();
        functional.restore(&initial).unwrap();
        gate.restore(&initial).unwrap();
        assert_eq!(
            functional.state(),
            initial,
            "initial functional frame {case:?}"
        );
        assert_eq!(gate.state(), initial, "initial gate frame {case:?}");

        let functional_trace = functional.step().unwrap();
        let gate_trace = gate.step().unwrap();
        assert_eq!(
            functional_trace, expected_trace,
            "functional trace {case:?}"
        );
        assert_eq!(gate_trace, expected_trace, "gate trace {case:?}");
        assert_eq!(
            first_difference(&functional.state(), &expected),
            None,
            "functional frame {case:?}"
        );
        assert_eq!(
            first_difference(&gate.state(), &expected),
            None,
            "gate frame {case:?}"
        );
    }
    assert_eq!(counts, [[24, 24], [24, 24]]);
}

#[test]
fn independent_oracle_rejects_three_specific_wrong_frames() {
    let odd_long_u = Case {
        opcode: Opcode::U,
        code: 7,
        length: Length::Long,
        length_bit: 1,
        address: 1023,
        accumulator: 1_u128 << 53,
    };
    let initial = initial_frame(odd_long_u);
    let actual = expected_frame(&initial, odd_long_u);
    assert_eq!((actual.memory[1022], actual.memory[1023]), (0x20000, 0));
    let mut stale_junior = actual.clone();
    stale_junior.memory[1022] = initial.memory[1022];
    assert_eq!(
        first_difference(&stale_junior, &actual).as_deref(),
        Some("memory[1022]")
    );

    let short_t = Case {
        opcode: Opcode::T,
        code: 5,
        length: Length::Short,
        length_bit: 0,
        address: 511,
        accumulator: (1_u128 << 70) | (1_u128 << 36) | 1,
    };
    let initial = initial_frame(short_t);
    let actual = expected_frame(&initial, short_t);
    let mut post_write_operand = actual.clone();
    let written = actual.memory[short_t.address] & 0x1ffff;
    post_write_operand.multiplicand = split_digits(u128::from(written) << 28, 3)
        .try_into()
        .unwrap();
    assert_eq!(
        first_difference(&post_write_operand, &actual).as_deref(),
        Some("multiplicand")
    );

    let low_tail_u = Case {
        opcode: Opcode::U,
        code: 7,
        length: Length::Short,
        length_bit: 0,
        address: 0,
        accumulator: 1,
    };
    let initial = initial_frame(low_tail_u);
    let actual = expected_frame(&initial, low_tail_u);
    let mut cleared_tail = actual.clone();
    cleared_tail.accumulator = [0; 5];
    assert_eq!(
        first_difference(&cleared_tail, &actual).as_deref(),
        Some("accumulator")
    );
}

#[test]
fn paired_direct_long_accessors_cover_all_512_word_pairs() {
    use edsac_simulator::EdsacError;

    let mut expected = direct_long_initial_frame();
    let mut functional = EdsacSimulator::new();
    let mut gate = EdsacGateLevel::new();
    functional.restore(&expected).unwrap();
    gate.restore(&expected).unwrap();
    assert_eq!(first_difference(&functional.state(), &expected), None);
    assert_eq!(first_difference(&gate.state(), &expected), None);

    for k in 0..512 {
        let even = 2 * k;
        let odd = even + 1;
        let junior = (1 - (k % 2) as u32) * 131_072 + k as u32 + 1;
        let senior = 65_536 + k as u32;
        let word = u64::from(senior) * 262_144 + u64::from(junior);

        // Advance the oracle only for the selected pair. All other cells and
        // the rest of the frame retain their prior expected values.
        expected.memory[even] = junior;
        expected.memory[odd] = senior;
        assert_eq!(
            functional.write_long(even, word),
            Ok(()),
            "functional write {even}"
        );
        assert_eq!(
            first_difference(&functional.state(), &expected),
            None,
            "functional frame after write {even}"
        );
        assert_eq!(gate.write_long(even, word), Ok(()), "gate write {even}");
        assert_eq!(
            first_difference(&gate.state(), &expected),
            None,
            "gate frame after write {even}"
        );
        assert_eq!(
            functional.read_long(even),
            Ok(word),
            "functional read {even}"
        );
        assert_eq!(
            first_difference(&functional.state(), &expected),
            None,
            "functional frame after read {even}"
        );
        assert_eq!(gate.read_long(even), Ok(word), "gate read {even}");
        assert_eq!(
            first_difference(&gate.state(), &expected),
            None,
            "gate frame after read {even}"
        );

        // The terminal odd cell has no following cell, so bounds wins over parity.
        let error = if odd == 1023 {
            EdsacError::InvalidAddress { address: odd }
        } else {
            EdsacError::MisalignedLongAddress { address: odd }
        };
        assert_eq!(
            functional.read_long(odd),
            Err(error.clone()),
            "functional read {odd}"
        );
        assert_eq!(
            first_difference(&functional.state(), &expected),
            None,
            "functional frame after rejected read {odd}"
        );
        assert_eq!(gate.read_long(odd), Err(error.clone()), "gate read {odd}");
        assert_eq!(
            first_difference(&gate.state(), &expected),
            None,
            "gate frame after rejected read {odd}"
        );
        assert_eq!(
            functional.write_long(odd, 0),
            Err(error.clone()),
            "functional write {odd}"
        );
        assert_eq!(
            first_difference(&functional.state(), &expected),
            None,
            "functional frame after rejected write {odd}"
        );
        assert_eq!(gate.write_long(odd, 0), Err(error), "gate write {odd}");
        assert_eq!(
            first_difference(&gate.state(), &expected),
            None,
            "gate frame after rejected write {odd}"
        );
    }
}

fn direct_long_initial_frame() -> EdsacState {
    let mut memory = Box::new([0_u32; 1024]);
    for (k, pair) in memory.as_chunks_mut::<2>().0.iter_mut().enumerate() {
        // The even sentinel starts with bit 17 set on the pairs that clear it.
        pair[0] = 0x4000 + k as u32 + (k % 2) as u32 * 131_072;
        pair[1] = 0x1100 + (2 * k + 1) as u32;
    }
    EdsacState {
        memory,
        scr: ORIGIN,
        order_tank: 0x2aaa,
        accumulator: [0x1234, 0x2345, 0x3456, 0x4567, 0x5670],
        multiplier: [0x1234, 0x2345, 0x3400],
        multiplicand: [0x4567, 0x1234, 0x2400],
        multiplicand_length: Length::Long,
        input: vec![0x11, 0x12, 0x13],
        input_cursor: 1,
        output: vec![0x1a, 0x1b],
        last_output: 0x1b,
        halted: true,
        loaded_origin: ORIGIN,
        loaded_words: 2,
    }
}

#[test]
fn direct_long_frame_comparator_detects_rejected_write_leak_and_omitted_bit17() {
    let mut expected = direct_long_initial_frame();
    expected.memory[0] = 131_073;
    expected.memory[1] = 65_536;

    let mut functional = EdsacSimulator::new();
    functional.restore(&expected).unwrap();
    assert_eq!(
        functional.write_long(1, 0),
        Err(edsac_simulator::EdsacError::MisalignedLongAddress { address: 1 })
    );
    let mut leaked_zero = functional.state();
    assert_eq!(first_difference(&leaked_zero, &expected), None);
    // Keep the typed rejection and simulate a write leaking into the even cell.
    leaked_zero.memory[0] = 0;
    assert_eq!(
        first_difference(&leaked_zero, &expected).as_deref(),
        Some("memory[0]")
    );

    // Start again from pair zero's committed frame and drop just bit 17.
    let mut omitted_bit17 = expected.clone();
    omitted_bit17.memory[0] &= !(1 << 17);
    assert_eq!(
        first_difference(&omitted_bit17, &expected).as_deref(),
        Some("memory[0]")
    );
}

#[derive(Clone, Copy, Debug)]
struct CollateCase {
    address: usize,
    length: Length,
    length_bit: u8,
    multiplier: u128,
}

fn collate_cases() -> Vec<CollateCase> {
    [0_u128, 1, 1_u128 << 17, (1_u128 << 35) - 1]
        .into_iter()
        .flat_map(|multiplier| {
            [100_usize, 101].into_iter().flat_map(move |address| {
                [(Length::Short, 0_u8), (Length::Long, 1_u8)]
                    .into_iter()
                    .map(move |(length, length_bit)| CollateCase {
                        address,
                        length,
                        length_bit,
                        multiplier,
                    })
            })
        })
        .collect()
}

fn collate_operand(initial: &EdsacState, case: CollateCase) -> u128 {
    match case.length {
        Length::Short => u128::from(initial.memory[case.address] & 0x1ffff) << 18,
        Length::Long => {
            let even = case.address & !1;
            (u128::from(initial.memory[even + 1]) << 18) + u128::from(initial.memory[even])
        }
    }
}

fn collate_initial_frame(case: CollateCase) -> EdsacState {
    let seed = Case {
        opcode: Opcode::C,
        code: 30,
        length: case.length,
        length_bit: case.length_bit,
        address: case.address,
        accumulator: (1_u128 << 71) - 1,
    };
    let mut frame = initial_frame(seed);
    frame.memory[100] = 0x20001;
    frame.memory[101] = 0x10002;
    frame.multiplier = split_digits(case.multiplier << 10, 3).try_into().unwrap();
    frame
}

fn collate_expected_frame(initial: &EdsacState, case: CollateCase) -> EdsacState {
    let operand = collate_operand(initial, case);
    let contribution = (case.multiplier & operand) << 36;
    let mask = (1_u128 << 71) - 1;
    let mut expected = initial.clone();
    expected.scr = ORIGIN + 1;
    expected.order_tank = initial.memory[ORIGIN];
    expected.accumulator = accumulator_digits((mask + contribution) & mask);
    expected.multiplicand = split_digits(operand << 10, 3).try_into().unwrap();
    expected.multiplicand_length = case.length;
    expected
}

fn collate_expected_trace(case: CollateCase, raw: u32) -> StepTrace {
    let suffix = if case.length == Length::Short {
        'F'
    } else {
        'D'
    };
    StepTrace {
        pc_before: ORIGIN,
        pc_after: ORIGIN + 1,
        instruction: raw,
        opcode: Opcode::C,
        address: case.address,
        length: case.length,
        mnemonic: "C".into(),
        description: format!("C {}{suffix}", case.address),
        io_code: None,
    }
}

#[test]
fn paired_c_collate_matrix_matches_independent_full_state_and_trace_oracle() {
    let all_cases = collate_cases();
    assert_eq!(all_cases.len(), 16);
    let mut changed = [0_usize; 2];
    let mut unchanged = [0_usize; 2];
    for case in all_cases {
        let initial = collate_initial_frame(case);
        let expected = collate_expected_frame(&initial, case);
        let expected_trace = collate_expected_trace(case, initial.memory[ORIGIN]);
        let mut functional = EdsacSimulator::new();
        let mut gate = EdsacGateLevel::new();
        functional.restore(&initial).unwrap();
        gate.restore(&initial).unwrap();
        assert_eq!(functional.state(), initial, "initial functional {case:?}");
        assert_eq!(gate.state(), initial, "initial gate {case:?}");
        let functional_trace = functional.step().unwrap();
        let gate_trace = gate.step().unwrap();
        assert_eq!(
            functional_trace, expected_trace,
            "functional trace {case:?}"
        );
        assert_eq!(gate_trace, expected_trace, "gate trace {case:?}");
        assert_eq!(
            first_difference(&functional.state(), &expected),
            None,
            "functional frame {case:?}"
        );
        assert_eq!(
            first_difference(&gate.state(), &expected),
            None,
            "gate frame {case:?}"
        );
        for (index, actual) in [functional.state(), gate.state()].into_iter().enumerate() {
            if actual.accumulator == initial.accumulator {
                unchanged[index] += 1;
            } else {
                changed[index] += 1;
            }
        }
        let low_36 = (1_u128 << 36) - 1;
        let post_value = ((u128::from(expected.accumulator[0]) << 60)
            | (u128::from(expected.accumulator[1]) << 45)
            | (u128::from(expected.accumulator[2]) << 30)
            | (u128::from(expected.accumulator[3]) << 15)
            | u128::from(expected.accumulator[4]))
            >> 4;
        assert_eq!(post_value & low_36, low_36, "low 36 bits {case:?}");
    }
    assert_eq!(changed, [8, 8]);
    assert_eq!(unchanged, [8, 8]);
}

#[test]
fn c_collate_oracle_rejects_missed_carry_and_sandwich_bit_controls() {
    let carry_case = CollateCase {
        address: 100,
        length: Length::Long,
        length_bit: 1,
        multiplier: 1,
    };
    let initial = collate_initial_frame(carry_case);
    let expected = collate_expected_frame(&initial, carry_case);
    assert_eq!(expected.accumulator[2], 0x03ff);
    let mut missed_carry = expected.clone();
    missed_carry.accumulator[0] = 0x7fff;
    missed_carry.accumulator[1] = 0x7fff;
    assert_eq!(
        first_difference(&missed_carry, &expected).as_deref(),
        Some("accumulator")
    );

    let sandwich_case = CollateCase {
        address: 100,
        length: Length::Long,
        length_bit: 1,
        multiplier: 1_u128 << 17,
    };
    let initial = collate_initial_frame(sandwich_case);
    let expected = collate_expected_frame(&initial, sandwich_case);
    let mut omitted_sandwich = expected.clone();
    omitted_sandwich.accumulator = accumulator_digits((1_u128 << 71) - 1);
    assert_eq!(
        first_difference(&omitted_sandwich, &expected).as_deref(),
        Some("accumulator")
    );
}

#[test]
fn paired_signed_multiply_sequence_matches_literal_traces_and_frames() {
    let program = [0x150c9, 0x1e0cd, 0x1f0cd, 0x160cd, 0x0d000];
    let mut memory = Box::new([0; 1024]);
    memory[..program.len()].copy_from_slice(&program);
    // Long words use an 18-bit junior cell and a 17-bit senior cell.
    memory[100..104].copy_from_slice(&[0, 512, 0, 130_560]);
    let initial = EdsacState {
        memory,
        scr: 0,
        order_tank: 0,
        accumulator: [0; 5],
        multiplier: [0; 3],
        multiplicand: [0; 3],
        multiplicand_length: Length::Short,
        input: vec![],
        input_cursor: 0,
        output: vec![],
        last_output: 0,
        halted: false,
        loaded_origin: 0,
        loaded_words: program.len(),
    };
    let mut functional = EdsacSimulator::new();
    let mut gate = EdsacGateLevel::new();
    functional.restore(&initial).unwrap();
    gate.restore(&initial).unwrap();
    assert_eq!(first_difference(&functional.state(), &initial), None);
    assert_eq!(first_difference(&gate.state(), &initial), None);

    let h = [128, 0, 0];
    let r = [32_640, 0, 0];
    let collated = 1_u128 << 63;
    let product_magnitude = 1_u128 << 56;
    // C adds (H & R) << 36. V adds 4*H*R and N adds its opposite.
    let checkpoints = [
        (Opcode::H, "H", 100, 0, h),
        (Opcode::C, "C", 102, collated, r),
        (Opcode::V, "V", 102, collated - product_magnitude, h),
        (Opcode::N, "N", 102, collated, h),
    ];
    for (pc, (opcode, mnemonic, address, accumulator, multiplicand)) in
        checkpoints.into_iter().enumerate()
    {
        let expected_trace = StepTrace {
            pc_before: pc,
            pc_after: pc + 1,
            instruction: program[pc],
            opcode,
            address,
            length: Length::Long,
            mnemonic: mnemonic.into(),
            description: format!("{mnemonic} {address}D"),
            io_code: None,
        };
        let mut expected = initial.clone();
        expected.scr = pc + 1;
        expected.order_tank = program[pc];
        expected.accumulator = accumulator_digits(accumulator);
        expected.multiplier = h;
        expected.multiplicand = multiplicand;
        expected.multiplicand_length = Length::Long;

        assert_eq!(
            functional.step().unwrap(),
            expected_trace,
            "functional {mnemonic} trace"
        );
        assert_eq!(
            first_difference(&functional.state(), &expected),
            None,
            "functional {mnemonic} frame"
        );
        assert_eq!(
            gate.step().unwrap(),
            expected_trace,
            "gate {mnemonic} trace"
        );
        assert_eq!(
            first_difference(&gate.state(), &expected),
            None,
            "gate {mnemonic} frame"
        );

        if opcode == Opcode::V {
            // Opposite sign errors in V and N can cancel, so reject the V frame itself.
            let mut wrong_sign = expected.clone();
            wrong_sign.accumulator = accumulator_digits(collated + product_magnitude);
            assert_eq!(
                first_difference(&wrong_sign, &expected).as_deref(),
                Some("accumulator"),
                "wrong-sign V frame"
            );
        }
    }
}
