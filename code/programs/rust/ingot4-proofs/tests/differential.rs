//! The native forms against `intel4004-gatelevel`, the gate-level 4004 model.
//!
//! The ALU is not exposed as a function by that crate, so the oracle is the whole CPU: put
//! `(a, b, cy)` into its state, run the one instruction that exercises each ALU op, read back
//! the accumulator and carry (the adapter is the one `ingot4-netlist`'s own tests use).
//! Reserved codes 13 to 15 are not instructions; the PF46 rule is HOLD.
//!
//! The decoder is NOT compared line by line: the oracle's decoder implements many opcodes
//! PF46 leaves out and rejects bytes PF46 makes NOPs (PF46 wins, by design), and its flags are
//! not the Ingot-4 control lines. The one meaningful common ground is the instruction length.

use hw_proof::NativeIo;
use ingot4_proofs::alu_spec::{alu_model, alu_native};
use ingot4_proofs::decoder_spec::decoder_model;
use intel4004_gatelevel::decoder::decode as oracle_decode;
use intel4004_gatelevel::{GateState, Intel4004GateLevel};

/// The one instruction byte that exercises each ALU op (`LD R3` and `ADD R3` read `b` from R3).
fn instruction(op: u64) -> Option<u8> {
    Some(match op {
        0 => 0x00,
        1 => 0xA3,
        2 => 0x83,
        3 => 0x93,
        4 => 0xF2,
        5 => 0xF4,
        6 => 0xF1,
        7 => 0xF3,
        8 => 0xF7,
        9 => 0xF0,
        10 => 0xF5,
        11 => 0xF6,
        12 => 0xF9,
        _ => return None,
    })
}

#[test]
fn the_alu_native_form_agrees_with_the_gate_level_4004_on_every_input() {
    let mut cpu = Intel4004GateLevel::new();
    let base: GateState = cpu.snapshot();
    let mut compared = 0;
    for p in 0..8192u64 {
        let (op, a, b, cy) = (p & 15, (p >> 4) & 15, (p >> 8) & 15, (p >> 12) & 1);
        let native = alu_native(&NativeIo {
            inputs: vec![op, a, b, cy],
            state: 0,
        });
        assert_eq!(
            native.outputs,
            vec![alu_model(op, a, b, cy).0, alu_model(op, a, b, cy).1]
        );
        let Some(byte) = instruction(op) else {
            // Reserved: HOLD, by PF46.
            assert_eq!(native.outputs, vec![a, cy], "op {op}");
            continue;
        };
        let mut s = base.clone();
        s.accumulator = a as u8;
        s.registers[3] = b as u8;
        s.carry = cy == 1;
        s.rom[0] = byte;
        s.pc = 0;
        s.halted = false;
        cpu.restore(&s).expect("restore");
        cpu.step().expect("step");
        let got = vec![u64::from(cpu.accumulator()), u64::from(cpu.carry())];
        assert_eq!(native.outputs, got, "op {op} a {a} b {b} cy {cy}");
        compared += 1;
    }
    assert_eq!(compared, 13 * 16 * 16 * 2);
}

#[test]
fn the_decoder_next_phase_line_agrees_with_the_oracle_instruction_length() {
    let mut compared = 0;
    for byte in 0..=255u64 {
        // The Ingot-4 two-byte opcodes: JCN, FIM (even low nibble only), JUN, JMS.
        let ours = matches!(byte >> 4, 1 | 4 | 5) || (byte >> 4 == 2 && byte & 1 == 0);
        let model = decoder_model(byte, 0)[11] == 1;
        assert_eq!(model, ours, "{byte:#04x}");
        // The oracle agrees wherever it implements the opcode the same way: not on 0x02..=0x0F,
        // 0xFE and 0xFF (it rejects them), nor SRC and ISZ (it has them, PF46 does not).
        let in_subset = matches!(byte >> 4, 1 | 4 | 5 | 8..=13)
            || byte == 0x00
            || byte == 0x01
            || (byte >> 4 == 2 && byte & 1 == 0)
            || (byte >> 4 == 15 && matches!(byte & 15, 0..=7 | 9));
        if in_subset {
            assert_eq!(
                oracle_decode(byte as u8, None).is_two_byte == 1,
                ours,
                "{byte:#04x}"
            );
            compared += 1;
        }
    }
    assert!(compared > 100);
}
