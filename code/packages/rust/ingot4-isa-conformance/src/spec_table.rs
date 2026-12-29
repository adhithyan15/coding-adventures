//! The opcode list, read from the PF46 spec text itself.
//!
//! The coverage tests must not take their list of opcodes from the model's decoder (that would
//! check the model against itself), so this module parses the instruction table of
//! `PF46-ingot-4-cpu.md`, embedded at compile time:
//!
//! * section 4.2: the 17 rows `| n | `MNEMONIC operands` | `bbbb bbbb` | semantics | bytes | clocks | ... |`;
//! * section 4.3: tier A2 (`CLB` `RAL` `RAR`) and tier B (`NOP`, `TCS`), written as
//!   `` `CLB` (`0xF0`: ... ``.  `TCS` already has its row 8; `NOP` has only its 4.3 entry.
//!
//! The encoding column writes each opcode as a bit pattern: `0` and `1` are fixed bits, a
//! letter (`N`, `R`, `C`, `P`, `A`) is a free field bit.  [`SpecOpcode::bytes`] expands it.

/// The spec text (PF46, section 4).
pub const PF46: &str = include_str!("../../../../specs/PF46-ingot-4-cpu.md");

/// One opcode row of the spec.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SpecOpcode {
    /// `LDM`, `ADD`, ...
    pub mnemonic: String,
    /// Bits of the first byte that are fixed.
    pub mask: u8,
    /// Their values.
    pub value: u8,
    /// Instruction length in bytes.
    pub bytes: u8,
    /// Clocks the spec states.
    pub clocks: u8,
}

impl SpecOpcode {
    /// Every first byte this row covers (the free bits take all values).
    pub fn first_bytes(&self) -> Vec<u8> {
        (0..=255u8)
            .filter(|b| b & self.mask == self.value)
            .collect()
    }
}

/// Turn `1101 NNNN` into `(mask, value)`.
fn pattern(bits: &str) -> Option<(u8, u8)> {
    let bits: Vec<char> = bits.chars().filter(|c| !c.is_whitespace()).collect();
    if bits.len() != 8 {
        return None;
    }
    let (mut mask, mut value) = (0u8, 0u8);
    for c in bits {
        mask <<= 1;
        value <<= 1;
        match c {
            '0' => mask |= 1,
            '1' => {
                mask |= 1;
                value |= 1;
            }
            _ => {}
        }
    }
    Some((mask, value))
}

/// The text between the first pair of backticks in `s`.
fn first_code(s: &str) -> Option<&str> {
    let a = s.find('`')? + 1;
    let b = s[a..].find('`')? + a;
    Some(&s[a..b])
}

/// Parse the opcode list out of `text` (normally [`PF46`]).  Returns the 21 opcodes of
/// tiers A, A2 and B in table order, or a message saying what was not found.
pub fn parse_opcodes(text: &str) -> Result<Vec<SpecOpcode>, String> {
    let mut out: Vec<SpecOpcode> = Vec::new();
    // Section 4.2: the numbered rows.
    for line in text.lines() {
        let cells: Vec<&str> = line.split('|').map(str::trim).collect();
        if cells.len() < 8 || cells[1].parse::<u32>().is_err() {
            continue;
        }
        let (Some(name), Some(bits)) = (first_code(cells[2]), first_code(cells[3])) else {
            continue;
        };
        let Some((mask, value)) = pattern(bits) else {
            continue;
        };
        let (Ok(bytes), Ok(clocks)) = (cells[5].parse::<u8>(), cells[6].parse::<u8>()) else {
            continue;
        };
        out.push(SpecOpcode {
            mnemonic: name.split_whitespace().next().unwrap_or("").to_string(),
            mask,
            value,
            bytes,
            clocks,
        });
    }
    // Section 4.3, tiers A2 and B: "`NAME` (`0xHH`".
    for line in text
        .lines()
        .filter(|l| l.starts_with("| **A2") || l.starts_with("| **B"))
    {
        let mut rest = line;
        while let Some(at) = rest.find("` (`0x") {
            // The mnemonic is the text after the last backtick before "` (`0x".
            let name = rest[..at].rsplit('`').next().unwrap_or("");
            let hex = rest
                .get(at + 6..at + 8)
                .ok_or_else(|| format!("{name}: `0x` is not followed by two hex digits"))?;
            let value = u8::from_str_radix(hex, 16).map_err(|e| format!("{name}: {e}"))?;
            if !out.iter().any(|o| o.mnemonic == name) {
                out.push(SpecOpcode {
                    mnemonic: name.to_string(),
                    mask: 0xFF,
                    value,
                    bytes: 1,
                    clocks: 1,
                });
            }
            rest = rest.get(at + 8..).unwrap_or("");
        }
    }
    if out.len() == 21 {
        Ok(out)
    } else {
        Err(format!(
            "expected the 21 opcodes of PF46 4.2 and 4.3, found {}",
            out.len()
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_spec_lists_21_opcodes_with_the_documented_encodings() {
        let ops = parse_opcodes(PF46).unwrap();
        let find = |m: &str| ops.iter().find(|o| o.mnemonic == m).unwrap();
        assert_eq!((find("LDM").mask, find("LDM").value), (0xF0, 0xD0));
        assert_eq!(find("FIM").first_bytes().len(), 8);
        assert_eq!(find("JCN").bytes, 2);
        assert_eq!(find("NOP").first_bytes(), vec![0x00]);
        assert_eq!(find("RAL").first_bytes(), vec![0xF5]);
    }

    #[test]
    fn a_table_with_the_wrong_row_count_is_refused() {
        assert!(parse_opcodes("no table here")
            .unwrap_err()
            .contains("found 0"));
    }

    #[test]
    fn bad_patterns_are_ignored() {
        assert_eq!(pattern("1101 NNN"), None);
        assert_eq!(pattern("0010 PPP0"), Some((0xF1, 0x20)));
        assert_eq!(first_code("no ticks"), None);
        assert_eq!(first_code("`open"), None);
    }

    #[test]
    fn a_short_or_non_ascii_tier_b_line_is_an_error_not_a_panic() {
        // Ends right after "0x"; and "0x" followed by a 3-byte character (a slice at +8 would split it).
        for t in [
            "| **B - x** | `NOP` (`0x",
            "| **B - x** | `NOP` (`0x0",
            "| **B - x** | `NOP` (`0x\u{20ac}`",
        ] {
            let e = parse_opcodes(t).unwrap_err();
            assert!(e.contains("NOP"), "{e}");
        }
    }

    #[test]
    fn a_bad_hex_in_tier_b_is_reported() {
        let t = "| **B - x** | `NOP` (`0xZZ`: x) |";
        assert!(parse_opcodes(t).unwrap_err().contains("NOP"));
    }
}
