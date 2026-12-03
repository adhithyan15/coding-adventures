//! # NES Cartridge Mappers: NROM (0), MMC1 (1), and MMC3 (4)
//!
//! Implements [`Cartridge`], wrapping validated PRG-ROM, PRG-RAM, and
//! CHR-ROM/CHR-RAM storage with zero-allocation runtime bank switching and
//! direct [`sim_nes_ppu::ChrBus`] + PPU A12 rising-edge scanline IRQ wiring:
//!
//! - **Mapper 0 (`NROM`):** 16 KiB (mirrored across `$8000`–`$BFFF` and
//!   `$C000`–`$FFFF`) or 32 KiB PRG-ROM, 8 KiB CHR-ROM/RAM, fixed mirroring.
//! - **Mapper 1 (`MMC1` / SxROM):** 5-bit serial shift register (`$8000`–`$FFFF`,
//!   bit-7 reset sets PRG mode 3), dynamic mirroring, 32 KiB / fixed-first /
//!   fixed-last PRG banking, 8 KiB / dual 4 KiB CHR banking, and PRG-RAM enable.
//! - **Mapper 4 (`MMC3` / TxROM):** `$8000`/`$8001` PRG/CHR banking with PRG &
//!   CHR A12 inversion bits, `$A000` mirroring, `$A001` PRG-RAM protect, and
//!   `$C000`/`$C001`/`$E000`/`$E001` **PPU A12 rising-edge scanline IRQ**
//!   filtered via [`sim_nes_ppu::MMC3_A12_LOW_FILTER_DOTS`].
//!
//! Every bank index is masked/reduced modulo the backing bank count (CWE-125 /
//! CWE-787) so hostile register writes can never index out of bounds.

use sim_nes_ppu::{ChrBus, MirroringMode, MMC3_A12_LOW_FILTER_DOTS};

use crate::apu::DmcMemoryReader;
use crate::error::NesApuMapperError;
use crate::ines::{
    parse_ines_rom, InesRom, CHR_ROM_BANK_SIZE, MAX_CHR_ROM_BYTES, MAX_PRG_RAM_BYTES,
    MAX_PRG_ROM_BYTES, PRG_RAM_BANK_SIZE, PRG_ROM_BANK_SIZE,
};

/// Supported NES cartridge mapper kinds.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum MapperKind {
    /// Mapper 0 (`NROM`): fixed 16 KiB / 32 KiB PRG, 8 KiB CHR.
    Nrom = 0,
    /// Mapper 1 (`MMC1` / SxROM): serial shift-register PRG/CHR/mirroring mapper.
    Mmc1 = 1,
    /// Mapper 4 (`MMC3` / TxROM): 8 KiB PRG / 1 KiB CHR + PPU A12 scanline IRQ.
    Mmc3 = 4,
}

impl MapperKind {
    /// Converts a numeric iNES mapper ID (`0`, `1`, `4`) into [`MapperKind`].
    ///
    /// # Errors
    ///
    /// Returns [`NesApuMapperError::UnsupportedMapper`] for any other ID.
    pub const fn from_id(mapper_id: u16) -> Result<Self, NesApuMapperError> {
        match mapper_id {
            0 => Ok(Self::Nrom),
            1 => Ok(Self::Mmc1),
            4 => Ok(Self::Mmc3),
            _ => Err(NesApuMapperError::UnsupportedMapper { mapper_id }),
        }
    }

    /// Returns the numeric iNES mapper ID.
    pub const fn id(self) -> u16 {
        self as u16
    }
}

/// Internal register state for Mapper 1 (`MMC1`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Mmc1State {
    shift_reg: u8,
    control: u8,
    chr_bank_0: u8,
    chr_bank_1: u8,
    prg_bank: u8,
    prg_ram_disabled: bool,
}

impl Default for Mmc1State {
    fn default() -> Self {
        Self {
            shift_reg: 0x10,
            control: 0x0C, // PRG mode 3 (fix last 16 KiB bank at $C000)
            chr_bank_0: 0,
            chr_bank_1: 0,
            prg_bank: 0,
            prg_ram_disabled: false,
        }
    }
}

/// Internal register & scanline IRQ state for Mapper 4 (`MMC3`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Mmc3State {
    bank_select: u8,
    bank_regs: [u8; 8],
    prg_ram_enabled: bool,
    prg_ram_write_protect: bool,
    irq_latch: u8,
    irq_counter: u8,
    irq_reload: bool,
    irq_enabled: bool,
    irq_pending: bool,
    last_a12_dot: Option<u64>,
    filtered_a12_edges: u64,
}

impl Default for Mmc3State {
    fn default() -> Self {
        Self {
            bank_select: 0,
            bank_regs: [0; 8],
            prg_ram_enabled: true,
            prg_ram_write_protect: false,
            irq_latch: 0,
            irq_counter: 0,
            irq_reload: false,
            irq_enabled: false,
            irq_pending: false,
            last_a12_dot: None,
            filtered_a12_edges: 0,
        }
    }
}

/// Loaded NES cartridge implementing PRG-ROM/RAM mapping, CHR banking via
/// [`sim_nes_ppu::ChrBus`], A12 scanline IRQs, and [`DmcMemoryReader`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Cartridge {
    mapper_kind: MapperKind,
    prg_rom: Vec<u8>,
    prg_ram: Box<[u8]>,
    chr_data: Vec<u8>,
    chr_is_ram: bool,
    mirroring: MirroringMode,
    fixed_four_screen: bool,
    mmc1: Mmc1State,
    mmc3: Mmc3State,
}

impl Cartridge {
    /// Parses untrusted iNES bytes and constructs a ready-to-run [`Cartridge`].
    ///
    /// # Errors
    ///
    /// Propagates any [`NesApuMapperError`] from [`parse_ines_rom`].
    pub fn from_ines_bytes(bytes: &[u8]) -> Result<Self, NesApuMapperError> {
        let rom = parse_ines_rom(bytes)?;
        Self::from_ines_rom(rom)
    }

    /// Constructs a [`Cartridge`] from a validated [`InesRom`].
    ///
    /// # Errors
    ///
    /// Returns [`NesApuMapperError`] if PRG/CHR sizes or mapper ID violate invariants.
    pub fn from_ines_rom(rom: InesRom) -> Result<Self, NesApuMapperError> {
        Self::from_parts(
            rom.header.mapper_id,
            rom.header.mirroring,
            rom.prg_rom,
            rom.chr_rom,
            rom.header.prg_ram_bytes,
            rom.trainer.as_deref(),
        )
    }

    /// Constructs a [`Cartridge`] directly from validated ROM buffers.
    ///
    /// # Errors
    ///
    /// Validates `mapper_id`, `prg_rom` (16 KiB–512 KiB, multiple of 16 KiB),
    /// `chr_rom` (empty -> 8 KiB CHR-RAM, or multiple of 8 KiB up to 256 KiB),
    /// and `prg_ram_bytes` (`<= 32 KiB`, with `0` defaulting to `8 KiB`) before
    /// constructing the cartridge.
    pub fn from_parts(
        mapper_id: u16,
        mirroring: MirroringMode,
        prg_rom: Vec<u8>,
        chr_rom: Vec<u8>,
        prg_ram_bytes: usize,
        trainer: Option<&[u8]>,
    ) -> Result<Self, NesApuMapperError> {
        let mapper_kind = MapperKind::from_id(mapper_id)?;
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
        if !chr_rom.is_empty() && !chr_rom.len().is_multiple_of(CHR_ROM_BANK_SIZE) {
            return Err(NesApuMapperError::InvalidChrBankSize {
                bytes: chr_rom.len(),
            });
        }
        let ram_len = if prg_ram_bytes == 0 {
            PRG_RAM_BANK_SIZE
        } else {
            prg_ram_bytes
        };
        if ram_len > MAX_PRG_RAM_BYTES {
            return Err(NesApuMapperError::PrgRamTooLarge {
                bytes: ram_len,
                max: MAX_PRG_RAM_BYTES,
            });
        }

        let mut prg_ram = vec![0u8; ram_len].into_boxed_slice();
        if let Some(tr) = trainer {
            let start = 0x1000usize;
            let copy_len = tr.len().min(prg_ram.len().saturating_sub(start));
            if copy_len > 0 {
                prg_ram[start..start + copy_len].copy_from_slice(&tr[..copy_len]);
            }
        }

        let chr_is_ram = chr_rom.is_empty();
        let chr_data = if chr_is_ram {
            vec![0u8; CHR_ROM_BANK_SIZE]
        } else {
            chr_rom
        };

        Ok(Self {
            mapper_kind,
            prg_rom,
            prg_ram,
            chr_data,
            chr_is_ram,
            mirroring,
            fixed_four_screen: mirroring == MirroringMode::FourScreen,
            mmc1: Mmc1State::default(),
            mmc3: Mmc3State::default(),
        })
    }

    /// Returns the active [`MapperKind`].
    pub const fn mapper_kind(&self) -> MapperKind {
        self.mapper_kind
    }

    /// Returns the numeric iNES mapper ID (`0`, `1`, or `4`).
    pub const fn mapper_id(&self) -> u16 {
        self.mapper_kind.id()
    }

    /// Returns the active nametable [`MirroringMode`] (dynamically updated by MMC1/MMC3).
    pub const fn mirroring(&self) -> MirroringMode {
        self.mirroring
    }

    /// Returns `true` if the mapper (MMC3) currently asserts a hardware IRQ.
    pub const fn irq_pending(&self) -> bool {
        match self.mapper_kind {
            MapperKind::Nrom | MapperKind::Mmc1 => false,
            MapperKind::Mmc3 => self.mmc3.irq_pending,
        }
    }

    /// Returns the total MMC3-filtered A12 rising edges observed.
    pub const fn filtered_a12_edges(&self) -> u64 {
        self.mmc3.filtered_a12_edges
    }

    /// Returns `true` when CHR memory is writable RAM (`chr_banks_8k == 0`).
    pub const fn uses_chr_ram(&self) -> bool {
        self.chr_is_ram
    }

    /// Resets mapper bank/IRQ registers to power-on defaults (preserving ROM & battery RAM).
    pub fn reset_mapper(&mut self) {
        self.mmc1 = Mmc1State::default();
        self.mmc3 = Mmc3State::default();
    }

    /// Reads one byte from cartridge CPU address space (`$6000`–`$FFFF`).
    ///
    /// Zero heap allocation; all indices are masked/reduced modulo bank count.
    pub fn cpu_read(&self, addr: u16) -> u8 {
        if addr < 0x6000 {
            return 0;
        }
        if addr < 0x8000 {
            return self.read_prg_ram(addr);
        }
        match self.mapper_kind {
            MapperKind::Nrom => {
                let offset = (addr as usize) - 0x8000;
                self.prg_rom[offset % self.prg_rom.len()]
            }
            MapperKind::Mmc1 => self.read_mmc1_prg(addr),
            MapperKind::Mmc3 => self.read_mmc3_prg(addr),
        }
    }

    /// Writes one byte to cartridge CPU address space (`$6000`–`$FFFF`).
    ///
    /// Zero heap allocation.
    pub fn cpu_write(&mut self, addr: u16, val: u8) {
        if addr < 0x6000 {
            return;
        }
        if addr < 0x8000 {
            self.write_prg_ram(addr, val);
            return;
        }
        match self.mapper_kind {
            MapperKind::Nrom => {}
            MapperKind::Mmc1 => self.write_mmc1_reg(addr, val),
            MapperKind::Mmc3 => self.write_mmc3_reg(addr, val),
        }
    }

    /// Checked CPU read validating `addr >= 0x6000`.
    ///
    /// # Errors
    ///
    /// Returns [`NesApuMapperError::InvalidBusAddress`] if `addr < 0x6000`.
    pub fn cpu_read_checked(&self, addr: u16) -> Result<u8, NesApuMapperError> {
        if addr < 0x6000 {
            return Err(NesApuMapperError::InvalidBusAddress { addr });
        }
        Ok(self.cpu_read(addr))
    }

    /// Checked CPU write validating `addr >= 0x6000`.
    ///
    /// # Errors
    ///
    /// Returns [`NesApuMapperError::InvalidBusAddress`] if `addr < 0x6000`.
    pub fn cpu_write_checked(&mut self, addr: u16, val: u8) -> Result<(), NesApuMapperError> {
        if addr < 0x6000 {
            return Err(NesApuMapperError::InvalidBusAddress { addr });
        }
        self.cpu_write(addr, val);
        Ok(())
    }

    // -----------------------------------------------------------------------
    // Internal PRG-RAM & Mapper Banking Helpers
    // -----------------------------------------------------------------------

    fn read_prg_ram(&self, addr: u16) -> u8 {
        if self.prg_ram.is_empty() {
            return 0;
        }
        match self.mapper_kind {
            MapperKind::Mmc1 if self.mmc1.prg_ram_disabled => return 0,
            MapperKind::Mmc3 if !self.mmc3.prg_ram_enabled => return 0,
            _ => {}
        }
        let idx = ((addr - 0x6000) as usize) % self.prg_ram.len();
        self.prg_ram[idx]
    }

    fn write_prg_ram(&mut self, addr: u16, val: u8) {
        if self.prg_ram.is_empty() {
            return;
        }
        match self.mapper_kind {
            MapperKind::Mmc1 if self.mmc1.prg_ram_disabled => return,
            MapperKind::Mmc3 if !self.mmc3.prg_ram_enabled || self.mmc3.prg_ram_write_protect => {
                return;
            }
            _ => {}
        }
        let idx = ((addr - 0x6000) as usize) % self.prg_ram.len();
        self.prg_ram[idx] = val;
    }

    fn prg_16k_bank_count(&self) -> usize {
        (self.prg_rom.len() / PRG_ROM_BANK_SIZE).max(1)
    }

    fn prg_8k_bank_count(&self) -> usize {
        (self.prg_rom.len() / 8_192).max(1)
    }

    fn read_mmc1_prg(&self, addr: u16) -> u8 {
        let num_16k = self.prg_16k_bank_count();
        let mode = (self.mmc1.control >> 2) & 0x03;
        let bank_sel = (self.mmc1.prg_bank & 0x0F) as usize;
        let (bank_16k, offset) = match mode {
            0 | 1 => {
                let num_32k = (num_16k / 2).max(1);
                let bank_32k = ((bank_sel >> 1) % num_32k) * 2;
                let hi_half = if addr >= 0xC000 { 1 } else { 0 };
                (
                    (bank_32k + hi_half) % num_16k,
                    (addr as usize) & (PRG_ROM_BANK_SIZE - 1),
                )
            }
            2 => {
                if addr < 0xC000 {
                    (0, (addr as usize) & (PRG_ROM_BANK_SIZE - 1))
                } else {
                    (
                        bank_sel % num_16k,
                        (addr as usize) & (PRG_ROM_BANK_SIZE - 1),
                    )
                }
            }
            _ => {
                if addr < 0xC000 {
                    (
                        bank_sel % num_16k,
                        (addr as usize) & (PRG_ROM_BANK_SIZE - 1),
                    )
                } else {
                    (num_16k - 1, (addr as usize) & (PRG_ROM_BANK_SIZE - 1))
                }
            }
        };
        let byte_idx = bank_16k * PRG_ROM_BANK_SIZE + offset;
        self.prg_rom[byte_idx % self.prg_rom.len()]
    }

    fn write_mmc1_reg(&mut self, addr: u16, val: u8) {
        if (val & 0x80) != 0 {
            self.mmc1.shift_reg = 0x10;
            self.mmc1.control |= 0x0C;
            self.update_mmc1_mirroring();
            return;
        }
        let complete = (self.mmc1.shift_reg & 0x01) != 0;
        self.mmc1.shift_reg = (self.mmc1.shift_reg >> 1) | ((val & 0x01) << 4);
        if complete {
            let reg_val = self.mmc1.shift_reg & 0x1F;
            match (addr >> 13) & 0x03 {
                0 => {
                    self.mmc1.control = reg_val;
                    self.update_mmc1_mirroring();
                }
                1 => self.mmc1.chr_bank_0 = reg_val,
                2 => self.mmc1.chr_bank_1 = reg_val,
                _ => {
                    self.mmc1.prg_bank = reg_val & 0x0F;
                    self.mmc1.prg_ram_disabled = (reg_val & 0x10) != 0;
                }
            }
            self.mmc1.shift_reg = 0x10;
        }
    }

    fn update_mmc1_mirroring(&mut self) {
        if self.fixed_four_screen {
            return;
        }
        self.mirroring = match self.mmc1.control & 0x03 {
            0 => MirroringMode::SingleScreenLower,
            1 => MirroringMode::SingleScreenUpper,
            2 => MirroringMode::Vertical,
            _ => MirroringMode::Horizontal,
        };
    }

    fn read_mmc3_prg(&self, addr: u16) -> u8 {
        let num_8k = self.prg_8k_bank_count();
        let prg_mode = (self.mmc3.bank_select & 0x40) != 0;
        let r6 = (self.mmc3.bank_regs[6] & 0x3F) as usize;
        let r7 = (self.mmc3.bank_regs[7] & 0x3F) as usize;
        let second_last = num_8k.saturating_sub(2);
        let last = num_8k.saturating_sub(1);

        let bank_8k = match (addr >> 13) & 0x03 {
            0 => {
                // $8000-$9FFF
                if prg_mode {
                    second_last
                } else {
                    r6 % num_8k
                }
            }
            1 => {
                // $A000-$BFFF
                r7 % num_8k
            }
            2 => {
                // $C000-$DFFF
                if prg_mode {
                    r6 % num_8k
                } else {
                    second_last
                }
            }
            _ => {
                // $E000-$FFFF
                last
            }
        };
        let offset = (addr as usize) & 0x1FFF;
        let byte_idx = bank_8k * 8_192 + offset;
        self.prg_rom[byte_idx % self.prg_rom.len()]
    }

    fn write_mmc3_reg(&mut self, addr: u16, val: u8) {
        let even = (addr & 1) == 0;
        match addr & 0xE000 {
            0x8000 => {
                if even {
                    self.mmc3.bank_select = val;
                } else {
                    let target = (self.mmc3.bank_select & 0x07) as usize;
                    let masked = match target {
                        0 | 1 => val & 0xFE,
                        6 | 7 => val & 0x3F,
                        _ => val,
                    };
                    self.mmc3.bank_regs[target] = masked;
                }
            }
            0xA000 => {
                if even {
                    if !self.fixed_four_screen {
                        self.mirroring = if (val & 0x01) == 0 {
                            MirroringMode::Vertical
                        } else {
                            MirroringMode::Horizontal
                        };
                    }
                } else {
                    self.mmc3.prg_ram_enabled = (val & 0x80) != 0;
                    self.mmc3.prg_ram_write_protect = (val & 0x40) != 0;
                }
            }
            0xC000 => {
                if even {
                    self.mmc3.irq_latch = val;
                } else {
                    self.mmc3.irq_reload = true;
                }
            }
            0xE000 => {
                if even {
                    self.mmc3.irq_enabled = false;
                    self.mmc3.irq_pending = false;
                } else {
                    self.mmc3.irq_enabled = true;
                }
            }
            _ => {}
        }
    }

    fn chr_byte_index(&self, addr: u16) -> usize {
        let masked = (addr as usize) & 0x1FFF;
        match self.mapper_kind {
            MapperKind::Nrom => masked % self.chr_data.len(),
            MapperKind::Mmc1 => {
                let num_4k = (self.chr_data.len() / 4_096).max(1);
                let chr_mode_4k = (self.mmc1.control & 0x10) != 0;
                let (bank_4k, off) = if chr_mode_4k {
                    if masked < 0x1000 {
                        ((self.mmc1.chr_bank_0 as usize) % num_4k, masked)
                    } else {
                        ((self.mmc1.chr_bank_1 as usize) % num_4k, masked - 0x1000)
                    }
                } else {
                    let num_8k = (num_4k / 2).max(1);
                    let base_4k = (((self.mmc1.chr_bank_0 as usize) >> 1) % num_8k) * 2;
                    let half = if masked >= 0x1000 { 1 } else { 0 };
                    ((base_4k + half) % num_4k, masked & 0x0FFF)
                };
                (bank_4k * 4_096 + off) % self.chr_data.len()
            }
            MapperKind::Mmc3 => {
                let num_1k = (self.chr_data.len() / 1_024).max(1);
                let inv = (self.mmc3.bank_select & 0x80) != 0;
                let slot = masked >> 10; // 0..8
                let r0 = self.mmc3.bank_regs[0] as usize;
                let r1 = self.mmc3.bank_regs[1] as usize;
                let r2 = self.mmc3.bank_regs[2] as usize;
                let r3 = self.mmc3.bank_regs[3] as usize;
                let r4 = self.mmc3.bank_regs[4] as usize;
                let r5 = self.mmc3.bank_regs[5] as usize;

                let bank_1k = if !inv {
                    match slot {
                        0 => r0,
                        1 => r0 + 1,
                        2 => r1,
                        3 => r1 + 1,
                        4 => r2,
                        5 => r3,
                        6 => r4,
                        _ => r5,
                    }
                } else {
                    match slot {
                        0 => r2,
                        1 => r3,
                        2 => r4,
                        3 => r5,
                        4 => r0,
                        5 => r0 + 1,
                        6 => r1,
                        _ => r1 + 1,
                    }
                };
                ((bank_1k % num_1k) * 1_024 + (masked & 0x03FF)) % self.chr_data.len()
            }
        }
    }
}

impl ChrBus for Cartridge {
    fn chr_read(&mut self, addr: u16) -> u8 {
        if self.chr_data.is_empty() {
            return 0;
        }
        let idx = self.chr_byte_index(addr);
        self.chr_data[idx]
    }

    fn chr_write(&mut self, addr: u16, val: u8) {
        if !self.chr_is_ram || self.chr_data.is_empty() {
            return;
        }
        let idx = self.chr_byte_index(addr);
        self.chr_data[idx] = val;
    }

    fn on_a12_rising_edge(&mut self, ppu_dot_total: u64) {
        if self.mapper_kind != MapperKind::Mmc3 {
            return;
        }
        let passes_filter = match self.mmc3.last_a12_dot {
            None => true,
            Some(prev) => ppu_dot_total.saturating_sub(prev) >= MMC3_A12_LOW_FILTER_DOTS,
        };
        self.mmc3.last_a12_dot = Some(ppu_dot_total);
        if !passes_filter {
            return;
        }
        self.mmc3.filtered_a12_edges = self.mmc3.filtered_a12_edges.saturating_add(1);
        if self.mmc3.irq_counter == 0 || self.mmc3.irq_reload {
            self.mmc3.irq_counter = self.mmc3.irq_latch;
            self.mmc3.irq_reload = false;
        } else {
            self.mmc3.irq_counter -= 1;
        }
        if self.mmc3.irq_counter == 0 && self.mmc3.irq_enabled {
            self.mmc3.irq_pending = true;
        }
    }
}

impl DmcMemoryReader for Cartridge {
    fn read_dmc_byte(&mut self, addr: u16) -> u8 {
        self.cpu_read(addr)
    }
}
