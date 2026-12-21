//! # The Ingot-G1 shader decoder, as GPU00 sections 2.2 and 2.3 state it (obligation P2)
//!
//! The decoder is a pure function of the instruction byte and `go`, where `go = NOT done_eff`
//! is the shared freeze (`done AND NOT start`, section 2.4): 2^8 x 2 = 512 inputs. This file is
//! its **specification** (hashed into the receipt's `spec` field), written as a *table*: for each
//! output line, the byte patterns `(mask, value)` that raise it, taken from the encoding diagram
//! of section 2.2.
//!
//! ```text
//!  byte        mnemonic        lines raised (go-gated lines marked *)
//!  ----------  --------------  ------------------------------------------------------------
//!  0 000 dd ss MOV             h_mov  we*            0x00-0x0F    (0x00 is MOV r0,r0, the no-op)
//!  0 001 dd ss ADD             h_add  we*            0x10-0x1F
//!  0 010 dd ss SUB             h_sub  we*            0x20-0x2F
//!  0 011 dd ss AND             h_and  we*            0x30-0x3F
//!  0 100 dd ss OR              h_or   we*            0x40-0x4F
//!  0 101 dd ss XOR             h_xor  we*            0x50-0x5F
//!  0 11x dd ss CMPEQ / CMPLT   cmp*                  0x60-0x7F    (bit 4 picks EQ or LT)
//!  1 0 dd iiii LDI             h_ldi  we*            0x80-0xBF
//!  1100 dd kk  SHL SHR NOT SWP h_unary we*           0xC0-0xCF
//!  1101 dd ss  RDS             h_rds  we*            0xD0-0xDF
//!  111000 ss   OUT             out*                  0xE0-0xE3
//!  0xE4        MSET            mset*
//!  0xE5        MNOT            mnot*
//!  0xFF        END             end*
//!  every other byte (0xE6-0xFE)  NOP: no line, `rd` is still the plain field bits
//! ```
//!
//! `rd` is the destination field the lane reads: bits `[5:4]` for `LDI` and bits `[3:2]` for
//! every other byte. It is a function of the byte for **all 256 bytes** (the decoder is a mux on
//! the `LDI` line and does not care whether the byte writes a register), and this specification
//! says so: a byte with no destination (a `NOP`, `OUT`, `MSET`) still shows its `[3:2]` bits on
//! `rd`, and nothing downstream reads them because `we` is low.
//!
//! The lines that change state (`we out cmp mset mnot end`) are **gated by `go`**: with
//! `go = 0` every one of them is 0 whatever the byte is (P2: "`go = NOT done_eff` gates every
//! state-changing line"). The class selects `h_*` are not gated: they only steer the result
//! mux, and the write enable is what is gated.
//!
//! ## Two forms
//!
//! [`DecoderSpec`] runs in both domains (the table is evaluated as masked compares).
//! [`decoder_native`] is a second spelling as a plain `match` on the high and low nibbles of the
//! byte, with no table; enumeration compares the two on all 512 `(byte, go)` pairs.
//!
//! Ports, in order. Inputs: `byte[8]`, `go`. Outputs: `rd[2]`, then the one-bit lines in the
//! order of [`LINES`].

use hw_proof::{BvDomain, NativeIo, NativeOut, Spec, SpecIo, SpecOut};

/// The one-bit output lines, in output-port order (after `rd`), with whether `go` gates them.
pub const LINES: [(&str, bool); 15] = [
    ("h_mov", false),
    ("h_add", false),
    ("h_sub", false),
    ("h_and", false),
    ("h_or", false),
    ("h_xor", false),
    ("h_ldi", false),
    ("h_unary", false),
    ("h_rds", false),
    ("we", true),
    ("out", true),
    ("cmp", true),
    ("mset", true),
    ("mnot", true),
    ("end", true),
];

/// One pattern: a byte matches when `byte & mask == value`.
type Pat = (u8, u8);

/// The byte patterns of each line, in [`LINES`] order (section 2.2).
fn patterns(line: usize) -> &'static [Pat] {
    match line {
        0 => &[(0xF0, 0x00)],
        1 => &[(0xF0, 0x10)],
        2 => &[(0xF0, 0x20)],
        3 => &[(0xF0, 0x30)],
        4 => &[(0xF0, 0x40)],
        5 => &[(0xF0, 0x50)],
        6 => &[(0xC0, 0x80)],
        7 => &[(0xF0, 0xC0)],
        8 => &[(0xF0, 0xD0)],
        // we: MOV..XOR (0x00-0x5F), LDI, unary, RDS.
        9 => &[
            (0xF0, 0x00),
            (0xF0, 0x10),
            (0xF0, 0x20),
            (0xF0, 0x30),
            (0xF0, 0x40),
            (0xF0, 0x50),
            (0xC0, 0x80),
            (0xF0, 0xC0),
            (0xF0, 0xD0),
        ],
        10 => &[(0xFC, 0xE0)],
        11 => &[(0xE0, 0x60)],
        12 => &[(0xFF, 0xE4)],
        13 => &[(0xFF, 0xE5)],
        _ => &[(0xFF, 0xFF)],
    }
}

/// The decoder specification (the table above).
#[derive(Clone, Copy, Debug, Default)]
pub struct DecoderSpec;

impl Spec for DecoderSpec {
    fn eval<D: BvDomain>(&self, d: &mut D, io: &SpecIo<D::V>) -> SpecOut<D::V> {
        let (byte, go) = (&io.inputs[0], &io.inputs[1]);
        let zero1 = d.constant(1, 0);
        // rd = LDI ? byte[5:4] : byte[3:2]
        let ldi_masked = {
            let m = d.constant(8, 0xC0);
            d.and(byte, &m)
        };
        let ldi_value = d.constant(8, 0x80);
        let is_ldi = d.eq(&ldi_masked, &ldi_value);
        let rd_ldi = d.slice(byte, 5, 4);
        let rd_std = d.slice(byte, 3, 2);
        let rd = d.mux(&is_ldi, &rd_ldi, &rd_std);
        let mut outputs = vec![rd];
        for (line, &(_, gated)) in LINES.iter().enumerate() {
            let mut hit = zero1.clone();
            for &(mask, value) in patterns(line) {
                let m = d.constant(8, u128::from(mask));
                let v = d.constant(8, u128::from(value));
                let masked = d.and(byte, &m);
                let this = d.eq(&masked, &v);
                hit = d.or(&hit, &this);
            }
            outputs.push(if gated { d.and(&hit, go) } else { hit });
        }
        SpecOut {
            outputs,
            next: None,
        }
    }
}

/// The outputs for `(byte, go)` as plain integers: `rd` then the lines of [`LINES`].
pub fn decoder_model(byte: u64, go: u64) -> [u64; 16] {
    let (hi, lo) = (byte >> 4, byte & 15);
    let b = |c: bool| u64::from(c);
    let rd = if hi >> 2 == 2 {
        (byte >> 4) & 3
    } else {
        (byte >> 2) & 3
    };
    let two_reg_write = hi < 6;
    let ldi = hi >> 2 == 2;
    let unary = hi == 12;
    let rds = hi == 13;
    [
        rd,
        b(hi == 0),
        b(hi == 1),
        b(hi == 2),
        b(hi == 3),
        b(hi == 4),
        b(hi == 5),
        b(ldi),
        b(unary),
        b(rds),
        b(two_reg_write || ldi || unary || rds) & go,
        b(hi == 14 && lo < 4) & go,
        b(hi == 6 || hi == 7) & go,
        b(byte == 0xE4) & go,
        b(byte == 0xE5) & go,
        b(byte == 0xFF) & go,
    ]
}

/// The native-integer form of the decoder specification (VER18 7.5).
pub fn decoder_native(io: &NativeIo) -> NativeOut {
    NativeOut {
        outputs: decoder_model(io.inputs[0] & 255, io.inputs[1] & 1).to_vec(),
        next: 0,
    }
}
