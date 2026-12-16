//! # The Ingot-G1 encoding, as data
//!
//! Section 2.2 of `GPU00-ingot-g1.md` packs every instruction into one byte, and every one of
//! the 256 bytes decodes (there is no illegal instruction):
//!
//! ```text
//!  bit  7 6 5 4 3 2 1 0
//!       0 o o o d d s s    two-register ops   rd <- rd OP rs          (0x00 - 0x7F)
//!       1 0 d d i i i i    LDI rd, imm4                                (0x80 - 0xBF)
//!       1 1 0 0 d d k k    unary on rd: SHL / SHR / NOT / SWP          (0xC0 - 0xCF)
//!       1 1 0 1 d d s s    RDS rd, sel   (read X / Y / F / LANE)       (0xD0 - 0xDF)
//!       1 1 1 0 0 0 s s    OUT rs                                      (0xE0 - 0xE3)
//!       1 1 1 0 0 1 0 0    MSET    1 1 1 0 0 1 0 1    MNOT             (0xE4, 0xE5)
//!       1 1 1 1 1 1 1 1    END                                         (0xFF)
//!       every other byte   NOP (reserved)                             (0xE6 - 0xFE)
//! ```
//!
//! This module is the *plain* decoder: a byte becomes an [`Instr`] by an ordinary `match`. It
//! serves the assembler, the validator and the plain interpreter. The model proper
//! ([`crate::step`]) decodes with bit-level predicates over `BvDomain`; the two are written
//! separately on purpose, and an exhaustive test checks they agree on all 256 bytes.
//!
//! A worked example: `XOR r0,r1` is `0 101 00 01` = `0x51`. The `0` selects "two-register",
//! `101` is XOR (op 5), `00` is rd = r0, `01` is rs = r1.

/// GPU lanes in the array (`lanes`, spec section 2.1).
pub const LANES: usize = 4;
/// General registers per lane.
pub const REGS: usize = 4;
/// The shader budget: instruction slots (= clocks) per group (spec section 4.2).
pub const SLOTS: usize = 16;
/// The register width, `W`.
pub const WIDTH: usize = 8;
/// The colour register width: `RRGGBB`.
pub const COLOUR_BITS: usize = 6;
/// The byte of `END`.
pub const END_BYTE: u8 = 0xFF;
/// The byte of `MSET`.
pub const MSET_BYTE: u8 = 0xE4;
/// The byte of `MNOT`.
pub const MNOT_BYTE: u8 = 0xE5;

/// The eight two-register operations, numbered by the `ooo` field.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Op2 {
    /// `rd <- rs`
    Mov = 0,
    /// `rd <- rd + rs`
    Add = 1,
    /// `rd <- rd - rs`
    Sub = 2,
    /// `rd <- rd AND rs`
    And = 3,
    /// `rd <- rd OR rs`
    Or = 4,
    /// `rd <- rd XOR rs`
    Xor = 5,
    /// `m <- m_eff AND (rd == rs)`
    CmpEq = 6,
    /// `m <- m_eff AND (rd < rs)` (unsigned)
    CmpLt = 7,
}

impl Op2 {
    const ALL: [Op2; 8] = [
        Op2::Mov,
        Op2::Add,
        Op2::Sub,
        Op2::And,
        Op2::Or,
        Op2::Xor,
        Op2::CmpEq,
        Op2::CmpLt,
    ];

    /// The op for the 3-bit field `n` (higher bits are ignored).
    pub fn from_bits(n: u8) -> Op2 {
        Op2::ALL[usize::from(n & 7)]
    }

    /// The assembly mnemonic.
    pub fn mnemonic(self) -> &'static str {
        ["MOV", "ADD", "SUB", "AND", "OR", "XOR", "CMPEQ", "CMPLT"][self as usize]
    }

    /// True for the two compares, which update the mask instead of a register.
    pub fn is_compare(self) -> bool {
        matches!(self, Op2::CmpEq | Op2::CmpLt)
    }
}

/// The four one-register operations, numbered by the `kk` field.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Op1 {
    /// `rd <- (rd << 1) mod 256`
    Shl = 0,
    /// `rd <- rd >> 1`, logical
    Shr = 1,
    /// `rd <- NOT rd`
    Not = 2,
    /// `rd <- {rd[3:0], rd[7:4]}`
    Swp = 3,
}

impl Op1 {
    /// The op for the 2-bit field `n` (higher bits are ignored).
    pub fn from_bits(n: u8) -> Op1 {
        [Op1::Shl, Op1::Shr, Op1::Not, Op1::Swp][usize::from(n & 3)]
    }

    /// The assembly mnemonic.
    pub fn mnemonic(self) -> &'static str {
        ["SHL", "SHR", "NOT", "SWP"][self as usize]
    }
}

/// What `RDS` reads.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sel {
    /// `4*g + k`
    X = 0,
    /// the line number divided by two
    Y = 1,
    /// the frame counter
    F = 2,
    /// the lane number `k`
    Lane = 3,
}

impl Sel {
    /// The selector for the 2-bit field `n` (higher bits are ignored).
    pub fn from_bits(n: u8) -> Sel {
        [Sel::X, Sel::Y, Sel::F, Sel::Lane][usize::from(n & 3)]
    }

    /// The assembly spelling.
    pub fn name(self) -> &'static str {
        ["X", "Y", "F", "LANE"][self as usize]
    }
}

/// One decoded instruction.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Instr {
    /// `rd <- rd OP rs` (or a compare, which updates the mask).
    Two {
        /// The operation.
        op: Op2,
        /// Destination (and first source).
        rd: u8,
        /// Second source.
        rs: u8,
    },
    /// `rd <- 0000:imm4`
    Ldi {
        /// Destination.
        rd: u8,
        /// The 4-bit immediate.
        imm: u8,
    },
    /// A one-register operation.
    One {
        /// The operation.
        op: Op1,
        /// Destination (and source).
        rd: u8,
    },
    /// `rd <- X | Y | F | LANE`
    Rds {
        /// Destination.
        rd: u8,
        /// What to read.
        sel: Sel,
    },
    /// `c <- rs[5:0]`
    Out {
        /// Source.
        rs: u8,
    },
    /// `m <- 1`
    Mset,
    /// `m <- NOT m_eff`
    Mnot,
    /// `done <- 1`
    End,
    /// A reserved byte `0xE6..=0xFE`, decoded as a no-op. The byte is kept so that
    /// [`encode`] is the inverse of [`decode`] on all 256 values.
    Nop(u8),
}

/// Decode one byte. Total: every byte is an instruction (spec section 2.2).
pub fn decode(b: u8) -> Instr {
    let dd = (b >> 2) & 3;
    let ss = b & 3;
    match b {
        0x00..=0x7F => Instr::Two {
            op: Op2::from_bits(b >> 4),
            rd: dd,
            rs: ss,
        },
        0x80..=0xBF => Instr::Ldi {
            rd: (b >> 4) & 3,
            imm: b & 15,
        },
        0xC0..=0xCF => Instr::One {
            op: Op1::from_bits(b),
            rd: dd,
        },
        0xD0..=0xDF => Instr::Rds {
            rd: dd,
            sel: Sel::from_bits(b),
        },
        0xE0..=0xE3 => Instr::Out { rs: ss },
        MSET_BYTE => Instr::Mset,
        MNOT_BYTE => Instr::Mnot,
        END_BYTE => Instr::End,
        _ => Instr::Nop(b),
    }
}

/// Encode an instruction; the inverse of [`decode`] (operand fields are masked to their width).
pub fn encode(i: Instr) -> u8 {
    match i {
        Instr::Two { op, rd, rs } => ((op as u8) << 4) | ((rd & 3) << 2) | (rs & 3),
        Instr::Ldi { rd, imm } => 0x80 | ((rd & 3) << 4) | (imm & 15),
        Instr::One { op, rd } => 0xC0 | ((rd & 3) << 2) | op as u8,
        Instr::Rds { rd, sel } => 0xD0 | ((rd & 3) << 2) | sel as u8,
        Instr::Out { rs } => 0xE0 | (rs & 3),
        Instr::Mset => MSET_BYTE,
        Instr::Mnot => MNOT_BYTE,
        Instr::End => END_BYTE,
        Instr::Nop(b) => b,
    }
}

impl Instr {
    /// The registers this instruction **reads** (spec section 2.3, "Which operands are
    /// reads"): `MOV` reads only `rs`; `LDI` and `RDS` read nothing; the unary ops read `rd`;
    /// the other two-register ops and both compares read `rd` and `rs`; `OUT` reads `rs`.
    pub fn reads(self) -> Vec<u8> {
        match self {
            Instr::Two {
                op: Op2::Mov, rs, ..
            } => vec![rs],
            Instr::Two { rd, rs, .. } => vec![rd & 3, rs & 3],
            Instr::One { rd, .. } => vec![rd & 3],
            Instr::Out { rs } => vec![rs & 3],
            _ => Vec::new(),
        }
    }

    /// The register this instruction writes (predicated), if any. Compares write the mask,
    /// not a register.
    pub fn writes_reg(self) -> Option<u8> {
        match self {
            Instr::Two { op, rd, .. } if !op.is_compare() => Some(rd & 3),
            Instr::Ldi { rd, .. } | Instr::One { rd, .. } | Instr::Rds { rd, .. } => Some(rd & 3),
            _ => None,
        }
    }

    /// The assembly text of the instruction.
    pub fn text(self) -> String {
        match self {
            Instr::Two { op, rd, rs } => format!("{} r{rd},r{rs}", op.mnemonic()),
            Instr::Ldi { rd, imm } => format!("LDI r{rd},{imm}"),
            Instr::One { op, rd } => format!("{} r{rd}", op.mnemonic()),
            Instr::Rds { rd, sel } => format!("RDS r{rd},{}", sel.name()),
            Instr::Out { rs } => format!("OUT r{rs}"),
            Instr::Mset => "MSET".to_string(),
            Instr::Mnot => "MNOT".to_string(),
            Instr::End => "END".to_string(),
            Instr::Nop(b) => format!("NOP # reserved 0x{b:02X}"),
        }
    }
}
