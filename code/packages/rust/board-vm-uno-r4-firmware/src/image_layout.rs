//! # Can this linked image be flashed, and will its constructors run? (#24278)
//!
//! Reads a linked 32-bit little-endian ELF and answers, without any tool:
//!
//! 1. Is everything that goes into the raw binary loaded inside the sketch's
//!    flash? `objcopy -O binary` writes one file from the lowest load address
//!    to the highest, so a single section loaded in RAM makes it 512 MB.
//! 2. Are the constructor tables in flash, run where they are stored, and
//!    bounded by the symbols the walker uses?
//! 3. Does the code call the walker? That a call exists, not that it comes
//!    before anything: `lib.rs` reads each image's source for the order.
//! 4. Is there no `.init` or `.ctors` section? Those are the older ways to
//!    run code before `main`; nothing here runs them.
//! 5. Is there still room to grow? An image within [`FLASH_HEADROOM`] of the
//!    end of flash fails now, while there is room to fix it, and not on the
//!    change that no longer links.
//!
//! Every odd shape is a fault: an image this cannot read is not passed.
//!
//! The artifact tool runs it on each build before `objcopy`; the package
//! `BUILD` runs it on every image that needs no Arduino core, one of which
//! (`uno-r4-constructor-probe`) has a constructor, so a table that is not
//! emitted, placed or walked fails the build. It reads the image; it does not
//! execute it.

extern crate std;
use std::vec::Vec;

/// The sketch's flash: after the bootloader, to the end of code flash.
pub const FLASH_START: u32 = 0x0000_4000;
pub const FLASH_END: u32 = 0x0004_0000;
/// What an image must leave free at the end of flash.
pub const FLASH_HEADROOM: u32 = 8 * 1024;
/// The walker every image must call ([`crate::constructors`]).
pub const WALKER: &str = "board_vm_run_constructors";
const TABLE_START: &str = "__board_vm_ctors_start";
const TABLE_END: &str = "__board_vm_ctors_end";

const PT_LOAD: u32 = 1;
const SHT_SYMTAB: u32 = 2;
const SHT_NOBITS: u32 = 8;
const SHT_INIT_ARRAY: u32 = 14;
const SHT_PREINIT_ARRAY: u32 = 16;
const SHF_ALLOC: u32 = 2;
const SHF_EXECINSTR: u32 = 4;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ImageReport {
    /// What `objcopy -O binary` would write.
    pub binary_bytes: u32,
    pub constructors: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ImageFault {
    /// Not a little-endian ELF32, or a header points outside the file.
    Malformed,
    /// Nothing is loaded at the start of flash.
    NoVectorTable,
    OutsideFlash {
        load_address: u32,
        bytes: u32,
    },
    /// A constructor table that does not run from where it is stored, or is
    /// outside the walked range.
    Constructors,
    MissingSymbol(&'static str),
    WalkerNeverCalled,
    /// An `.init` or `.ctors` section, which nothing runs.
    UnrunInitializers,
    /// Less than [`FLASH_HEADROOM`] of flash is left.
    NoHeadroom {
        free_bytes: u32,
    },
}

impl core::fmt::Display for ImageFault {
    fn fmt(&self, out: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::Malformed => write!(out, "not a readable ELF32 image"),
            Self::NoVectorTable => write!(out, "nothing loads at the start of flash"),
            Self::OutsideFlash {
                load_address,
                bytes,
            } => write!(
                out,
                "{bytes} bytes load at {load_address:#010x}, outside flash"
            ),
            Self::Constructors => write!(out, "the constructor table is not placed for the walker"),
            Self::MissingSymbol(name) => write!(out, "no symbol {name}"),
            Self::WalkerNeverCalled => write!(out, "nothing calls {WALKER}"),
            Self::UnrunInitializers => write!(out, ".init or .ctors, which nothing runs"),
            Self::NoHeadroom { free_bytes } => write!(
                out,
                "{free_bytes} bytes of flash left, under the {FLASH_HEADROOM} kept free"
            ),
        }
    }
}

struct Section {
    /// Offset of the name in the section name table.
    name: u32,
    kind: u32,
    flags: u32,
    address: u32,
    offset: u32,
    size: u32,
    link: u32,
}

fn bytes(elf: &[u8], offset: u32, len: u32) -> Result<&[u8], ImageFault> {
    let start = offset as usize;
    start
        .checked_add(len as usize)
        .and_then(|end| elf.get(start..end))
        .ok_or(ImageFault::Malformed)
}

fn u16_at(elf: &[u8], offset: u32) -> Result<u16, ImageFault> {
    let b = bytes(elf, offset, 2)?;
    Ok(u16::from_le_bytes([b[0], b[1]]))
}

fn u32_at(elf: &[u8], offset: u32) -> Result<u32, ImageFault> {
    let b = bytes(elf, offset, 4)?;
    Ok(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
}

/// The offsets of a header table's entries.
fn entries(
    elf: &[u8],
    at: u32,
    size_at: u32,
    count_at: u32,
    size: u32,
) -> Result<Vec<u32>, ImageFault> {
    let table = u32_at(elf, at)?;
    if u32::from(u16_at(elf, size_at)?) != size {
        return Err(ImageFault::Malformed);
    }
    let count = u32::from(u16_at(elf, count_at)?);
    bytes(elf, table, count * size)?;
    Ok((0..count).map(|index| table + index * size).collect())
}

fn sections(elf: &[u8]) -> Result<Vec<Section>, ImageFault> {
    entries(elf, 32, 46, 48, 40)?
        .into_iter()
        .map(|at| {
            Ok(Section {
                name: u32_at(elf, at)?,
                kind: u32_at(elf, at + 4)?,
                flags: u32_at(elf, at + 8)?,
                address: u32_at(elf, at + 12)?,
                offset: u32_at(elf, at + 16)?,
                size: u32_at(elf, at + 20)?,
                link: u32_at(elf, at + 24)?,
            })
        })
        .collect()
}

/// Whether any section that is loaded holds the older kinds of initializer.
fn unrun_initializers(elf: &[u8], sections: &[Section]) -> Result<bool, ImageFault> {
    let names = sections
        .get(usize::from(u16_at(elf, 50)?))
        .ok_or(ImageFault::Malformed)?;
    let names = bytes(elf, names.offset, names.size)?;
    for section in sections {
        if section.flags & SHF_ALLOC == 0 || section.size == 0 {
            continue;
        }
        let name = names
            .get(section.name as usize..)
            .and_then(|tail| tail.split(|&b| b == 0).next())
            .ok_or(ImageFault::Malformed)?;
        if name == b".init" || name == b".ctors" || name.starts_with(b".ctors.") {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Where a section's bytes are loaded: by the segment that carries them.
fn load_address(elf: &[u8], section: &Section) -> Result<u32, ImageFault> {
    for at in entries(elf, 28, 42, 44, 32)? {
        let (kind, offset) = (u32_at(elf, at)?, u32_at(elf, at + 4)?);
        let (physical, file_size) = (u32_at(elf, at + 12)?, u32_at(elf, at + 16)?);
        if kind == PT_LOAD && section.offset >= offset && section.offset - offset < file_size {
            return physical
                .checked_add(section.offset - offset)
                .ok_or(ImageFault::Malformed);
        }
    }
    Err(ImageFault::Malformed)
}

/// The value of a defined symbol.
fn symbol(elf: &[u8], sections: &[Section], name: &'static str) -> Result<u32, ImageFault> {
    for table in sections.iter().filter(|s| s.kind == SHT_SYMTAB) {
        let strings = sections
            .get(table.link as usize)
            .ok_or(ImageFault::Malformed)?;
        let strings = bytes(elf, strings.offset, strings.size)?;
        for entry in bytes(elf, table.offset, table.size)?.as_chunks::<16>().0 {
            let start = u32::from_le_bytes([entry[0], entry[1], entry[2], entry[3]]) as usize;
            let found = strings
                .get(start..)
                .and_then(|tail| tail.split(|&b| b == 0).next());
            let defined = entry[14] != 0 || entry[15] != 0;
            if defined && found == Some(name.as_bytes()) {
                return Ok(u32::from_le_bytes([entry[4], entry[5], entry[6], entry[7]]));
            }
        }
    }
    Err(ImageFault::MissingSymbol(name))
}

/// The target of a Thumb `BL` or `B.W` at `at`, if the two halfwords are one.
fn branch_target(at: u32, first: u16, second: u16) -> Option<u32> {
    if first & 0xF800 != 0xF000 || !matches!(second & 0xD000, 0xD000 | 0x9000) {
        return None;
    }
    let (first, second) = (u32::from(first), u32::from(second));
    let sign = (first >> 10) & 1;
    let i1 = 1 ^ ((second >> 13) & 1) ^ sign;
    let i2 = 1 ^ ((second >> 11) & 1) ^ sign;
    let raw =
        (sign << 24) | (i1 << 23) | (i2 << 22) | ((first & 0x3FF) << 12) | ((second & 0x7FF) << 1);
    // Sign-extend the 25-bit offset; it counts from the next instruction + 4.
    let offset = ((raw << 7) as i32) >> 7;
    Some(at.wrapping_add(4).wrapping_add(offset as u32))
}

fn calls(elf: &[u8], sections: &[Section], target: u32) -> Result<bool, ImageFault> {
    for code in sections.iter().filter(|s| s.flags & SHF_EXECINSTR != 0) {
        let text = bytes(elf, code.offset, code.size)?;
        let halfword = |i: usize| u16::from_le_bytes([text[i], text[i + 1]]);
        let mut i = 0;
        while i + 4 <= text.len() {
            let at = code.address.wrapping_add(i as u32);
            if branch_target(at, halfword(i), halfword(i + 2)) == Some(target) {
                return Ok(true);
            }
            i += 2;
        }
    }
    Ok(false)
}

/// Check a linked Uno R4 image.
pub fn check_image(elf: &[u8]) -> Result<ImageReport, ImageFault> {
    if bytes(elf, 0, 6)? != b"\x7fELF\x01\x01" {
        return Err(ImageFault::Malformed);
    }
    let sections = sections(elf)?;
    if unrun_initializers(elf, &sections)? {
        return Err(ImageFault::UnrunInitializers);
    }

    let (mut lowest, mut highest) = (u32::MAX, 0u32);
    for section in &sections {
        if section.flags & SHF_ALLOC == 0 || section.kind == SHT_NOBITS || section.size == 0 {
            continue;
        }
        let load = load_address(elf, section)?;
        let end = load
            .checked_add(section.size)
            .ok_or(ImageFault::Malformed)?;
        if load < FLASH_START || end > FLASH_END {
            return Err(ImageFault::OutsideFlash {
                load_address: load,
                bytes: section.size,
            });
        }
        lowest = lowest.min(load);
        highest = highest.max(end);
    }
    if lowest != FLASH_START {
        return Err(ImageFault::NoVectorTable);
    }

    let start = symbol(elf, &sections, TABLE_START)?;
    let end = symbol(elf, &sections, TABLE_END)?;
    if end < start || !(end - start).is_multiple_of(4) {
        return Err(ImageFault::Constructors);
    }
    let mut walked = 0u32;
    for table in &sections {
        if !matches!(table.kind, SHT_INIT_ARRAY | SHT_PREINIT_ARRAY) || table.size == 0 {
            continue;
        }
        let inside = table.address >= start
            && table
                .address
                .checked_add(table.size)
                .is_some_and(|table_end| table_end <= end);
        if !inside || load_address(elf, table)? != table.address {
            return Err(ImageFault::Constructors);
        }
        walked += table.size;
    }
    // Nothing else may sit between the symbols: it would be called.
    if walked != end - start {
        return Err(ImageFault::Constructors);
    }

    let walker = symbol(elf, &sections, WALKER)? & !1;
    if !calls(elf, &sections, walker)? {
        return Err(ImageFault::WalkerNeverCalled);
    }
    let free_bytes = FLASH_END - highest;
    if free_bytes < FLASH_HEADROOM {
        return Err(ImageFault::NoHeadroom { free_bytes });
    }
    Ok(ImageReport {
        binary_bytes: highest - lowest,
        constructors: walked / 4,
    })
}

pub mod sample;

#[cfg(test)]
mod tests;
