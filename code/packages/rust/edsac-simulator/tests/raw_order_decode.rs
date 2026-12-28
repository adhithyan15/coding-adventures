//! Exercise every raw order through the same public `step` path users call.
//!
//! The gate-level package checks helper-level decode. This fixture checks the
//! functional machine instead: it installs one raw odd-cell order at address
//! one, supplies the only external input needed by I, and retires at most one
//! order. Expected fields come from integer arithmetic and a literal opcode
//! table, never from `encode_order` or a production decoder.

use edsac_simulator::{EdsacError, EdsacSimulator, Length, Opcode, StepTrace};
use std::time::Instant;

const ORDER_COUNT: usize = 1 << 17;

fn literal_opcode(code: u8) -> Option<Opcode> {
    Some(match code {
        3 => Opcode::E,
        4 => Opcode::R,
        5 => Opcode::T,
        6 => Opcode::Y,
        7 => Opcode::U,
        8 => Opcode::I,
        9 => Opcode::O,
        12 => Opcode::S,
        13 => Opcode::Z,
        17 => Opcode::F,
        21 => Opcode::H,
        22 => Opcode::N,
        25 => Opcode::L,
        26 => Opcode::X,
        27 => Opcode::G,
        28 => Opcode::A,
        30 => Opcode::C,
        31 => Opcode::V,
        _ => return None,
    })
}

fn expected_pulse_count(raw: u32) -> usize {
    let mut value = raw;
    let mut count = 1;
    while value.is_multiple_of(2) {
        value /= 2;
        count += 1;
    }
    count
}

fn expected_shift_accumulator(opcode: Opcode, count: usize) -> [u16; 5] {
    match opcode {
        Opcode::R => [0, 0, 0, 1 << (15 - count), 0],
        Opcode::L => [0, 0, 1 << count, 0, 0],
        _ => unreachable!("only R and L have shift accumulator expectations"),
    }
}

#[derive(Clone, Debug)]
enum Observation {
    Unknown {
        opcode: u8,
        instruction: u32,
        unchanged: bool,
    },
    InvalidLength {
        opcode: Opcode,
        instruction: u32,
        unchanged: bool,
    },
    Retired {
        trace: StepTrace,
        order_tank: u32,
        accumulator: [u16; 5],
    },
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum ReceiptKind {
    Unknown,
    InvalidLength,
    Short,
    Long,
}

/// Return the first raw-order field that disagrees with the independent oracle.
fn check_observation(raw: u32, observed: &Observation) -> Result<ReceiptKind, String> {
    let code = (raw >> 12) as u8;
    let address = ((raw >> 1) & 0x03ff) as usize;
    let length = if raw & 1 == 0 {
        Length::Short
    } else {
        Length::Long
    };
    let fail = |field: &str| format!("raw {raw:#07x} field {field} differs");

    let Some(opcode) = literal_opcode(code) else {
        return match observed {
            Observation::Unknown {
                opcode,
                instruction,
                unchanged,
            } if *opcode == code && *instruction == raw && *unchanged => Ok(ReceiptKind::Unknown),
            Observation::Unknown { opcode, .. } if *opcode != code => Err(fail("opcode")),
            Observation::Unknown { instruction, .. } if *instruction != raw => {
                Err(fail("instruction"))
            }
            Observation::Unknown {
                unchanged: false, ..
            } => Err(fail("state_unchanged")),
            _ => Err(fail("classification")),
        };
    };

    let short_only = matches!(code, 3 | 6 | 8 | 9 | 13 | 17 | 27);
    if length == Length::Long && short_only {
        return match observed {
            Observation::InvalidLength {
                opcode: actual_opcode,
                instruction,
                unchanged,
            } if *actual_opcode == opcode && *instruction == raw && *unchanged => {
                Ok(ReceiptKind::InvalidLength)
            }
            Observation::InvalidLength {
                opcode: actual_opcode,
                ..
            } if *actual_opcode != opcode => Err(fail("opcode")),
            Observation::InvalidLength { instruction, .. } if *instruction != raw => {
                Err(fail("instruction"))
            }
            Observation::InvalidLength {
                unchanged: false, ..
            } => Err(fail("state_unchanged")),
            _ => Err(fail("classification")),
        };
    }

    let Observation::Retired {
        trace,
        order_tank,
        accumulator,
    } = observed
    else {
        return Err(fail("classification"));
    };
    let expected_pc_after = if opcode == Opcode::E { address } else { 2 };
    if trace.instruction != raw {
        return Err(fail("instruction"));
    }
    if trace.opcode != opcode {
        return Err(fail("opcode"));
    }
    if trace.address != address {
        return Err(fail("address"));
    }
    if trace.length != length {
        return Err(fail("length"));
    }
    if trace.pc_before != 1 || trace.pc_after != expected_pc_after {
        return Err(fail("sequence_control"));
    }
    if *order_tank != raw {
        return Err(fail("order_tank"));
    }
    if matches!(opcode, Opcode::R | Opcode::L) {
        let count = expected_pulse_count(raw);
        let description = format!("{} {count}", if opcode == Opcode::R { "R" } else { "L" });
        if trace.description != description {
            return Err(fail("shift_pulse_description"));
        }
        if *accumulator != expected_shift_accumulator(opcode, count) {
            return Err(fail("shift_accumulator"));
        }
    }
    Ok(if length == Length::Short {
        ReceiptKind::Short
    } else {
        ReceiptKind::Long
    })
}

fn sample_retired(raw: u32, description: &str, accumulator: [u16; 5]) -> Observation {
    let code = (raw >> 12) as u8;
    let opcode = literal_opcode(code).expect("sample raw order uses a known opcode");
    let address = ((raw >> 1) & 0x03ff) as usize;
    let length = if raw & 1 == 0 {
        Length::Short
    } else {
        Length::Long
    };
    Observation::Retired {
        trace: StepTrace {
            pc_before: 1,
            pc_after: if opcode == Opcode::E { address } else { 2 },
            instruction: raw,
            opcode,
            address,
            length,
            mnemonic: String::new(),
            description: description.to_owned(),
            io_code: None,
        },
        order_tank: raw,
        accumulator,
    }
}

fn assert_first_difference(raw: u32, observed: &Observation, field: &str) {
    let mismatch = check_observation(raw, observed).expect_err("mutant must be rejected");
    assert!(mismatch.contains(&format!("raw {raw:#07x}")), "{mismatch}");
    assert!(mismatch.contains(&format!("field {field}")), "{mismatch}");
}

#[test]
fn every_raw_order_matches_the_literal_one_step_decode_partition() {
    // One bit per possible instruction records that each raw input was visited.
    let mut visited = [0_u8; ORDER_COUNT / 8];
    let mut machine = EdsacSimulator::new();
    let mut unknown_count = 0;
    let mut invalid_length_count = 0;
    let mut accepted_short_count = 0;
    let mut accepted_long_count = 0;
    let mut shift_pulses = [[None; 2]; 2 * 1024 * 2];
    let started = Instant::now();

    for raw in 0..ORDER_COUNT as u32 {
        let byte = raw as usize / 8;
        let bit = 1_u8 << (raw & 7);
        assert_eq!(visited[byte] & bit, 0, "duplicate raw order {raw:#07x}");
        visited[byte] |= bit;

        // load_words installs this exact unencoded raw order in odd cell one.
        machine.load_words(&[raw], 1).unwrap();
        machine.set_input(&[21]).unwrap();
        machine.set_accumulator([0, 0, 1, 0, 0]).unwrap();
        let before = machine.state();
        let observed = match machine.step() {
            Err(EdsacError::UnknownOpcode {
                opcode,
                instruction,
            }) => Observation::Unknown {
                opcode,
                instruction,
                unchanged: machine.state() == before,
            },
            Err(EdsacError::InvalidLength {
                opcode,
                instruction,
            }) => Observation::InvalidLength {
                opcode,
                instruction,
                unchanged: machine.state() == before,
            },
            Err(other) => panic!("raw {raw:#07x}: unexpected one-step error {other:?}"),
            Ok(trace) => {
                let state = machine.state();
                Observation::Retired {
                    trace,
                    order_tank: state.order_tank,
                    accumulator: state.accumulator,
                }
            }
        };

        match check_observation(raw, &observed).unwrap_or_else(|mismatch| panic!("{mismatch}")) {
            ReceiptKind::Unknown => unknown_count += 1,
            ReceiptKind::InvalidLength => invalid_length_count += 1,
            ReceiptKind::Short => accepted_short_count += 1,
            ReceiptKind::Long => accepted_long_count += 1,
        }

        let code = (raw >> 12) as u8;
        if matches!(code, 4 | 25) {
            let address = ((raw >> 1) & 0x03ff) as usize;
            let length = (raw & 1) as usize;
            let bit_11 = ((raw >> 11) & 1) as usize;
            let opcode_index = usize::from(code == 25);
            let pair_index = (opcode_index * 1024 + address) * 2 + length;
            shift_pulses[pair_index][bit_11] = Some(expected_pulse_count(raw));
        }
    }

    assert!(visited.iter().all(|byte| *byte == u8::MAX));
    assert_eq!(unknown_count, 57_344);
    assert_eq!(invalid_length_count, 14_336);
    assert_eq!(accepted_short_count, 36_864);
    assert_eq!(accepted_long_count, 22_528);

    let changed_bit_11_pairs = shift_pulses
        .iter()
        .map(|pair| {
            let [without_bit_11, with_bit_11] = pair;
            assert!(without_bit_11.is_some() && with_bit_11.is_some());
            if without_bit_11 != with_bit_11 {
                1
            } else {
                0
            }
        })
        .sum::<usize>();
    assert_eq!(shift_pulses.len(), 4_096);
    assert_eq!(changed_bit_11_pairs, 2);

    // These exact pairs show the bit-11 effect and that lower bits take priority.
    assert_eq!(expected_pulse_count(0x04000), 15);
    assert_eq!(expected_pulse_count(0x04800), 12);
    assert_eq!(expected_pulse_count(0x19000), 13);
    assert_eq!(expected_pulse_count(0x19800), 12);
    assert_eq!(expected_pulse_count(0x04001), 1);
    assert_eq!(expected_pulse_count(0x04801), 1);
    assert_eq!(expected_pulse_count(0x19002), 2);
    assert_eq!(expected_pulse_count(0x19802), 2);

    eprintln!(
        "functional raw-order receipt: 131072 unique one-step inputs in {:?}; unknown={unknown_count}, invalid-long={invalid_length_count}, short={accepted_short_count}, long={accepted_long_count}, shift-bit11-pairs={changed_bit_11_pairs}/4096",
        started.elapsed()
    );
}

#[test]
fn functional_decode_checker_rejects_bit_and_transaction_mutants() {
    let raw = 0x04800;
    let correct = sample_retired(raw, "R 12", [0, 0, 0, 1 << 3, 0]);
    assert!(check_observation(raw, &correct).is_ok());

    // Clearing bit 11 before counting pulses would claim R 15 instead of R 12.
    let lost_bit_11 = sample_retired(raw, "R 15", [0, 0, 0, 1, 0]);
    assert_first_difference(raw, &lost_bit_11, "shift_pulse_description");

    // Advancing the pulse count by one changes the one-hot slice as well.
    let pulse_offset = sample_retired(raw, "R 12", [0, 0, 0, 1 << 2, 0]);
    assert_first_difference(raw, &pulse_offset, "shift_accumulator");

    // E accepts only the short form; a successful long trace is a bad decode.
    let long_e = sample_retired(0x03001, "E 0D", [0, 0, 1, 0, 0]);
    assert_first_difference(0x03001, &long_e, "classification");

    // The raw opcode bits say 19 (unknown), not 3 (E).
    let opcode_drift = Observation::Unknown {
        opcode: 3,
        instruction: 0x03000,
        unchanged: true,
    };
    assert_first_difference(0x13000, &opcode_drift, "opcode");

    // A typed rejection that changed any part of state must also fail receipt.
    let mutated_rejection = Observation::InvalidLength {
        opcode: Opcode::E,
        instruction: 0x03001,
        unchanged: false,
    };
    assert_first_difference(0x03001, &mutated_rejection, "state_unchanged");
}
