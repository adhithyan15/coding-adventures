//! # The Ingot-4 instruction decoder
//!
//! The decoder is a pure function of the instruction byte and the fetch phase. This file is
//! its **specification** (hashed into the receipt's `spec` field), written as a *table*: one
//! row per opcode family, saying which bytes it matches (`byte & mask == value`), in which
//! phase, and which control lines it asserts.
//!
//! ## Where each fact comes from
//!
//! * Which bytes are which instruction, and what each does (what it writes, whether it takes
//!   a second byte): PF46 section 4.2 (the subset) and 4.3 (decisions: every other byte is a
//!   one-byte NOP, `SRC` and `ISZ` included).
//! * The phase model (one-byte instructions act in the clock that reads them, two-byte
//!   instructions act in the clock that reads the second byte): PF46 section 6.1 and PF46d
//!   section 4.1.
//! * The **names and meanings of the control lines** (`b_imm`, `acc_we`, `cy_we`, `xch_we`,
//!   `fim_we`, `push`, `ret`, `jump`, `jcn`, `halt`, `next_phase`) and the `alu_op` of each
//!   opcode: PF46d sections 4.1 to 4.3 and the header comment of
//!   `ingot4-netlist/src/decoder.rs`. PF46 section 4 has no control-line table; the table
//!   below copies that header's assignments, so for the *names* of the lines this file is
//!   not independent of the builder's documentation.
//!
//! What is independent is the **shape**: the netlist (`ingot4_netlist::decode`) is one AND per
//! high nibble and an OR per line; this file never reads that network. And
//! `tests/pf46_semantics.rs` re-derives every line from the instruction semantics of PF46
//! section 4.2 (which opcodes write `ACC`, write `CY`, push, pop, jump, halt, take a second
//! byte), without this table, and checks the native form, this specification and the netlist
//! against it on all 512 inputs.
//!
//! ```text
//!  byte   name  phase 0 (first or only byte)         phase 1 (second byte)
//!  -----  ----  ------------------------------------  ---------------------
//!  0x01   HLT   halt
//!  0x1C   JCN   next_phase                            jcn
//!  0x2P   FIM   next_phase (P even only)              fim_we
//!  0x4A   JUN   next_phase                            jump
//!  0x5A   JMS   next_phase                            jump push
//!  0x8R   ADD   alu_op=2 acc_we cy_we
//!  0x9R   SUB   alu_op=3 acc_we cy_we
//!  0xAR   LD    alu_op=1 acc_we
//!  0xBR   XCH   alu_op=1 acc_we xch_we
//!  0xCN   BBL   alu_op=1 b_imm acc_we ret
//!  0xDN   LDM   alu_op=1 b_imm acc_we
//!  0xF0   CLB   alu_op=9  acc_we cy_we      0xF5 RAL  alu_op=10 acc_we cy_we
//!  0xF1   CLC   alu_op=6  cy_we             0xF6 RAR  alu_op=11 acc_we cy_we
//!  0xF2   IAC   alu_op=4  acc_we cy_we      0xF7 TCC  alu_op=8  acc_we cy_we
//!  0xF3   CMC   alu_op=7  cy_we             0xF9 TCS  alu_op=12 acc_we cy_we
//!  0xF4   CMA   alu_op=5  acc_we
//! ```
//!
//! **Every other byte decodes as NOP** (every line 0, `alu_op = 0`), and **phase 1 of a
//! one-byte opcode asserts nothing**, so a corrupted phase flop cannot execute an instruction
//! twice. A row matches in one phase only, and no two rows of one phase overlap, so OR-ing the
//! rows that match is the same as picking the one that matches.
//!
//! ## Two forms
//!
//! [`DecoderSpec`] runs in both domains (the table is evaluated as comparisons and a
//! multiplexer per row). [`decoder_native`] is a second spelling as a plain `match` on the two
//! nibbles of the byte, with no table at all; enumeration compares the two on all 512
//! (byte, phase) pairs.
//!
//! Ports, in order. Inputs: `op[8]`, `phase`. Outputs: `alu_op[4]`, `b_imm`, `acc_we`,
//! `cy_we`, `xch_we`, `fim_we`, `push`, `ret`, `jump`, `jcn`, `halt`, `next_phase`.

use hw_proof::{BvDomain, NativeIo, NativeOut, Spec, SpecIo, SpecOut};

/// The one-bit control lines, in output-port order, after `alu_op`.
pub const LINES: [&str; 11] = [
    "b_imm",
    "acc_we",
    "cy_we",
    "xch_we",
    "fim_we",
    "push",
    "ret",
    "jump",
    "jcn",
    "halt",
    "next_phase",
];

// A row's effect is one 15-bit word: bits 0 to 3 are `alu_op`, bit 4 + k is `LINES[k]`.
const B_IMM: u16 = 1 << 4;
const ACC: u16 = 1 << 5;
const CY: u16 = 1 << 6;
const XCH: u16 = 1 << 7;
const FIM: u16 = 1 << 8;
const PUSH: u16 = 1 << 9;
const RET: u16 = 1 << 10;
const JUMP: u16 = 1 << 11;
const JCN: u16 = 1 << 12;
const HALT: u16 = 1 << 13;
const NEXT: u16 = 1 << 14;

/// One row of the table: `(phase, mask, value, word)`. In `phase`, a byte with
/// `byte & mask == value` asserts `word`.
type Row = (u8, u8, u8, u16);

/// One row per opcode family (see the header for the sources).
const TABLE: [Row; 24] = [
    (0, 0xFF, 0x01, HALT),
    (0, 0xF0, 0x10, NEXT),
    (0, 0xF1, 0x20, NEXT),
    (0, 0xF0, 0x40, NEXT),
    (0, 0xF0, 0x50, NEXT),
    (0, 0xF0, 0x80, 2 | ACC | CY),
    (0, 0xF0, 0x90, 3 | ACC | CY),
    (0, 0xF0, 0xA0, 1 | ACC),
    (0, 0xF0, 0xB0, 1 | ACC | XCH),
    (0, 0xF0, 0xC0, 1 | B_IMM | ACC | RET),
    (0, 0xF0, 0xD0, 1 | B_IMM | ACC),
    (0, 0xFF, 0xF0, 9 | ACC | CY),
    (0, 0xFF, 0xF1, 6 | CY),
    (0, 0xFF, 0xF2, 4 | ACC | CY),
    (0, 0xFF, 0xF3, 7 | CY),
    (0, 0xFF, 0xF4, 5 | ACC),
    (0, 0xFF, 0xF5, 10 | ACC | CY),
    (0, 0xFF, 0xF6, 11 | ACC | CY),
    (0, 0xFF, 0xF7, 8 | ACC | CY),
    (0, 0xFF, 0xF9, 12 | ACC | CY),
    (1, 0xF0, 0x10, JCN),
    (1, 0xF1, 0x20, FIM),
    (1, 0xF0, 0x40, JUMP),
    (1, 0xF0, 0x50, JUMP | PUSH),
];

/// The decoder specification (the table above).
#[derive(Clone, Copy, Debug, Default)]
pub struct DecoderSpec;

impl Spec for DecoderSpec {
    fn eval<D: BvDomain>(&self, d: &mut D, io: &SpecIo<D::V>) -> SpecOut<D::V> {
        let (op, phase) = (&io.inputs[0], &io.inputs[1]);
        let nphase = d.not(phase);
        let zero = d.constant(15, 0);
        let mut word = zero.clone();
        for &(row_phase, row_mask, row_value, row_word) in &TABLE {
            let mask = d.constant(8, u128::from(row_mask));
            let want = d.constant(8, u128::from(row_value));
            let masked = d.and(op, &mask);
            let byte_hit = d.eq(&masked, &want);
            let in_phase = if row_phase == 0 { &nphase } else { phase };
            let hit = d.and(&byte_hit, in_phase);
            let effect = d.constant(15, u128::from(row_word));
            let this = d.mux(&hit, &effect, &zero);
            word = d.or(&word, &this);
        }
        let mut outputs = vec![d.slice(&word, 3, 0)];
        for k in 0..LINES.len() {
            outputs.push(d.bit(&word, 4 + k));
        }
        SpecOut {
            outputs,
            next: None,
        }
    }
}

/// The control lines for `(byte, phase)` as plain integers: `alu_op` then [`LINES`].
pub fn decoder_model(byte: u64, phase: u64) -> [u64; 12] {
    let (hi, lo) = (byte >> 4, byte & 15);
    // alu_op, b_imm, acc_we, cy_we, xch_we, fim_we, push, ret, jump, jcn, halt, next_phase
    let mut o = [0u64; 12];
    if phase == 0 {
        match (hi, lo) {
            (0, 1) => o[10] = 1,
            (1, _) | (4, _) | (5, _) => o[11] = 1,
            (2, l) if l % 2 == 0 => o[11] = 1,
            (8, _) => o = [2, 0, 1, 1, 0, 0, 0, 0, 0, 0, 0, 0],
            (9, _) => o = [3, 0, 1, 1, 0, 0, 0, 0, 0, 0, 0, 0],
            (10, _) => o = [1, 0, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0],
            (11, _) => o = [1, 0, 1, 0, 1, 0, 0, 0, 0, 0, 0, 0],
            (12, _) => o = [1, 1, 1, 0, 0, 0, 0, 1, 0, 0, 0, 0],
            (13, _) => o = [1, 1, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0],
            (15, 0) => o = [9, 0, 1, 1, 0, 0, 0, 0, 0, 0, 0, 0],
            (15, 1) => o = [6, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0, 0],
            (15, 2) => o = [4, 0, 1, 1, 0, 0, 0, 0, 0, 0, 0, 0],
            (15, 3) => o = [7, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0, 0],
            (15, 4) => o = [5, 0, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0],
            (15, 5) => o = [10, 0, 1, 1, 0, 0, 0, 0, 0, 0, 0, 0],
            (15, 6) => o = [11, 0, 1, 1, 0, 0, 0, 0, 0, 0, 0, 0],
            (15, 7) => o = [8, 0, 1, 1, 0, 0, 0, 0, 0, 0, 0, 0],
            (15, 9) => o = [12, 0, 1, 1, 0, 0, 0, 0, 0, 0, 0, 0],
            _ => {}
        }
    } else {
        match (hi, lo) {
            (1, _) => o[9] = 1,
            (2, l) if l % 2 == 0 => o[5] = 1,
            (4, _) => o[8] = 1,
            (5, _) => {
                o[8] = 1;
                o[6] = 1;
            }
            _ => {}
        }
    }
    o
}

/// The native-integer form of the decoder specification (VER18 7.5).
pub fn decoder_native(io: &NativeIo) -> NativeOut {
    NativeOut {
        outputs: decoder_model(io.inputs[0] & 255, io.inputs[1] & 1).to_vec(),
        next: 0,
    }
}
