//! # The opcode table: which first bytes are instructions, and how long they are
//!
//! A plain table, written from PF46 sections 4.2 and 4.3 and **not** derived from
//! [`crate::step`]: the step function decodes with bit-vector equalities, this file with a
//! `match`. Two spellings of the same table is the point; a test requires them to agree on
//! all 256 first bytes (length and, for the undefined ones, the `NOP` rule).
//!
//! ```text
//!   byte     instruction     bytes        byte     instruction     bytes
//!   00       NOP               1          8n       ADD Rn            1
//!   01       HLT               1          9n       SUB Rn            1
//!   1c       JCN c,a8          2          An       LD  Rn            1
//!   2p (p even) FIM Pp,d8     2          Bn       XCH Rn            1
//!   4h       JUN h:a8          2          Cn       BBL n             1
//!   5h       JMS h:a8          2          Dn       LDM n             1
//!   F0 CLB  F1 CLC  F2 IAC  F3 CMC  F4 CMA  F5 RAL  F6 RAR  F7 TCC  F9 TCS   (1 byte each)
//! ```
//!
//! That is 21 opcodes (PF46d decision D7): tier A (16), tier A2 (`CLB RAL RAR`) and tier B
//! (`NOP TCS`). Every other first byte is **undefined** and executes as a one-byte `NOP`
//! (PF46 section 4.3 tier D, section 6.4 "Unimplemented opcodes are one byte").

/// What the table knows about one defined opcode.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OpInfo {
    /// The 4004 mnemonic, upper case (one word, no operands).
    pub mnemonic: &'static str,
    /// Instruction length in bytes: 2 for `JCN FIM JUN JMS`, else 1.
    pub len: u8,
}

const fn one(mnemonic: &'static str) -> Option<OpInfo> {
    Some(OpInfo { mnemonic, len: 1 })
}

const fn two(mnemonic: &'static str) -> Option<OpInfo> {
    Some(OpInfo { mnemonic, len: 2 })
}

/// How many of the 256 first bytes are defined: `NOP HLT`, 16 `JCN`, 8 `FIM`, 16 each of `JUN JMS`,
/// 16 each of `ADD SUB LD XCH BBL LDM`, and 9 of the `F` row.
pub const DEFINED_BYTES: usize = 2 + 16 + 8 + 2 * 16 + 6 * 16 + 9;

/// Decode a first byte; `None` if it is not one of the 21 defined opcodes.
///
/// ```
/// use ingot4_isa::opcodes::{decode, OpInfo};
/// assert_eq!(decode(0xD5), Some(OpInfo { mnemonic: "LDM", len: 1 }));
/// assert_eq!(decode(0x50).map(|o| o.len), Some(2)); // JMS
/// assert_eq!(decode(0x21), None);                   // SRC: undefined here, so a NOP
/// ```
pub fn decode(byte: u8) -> Option<OpInfo> {
    match byte >> 4 {
        0x0 => match byte {
            0x00 => one("NOP"),
            0x01 => one("HLT"),
            _ => None,
        },
        0x1 => two("JCN"),
        0x2 if byte & 1 == 0 => two("FIM"),
        0x4 => two("JUN"),
        0x5 => two("JMS"),
        0x8 => one("ADD"),
        0x9 => one("SUB"),
        0xA => one("LD"),
        0xB => one("XCH"),
        0xC => one("BBL"),
        0xD => one("LDM"),
        0xF => match byte & 0xF {
            0x0 => one("CLB"),
            0x1 => one("CLC"),
            0x2 => one("IAC"),
            0x3 => one("CMC"),
            0x4 => one("CMA"),
            0x5 => one("RAL"),
            0x6 => one("RAR"),
            0x7 => one("TCC"),
            0x9 => one("TCS"),
            _ => None,
        },
        _ => None,
    }
}

/// The instruction length the model uses for `byte`: 2 for the four two-byte opcodes, else 1
/// (an undefined byte is a one-byte `NOP`).
pub fn length(byte: u8) -> u8 {
    decode(byte).map_or(1, |o| o.len)
}

/// The mnemonic of the instruction `byte` executes as; `"NOP"` for an undefined byte.
pub fn mnemonic(byte: u8) -> &'static str {
    decode(byte).map_or("NOP", |o| o.mnemonic)
}
