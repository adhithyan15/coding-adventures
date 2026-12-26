//! # All 256 first bytes (spec sections 5 and 7.1)
//!
//! An opcode table written **independently** of the step function, as plain `match` arms, so
//! that a test can compare the two: the lengths, clock counts and classes here must be what
//! the model does.
//!
//! ```text
//!   00            NOP          20..2F even FIM / odd SRC      60..6F INC    A0..AF LD
//!   01            HLT          30..3F even FIN / odd JIN      70..7F ISZ    B0..BF XCH
//!   02..0F        undefined    40..4F JUN                     80..8F ADD    C0..CF BBL
//!   10..1F        JCN          50..5F JMS                     90..9F SUB    D0..DF LDM
//!   E0..EF        memory and port group                       F0..FD accumulator group
//!   FE, FF        undefined
//! ```

/// How a first byte is classed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Class {
    /// One of the 46 instructions.
    Instruction,
    /// `0x01`, the repository's halt convention (not one of the 46).
    Halt,
    /// Not defined: executes as a one-byte `NOP`, tagged.
    Undefined,
}

/// What a first byte is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OpInfo {
    /// The mnemonic (`"NOP"` for an undefined byte, as it executes).
    pub mnemonic: &'static str,
    /// ROM bytes: 1 or 2.
    pub length: u8,
    /// Netlist clocks: 1 or 2 (`FIN` is the one with 2 clocks and 1 byte).
    pub clocks: u8,
    /// Its class.
    pub class: Class,
}

/// The 16 mnemonics of the `0xE_` group.
const E_GROUP: [&str; 16] = [
    "WRM", "WMP", "WRR", "WPM", "WR0", "WR1", "WR2", "WR3", "SBM", "RDM", "RDR", "ADM", "RD0",
    "RD1", "RD2", "RD3",
];
/// The 14 defined mnemonics of the `0xF_` group.
const F_GROUP: [&str; 14] = [
    "CLB", "CLC", "IAC", "CMC", "CMA", "RAL", "RAR", "TCC", "DAC", "TCS", "STC", "DAA", "KBP",
    "DCL",
];

/// Describe a first byte. Every byte has an answer.
///
/// ```
/// use ingot4x_isa::opcodes::{describe, Class};
/// assert_eq!(describe(0x21).mnemonic, "SRC");
/// assert_eq!((describe(0x30).length, describe(0x30).clocks), (1, 2)); // FIN
/// assert_eq!(describe(0xFE).class, Class::Undefined);
/// ```
pub fn describe(byte: u8) -> OpInfo {
    let (hi, lo) = (byte >> 4, byte & 0xF);
    let one = |mnemonic| OpInfo {
        mnemonic,
        length: 1,
        clocks: 1,
        class: Class::Instruction,
    };
    let two = |mnemonic| OpInfo {
        mnemonic,
        length: 2,
        clocks: 2,
        class: Class::Instruction,
    };
    let undefined = OpInfo {
        mnemonic: "NOP",
        length: 1,
        clocks: 1,
        class: Class::Undefined,
    };
    match (hi, lo) {
        (0x0, 0x0) => one("NOP"),
        (0x0, 0x1) => OpInfo {
            class: Class::Halt,
            ..one("HLT")
        },
        (0x0, _) => undefined,
        (0x1, _) => two("JCN"),
        (0x2, l) if l & 1 == 0 => two("FIM"),
        (0x2, _) => one("SRC"),
        (0x3, l) if l & 1 == 0 => OpInfo {
            clocks: 2,
            ..one("FIN")
        },
        (0x3, _) => one("JIN"),
        (0x4, _) => two("JUN"),
        (0x5, _) => two("JMS"),
        (0x6, _) => one("INC"),
        (0x7, _) => two("ISZ"),
        (0x8, _) => one("ADD"),
        (0x9, _) => one("SUB"),
        (0xA, _) => one("LD"),
        (0xB, _) => one("XCH"),
        (0xC, _) => one("BBL"),
        (0xD, _) => one("LDM"),
        (0xE, l) => one(E_GROUP[usize::from(l)]),
        (_, l) => match F_GROUP.get(usize::from(l)) {
            Some(m) => one(m),
            None => undefined,
        },
    }
}
