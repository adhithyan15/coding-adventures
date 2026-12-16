//! # The assembler
//!
//! Text in, a [`ShaderImage`] out. The syntax is the one of the golden table in spec
//! section 8:
//!
//! ```text
//!   LDI r0,3 ; SWP r0 ; OUT r0 ; END            -> 83 C3 E0 FF
//! ```
//!
//! * Instructions are separated by a newline **or** a semicolon (the golden table writes them
//!   with `;`).
//! * `#` starts a comment that runs to the end of the line. (`;` cannot, because it is the
//!   separator.)
//! * Mnemonics and selectors are case-insensitive; registers are `r0..r3`; an `LDI`
//!   immediate is decimal or `0x` hex, `0..=15`.
//! * More than 16 instructions is [`AsmError::TooLong`], reported against the budget.
//!
//! [`disassemble`] is the inverse for a byte string; `assemble(disassemble(b)) == b` for every
//! defined byte (a reserved byte is shown as a comment and re-assembles to nothing, so the
//! round trip is only claimed for the 247 defined ones).
//!
//! ## The image rotation
//!
//! [`assemble`] returns the natural, slot-ordered image. Burning it into the ROM is a second
//! step, [`ShaderImage::rom_image`], which applies the one-clock rotation of spec
//! section 3.3 (`rom[a] = slot[(a + 1) mod 16]`); [`assemble_rom`] does both.

use crate::error::AsmError;
use crate::image::ShaderImage;
use crate::opcodes::{decode, encode, Instr, Op1, Op2, Sel, SLOTS};

/// Assemble `src` into a shader.
pub fn assemble(src: &str) -> Result<ShaderImage, AsmError> {
    let mut bytes = Vec::new();
    let stripped = src
        .lines()
        .map(|l| l.split('#').next().unwrap_or(""))
        .collect::<Vec<_>>()
        .join("\n");
    for item in stripped.split(['\n', ';']) {
        let item = item.trim();
        if item.is_empty() {
            continue;
        }
        bytes.push(encode(parse_one(bytes.len() + 1, item)?));
    }
    ShaderImage::new(&bytes).map_err(|_| AsmError::TooLong { bytes: bytes.len() })
}

/// Assemble and rotate: the 16 bytes for the external ROM.
pub fn assemble_rom(src: &str) -> Result<[u8; SLOTS], AsmError> {
    Ok(assemble(src)?.rom_image())
}

/// The assembly text of a byte string, one instruction per line.
pub fn disassemble(bytes: &[u8]) -> String {
    bytes
        .iter()
        .map(|&b| decode(b).text())
        .collect::<Vec<_>>()
        .join("\n")
}

fn reg(line: usize, s: &str) -> Result<u8, AsmError> {
    let t = s.trim().to_ascii_lowercase();
    match t.as_str() {
        "r0" => Ok(0),
        "r1" => Ok(1),
        "r2" => Ok(2),
        "r3" => Ok(3),
        _ => Err(AsmError::BadRegister {
            line,
            text: s.trim().to_string(),
        }),
    }
}

fn imm(line: usize, s: &str) -> Result<u8, AsmError> {
    let t = s.trim().to_ascii_lowercase();
    let parsed = match t.strip_prefix("0x") {
        Some(h) => u8::from_str_radix(h, 16),
        None => t.parse::<u8>(),
    };
    match parsed {
        Ok(v) if v <= 15 => Ok(v),
        _ => Err(AsmError::BadImmediate {
            line,
            text: s.trim().to_string(),
        }),
    }
}

fn selector(line: usize, s: &str) -> Result<Sel, AsmError> {
    match s.trim().to_ascii_uppercase().as_str() {
        "X" => Ok(Sel::X),
        "Y" => Ok(Sel::Y),
        "F" => Ok(Sel::F),
        "LANE" => Ok(Sel::Lane),
        _ => Err(AsmError::BadSelector {
            line,
            text: s.trim().to_string(),
        }),
    }
}

fn arity(line: usize, ops: &[&str], expected: usize) -> Result<(), AsmError> {
    if ops.len() == expected {
        Ok(())
    } else {
        Err(AsmError::OperandCount {
            line,
            expected,
            got: ops.len(),
        })
    }
}

fn parse_one(line: usize, item: &str) -> Result<Instr, AsmError> {
    let (mnemonic, rest) = match item.split_once(char::is_whitespace) {
        Some((m, r)) => (m, r.trim()),
        None => (item, ""),
    };
    let ops: Vec<&str> = if rest.is_empty() {
        Vec::new()
    } else {
        rest.split(',').collect()
    };
    let m = mnemonic.to_ascii_uppercase();
    let two = [
        ("MOV", Op2::Mov),
        ("ADD", Op2::Add),
        ("SUB", Op2::Sub),
        ("AND", Op2::And),
        ("OR", Op2::Or),
        ("XOR", Op2::Xor),
        ("CMPEQ", Op2::CmpEq),
        ("CMPLT", Op2::CmpLt),
    ];
    let one = [
        ("SHL", Op1::Shl),
        ("SHR", Op1::Shr),
        ("NOT", Op1::Not),
        ("SWP", Op1::Swp),
    ];
    if let Some(&(_, op)) = two.iter().find(|(n, _)| *n == m) {
        arity(line, &ops, 2)?;
        return Ok(Instr::Two {
            op,
            rd: reg(line, ops[0])?,
            rs: reg(line, ops[1])?,
        });
    }
    if let Some(&(_, op)) = one.iter().find(|(n, _)| *n == m) {
        arity(line, &ops, 1)?;
        return Ok(Instr::One {
            op,
            rd: reg(line, ops[0])?,
        });
    }
    match m.as_str() {
        "LDI" => {
            arity(line, &ops, 2)?;
            Ok(Instr::Ldi {
                rd: reg(line, ops[0])?,
                imm: imm(line, ops[1])?,
            })
        }
        "RDS" => {
            arity(line, &ops, 2)?;
            Ok(Instr::Rds {
                rd: reg(line, ops[0])?,
                sel: selector(line, ops[1])?,
            })
        }
        "OUT" => {
            arity(line, &ops, 1)?;
            Ok(Instr::Out {
                rs: reg(line, ops[0])?,
            })
        }
        "MSET" => arity(line, &ops, 0).map(|_| Instr::Mset),
        "MNOT" => arity(line, &ops, 0).map(|_| Instr::Mnot),
        "END" => arity(line, &ops, 0).map(|_| Instr::End),
        "NOP" => arity(line, &ops, 0).map(|_| Instr::Two {
            op: Op2::Mov,
            rd: 0,
            rs: 0,
        }),
        _ => Err(AsmError::UnknownMnemonic {
            line,
            text: mnemonic.to_string(),
        }),
    }
}
