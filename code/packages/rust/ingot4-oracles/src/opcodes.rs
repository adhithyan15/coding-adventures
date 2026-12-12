//! The Ingot-4 opcode table, written down independently of every simulator.
//!
//! The netlist oracle has to say *which instruction it retired* (the
//! `mnemonic` of a trace row) and *how long that instruction is*.  The netlist
//! itself has no mnemonic output, so the adapter keeps this small table.  It is
//! deliberately **not** copied from `intel4004-simulator` or `intel4004-gatelevel`:
//! a mnemonic taken from the reference would agree with the reference by
//! construction and hide a decoder fault (`cpu-lockstep`'s `Oracle` contract).
//! The table is PF46 section 4.2 (Tier A + B, plus `CMC RAL RAR TCC CLB`), the
//! 21 opcodes the six blocks decode (PF46d decision D7).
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
//! Every other byte is *outside the subset*: the netlist executes it as a
//! one-byte `NOP` (PF46 section 4.3) while the 4004 oracles implement some of
//! those bytes (`INC`, `ISZ`, `SRC`, ...) and reject others.  [`decode`] returns
//! `None` for them, and the oracle reports that as undefined behaviour instead of
//! pretending the machines agree.

/// What the table knows about one subset opcode.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Decoded {
    /// The opcode word (a 4004 mnemonic, upper case).
    pub mnemonic: &'static str,
    /// Instruction length in bytes: 1, or 2 for `JCN FIM JUN JMS`.
    pub len: u8,
}

const fn one(mnemonic: &'static str) -> Option<Decoded> {
    Some(Decoded { mnemonic, len: 1 })
}

const fn two(mnemonic: &'static str) -> Option<Decoded> {
    Some(Decoded { mnemonic, len: 2 })
}

/// Decode the first byte of an instruction; `None` if it is outside the subset.
///
/// ```
/// use ingot4_oracles::opcodes::{decode, Decoded};
/// assert_eq!(decode(0xD5), Some(Decoded { mnemonic: "LDM", len: 1 }));
/// assert_eq!(decode(0x50).map(|d| d.len), Some(2)); // JMS
/// assert_eq!(decode(0x21), None); // SRC: not in the subset
/// ```
pub fn decode(byte: u8) -> Option<Decoded> {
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
