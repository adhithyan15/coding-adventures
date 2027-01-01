//! # The opcode table: the data side (`ING07` section 5, "What anchors the table")
//!
//! Three artefacts say what each of the 256 first bytes means, and they are written differently
//! on purpose:
//!
//! ```text
//!   1. step::decode / step::step   the model's OWN `match` on the opcode fields   (step.rs)
//!   2. this module                  the isa-table DATA, built from the committed file
//!   3. the two oracles              intel8008-simulator, intel8008-gatelevel      (tests)
//! ```
//!
//! This module is item 2. It does **not** hold a hand-copied table: the rows come from
//! `code/specs/data/ingot8/isa-table.tsv`, embedded at compile time by `ingot8-isa-table-check`
//! (which parses it with hostile-text rules and checks it against both oracles), so there is
//! exactly one source of the data. `step` never reads this module; the unit tests compare the
//! two byte by byte, so a wrong row cannot hide behind a right `match`, nor the reverse.
//!
//! The table is **not independent of the decoder it will feed** (ING07 section 5): a row wrong
//! in the same way here and in both oracles would survive, which is why "compatible" is defined
//! by the oracles.

use ingot8_isa_table_check::{committed, MemAccess};
use std::sync::OnceLock;

/// The class of an instruction: the `class` column of the table (ING07 section 3.6).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Class {
    /// Register or memory copy: 37 valid slots (F8).
    Mov,
    /// Move immediate.
    Mvi,
    /// Increment.
    Inr,
    /// Decrement.
    Dcr,
    /// ALU, register or `M` source (`ADD ADC SUB SBB ANA XRA ORA CMP`).
    Alu,
    /// ALU, immediate source (`ADI ACI SUI SBI ANI XRI ORI CPI`).
    AluI,
    /// Rotate `A` (`RLC RRC RAL RAR`).
    Rot,
    /// Input from a port.
    In,
    /// Output to a port.
    Out,
    /// Unconditional jump.
    Jmp,
    /// Conditional jump.
    Jcc,
    /// Unconditional call.
    Cal,
    /// Conditional call.
    Ccc,
    /// Unconditional return (`0x3F`).
    Ret,
    /// Conditional return (15 bytes, F9).
    Rcc,
    /// Restart: one-byte call to `n * 8`.
    Rst,
    /// Halt (`0x76`, `0xFF`).
    Hlt,
    /// Not an instruction: the model faults (63 bytes).
    Undef,
}

impl Class {
    /// Parse the table's class name.
    pub fn from_name(name: &str) -> Option<Class> {
        Some(match name {
            "MOV" => Class::Mov,
            "MVI" => Class::Mvi,
            "INR" => Class::Inr,
            "DCR" => Class::Dcr,
            "ALU" => Class::Alu,
            "ALUI" => Class::AluI,
            "ROT" => Class::Rot,
            "IN" => Class::In,
            "OUT" => Class::Out,
            "JMP" => Class::Jmp,
            "JCC" => Class::Jcc,
            "CAL" => Class::Cal,
            "CCC" => Class::Ccc,
            "RET" => Class::Ret,
            "RCC" => Class::Rcc,
            "RST" => Class::Rst,
            "HLT" => Class::Hlt,
            "UNDEF" => Class::Undef,
            _ => return None,
        })
    }

    /// The class name as the table spells it.
    pub fn name(self) -> &'static str {
        match self {
            Class::Mov => "MOV",
            Class::Mvi => "MVI",
            Class::Inr => "INR",
            Class::Dcr => "DCR",
            Class::Alu => "ALU",
            Class::AluI => "ALUI",
            Class::Rot => "ROT",
            Class::In => "IN",
            Class::Out => "OUT",
            Class::Jmp => "JMP",
            Class::Jcc => "JCC",
            Class::Cal => "CAL",
            Class::Ccc => "CCC",
            Class::Ret => "RET",
            Class::Rcc => "RCC",
            Class::Rst => "RST",
            Class::Hlt => "HLT",
            Class::Undef => "UNDEF",
        }
    }
}

/// One row of the table, in the form the model's tests and the later decoder need.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OpInfo {
    /// The first byte.
    pub byte: u8,
    /// Is it an instruction (193 bytes) or not (63)?
    pub defined: bool,
    /// Instruction length in bytes, 1..=3.
    pub length: u8,
    /// The mnemonic with operand data removed; `-` for an undefined byte.
    pub mnemonic: String,
    /// Its class.
    pub class: Class,
    /// Register written (a letter of `B C D E H L M A`), if any.
    pub dst: Option<char>,
    /// Register read as the explicit operand, if any.
    pub src: Option<char>,
    /// The flag tested by a conditional transfer (`C Z S P`), if any.
    pub cond: Option<char>,
    /// `T` (taken when the flag is set) or `F` (taken when clear), if conditional.
    pub sense: Option<char>,
    /// The port of `IN` (0..=7) or the 5-bit field of `OUT`, if any.
    pub port: Option<u8>,
    /// How it touches `M`.
    pub mem: MemAccess,
    /// The bus-cycle types in order (`IF`, `MR`, `MW`, `IO`).
    pub bus: Vec<String>,
    /// Bus cycles (three clocks each) for a running core, 1..=3 (the model's own count is
    /// [`crate::step::cycles_of`]).
    pub cycles: u8,
}

/// The 256 rows, indexed by first byte, built once from the committed `isa-table.tsv`.
///
/// # Panics
///
/// Only if the committed file is broken or names an unknown class, which the unit tests (and the
/// table crate's own tests) would report first.
pub fn table() -> &'static [OpInfo; 256] {
    static TABLE: OnceLock<Box<[OpInfo; 256]>> = OnceLock::new();
    TABLE.get_or_init(|| {
        let t = committed();
        let rows: Vec<OpInfo> = t
            .rows()
            .iter()
            .map(|r| OpInfo {
                byte: r.byte,
                defined: r.defined,
                length: r.length as u8,
                mnemonic: r.mnemonic.clone(),
                class: Class::from_name(&r.class).expect("the committed table names a known class"),
                dst: r.dst,
                src: r.src,
                cond: r.cond,
                sense: r.sense,
                port: r.port,
                mem: r.mem,
                bus: r.bus.clone(),
                cycles: r.cycles as u8,
            })
            .collect();
        let boxed: Box<[OpInfo; 256]> = rows
            .into_boxed_slice()
            .try_into()
            .expect("the committed table has 256 rows");
        boxed
    })
}

/// The row of a first byte.
pub fn info(byte: u8) -> &'static OpInfo {
    &table()[byte as usize]
}

/// How many first bytes are defined (193 in the committed table).
pub fn defined_count() -> usize {
    table().iter().filter(|r| r.defined).count()
}
