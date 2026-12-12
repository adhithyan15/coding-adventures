//! The specifications against hand-written rows of PF46 (so a typo in a table shows up here,
//! not only as a disagreement with the netlist).

use hw_proof::NativeIo;
use ingot4_proofs::alu_spec::{alu_model, alu_native};
use ingot4_proofs::decoder_spec::{decoder_model, decoder_native, LINES};
use ingot4_proofs::jcn_spec::{jcn_model, jcn_native};

#[test]
fn pf46_worked_subtractions() {
    // ACC=5 Rn=3 CY=0: 0101 + 1100 + 1 = 1 0010 -> ACC=2, CY=1 (no borrow).
    assert_eq!(alu_model(3, 5, 3, 0), (2, 1));
    // ACC=3 Rn=5 CY=0: 0011 + 1010 + 1 = 0 1110 -> ACC=14, CY=0 (borrow).
    assert_eq!(alu_model(3, 3, 5, 0), (14, 0));
}

#[test]
fn alu_rows_by_hand() {
    assert_eq!(alu_model(0, 7, 9, 1), (7, 1), "HOLD");
    assert_eq!(alu_model(1, 7, 9, 1), (9, 1), "PASS_B");
    assert_eq!(alu_model(2, 15, 1, 0), (0, 1), "ADD carries out");
    assert_eq!(alu_model(2, 15, 15, 1), (15, 1));
    assert_eq!(alu_model(4, 15, 0, 0), (0, 1), "IAC wraps");
    assert_eq!(alu_model(4, 3, 0, 1), (4, 0));
    assert_eq!(alu_model(5, 0b1010, 0, 1), (0b0101, 1), "CMA keeps CY");
    assert_eq!(alu_model(6, 9, 0, 1), (9, 0), "CLC");
    assert_eq!(alu_model(7, 9, 0, 1), (9, 0), "CMC");
    assert_eq!(alu_model(7, 9, 0, 0), (9, 1));
    assert_eq!(alu_model(8, 9, 0, 1), (1, 0), "TCC");
    assert_eq!(alu_model(9, 9, 9, 1), (0, 0), "CLB");
    assert_eq!(alu_model(10, 0b1001, 0, 0), (0b0010, 1), "RAL");
    assert_eq!(alu_model(10, 0b0001, 0, 1), (0b0011, 0));
    assert_eq!(alu_model(11, 0b1001, 0, 0), (0b0100, 1), "RAR");
    assert_eq!(alu_model(11, 0b0010, 0, 1), (0b1001, 0));
    assert_eq!(alu_model(12, 5, 5, 0), (9, 0), "TCS");
    assert_eq!(alu_model(12, 5, 5, 1), (10, 0));
    for op in 13..16 {
        assert_eq!(alu_model(op, 6, 7, 1), (6, 1), "reserved op {op} is HOLD");
    }
}

#[test]
fn native_forms_mask_their_inputs_like_the_ports() {
    let io = NativeIo {
        inputs: vec![0x12, 0xF5, 0xF3, 0x3],
        state: 0,
    };
    assert_eq!(
        alu_native(&io).outputs,
        vec![9, 0],
        "ADD 5 + 3 + 1 after masking"
    );
    let d = NativeIo {
        inputs: vec![0x1FF, 3],
        state: 0,
    };
    assert_eq!(decoder_native(&d).outputs, decoder_model(0xFF, 1).to_vec());
    let j = NativeIo {
        inputs: vec![0x1F, 3, 3, 3],
        state: 0,
    };
    assert_eq!(jcn_native(&j).outputs, vec![jcn_model(15, 1, 1, 1)]);
}

fn lines(byte: u64, phase: u64) -> Vec<&'static str> {
    let o = decoder_model(byte, phase);
    LINES
        .iter()
        .zip(&o[1..])
        .filter(|(_, &v)| v == 1)
        .map(|(n, _)| *n)
        .collect()
}

#[test]
fn decoder_rows_by_hand() {
    assert_eq!(lines(0x01, 0), ["halt"]);
    assert_eq!(lines(0x1C, 0), ["next_phase"]);
    assert_eq!(lines(0x1C, 1), ["jcn"]);
    assert_eq!(lines(0x24, 0), ["next_phase"]);
    assert_eq!(lines(0x24, 1), ["fim_we"]);
    assert_eq!(
        lines(0x25, 0),
        Vec::<&str>::new(),
        "SRC (odd 0x2_) is a one-byte NOP"
    );
    assert_eq!(lines(0x25, 1), Vec::<&str>::new());
    assert_eq!(lines(0x4A, 1), ["jump"]);
    assert_eq!(lines(0x5A, 1), ["push", "jump"]);
    assert_eq!(decoder_model(0x83, 0)[0], 2);
    assert_eq!(lines(0x83, 0), ["acc_we", "cy_we"]);
    assert_eq!(lines(0x93, 0), ["acc_we", "cy_we"]);
    assert_eq!(lines(0xA3, 0), ["acc_we"]);
    assert_eq!(lines(0xB3, 0), ["acc_we", "xch_we"]);
    assert_eq!(lines(0xC5, 0), ["b_imm", "acc_we", "ret"]);
    assert_eq!(lines(0xD5, 0), ["b_imm", "acc_we"]);
    for (byte, op) in [
        (0xF0, 9),
        (0xF1, 6),
        (0xF2, 4),
        (0xF3, 7),
        (0xF4, 5),
        (0xF5, 10),
        (0xF6, 11),
        (0xF7, 8),
        (0xF9, 12),
    ] {
        assert_eq!(decoder_model(byte, 0)[0], op, "{byte:#04x}");
    }
    assert_eq!(lines(0xF1, 0), ["cy_we"]);
    assert_eq!(lines(0xF4, 0), ["acc_we"]);
    // Everything else is a NOP: stray bytes, the oracle-only opcodes, the I/O page.
    for byte in [
        0x02u64, 0x0F, 0x30, 0x60, 0x70, 0xE0, 0xF8, 0xFA, 0xFE, 0xFF,
    ] {
        assert_eq!(decoder_model(byte, 0), [0; 12], "{byte:#04x}");
        assert_eq!(decoder_model(byte, 1), [0; 12], "{byte:#04x} phase 1");
    }
    // Phase 1 of a one-byte opcode asserts nothing.
    for byte in [0x01u64, 0x83, 0xA3, 0xB3, 0xC5, 0xD5, 0xF2] {
        assert_eq!(decoder_model(byte, 1), [0; 12], "{byte:#04x}");
    }
}

#[test]
fn jcn_truth_table_by_hand() {
    // 0100: jump if ACC == 0.  1100: jump if ACC != 0.  0010: CY.  0001: TEST.  1xxx inverts.
    assert_eq!(jcn_model(0b0100, 1, 0, 0), 1);
    assert_eq!(jcn_model(0b0100, 0, 0, 0), 0);
    assert_eq!(jcn_model(0b1100, 1, 0, 0), 0);
    assert_eq!(jcn_model(0b1100, 0, 0, 0), 1);
    assert_eq!(jcn_model(0b0010, 0, 1, 0), 1);
    assert_eq!(jcn_model(0b0010, 1, 0, 1), 0);
    assert_eq!(jcn_model(0b0001, 0, 0, 1), 1);
    assert_eq!(
        jcn_model(0b0000, 1, 1, 1),
        0,
        "no test selected: never taken"
    );
    assert_eq!(
        jcn_model(0b1000, 0, 0, 0),
        1,
        "no test selected, inverted: always taken"
    );
    assert_eq!(
        jcn_model(0b0111, 0, 0, 1),
        1,
        "the selected tests are OR-ed"
    );
}
