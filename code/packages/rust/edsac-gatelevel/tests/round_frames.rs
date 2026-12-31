use edsac_gatelevel::EdsacGateLevel;
use edsac_simulator::{EdsacSimulator, EdsacState, Length, Opcode, StepTrace};

const H: [u128; 6] = [0, 31, (1 << 20) - 1, (1 << 34) - 1, 1 << 34, (1 << 35) - 1];
const L: [u128; 6] = [0, 1, (1 << 35) - 1, 1 << 35, (1 << 35) + 1, (1 << 36) - 1];

#[derive(Clone, Copy, Debug)]
struct Case {
    address: usize,
    instruction: u32,
    value: u128,
}

impl Case {
    fn replay_key(self) -> String {
        format!("Y@{}:{:013x}", self.address, self.value)
    }
}
#[derive(Debug, Eq, PartialEq)]
struct Mismatch {
    field: &'static str,
    action: &'static str,
    replay_key: String,
}

fn cases() -> Vec<Case> {
    [(100, 0x60c8), (101, 0x60ca)]
        .into_iter()
        .flat_map(|(address, instruction)| {
            H.into_iter().flat_map(move |high| {
                L.into_iter().map(move |low| Case {
                    address,
                    instruction,
                    value: high * (1 << 36) + low,
                })
            })
        })
        .collect()
}

fn digits(value: u128) -> [u16; 5] {
    std::array::from_fn(|i| ((value << 4 >> ((4 - i) * 15)) & 0x7fff) as u16)
}

fn initial(c: Case) -> EdsacState {
    let mut memory = Box::new([0_u32; 1024]);
    memory[17] = c.instruction;
    memory[100] = 0x20003;
    memory[101] = 0x10002;
    EdsacState {
        memory,
        scr: 17,
        order_tank: 0x1234,
        accumulator: digits(c.value),
        multiplier: [0x1234, 0x2345, 0x3000],
        multiplicand: [0x1111, 0x2222, 0x2000],
        multiplicand_length: Length::Long,
        input: vec![0x11, 0x12],
        input_cursor: 1,
        output: vec![0x1a],
        last_output: 0x1a,
        halted: false,
        loaded_origin: 17,
        loaded_words: 2,
    }
}

fn operand(word: u32) -> [u16; 3] {
    [((word >> 2) & 0x7fff) as u16, ((word & 3) << 13) as u16, 0]
}

fn expected(c: Case, before: &EdsacState) -> EdsacState {
    let mut e = before.clone();
    e.accumulator = digits(c.value.wrapping_add(1 << 35) & ((1 << 71) - 1));
    e.multiplicand = operand(before.memory[c.address]);
    e.multiplicand_length = Length::Short;
    e.scr = 18;
    e.order_tank = c.instruction;
    e
}

fn state_diff(a: &EdsacState, e: &EdsacState, action: &'static str, key: &str) -> Option<Mismatch> {
    let field = if a.memory != e.memory {
        Some("memory")
    } else if a.scr != e.scr {
        Some("scr")
    } else if a.order_tank != e.order_tank {
        Some("order_tank")
    } else if a.accumulator != e.accumulator {
        Some("accumulator")
    } else if a.multiplier != e.multiplier {
        Some("multiplier")
    } else if a.multiplicand != e.multiplicand {
        Some("multiplicand")
    } else if a.multiplicand_length != e.multiplicand_length {
        Some("multiplicand_length")
    } else if a.input != e.input {
        Some("input")
    } else if a.input_cursor != e.input_cursor {
        Some("input_cursor")
    } else if a.output != e.output {
        Some("output")
    } else if a.last_output != e.last_output {
        Some("last_output")
    } else if a.halted != e.halted {
        Some("halted")
    } else if a.loaded_origin != e.loaded_origin {
        Some("loaded_origin")
    } else if a.loaded_words != e.loaded_words {
        Some("loaded_words")
    } else {
        None
    };
    field.map(|field| Mismatch {
        field,
        action,
        replay_key: key.to_owned(),
    })
}

fn trace_diff(a: &StepTrace, e: &StepTrace) -> Option<&'static str> {
    if a.pc_before != e.pc_before {
        return Some("pc_before");
    }
    if a.pc_after != e.pc_after {
        return Some("pc_after");
    }
    if a.instruction != e.instruction {
        return Some("instruction");
    }
    if a.opcode != e.opcode {
        return Some("opcode");
    }
    if a.address != e.address {
        return Some("address");
    }
    if a.length != e.length {
        return Some("length");
    }
    if a.mnemonic != e.mnemonic {
        return Some("mnemonic");
    }
    if a.description != e.description {
        return Some("description");
    }
    if a.io_code != e.io_code {
        return Some("io_code");
    }
    None
}

fn trace(c: Case) -> StepTrace {
    StepTrace {
        pc_before: 17,
        pc_after: 18,
        instruction: c.instruction,
        opcode: Opcode::Y,
        address: c.address,
        length: Length::Short,
        mnemonic: "Y".into(),
        description: format!("Y {}F", c.address),
        io_code: None,
    }
}

#[test]
fn paired_y_round_matrix_matches_literal_full_frame_and_trace() {
    let all = cases();
    assert_eq!(all.len(), 72);
    for c in all {
        let before = initial(c);
        let want = expected(c, &before);
        let mut f = EdsacSimulator::new();
        let mut g = EdsacGateLevel::new();
        f.restore(&before).unwrap();
        g.restore(&before).unwrap();
        let key = c.replay_key();
        assert_eq!(
            state_diff(&f.state(), &before, "restored pre-step", &key),
            None,
            "functional pre-step {key}"
        );
        assert_eq!(
            state_diff(&g.state(), &before, "restored pre-step", &key),
            None,
            "gate pre-step {key}"
        );
        let ft = f.step().unwrap();
        let gt = g.step().unwrap();
        assert_eq!(
            state_diff(&f.state(), &want, "Y round", &key),
            None,
            "functional {key}"
        );
        assert_eq!(
            state_diff(&g.state(), &want, "Y round", &key),
            None,
            "gate {key}"
        );
        assert_eq!(trace_diff(&ft, &trace(c)), None, "functional trace {key}");
        assert_eq!(trace_diff(&gt, &trace(c)), None, "gate trace {key}");
    }
}

#[test]
fn oracle_rejects_missing_carry_lost_low_bit_and_stale_multiplicand() {
    let carry = Case {
        address: 100,
        instruction: 0x60c8,
        value: 31 * (1 << 36) + (1 << 35),
    };
    let mut bad = expected(carry, &initial(carry));
    bad.accumulator = digits(31 * (1 << 36));
    let carry_key = carry.replay_key();
    assert_eq!(carry_key, "Y@100:001f800000000");
    let d = state_diff(
        &bad,
        &expected(carry, &initial(carry)),
        "omit carry",
        &carry_key,
    )
    .unwrap();
    assert_eq!(d.field, "accumulator");
    assert_eq!(d.action, "omit carry");
    assert_eq!(d.replay_key, carry_key);
    let low = Case {
        address: 100,
        instruction: 0x60c8,
        value: 1,
    };
    let mut bad = expected(low, &initial(low));
    bad.accumulator = digits(1 << 35);
    let low_key = low.replay_key();
    assert_eq!(low_key, "Y@100:0000000000001");
    let d = state_diff(
        &bad,
        &expected(low, &initial(low)),
        "lose low bit",
        &low_key,
    )
    .unwrap();
    assert_eq!(d.field, "accumulator");
    assert_eq!(d.action, "lose low bit");
    assert_eq!(d.replay_key, low_key);
    let odd = Case {
        address: 101,
        instruction: 0x60ca,
        value: 1,
    };
    let mut bad = expected(odd, &initial(odd));
    bad.multiplicand = initial(odd).multiplicand;
    let odd_key = odd.replay_key();
    assert_eq!(odd_key, "Y@101:0000000000001");
    let d = state_diff(
        &bad,
        &expected(odd, &initial(odd)),
        "retain stale multiplicand",
        &odd_key,
    )
    .unwrap();
    assert_eq!(d.field, "multiplicand");
    assert_eq!(d.action, "retain stale multiplicand");
    assert_eq!(d.replay_key, odd_key);
}
