//! # Hardened iNES (`NES\x1a`) ROM Container Parser
//!
//! Parses standard 16-byte iNES headers and extracts optional 512-byte trainer,
//! PRG-ROM (`16 KiB` banks), and CHR-ROM (`8 KiB` banks) payloads with strict
//! CWE-20 / CWE-125 / CWE-190 / CWE-400 defenses:
//!
//! - Validates `NES\x1a` magic bytes and minimum 16-byte header length before
//!   reading any fields.
//! - Rejects zero PRG-ROM banks (`ZeroPrgRom`), oversized PRG/CHR/PRG-RAM
//!   declarations (`> 512 KiB` PRG, `> 256 KiB` CHR, `> 32 KiB` PRG-RAM), and
//!   unsupported mapper IDs (`UnsupportedMapper`) **before** allocating any
//!   ROM buffers.
//! - Uses `checked_mul` and `checked_add` for all offset and size arithmetic,
//!   rejecting truncated inputs atomically (`TruncatedRom`).

use sim_nes_ppu::MirroringMode;

use crate::error::NesApuMapperError;

/// Canonical 4-byte iNES magic signature (`"NES\x1a"`).
pub const INES_MAGIC: [u8; 4] = [b'N', b'E', b'S', 0x1A];

/// Size of the fixed iNES header in bytes.
pub const INES_HEADER_SIZE: usize = 16;

/// Size of the optional iNES trainer block in bytes.
pub const INES_TRAINER_SIZE: usize = 512;

/// Unit size of one iNES PRG-ROM bank (16 KiB).
pub const PRG_ROM_BANK_SIZE: usize = 16_384;

/// Unit size of one iNES CHR-ROM bank (8 KiB).
pub const CHR_ROM_BANK_SIZE: usize = 8_192;

/// Unit size of one PRG-RAM bank (8 KiB).
pub const PRG_RAM_BANK_SIZE: usize = 8_192;

/// Hard CWE-400 cap on PRG-ROM size (`512 KiB`, 32 banks of 16 KiB).
pub const MAX_PRG_ROM_BYTES: usize = 512 * 1024;

/// Hard CWE-400 cap on CHR-ROM size (`256 KiB`, 32 banks of 8 KiB).
pub const MAX_CHR_ROM_BYTES: usize = 256 * 1024;

/// Hard CWE-400 cap on PRG-RAM size (`32 KiB`, 4 banks of 8 KiB).
pub const MAX_PRG_RAM_BYTES: usize = 32 * 1024;

/// Maximum number of 16 KiB PRG-ROM banks permitted (`32`).
pub const MAX_PRG_BANKS_16K: u8 = 32;

/// Maximum number of 8 KiB CHR-ROM banks permitted (`32`).
pub const MAX_CHR_BANKS_8K: u8 = 32;

/// Returns `true` if `mapper_id` is supported (`NROM = 0`, `MMC1 = 1`, `MMC3 = 4`).
pub const fn is_supported_mapper(mapper_id: u16) -> bool {
    matches!(mapper_id, 0 | 1 | 4)
}

/// Validates iNES bank counts and mapper ID against CWE-400 caps, matching
/// `validate_ines_header_counts` in `code/specs/sim-nes-apu-mappers.warrant`.
///
/// # Errors
///
/// Returns [`NesApuMapperError::ZeroPrgRom`],
/// [`NesApuMapperError::PrgRomTooLarge`],
/// [`NesApuMapperError::ChrRomTooLarge`], or
/// [`NesApuMapperError::UnsupportedMapper`].
pub const fn validate_ines_header_counts(
    prg_banks_16k: u8,
    chr_banks_8k: u8,
    mapper_id: u16,
) -> Result<bool, NesApuMapperError> {
    if prg_banks_16k == 0 {
        return Err(NesApuMapperError::ZeroPrgRom);
    }
    if prg_banks_16k > MAX_PRG_BANKS_16K {
        return Err(NesApuMapperError::PrgRomTooLarge {
            bytes: (prg_banks_16k as usize) * PRG_ROM_BANK_SIZE,
            max: MAX_PRG_ROM_BYTES,
        });
    }
    if chr_banks_8k > MAX_CHR_BANKS_8K {
        return Err(NesApuMapperError::ChrRomTooLarge {
            bytes: (chr_banks_8k as usize) * CHR_ROM_BANK_SIZE,
            max: MAX_CHR_ROM_BYTES,
        });
    }
    if !is_supported_mapper(mapper_id) {
        return Err(NesApuMapperError::UnsupportedMapper { mapper_id });
    }
    Ok(true)
}

/// Validated metadata decoded from a 16-byte iNES header.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct InesHeader {
    /// Number of 16 KiB PRG-ROM banks.
    pub prg_banks_16k: u8,
    /// Number of 8 KiB CHR-ROM banks (`0` indicates CHR-RAM).
    pub chr_banks_8k: u8,
    /// Total PRG-ROM payload length in bytes.
    pub prg_rom_bytes: usize,
    /// Total CHR-ROM payload length in bytes (`0` indicates CHR-RAM).
    pub chr_rom_bytes: usize,
    /// Total PRG-RAM allocation size in bytes (`8_192..=32_768`).
    pub prg_ram_bytes: usize,
    /// Decoded iNES mapper number (`0`, `1`, or `4`).
    pub mapper_id: u16,
    /// Initial nametable mirroring mode.
    pub mirroring: MirroringMode,
    /// Battery-backed PRG-RAM flag (Flags 6 bit 1).
    pub has_battery: bool,
    /// 512-byte trainer presence flag (Flags 6 bit 2).
    pub has_trainer: bool,
}

/// Validated iNES ROM image parsed from untrusted bytes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InesRom {
    /// Parsed and validated 16-byte header metadata.
    pub header: InesHeader,
    /// Optional 512-byte trainer block (`$7000`–`$71FF`).
    pub trainer: Option<Box<[u8]>>,
    /// PRG-ROM payload (`16 KiB`..=`512 KiB`).
    pub prg_rom: Vec<u8>,
    /// CHR-ROM payload (empty when cartridge uses 8 KiB CHR-RAM).
    pub chr_rom: Vec<u8>,
}

/// Parses and validates a 16-byte iNES header without allocating heap memory.
///
/// # Errors
///
/// Rejects truncated headers, bad magic signatures, zero PRG-ROM, oversized
/// PRG/CHR/PRG-RAM counts, arithmetic overflows, or unsupported mappers.
pub fn parse_ines_header(bytes: &[u8]) -> Result<InesHeader, NesApuMapperError> {
    if bytes.len() < INES_HEADER_SIZE {
        return Err(NesApuMapperError::TruncatedRom {
            expected: INES_HEADER_SIZE,
            actual: bytes.len(),
        });
    }
    if bytes[0..4] != INES_MAGIC {
        return Err(NesApuMapperError::InvalidInesMagic);
    }

    let prg_banks_16k = bytes[4];
    let chr_banks_8k = bytes[5];
    let flags6 = bytes[6];
    let flags7 = bytes[7];
    let prg_ram_units = if bytes[8] == 0 { 1 } else { bytes[8] };

    let mapper_id = (((flags7 as u16) & 0xF0) | ((flags6 as u16) >> 4)) & 0x00FF;
    validate_ines_header_counts(prg_banks_16k, chr_banks_8k, mapper_id)?;

    let prg_rom_bytes = (prg_banks_16k as usize)
        .checked_mul(PRG_ROM_BANK_SIZE)
        .ok_or(NesApuMapperError::ArithmeticOverflow {
            context: "ines prg_rom_bytes",
        })?;
    if prg_rom_bytes > MAX_PRG_ROM_BYTES {
        return Err(NesApuMapperError::PrgRomTooLarge {
            bytes: prg_rom_bytes,
            max: MAX_PRG_ROM_BYTES,
        });
    }

    let chr_rom_bytes = (chr_banks_8k as usize)
        .checked_mul(CHR_ROM_BANK_SIZE)
        .ok_or(NesApuMapperError::ArithmeticOverflow {
            context: "ines chr_rom_bytes",
        })?;
    if chr_rom_bytes > MAX_CHR_ROM_BYTES {
        return Err(NesApuMapperError::ChrRomTooLarge {
            bytes: chr_rom_bytes,
            max: MAX_CHR_ROM_BYTES,
        });
    }

    let prg_ram_bytes = (prg_ram_units as usize)
        .checked_mul(PRG_RAM_BANK_SIZE)
        .ok_or(NesApuMapperError::ArithmeticOverflow {
            context: "ines prg_ram_bytes",
        })?;
    if prg_ram_bytes > MAX_PRG_RAM_BYTES {
        return Err(NesApuMapperError::PrgRamTooLarge {
            bytes: prg_ram_bytes,
            max: MAX_PRG_RAM_BYTES,
        });
    }

    let has_battery = (flags6 & 0x02) != 0;
    let has_trainer = (flags6 & 0x04) != 0;
    let four_screen = (flags6 & 0x08) != 0;
    let mirroring = if four_screen {
        MirroringMode::FourScreen
    } else if (flags6 & 0x01) != 0 {
        MirroringMode::Vertical
    } else {
        MirroringMode::Horizontal
    };

    Ok(InesHeader {
        prg_banks_16k,
        chr_banks_8k,
        prg_rom_bytes,
        chr_rom_bytes,
        prg_ram_bytes,
        mapper_id,
        mirroring,
        has_battery,
        has_trainer,
    })
}

/// Parses a complete iNES ROM image from `bytes`, verifying exact payload length
/// via `checked_add` before allocating ROM vectors.
///
/// # Errors
///
/// Returns [`NesApuMapperError`] on invalid magic, unsupported mapper,
/// oversized banks, integer overflow, or truncated ROM payload.
pub fn parse_ines_rom(bytes: &[u8]) -> Result<InesRom, NesApuMapperError> {
    let header = parse_ines_header(bytes)?;

    let trainer_bytes = if header.has_trainer {
        INES_TRAINER_SIZE
    } else {
        0
    };
    let prg_offset = INES_HEADER_SIZE.checked_add(trainer_bytes).ok_or(
        NesApuMapperError::ArithmeticOverflow {
            context: "ines prg_offset",
        },
    )?;
    let chr_offset = prg_offset.checked_add(header.prg_rom_bytes).ok_or(
        NesApuMapperError::ArithmeticOverflow {
            context: "ines chr_offset",
        },
    )?;
    let total_required = chr_offset.checked_add(header.chr_rom_bytes).ok_or(
        NesApuMapperError::ArithmeticOverflow {
            context: "ines total_required",
        },
    )?;

    if bytes.len() < total_required {
        return Err(NesApuMapperError::TruncatedRom {
            expected: total_required,
            actual: bytes.len(),
        });
    }

    let trainer = if header.has_trainer {
        Some(
            bytes[INES_HEADER_SIZE..prg_offset]
                .to_vec()
                .into_boxed_slice(),
        )
    } else {
        None
    };
    let prg_rom = bytes[prg_offset..chr_offset].to_vec();
    let chr_rom = bytes[chr_offset..total_required].to_vec();

    Ok(InesRom {
        header,
        trainer,
        prg_rom,
        chr_rom,
    })
}

/// Constructs a valid iNES image from raw PRG-ROM and optional CHR-ROM slices.
///
/// # Errors
///
/// Returns [`NesApuMapperError`] if `prg_rom` is empty, not a multiple of 16 KiB,
/// exceeds [`MAX_PRG_ROM_BYTES`], `chr_rom` is not a multiple of 8 KiB or exceeds
/// [`MAX_CHR_ROM_BYTES`], or `mapper_id` is unsupported.
pub fn build_ines_rom(
    mapper_id: u16,
    mirroring: MirroringMode,
    has_trainer: bool,
    prg_rom: &[u8],
    chr_rom: &[u8],
) -> Result<Vec<u8>, NesApuMapperError> {
    if prg_rom.is_empty() {
        return Err(NesApuMapperError::ZeroPrgRom);
    }
    if prg_rom.len() > MAX_PRG_ROM_BYTES {
        return Err(NesApuMapperError::PrgRomTooLarge {
            bytes: prg_rom.len(),
            max: MAX_PRG_ROM_BYTES,
        });
    }
    if !prg_rom.len().is_multiple_of(PRG_ROM_BANK_SIZE) {
        return Err(NesApuMapperError::InvalidPrgBankSize {
            bytes: prg_rom.len(),
        });
    }
    if chr_rom.len() > MAX_CHR_ROM_BYTES {
        return Err(NesApuMapperError::ChrRomTooLarge {
            bytes: chr_rom.len(),
            max: MAX_CHR_ROM_BYTES,
        });
    }
    if !chr_rom.len().is_multiple_of(CHR_ROM_BANK_SIZE) {
        return Err(NesApuMapperError::InvalidChrBankSize {
            bytes: chr_rom.len(),
        });
    }
    if !is_supported_mapper(mapper_id) {
        return Err(NesApuMapperError::UnsupportedMapper { mapper_id });
    }

    let prg_banks = (prg_rom.len() / PRG_ROM_BANK_SIZE) as u8;
    let chr_banks = (chr_rom.len() / CHR_ROM_BANK_SIZE) as u8;

    let mut flags6 = ((mapper_id as u8) & 0x0F) << 4;
    match mirroring {
        MirroringMode::Vertical => flags6 |= 0x01,
        MirroringMode::FourScreen => flags6 |= 0x08,
        MirroringMode::Horizontal
        | MirroringMode::SingleScreenLower
        | MirroringMode::SingleScreenUpper => {}
    }
    if has_trainer {
        flags6 |= 0x04;
    }
    let flags7 = (mapper_id as u8) & 0xF0;

    let mut out = Vec::with_capacity(
        INES_HEADER_SIZE
            + if has_trainer { INES_TRAINER_SIZE } else { 0 }
            + prg_rom.len()
            + chr_rom.len(),
    );
    out.extend_from_slice(&INES_MAGIC);
    out.push(prg_banks);
    out.push(chr_banks);
    out.push(flags6);
    out.push(flags7);
    out.extend_from_slice(&[0u8; 8]);
    if has_trainer {
        out.extend_from_slice(&[0u8; INES_TRAINER_SIZE]);
    }
    out.extend_from_slice(prg_rom);
    out.extend_from_slice(chr_rom);
    Ok(out)
}
