//! Hardened Game Boy (DMG) Cartridge Loader & Memory Bank Controllers:
//! `ROM-only`, `MBC1`, `MBC2`, `MBC3` (+ caller-clocked RTC), and `MBC5`.
//!
//! ## Security Hardening
//!
//! Untrusted cartridge ROM images are parsed fail-closed:
//! - Rejects images smaller than `MIN_ROM_BYTES` (`32 KiB`, covering `$0100..=$014F`)
//!   or larger than `MAX_ROM_BYTES` (`8 MiB`, CWE-400).
//! - Verifies the DMG header checksum at `$014D` (`sum = -b - 1` over `$0134..=$014C`).
//! - Uses `checked_mul` / `checked_add` / `checked_shl` on header ROM/RAM sizes and
//!   requires `declared_rom_bytes == rom.len()` (CWE-190 / CWE-125).
//! - Rejects unknown `$0147` cartridge types, unknown `$0148`/`$0149` size codes,
//!   and cartridges whose sizes exceed the selected MBC's hardware capability.
//! - Uses strict modulo/mask bank bounds on every ROM and RAM access (CWE-125 / CWE-787).
//! - `MBC3` Real-Time Clock is **100% deterministic and caller-clocked** via
//!   [`GameBoyCartridge::rtc_advance_seconds`] — zero `SystemTime` or ambient clock access.

use crate::error::ApuMbcError;
use crate::validate_cartridge_bounds;

/// Minimum valid Game Boy ROM size (`32 KiB` = 2 banks of 16 KiB).
pub const MIN_ROM_BYTES: usize = 32_768;
/// Maximum valid Game Boy ROM size (`8 MiB` = 512 banks of 16 KiB).
pub const MAX_ROM_BYTES: usize = 8 * 1024 * 1024;
/// Maximum valid external cartridge RAM size (`128 KiB` = 16 banks of 8 KiB).
pub const MAX_RAM_BYTES: usize = 128 * 1024;
/// Size of one Game Boy ROM bank (`16 KiB`).
pub const ROM_BANK_SIZE: usize = 16_384;
/// Size of one external Game Boy RAM bank (`8 KiB`).
pub const RAM_BANK_SIZE: usize = 8_192;
/// Size of built-in MBC2 RAM (`512` 4-bit nibbles).
pub const MBC2_RAM_SIZE: usize = 512;

/// Cartridge type code byte address (`$0147`).
pub const HEADER_CART_TYPE_ADDR: usize = 0x0147;
/// ROM size code byte address (`$0148`).
pub const HEADER_ROM_SIZE_ADDR: usize = 0x0148;
/// RAM size code byte address (`$0149`).
pub const HEADER_RAM_SIZE_ADDR: usize = 0x0149;
/// Header checksum byte address (`$014D`).
pub const HEADER_CHECKSUM_ADDR: usize = 0x014D;

/// Supported Game Boy Memory Bank Controller families.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MbcKind {
    /// Unbanked 32 KiB ROM (+ optional up to 8 KiB RAM).
    RomOnly,
    /// MBC1 (up to 2 MiB ROM / 32 KiB RAM, `0 -> 1` bank quirk, simple/advanced banking).
    Mbc1,
    /// MBC2 (up to 256 KiB ROM, built-in 512x4-bit RAM, `addr & 0x0100` select).
    Mbc2,
    /// MBC3 (up to 2 MiB ROM / 32 KiB RAM + optional deterministic RTC `S/M/H/DL/DH`).
    Mbc3,
    /// MBC5 (9-bit ROM bank up to 8 MiB where bank `0` is valid, 4-bit RAM bank up to 128 KiB).
    Mbc5,
}

/// Decoded DMG cartridge header metadata (`$0134..=$014D`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CartridgeHeader {
    /// Raw cartridge type byte (`$0147`).
    pub cart_type: u8,
    /// Selected MBC family.
    pub mbc_kind: MbcKind,
    /// Whether the cartridge declares external/built-in RAM.
    pub has_ram: bool,
    /// Whether the cartridge declares battery-backed persistence.
    pub has_battery: bool,
    /// Whether the cartridge declares an MBC3 Real-Time Clock.
    pub has_rtc: bool,
    /// Total ROM size in bytes (`32 KiB ..= 8 MiB`).
    pub rom_bytes: usize,
    /// Number of 16 KiB ROM banks (`2 ..= 512`).
    pub rom_banks: usize,
    /// Total RAM size in bytes (`0 ..= 128 KiB`, `512` for MBC2).
    pub ram_bytes: usize,
    /// Verified header checksum (`$014D`).
    pub header_checksum: u8,
}

/// Deterministic caller-clocked MBC3 Real-Time Clock registers (`S`, `M`, `H`, `DL`, `DH`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Mbc3RtcState {
    /// Seconds (`0..=59`, 6-bit register `$08`).
    pub seconds: u8,
    /// Minutes (`0..=59`, 6-bit register `$09`).
    pub minutes: u8,
    /// Hours (`0..=23`, 5-bit register `$0A`).
    pub hours: u8,
    /// Lower 8 bits of 9-bit day counter (`$0B`).
    pub day_low: u8,
    /// Control & MSB of day counter (`$0C`: bit 0 = day MSB, bit 6 = halt, bit 7 = day carry).
    pub day_high: u8,
}

impl Mbc3RtcState {
    /// Return the 9-bit day counter (`0..=511`).
    pub const fn day_counter(self) -> u16 {
        (self.day_low as u16) | (((self.day_high & 0x01) as u16) << 8)
    }

    /// Return whether the RTC halt flag (`DH` bit 6) is set.
    pub const fn is_halted(self) -> bool {
        (self.day_high & 0x40) != 0
    }

    /// Return whether the RTC day-counter overflow carry flag (`DH` bit 7) is set.
    pub const fn day_carry(self) -> bool {
        (self.day_high & 0x80) != 0
    }

    /// Advance the RTC deterministically by `elapsed_seconds` in `O(1)` time.
    ///
    /// Respects the `DH` bit-6 halt flag and latches the sticky `DH` bit-7 carry flag
    /// whenever the 9-bit day counter wraps past `511`. Performs zero ambient clock calls.
    pub fn advance_seconds(&mut self, elapsed_seconds: u64) {
        if self.is_halted() || elapsed_seconds == 0 {
            return;
        }

        let mut remaining = elapsed_seconds;

        // Normalize rare out-of-range hardware values (e.g., S >= 60 written directly by a ROM)
        // in strictly bounded steps before switching to O(1) u128 arithmetic.
        while remaining > 0 && (self.seconds >= 60 || self.minutes >= 60 || self.hours >= 24) {
            remaining -= 1;
            self.seconds = (self.seconds + 1) & 0x3F;
            if self.seconds == 0 {
                self.minutes = (self.minutes + 1) & 0x3F;
                if self.minutes == 0 {
                    self.hours = (self.hours + 1) & 0x1F;
                    if self.hours == 0 {
                        self.increment_day_once();
                    }
                }
            }
        }

        if remaining == 0 {
            return;
        }

        let base_secs = u128::from(self.seconds)
            + u128::from(self.minutes) * 60
            + u128::from(self.hours) * 3600;
        let total_secs = base_secs + u128::from(remaining);
        let added_days = total_secs / 86_400;
        let rem_secs = (total_secs % 86_400) as u64;

        self.hours = (rem_secs / 3_600) as u8;
        self.minutes = ((rem_secs % 3_600) / 60) as u8;
        self.seconds = (rem_secs % 60) as u8;

        if added_days > 0 {
            let cur_day = u128::from(self.day_counter());
            let new_total_days = cur_day + added_days;
            if new_total_days >= 512 {
                self.day_high |= 0x80;
            }
            let wrapped = (new_total_days % 512) as u16;
            self.day_low = (wrapped & 0xFF) as u8;
            self.day_high = (self.day_high & 0xFE) | (((wrapped >> 8) & 1) as u8);
        }
    }

    fn increment_day_once(&mut self) {
        let next = self.day_counter() + 1;
        if next >= 512 {
            self.day_high |= 0x80;
        }
        let wrapped = next & 0x01FF;
        self.day_low = (wrapped & 0xFF) as u8;
        self.day_high = (self.day_high & 0xFE) | (((wrapped >> 8) & 1) as u8);
    }

    fn read_reg(self, select: u8) -> u8 {
        match select {
            0x08 => self.seconds & 0x3F,
            0x09 => self.minutes & 0x3F,
            0x0A => self.hours & 0x1F,
            0x0B => self.day_low,
            0x0C => self.day_high & 0xC1,
            _ => 0xFF,
        }
    }

    fn write_reg(&mut self, select: u8, value: u8) {
        match select {
            0x08 => self.seconds = value & 0x3F,
            0x09 => self.minutes = value & 0x3F,
            0x0A => self.hours = value & 0x1F,
            0x0B => self.day_low = value,
            0x0C => self.day_high = value & 0xC1,
            _ => {}
        }
    }
}

/// Compute the official DMG header checksum over `$0134..=$014C` (`x = x - b - 1`).
pub fn compute_header_checksum(rom: &[u8]) -> Result<u8, ApuMbcError> {
    if rom.len() <= HEADER_CHECKSUM_ADDR {
        return Err(ApuMbcError::TruncatedHeader { length: rom.len() });
    }
    let mut sum: u8 = 0;
    for &byte in &rom[0x0134..=0x014C] {
        sum = sum.wrapping_sub(byte).wrapping_sub(1);
    }
    Ok(sum)
}

/// Parse and strictly validate a DMG cartridge ROM header (`$0100..=$014F`).
pub fn parse_cartridge_header(rom: &[u8]) -> Result<CartridgeHeader, ApuMbcError> {
    if rom.len() < MIN_ROM_BYTES {
        return Err(ApuMbcError::TruncatedHeader { length: rom.len() });
    }
    if rom.len() > MAX_ROM_BYTES {
        return Err(ApuMbcError::InvalidCartridgeBounds {
            rom_bytes: rom.len(),
            ram_bytes: 0,
        });
    }

    let expected_checksum = compute_header_checksum(rom)?;
    let actual_checksum = rom[HEADER_CHECKSUM_ADDR];
    if expected_checksum != actual_checksum {
        return Err(ApuMbcError::InvalidHeaderChecksum {
            expected: expected_checksum,
            actual: actual_checksum,
        });
    }

    let cart_type = rom[HEADER_CART_TYPE_ADDR];
    let (mbc_kind, has_ram, has_battery, has_rtc) = match cart_type {
        0x00 => (MbcKind::RomOnly, false, false, false),
        0x08 => (MbcKind::RomOnly, true, false, false),
        0x09 => (MbcKind::RomOnly, true, true, false),
        0x01 => (MbcKind::Mbc1, false, false, false),
        0x02 => (MbcKind::Mbc1, true, false, false),
        0x03 => (MbcKind::Mbc1, true, true, false),
        0x05 => (MbcKind::Mbc2, true, false, false),
        0x06 => (MbcKind::Mbc2, true, true, false),
        0x0F => (MbcKind::Mbc3, false, true, true),
        0x10 => (MbcKind::Mbc3, true, true, true),
        0x11 => (MbcKind::Mbc3, false, false, false),
        0x12 => (MbcKind::Mbc3, true, false, false),
        0x13 => (MbcKind::Mbc3, true, true, false),
        0x19 => (MbcKind::Mbc5, false, false, false),
        0x1A => (MbcKind::Mbc5, true, false, false),
        0x1B => (MbcKind::Mbc5, true, true, false),
        0x1C => (MbcKind::Mbc5, false, false, false),
        0x1D => (MbcKind::Mbc5, true, false, false),
        0x1E => (MbcKind::Mbc5, true, true, false),
        _ => return Err(ApuMbcError::UnsupportedCartridgeType { cart_type }),
    };

    let rom_code = rom[HEADER_ROM_SIZE_ADDR];
    if rom_code > 0x08 {
        return Err(ApuMbcError::UnsupportedRomSizeCode { code: rom_code });
    }
    let rom_banks = 2usize
        .checked_shl(u32::from(rom_code))
        .ok_or(ApuMbcError::ArithmeticOverflow)?;
    let declared_rom_bytes = rom_banks
        .checked_mul(ROM_BANK_SIZE)
        .ok_or(ApuMbcError::ArithmeticOverflow)?;
    if declared_rom_bytes != rom.len() {
        return Err(ApuMbcError::RomSizeMismatch {
            declared: declared_rom_bytes,
            actual: rom.len(),
        });
    }

    let ram_code = rom[HEADER_RAM_SIZE_ADDR];
    let declared_ram_bytes = match ram_code {
        0x00 => 0usize,
        0x01 => 2_048usize,
        0x02 => 8_192usize,
        0x03 => 32_768usize,
        0x04 => 131_072usize,
        0x05 => 65_536usize,
        _ => return Err(ApuMbcError::UnsupportedRamSizeCode { code: ram_code }),
    };

    let ram_bytes = match mbc_kind {
        MbcKind::Mbc2 => {
            if ram_code != 0x00 {
                return Err(ApuMbcError::CartridgeCapabilityMismatch {
                    reason:
                        "MBC2 cartridges must declare $0149 RAM size 0x00 (internal 512x4-bit RAM)",
                });
            }
            MBC2_RAM_SIZE
        }
        _ if !has_ram => 0usize,
        _ => declared_ram_bytes,
    };

    validate_cartridge_bounds(declared_rom_bytes, ram_bytes)?;

    // Enforce hardware limits per MBC family
    match mbc_kind {
        MbcKind::RomOnly => {
            if declared_rom_bytes > 32_768 || ram_bytes > 8_192 {
                return Err(ApuMbcError::CartridgeCapabilityMismatch {
                    reason: "ROM-only cartridge exceeds 32 KiB ROM / 8 KiB RAM",
                });
            }
        }
        MbcKind::Mbc1 => {
            if declared_rom_bytes > 2 * 1024 * 1024 || ram_bytes > 32_768 {
                return Err(ApuMbcError::CartridgeCapabilityMismatch {
                    reason: "MBC1 cartridge exceeds 2 MiB ROM / 32 KiB RAM",
                });
            }
        }
        MbcKind::Mbc2 => {
            if declared_rom_bytes > 256 * 1024 {
                return Err(ApuMbcError::CartridgeCapabilityMismatch {
                    reason: "MBC2 cartridge exceeds 256 KiB ROM",
                });
            }
        }
        MbcKind::Mbc3 => {
            if declared_rom_bytes > 2 * 1024 * 1024 || ram_bytes > 32_768 {
                return Err(ApuMbcError::CartridgeCapabilityMismatch {
                    reason: "MBC3 cartridge exceeds 2 MiB ROM / 32 KiB RAM",
                });
            }
        }
        MbcKind::Mbc5 => {
            if declared_rom_bytes > 8 * 1024 * 1024 || ram_bytes > 131_072 {
                return Err(ApuMbcError::CartridgeCapabilityMismatch {
                    reason: "MBC5 cartridge exceeds 8 MiB ROM / 128 KiB RAM",
                });
            }
        }
    }

    Ok(CartridgeHeader {
        cart_type,
        mbc_kind,
        has_ram,
        has_battery,
        has_rtc,
        rom_bytes: declared_rom_bytes,
        rom_banks,
        ram_bytes,
        header_checksum: actual_checksum,
    })
}

/// Compact boxed Game Boy cartridge with `ROM-only`, `MBC1`, `MBC2`, `MBC3`, or `MBC5`
/// banking and deterministic caller-clocked RTC.
#[derive(Debug, Clone)]
pub struct GameBoyCartridge {
    header: CartridgeHeader,
    rom: Box<[u8]>,
    ram: Box<[u8]>,
    ram_enable: bool,
    rom_bank_low: u16,
    ram_or_high_bank: u8,
    banking_mode: bool,
    rtc_live: Mbc3RtcState,
    rtc_latched: Mbc3RtcState,
    rtc_latch_prev: u8,
}

impl GameBoyCartridge {
    /// Construct a minimal empty 32 KiB `ROM-only` cartridge with valid header checksum
    /// (`size_of::<GameBoyCartridge>() <= 128` B).
    pub fn empty_rom_only() -> Self {
        let mut rom = vec![0xFFu8; MIN_ROM_BYTES];
        rom[0x0147] = 0x00;
        rom[0x0148] = 0x00;
        rom[0x0149] = 0x00;
        let mut sum: u8 = 0;
        for &b in &rom[0x0134..=0x014C] {
            sum = sum.wrapping_sub(b).wrapping_sub(1);
        }
        rom[0x014D] = sum;
        Self {
            header: CartridgeHeader {
                cart_type: 0x00,
                mbc_kind: MbcKind::RomOnly,
                has_ram: false,
                has_battery: false,
                has_rtc: false,
                rom_bytes: MIN_ROM_BYTES,
                rom_banks: 2,
                ram_bytes: 0,
                header_checksum: sum,
            },
            rom: rom.into_boxed_slice(),
            ram: Vec::new().into_boxed_slice(),
            ram_enable: false,
            rom_bank_low: 1,
            ram_or_high_bank: 0,
            banking_mode: false,
            rtc_live: Mbc3RtcState::default(),
            rtc_latched: Mbc3RtcState::default(),
            rtc_latch_prev: 0xFF,
        }
    }

    /// Parse and load a cartridge ROM image fail-closed.
    pub fn from_rom(rom: &[u8]) -> Result<Self, ApuMbcError> {
        let header = parse_cartridge_header(rom)?;
        let ram = vec![0u8; header.ram_bytes].into_boxed_slice();
        let initial_rom_bank = match header.mbc_kind {
            MbcKind::Mbc5 => 1,
            _ => 1,
        };
        Ok(Self {
            header,
            rom: rom.to_vec().into_boxed_slice(),
            ram,
            ram_enable: false,
            rom_bank_low: initial_rom_bank,
            ram_or_high_bank: 0,
            banking_mode: false,
            rtc_live: Mbc3RtcState::default(),
            rtc_latched: Mbc3RtcState::default(),
            rtc_latch_prev: 0xFF,
        })
    }

    /// Reset mapper registers, RTC state, and external RAM in place with zero heap allocations.
    pub fn reset_state_in_place(&mut self) {
        self.ram.fill(0);
        self.ram_enable = false;
        self.rom_bank_low = 1;
        self.ram_or_high_bank = 0;
        self.banking_mode = false;
        self.rtc_live = Mbc3RtcState::default();
        self.rtc_latched = Mbc3RtcState::default();
        self.rtc_latch_prev = 0xFF;
    }

    /// Return the parsed and verified cartridge header.
    pub const fn header(&self) -> CartridgeHeader {
        self.header
    }

    /// Return whether RAM / RTC is currently unlocked (`0x0A` written to `$0000..=$1FFF`).
    pub const fn is_ram_enabled(&self) -> bool {
        self.ram_enable
    }

    /// Return the live MBC3 RTC state.
    pub const fn rtc_live(&self) -> Mbc3RtcState {
        self.rtc_live
    }

    /// Return the latched MBC3 RTC state.
    pub const fn rtc_latched(&self) -> Mbc3RtcState {
        self.rtc_latched
    }

    /// Deterministically advance the MBC3 RTC by `seconds` (`0` allocations, zero `SystemTime`).
    pub fn rtc_advance_seconds(&mut self, seconds: u64) {
        if self.header.mbc_kind == MbcKind::Mbc3 && self.header.has_rtc {
            self.rtc_live.advance_seconds(seconds);
        }
    }

    /// Compute the effective 16 KiB ROM bank index mapped at `$0000..=$3FFF`.
    pub fn active_rom_bank_0(&self) -> usize {
        let banks = self.header.rom_banks;
        match self.header.mbc_kind {
            MbcKind::Mbc1 if self.banking_mode => (usize::from(self.ram_or_high_bank) << 5) % banks,
            _ => 0,
        }
    }

    /// Compute the effective 16 KiB ROM bank index mapped at `$4000..=$7FFF`.
    pub fn active_rom_bank_n(&self) -> usize {
        let banks = self.header.rom_banks;
        match self.header.mbc_kind {
            MbcKind::RomOnly => 1 % banks,
            MbcKind::Mbc1 => {
                let raw = (usize::from(self.ram_or_high_bank) << 5)
                    | usize::from(self.rom_bank_low & 0x1F);
                raw % banks
            }
            MbcKind::Mbc2 => usize::from(self.rom_bank_low & 0x0F) % banks,
            MbcKind::Mbc3 => usize::from(self.rom_bank_low & 0x7F) % banks,
            MbcKind::Mbc5 => usize::from(self.rom_bank_low & 0x01FF) % banks,
        }
    }

    /// Compute the effective 8 KiB RAM bank index for `$A000..=$BFFF`.
    pub fn active_ram_bank(&self) -> usize {
        match self.header.mbc_kind {
            MbcKind::RomOnly | MbcKind::Mbc2 => 0,
            MbcKind::Mbc1 => {
                if self.banking_mode {
                    usize::from(self.ram_or_high_bank & 0x03)
                } else {
                    0
                }
            }
            MbcKind::Mbc3 => usize::from(self.ram_or_high_bank & 0x03),
            MbcKind::Mbc5 => usize::from(self.ram_or_high_bank & 0x0F),
        }
    }

    /// Read a byte from cartridge ROM (`$0000..=$7FFF`).
    pub fn read_rom(&self, addr: u16) -> Result<u8, ApuMbcError> {
        let bank = match addr {
            0x0000..=0x3FFF => self.active_rom_bank_0(),
            0x4000..=0x7FFF => self.active_rom_bank_n(),
            _ => return Err(ApuMbcError::AddressOutOfBounds { addr }),
        };
        let offset_in_bank = usize::from(addr & 0x3FFF);
        let idx = bank
            .checked_mul(ROM_BANK_SIZE)
            .and_then(|base| base.checked_add(offset_in_bank))
            .ok_or(ApuMbcError::ArithmeticOverflow)?;
        Ok(self.rom.get(idx).copied().unwrap_or(0xFF))
    }

    /// Write a control command to cartridge ROM space (`$0000..=$7FFF`) to update MBC registers.
    pub fn write_rom_control(&mut self, addr: u16, value: u8) -> Result<(), ApuMbcError> {
        if addr > 0x7FFF {
            return Err(ApuMbcError::AddressOutOfBounds { addr });
        }
        match self.header.mbc_kind {
            MbcKind::RomOnly => Ok(()),
            MbcKind::Mbc1 => {
                match addr {
                    0x0000..=0x1FFF => self.ram_enable = (value & 0x0F) == 0x0A,
                    0x2000..=0x3FFF => {
                        let low = value & 0x1F;
                        self.rom_bank_low = u16::from(if low == 0 { 1 } else { low });
                    }
                    0x4000..=0x5FFF => self.ram_or_high_bank = value & 0x03,
                    0x6000..=0x7FFF => self.banking_mode = (value & 0x01) != 0,
                    _ => {}
                }
                Ok(())
            }
            MbcKind::Mbc2 => {
                if addr <= 0x3FFF {
                    if (addr & 0x0100) == 0 {
                        self.ram_enable = (value & 0x0F) == 0x0A;
                    } else {
                        let b = value & 0x0F;
                        self.rom_bank_low = u16::from(if b == 0 { 1 } else { b });
                    }
                }
                Ok(())
            }
            MbcKind::Mbc3 => {
                match addr {
                    0x0000..=0x1FFF => self.ram_enable = (value & 0x0F) == 0x0A,
                    0x2000..=0x3FFF => {
                        let b = value & 0x7F;
                        self.rom_bank_low = u16::from(if b == 0 { 1 } else { b });
                    }
                    0x4000..=0x5FFF => self.ram_or_high_bank = value,
                    0x6000..=0x7FFF => {
                        if self.rtc_latch_prev == 0x00 && value == 0x01 {
                            self.rtc_latched = self.rtc_live;
                        }
                        self.rtc_latch_prev = value;
                    }
                    _ => {}
                }
                Ok(())
            }
            MbcKind::Mbc5 => {
                match addr {
                    0x0000..=0x1FFF => self.ram_enable = (value & 0x0F) == 0x0A,
                    0x2000..=0x2FFF => {
                        self.rom_bank_low = (self.rom_bank_low & 0x0100) | u16::from(value);
                    }
                    0x3000..=0x3FFF => {
                        self.rom_bank_low =
                            (self.rom_bank_low & 0x00FF) | (u16::from(value & 0x01) << 8);
                    }
                    0x4000..=0x5FFF => self.ram_or_high_bank = value & 0x0F,
                    _ => {}
                }
                Ok(())
            }
        }
    }

    /// Read a byte from cartridge RAM or latched MBC3 RTC (`$A000..=$BFFF`).
    pub fn read_ram(&self, addr: u16) -> Result<u8, ApuMbcError> {
        if !(0xA000..=0xBFFF).contains(&addr) {
            return Err(ApuMbcError::AddressOutOfBounds { addr });
        }
        if !self.ram_enable {
            return Ok(0xFF);
        }

        if self.header.mbc_kind == MbcKind::Mbc3
            && self.header.has_rtc
            && (0x08..=0x0C).contains(&self.ram_or_high_bank)
        {
            return Ok(self.rtc_latched.read_reg(self.ram_or_high_bank));
        }

        if self.ram.is_empty() {
            return Ok(0xFF);
        }

        if self.header.mbc_kind == MbcKind::Mbc2 {
            let idx = usize::from(addr - 0xA000) & 0x01FF;
            let nibble = self.ram.get(idx).copied().unwrap_or(0x0F) & 0x0F;
            return Ok(0xF0 | nibble);
        }

        let bank = self.active_ram_bank();
        let offset = usize::from(addr - 0xA000);
        let raw_idx = bank
            .checked_mul(RAM_BANK_SIZE)
            .and_then(|base| base.checked_add(offset))
            .ok_or(ApuMbcError::ArithmeticOverflow)?;
        let idx = raw_idx % self.ram.len();
        Ok(self.ram.get(idx).copied().unwrap_or(0xFF))
    }

    /// Write a byte to cartridge RAM or live MBC3 RTC (`$A000..=$BFFF`).
    pub fn write_ram(&mut self, addr: u16, value: u8) -> Result<(), ApuMbcError> {
        if !(0xA000..=0xBFFF).contains(&addr) {
            return Err(ApuMbcError::AddressOutOfBounds { addr });
        }
        if !self.ram_enable {
            return Ok(());
        }

        if self.header.mbc_kind == MbcKind::Mbc3
            && self.header.has_rtc
            && (0x08..=0x0C).contains(&self.ram_or_high_bank)
        {
            self.rtc_live.write_reg(self.ram_or_high_bank, value);
            return Ok(());
        }

        if self.ram.is_empty() {
            return Ok(());
        }

        if self.header.mbc_kind == MbcKind::Mbc2 {
            let idx = usize::from(addr - 0xA000) & 0x01FF;
            if let Some(slot) = self.ram.get_mut(idx) {
                *slot = value & 0x0F;
            }
            return Ok(());
        }

        let bank = self.active_ram_bank();
        let offset = usize::from(addr - 0xA000);
        let raw_idx = bank
            .checked_mul(RAM_BANK_SIZE)
            .and_then(|base| base.checked_add(offset))
            .ok_or(ApuMbcError::ArithmeticOverflow)?;
        let idx = raw_idx % self.ram.len();
        if let Some(slot) = self.ram.get_mut(idx) {
            *slot = value;
        }
        Ok(())
    }

    /// Borrow the full external RAM slice (empty if cartridge has no RAM).
    pub fn ram_slice(&self) -> &[u8] {
        &self.ram
    }
}
