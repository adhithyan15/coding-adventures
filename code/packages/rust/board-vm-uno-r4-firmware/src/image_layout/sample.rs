//! A small linked image built by hand, for tests: the layout tests here and
//! the artifact tool's process tests, which fake the compiler.

extern crate std;
use std::{vec, vec::Vec};

/// What to build. The default is a good image with two constructors.
#[derive(Debug, Clone)]
pub struct Sample {
    pub vector_load: u32,
    pub table_address: u32,
    pub table_load: u32,
    pub constructors: u32,
    /// Added to the end symbol.
    pub end_skew: u32,
    pub call_walker: bool,
    /// Leave this symbol out.
    pub omit: Option<&'static str>,
    /// The name of the code section.
    pub code_section: &'static str,
}

impl Default for Sample {
    fn default() -> Self {
        Self {
            vector_load: super::FLASH_START,
            table_address: super::FLASH_START + 0x100,
            table_load: super::FLASH_START + 0x100,
            constructors: 2,
            end_skew: 0,
            call_walker: true,
            omit: None,
            code_section: ".text",
        }
    }
}

const TEXT: u32 = super::FLASH_START + 0x10;
const WALKER_AT: u32 = TEXT + 8;

impl Sample {
    pub fn build(&self) -> Vec<u8> {
        // Sections: null, vectors, text, table, symtab, strtab.
        let vectors = [0u8; 16];
        // BL walker from TEXT (offset 4), or a BX LR; then the walker's BX LR.
        let mut text = if self.call_walker {
            vec![0x00, 0xF0, 0x02, 0xF8]
        } else {
            vec![0x70, 0x47, 0x70, 0x47]
        };
        text.extend([0x70, 0x47, 0x70, 0x47, 0x70, 0x47, 0x70, 0x47]);
        let table = vec![0u8; self.constructors as usize * 4];

        let mut strings = vec![0u8];
        let mut symbols = vec![0u8; 16];
        let end = (self.table_address + table.len() as u32).wrapping_add(self.end_skew);
        for (name, value) in [
            (super::TABLE_START, self.table_address),
            (super::TABLE_END, end),
            (super::WALKER, WALKER_AT | 1),
        ] {
            if self.omit == Some(name) {
                continue;
            }
            for word in [strings.len() as u32, value, 0] {
                symbols.extend(word.to_le_bytes());
            }
            // info, other, section index 2.
            symbols.extend([0x10, 0, 2, 0]);
            strings.extend(name.as_bytes());
            strings.push(0);
        }

        const HEADER: usize = 52;
        const SEGMENTS: usize = 3;
        let mut elf = vec![0u8; HEADER + SEGMENTS * 32];
        let place = |data: &[u8], elf: &mut Vec<u8>| {
            let at = elf.len() as u32;
            elf.extend(data);
            (at, data.len() as u32)
        };
        // The section names: the code section's is the only one looked at.
        let mut names = vec![0u8];
        names.extend(self.code_section.as_bytes());
        names.push(0);

        let placed = [
            place(&vectors, &mut elf),
            place(&text, &mut elf),
            place(&table, &mut elf),
            place(&symbols, &mut elf),
            place(&strings, &mut elf),
            place(&names, &mut elf),
        ];
        let loads = [
            (placed[0], super::FLASH_START, self.vector_load),
            (placed[1], TEXT, TEXT),
            (placed[2], self.table_address, self.table_load),
        ];
        for (index, ((offset, size), address, load)) in loads.into_iter().enumerate() {
            let at = HEADER + index * 32;
            for (word, value) in [1, offset, address, load, size, size, 0, 4]
                .into_iter()
                .enumerate()
            {
                elf[at + word * 4..at + word * 4 + 4].copy_from_slice(&u32::to_le_bytes(value));
            }
        }

        let section_table = elf.len() as u32;
        // (name, type, flags, address, placed index, link)
        let sections = [
            (0u32, 1u32, 2u32, super::FLASH_START, 0usize, 0u32),
            (1, 1, 6, TEXT, 1, 0),
            (0, 14, 3, self.table_address, 2, 0),
            (0, 2, 0, 0, 3, 5),
            (0, 3, 0, 0, 4, 0),
            (0, 3, 0, 0, 5, 0),
        ];
        elf.extend([0u8; 40]);
        for (name, kind, flags, address, data, link) in sections {
            let (offset, size) = placed[data];
            for value in [name, kind, flags, address, offset, size, link, 0, 4, 0] {
                elf.extend(u32::to_le_bytes(value));
            }
        }

        elf[..6].copy_from_slice(b"\x7fELF\x01\x01");
        elf[28..32].copy_from_slice(&(HEADER as u32).to_le_bytes());
        elf[32..36].copy_from_slice(&section_table.to_le_bytes());
        for (at, value) in [
            (42, 32u16),
            (44, SEGMENTS as u16),
            (46, 40),
            (48, 7),
            // Section 6 holds the names.
            (50, 6),
        ] {
            elf[at..at + 2].copy_from_slice(&value.to_le_bytes());
        }
        elf
    }
}
