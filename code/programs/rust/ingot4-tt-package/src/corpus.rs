//! # The golden programs, read from the committed corpus
//!
//! `code/specs/data/ingot4/golden/<name>.expect.json` is written by the
//! `ingot4-golden` program from the two 4004 oracles and the Ingot-4 netlist,
//! and checked in lock step there.  This module only **reads** it; the package
//! never invents an expectation.
//!
//! ```json
//! { "name": "G1", "bytes": 12, "steps": 11, "halted": true, "acc": 0,
//!   "carry": 0, "pc": 3, "registers": [0, 0, 5, 7, 12, 0, ...],
//!   "image": "500301d5b2d7b3f1a283b4c0" }
//! ```
//!
//! The file is small and has a fixed shape (it is generated), so a few
//! string searches read it; no JSON crate is needed.

use std::path::Path;

use crate::safe_fs;

/// The programs the package runs, in order.  U1 is the hand-assembled one
/// (it exercises opcodes the Nib compiler does not emit); G5e is the variant of
/// G5 that halts through the error path.
pub const PROGRAMS: [&str; 9] = ["G1", "G2", "G3", "G4", "G5", "G5e", "G6", "G7", "U1"];

/// One program and the final state the golden corpus expects.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Program {
    /// File stem, e.g. `G1`.
    pub name: String,
    /// The program image, byte 0 first (at most 256 bytes: the W=8 window).
    pub image: Vec<u8>,
    /// Instructions retired up to and including `HLT`.
    pub steps: u64,
    /// Expected `R0..R15`.
    pub regs: [u8; 16],
    /// Expected `ACC` at halt.
    pub acc: u8,
    /// Expected `CY` at halt.
    pub carry: u8,
    /// Expected `PC` after `HLT` (the byte after the `HLT`, modulo 256).
    pub pc: u8,
    /// What the testbench drives on `uio_in` (bit 7 is the `TEST` pin): `00` for
    /// the golden programs, whose 4004 oracles tie `TEST` low.
    pub uio_in: u8,
    /// Where the expectation comes from, written into the `.exp` file as a comment.
    pub source: String,
}

impl Program {
    /// Upper bound on the clock cycles from reset release to `HALTED`: one
    /// cycle per byte, at most two bytes per instruction, plus the two cycles
    /// the reset synchronizer holds the core in reset and a margin of 2.
    pub fn cycle_budget(&self) -> u64 {
        2 * self.steps + 4
    }

    /// The image as `$readmemh` text: one byte per line, lowercase hex.
    pub fn hex_text(&self) -> String {
        self.image.iter().map(|b| format!("{b:02x}\n")).collect()
    }

    /// The expectation as `$readmemh` text, 19 lines: `R0..R15`, `ACC`, `CY`, `PC`.
    pub fn exp_text(&self) -> String {
        let mut s = format!(
            "// expected final state of {}: R0..R15, ACC, CY, PC\n// source: {}\n",
            self.name, self.source
        );
        for r in self.regs {
            s.push_str(&format!("{r:02x}\n"));
        }
        s.push_str(&format!(
            "{:02x}\n{:02x}\n{:02x}\n",
            self.acc, self.carry, self.pc
        ));
        s
    }
}

/// The text after `"key":` up to the next `,` or line end, trimmed.
fn raw<'a>(text: &'a str, key: &str) -> Result<&'a str, String> {
    let pat = format!("\"{key}\":");
    let at = text
        .find(&pat)
        .ok_or_else(|| format!("missing key {key}"))?;
    let rest = &text[at + pat.len()..];
    let end = rest.find(['\n', ',']).unwrap_or(rest.len());
    Ok(rest[..end].trim())
}

fn number(text: &str, key: &str) -> Result<u64, String> {
    raw(text, key)?
        .parse()
        .map_err(|_| format!("key {key} is not a number"))
}

fn byte(text: &str, key: &str) -> Result<u8, String> {
    u8::try_from(number(text, key)?).map_err(|_| format!("key {key} does not fit a byte"))
}

/// Parse one `<name>.expect.json`.
pub fn parse(name: &str, text: &str) -> Result<Program, String> {
    let quoted = format!("\"{name}\"");
    if raw(text, "name")? != quoted {
        return Err(format!("{name}: the file names another program"));
    }
    if raw(text, "halted")? != "true" {
        return Err(format!("{name}: the golden run did not halt"));
    }
    // The register list: `"registers": [0, 0, 5, ...]`.
    let at = text.find("\"registers\":").ok_or("missing key registers")?;
    let open = text[at..].find('[').ok_or("registers: no [")? + at;
    let close = text[open..].find(']').ok_or("registers: no ]")? + open;
    let regs_v: Vec<u8> = text[open + 1..close]
        .split(',')
        .map(|t| t.trim().parse::<u8>().map_err(|_| "registers: not a byte"))
        .collect::<Result<_, _>>()?;
    let regs: [u8; 16] = regs_v
        .try_into()
        .map_err(|_| "registers: not 16 values".to_string())?;
    if regs.iter().any(|&r| r > 15) {
        return Err(format!("{name}: a register value is not a nibble"));
    }
    // The image: a quoted hex string.
    let img = raw(text, "image")?.trim_matches('"');
    if img.len() % 2 != 0 || img.is_empty() || img.len() > 512 {
        return Err(format!("{name}: bad image length"));
    }
    let image = (0..img.len() / 2)
        .map(|i| u8::from_str_radix(&img[2 * i..2 * i + 2], 16).map_err(|_| "image: not hex"))
        .collect::<Result<Vec<u8>, _>>()?;
    if image.len() as u64 != number(text, "bytes")? {
        return Err(format!("{name}: image length differs from \"bytes\""));
    }
    let acc = byte(text, "acc")?;
    let carry = byte(text, "carry")?;
    if acc > 15 || carry > 1 {
        return Err(format!("{name}: acc or carry out of range"));
    }
    Ok(Program {
        name: name.to_string(),
        image,
        steps: number(text, "steps")?,
        regs,
        acc,
        carry,
        // The PC is 8 bits wide on this profile.
        pc: (number(text, "pc")? & 0xFF) as u8,
        uio_in: 0,
        source: format!(
            "code/specs/data/ingot4/golden/{name}.expect.json (lock step of the two 4004 oracles and the Ingot-4 netlist; TEST low)"
        ),
    })
}

/// Read every program of [`PROGRAMS`] from `dir`.
pub fn load(dir: &Path) -> Result<Vec<Program>, String> {
    PROGRAMS
        .iter()
        .map(|n| {
            let p = dir.join(format!("{n}.expect.json"));
            let text = safe_fs::read_capped_text(&p)
                .map_err(|e| format!("cannot read {n}.expect.json: {e}"))?;
            let prog = parse(n, &text)?;
            let hx = safe_fs::read_capped_text(&dir.join(format!("{n}.hex")))
                .map_err(|e| format!("cannot read {n}.hex: {e}"))?;
            if intel_hex_bytes(&hx)? != prog.image {
                return Err(format!(
                    "{n}: {n}.hex and the image in {n}.expect.json differ"
                ));
            }
            Ok(prog)
        })
        .collect()
}

/// The data bytes of an Intel HEX file (`<name>.hex`), in address order from 0.
/// Only record types 00 (data) and 01 (end of file) are accepted, and the
/// checksum of every record is verified.
pub fn intel_hex_bytes(text: &str) -> Result<Vec<u8>, String> {
    let mut out: Vec<u8> = Vec::new();
    let mut ended = false;
    for line in text.lines().map(str::trim).filter(|l| !l.is_empty()) {
        let body = line.strip_prefix(':').ok_or("hex: record without ':'")?;
        let raw = (0..body.len() / 2)
            .map(|i| u8::from_str_radix(body.get(2 * i..2 * i + 2).unwrap_or("zz"), 16))
            .collect::<Result<Vec<u8>, _>>()
            .map_err(|_| "hex: not hex digits")?;
        if body.len() % 2 != 0 || raw.len() < 5 || raw.len() != raw[0] as usize + 5 {
            return Err("hex: bad record length".to_string());
        }
        if raw.iter().fold(0u8, |a, &b| a.wrapping_add(b)) != 0 {
            return Err("hex: bad checksum".to_string());
        }
        match raw[3] {
            0 => {
                let addr = usize::from(raw[1]) << 8 | usize::from(raw[2]);
                if addr != out.len() {
                    return Err("hex: records are not contiguous from 0".to_string());
                }
                out.extend_from_slice(&raw[4..raw.len() - 1]);
            }
            1 => ended = true,
            _ => return Err("hex: unsupported record type".to_string()),
        }
    }
    if ended {
        Ok(out)
    } else {
        Err("hex: no end-of-file record".to_string())
    }
}
