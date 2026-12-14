//! Zero-allocation ARM7TDMI (ARMv4T) CPU core and 32-bit GBA system bus.
//!
//! Wires [`arm7tdmi_simulator`] CPU register/status state, `sim-gba-ppu-dma`
//! (`GbaPpu`, `DmaController`, `InterruptController`), and `sim-gba-audio-timer`
//! (`GbaAudioTimerSystem`, `GbaApu`, `GbaTimers`) across the full 32-bit GBA
//! address map (`BIOS`, `EWRAM`, `IWRAM`, `MMIO`, `PRAM`, `VRAM`, `OAM`,
//! `GamePak ROM`, `SRAM`) with **zero heap allocations** during frame stepping.

use arm7tdmi_simulator::{
    Arm7TdmiError, Arm7TdmiState, InstructionSet, Mode, PhysicalRegisters, CPSR_C, CPSR_I, CPSR_N,
    CPSR_T, CPSR_V, CPSR_Z,
};
use core::fmt;
use sim_gba_audio_timer::{
    GbaAudioError, GbaAudioTimerSystem, SystemStepSummary, AUDIO_MMIO_BASE, AUDIO_MMIO_END,
    IRQ_TIMER0, IRQ_TIMER1, IRQ_TIMER2, IRQ_TIMER3, TIMER_MMIO_BASE, TIMER_MMIO_END,
};
use sim_gba_ppu_dma::dma::{DMA_MMIO_BASE, DMA_MMIO_END};
use sim_gba_ppu_dma::{
    check_alignment, DmaStartTiming, GbaError, GbaMemoryBus, InterruptController, ARM_IRQ_VECTOR,
    CYCLES_PER_FRAME, CYCLES_PER_SCANLINE, IRQ_HBLANK, IRQ_VBLANK, OAM_SIZE, PRAM_SIZE, REG_IE,
    VRAM_SIZE,
};

/// Minimum valid `.gba` ROM image size in bytes (`192`-byte GBA header).
pub const MIN_GBA_ROM_BYTES: usize = 192;

/// Maximum `.gba` ROM image size in bytes (`32 MiB`).
pub const MAX_GBA_ROM_BYTES: usize = 32 * 1024 * 1024;

/// Offset of the fixed `0x96` byte inside the GBA cartridge header (`0xB2`).
pub const HEADER_FIXED_UNIT_ADDR: usize = 0xB2;

/// Offset of the GBA header complement checksum (`0xBD`).
pub const HEADER_CHECKSUM_ADDR: usize = 0xBD;

/// Size of GBA BIOS memory (`16 KiB`).
pub const BIOS_SIZE: usize = 0x4000;

/// Size of GBA External Work RAM (`256 KiB` at `0x0200_0000`).
pub const EWRAM_SIZE: usize = 0x4_0000;

/// Size of GBA Internal Work RAM (`32 KiB` at `0x0300_0000`).
pub const IWRAM_SIZE: usize = 0x8000;

/// Size of GBA GamePak SRAM (`64 KiB` at `0x0E00_0000`).
pub const SRAM_SIZE: usize = 0x1_0000;

/// GBA `KEYINPUT` MMIO register (`0x0400_0130`, 10-bit active-low).
pub const REG_KEYINPUT: u32 = 0x0400_0130;

/// GBA `KEYCNT` MMIO register (`0x0400_0132`).
pub const REG_KEYCNT: u32 = 0x0400_0132;

/// GBA `WAITCNT` MMIO register (`0x0400_0204`).
pub const REG_WAITCNT: u32 = 0x0400_0204;

/// GBA `HALTCNT` / `POSTFLG` MMIO register (`0x0400_0300` / `0x0400_0301`).
pub const REG_HALTCNT: u32 = 0x0400_0300;

/// IWRAM BIOS IRQ flags word (`0x0300_7FF8`) checked by `VBlankIntrWait`/`IntrWait`.
pub const BIOS_INTR_FLAGS_ADDR: u32 = 0x0300_7FF8;

/// IWRAM user IRQ handler vector (`0x0300_7FFC`).
pub const BIOS_IRQ_HANDLER_ADDR: u32 = 0x0300_7FFC;

/// GBA `IE`/`IF` keypad interrupt bit (`bit 12`).
pub const IRQ_KEYPAD: u16 = 1 << 12;

/// Valid 10-bit GBA keypad bitmask (`0x03FF`).
pub const GBA_KEY_MASK: u16 = 0x03FF;
/// GBA button: `A` (`0x0001`).
pub const GBA_BTN_A: u16 = 1 << 0;
/// GBA button: `B` (`0x0002`).
pub const GBA_BTN_B: u16 = 1 << 1;
/// GBA button: `Select` (`0x0004`).
pub const GBA_BTN_SELECT: u16 = 1 << 2;
/// GBA button: `Start` (`0x0008`).
pub const GBA_BTN_START: u16 = 1 << 3;
/// GBA button: D-Pad `Right` (`0x0010`).
pub const GBA_BTN_RIGHT: u16 = 1 << 4;
/// GBA button: D-Pad `Left` (`0x0020`).
pub const GBA_BTN_LEFT: u16 = 1 << 5;
/// GBA button: D-Pad `Up` (`0x0040`).
pub const GBA_BTN_UP: u16 = 1 << 6;
/// GBA button: D-Pad `Down` (`0x0080`).
pub const GBA_BTN_DOWN: u16 = 1 << 7;
/// GBA button: Shoulder `R` (`0x0100`).
pub const GBA_BTN_R: u16 = 1 << 8;
/// GBA button: Shoulder `L` (`0x0200`).
pub const GBA_BTN_L: u16 = 1 << 9;

/// ROM base address in the GBA memory map (`0x0800_0000`).
pub const ROM_BASE: u32 = 0x0800_0000;

/// Maximum ARM7TDMI instructions executed per GBA frame (`CWE-835`).
pub const MAX_FRAME_INSTRUCTIONS: u32 = 75_000;

/// Nominal GBA master cycles per frame (`280_896` = `228 * 1_232`).
pub const GBA_FRAME_CYCLES: u32 = CYCLES_PER_FRAME;

const CPSR_ADMITTED: u32 = 0xF000_00FF;
const CPSR_MODE_MASK: u32 = 0x1F;

/// Decoded 192-byte GBA cartridge header metadata.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GbaRomHeader {
    /// 12-byte uppercase ASCII game title (`0xA0..0xAC`).
    pub title: [u8; 12],
    /// 4-byte game code (`0xAC..0xB0`).
    pub game_code: [u8; 4],
    /// 2-byte maker code (`0xB0..0xB2`).
    pub maker_code: [u8; 2],
    /// Fixed unit byte (`0xB2`, must equal `0x96`).
    pub fixed_unit: u8,
    /// Software version byte (`0xBC`).
    pub version: u8,
    /// Complement header checksum (`0xBD`).
    pub checksum: u8,
}

impl GbaRomHeader {
    /// Sanitized ASCII display title extracted from the 12-byte ROM header.
    pub fn title_lossy(&self) -> String {
        let mut s = String::with_capacity(12);
        for &b in &self.title {
            if b == 0 {
                break;
            }
            if (0x20..=0x7E).contains(&b) {
                s.push(b as char);
            } else {
                s.push('?');
            }
        }
        s
    }
}

/// Errors raised while validating a `.gba` ROM or stepping the GBA bus/CPU.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GbaBusError {
    /// ROM was smaller than `192` bytes.
    RomTooSmall {
        /// Actual ROM byte count.
        len: usize,
    },
    /// ROM exceeded `32 MiB`.
    RomTooLarge {
        /// Actual ROM byte count.
        len: usize,
    },
    /// Header fixed byte at `0xB2` was not `0x96`.
    InvalidFixedUnit {
        /// Observed byte at `0xB2`.
        actual: u8,
    },
    /// Header complement checksum at `0xBD` mismatched.
    InvalidHeaderChecksum {
        /// Expected checksum computed over `0xA0..=0xBC`.
        expected: u8,
        /// Actual byte stored at `0xBD`.
        actual: u8,
    },
    /// Entry word at `0x00..0x04` was zero or `0xFFFF_FFFF`.
    InvalidEntryPoint {
        /// Observed entry word.
        word: u32,
    },
    /// Underlying `sim-gba-ppu-dma` error.
    PpuDma(GbaError),
    /// Underlying `sim-gba-audio-timer` error.
    AudioTimer(GbaAudioError),
    /// Underlying ARM7TDMI CPU decode/execution fault.
    Cpu(Arm7TdmiError),
}

impl fmt::Display for GbaBusError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::RomTooSmall { len } => {
                write!(
                    f,
                    "GBA ROM too small ({len} bytes, minimum {MIN_GBA_ROM_BYTES})"
                )
            }
            Self::RomTooLarge { len } => {
                write!(
                    f,
                    "GBA ROM too large ({len} bytes, maximum {MAX_GBA_ROM_BYTES})"
                )
            }
            Self::InvalidFixedUnit { actual } => {
                write!(
                    f,
                    "invalid GBA header fixed byte 0x{actual:02X} at 0xB2 (expected 0x96)"
                )
            }
            Self::InvalidHeaderChecksum { expected, actual } => write!(
                f,
                "invalid GBA header complement checksum 0x{actual:02X} (expected 0x{expected:02X})"
            ),
            Self::InvalidEntryPoint { word } => {
                write!(f, "invalid GBA ROM entry point word 0x{word:08X}")
            }
            Self::PpuDma(e) => write!(f, "GBA PPU/DMA error: {e}"),
            Self::AudioTimer(e) => write!(f, "GBA audio/timer error: {e}"),
            Self::Cpu(e) => write!(f, "ARM7TDMI CPU error: {e}"),
        }
    }
}

impl std::error::Error for GbaBusError {}

impl From<GbaError> for GbaBusError {
    fn from(value: GbaError) -> Self {
        Self::PpuDma(value)
    }
}

impl From<GbaAudioError> for GbaBusError {
    fn from(value: GbaAudioError) -> Self {
        Self::AudioTimer(value)
    }
}

impl From<Arm7TdmiError> for GbaBusError {
    fn from(value: Arm7TdmiError) -> Self {
        Self::Cpu(value)
    }
}

/// Compute the GBA complement header checksum over `rom[0xA0..=0xBC]`.
pub fn compute_gba_header_checksum(rom: &[u8]) -> Option<u8> {
    let slice = rom.get(0xA0..=0xBC)?;
    let mut sum = 0u8;
    for &b in slice {
        sum = sum.wrapping_add(b);
    }
    Some(0u8.wrapping_sub(sum.wrapping_add(0x19)))
}

/// Parse and validate a 192-byte GBA cartridge header.
pub fn parse_gba_header(rom: &[u8]) -> Result<GbaRomHeader, GbaBusError> {
    if rom.len() < MIN_GBA_ROM_BYTES {
        return Err(GbaBusError::RomTooSmall { len: rom.len() });
    }
    if rom.len() > MAX_GBA_ROM_BYTES {
        return Err(GbaBusError::RomTooLarge { len: rom.len() });
    }
    let entry_word = u32::from_le_bytes([rom[0], rom[1], rom[2], rom[3]]);
    if entry_word == 0 || entry_word == u32::MAX {
        return Err(GbaBusError::InvalidEntryPoint { word: entry_word });
    }
    let fixed_unit = rom[HEADER_FIXED_UNIT_ADDR];
    if fixed_unit != 0x96 {
        return Err(GbaBusError::InvalidFixedUnit { actual: fixed_unit });
    }
    let expected =
        compute_gba_header_checksum(rom).ok_or(GbaBusError::RomTooSmall { len: rom.len() })?;
    let actual = rom[HEADER_CHECKSUM_ADDR];
    if actual != expected {
        return Err(GbaBusError::InvalidHeaderChecksum { expected, actual });
    }

    let mut title = [0u8; 12];
    title.copy_from_slice(&rom[0xA0..0xAC]);
    let mut game_code = [0u8; 4];
    game_code.copy_from_slice(&rom[0xAC..0xB0]);
    let mut maker_code = [0u8; 2];
    maker_code.copy_from_slice(&rom[0xB0..0xB2]);

    Ok(GbaRomHeader {
        title,
        game_code,
        maker_code,
        fixed_unit,
        version: rom[0xBC],
        checksum: actual,
    })
}

/// Validated GBA cartridge image ready for execution in [`GbaConsoleBus`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GbaCartridge {
    header: GbaRomHeader,
    rom: Box<[u8]>,
}

impl GbaCartridge {
    /// Validate and load a `.gba` ROM byte buffer (`192 B..=32 MiB`).
    pub fn from_rom(bytes: &[u8]) -> Result<Self, GbaBusError> {
        let header = parse_gba_header(bytes)?;
        Ok(Self {
            header,
            rom: bytes.to_vec().into_boxed_slice(),
        })
    }

    /// Borrow the decoded [`GbaRomHeader`].
    pub const fn header(&self) -> &GbaRomHeader {
        &self.header
    }

    /// Borrow the raw ROM bytes.
    pub fn rom_bytes(&self) -> &[u8] {
        &self.rom
    }
}

/// Summary produced by stepping one complete GBA frame (`280_896` cycles).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct GbaFrameSummary {
    /// Total GBA master cycles elapsed in this frame (`280_896`).
    pub cycles_executed: u32,
    /// Total ARM7TDMI instructions executed in this frame.
    pub instructions_executed: u32,
    /// Interleaved stereo `i16` elements (`2 * stereo_frames`) written to `out_stereo`.
    pub audio_i16_written: usize,
    /// VBlank IRQs dispatched to the CPU during this frame.
    pub vblank_irqs: u64,
    /// HBlank IRQs dispatched to the CPU during this frame.
    pub hblank_irqs: u64,
    /// Timer 0..3 IRQs dispatched to the CPU during this frame.
    pub timer_irqs: u64,
    /// Total DMA bytes transferred (immediate + VBlank/HBlank + DirectSound refills).
    pub dma_bytes: u64,
}

/// Boxed GBA memory & MMIO subsystem (`BIOS`, `EWRAM`, `IWRAM`, `SRAM`, `ROM`, `GbaAudioTimerSystem`).
pub struct GbaBusMemory {
    /// Integrated PPU + 4-ch DMA + DirectSound/DMG APU + Timers 0-3 + InterruptController.
    pub sys: Box<GbaAudioTimerSystem>,
    bios: Box<[u8]>,
    ewram: Box<[u8]>,
    iwram: Box<[u8]>,
    sram: Box<[u8]>,
    rom: Box<[u8]>,
    header: GbaRomHeader,
    key_mask: u16,
    keycnt: u16,
    waitcnt: u16,
    postflg: u8,
    total_cycles: u64,
}

impl GbaBusMemory {
    /// Allocate and initialize [`GbaBusMemory`] for `cartridge` at `sample_rate_hz`.
    pub fn new(cartridge: GbaCartridge, sample_rate_hz: u32) -> Result<Self, GbaBusError> {
        let sys = Box::new(GbaAudioTimerSystem::new(sample_rate_hz)?);
        let mut bios = vec![0u8; BIOS_SIZE].into_boxed_slice();
        install_bios_irq_trampoline(&mut bios);
        Ok(Self {
            sys,
            bios,
            ewram: vec![0u8; EWRAM_SIZE].into_boxed_slice(),
            iwram: vec![0u8; IWRAM_SIZE].into_boxed_slice(),
            sram: vec![0u8; SRAM_SIZE].into_boxed_slice(),
            rom: cartridge.rom,
            header: cartridge.header,
            key_mask: 0,
            keycnt: 0,
            waitcnt: 0,
            postflg: 1,
            total_cycles: 0,
        })
    }

    /// Reset all RAM, PPU, DMA, Timers, APU, and IRQ state in place (**zero allocations**).
    pub fn hard_reset(&mut self) {
        self.sys.gba_hard_reset();
        self.ewram.fill(0);
        self.iwram.fill(0);
        self.sram.fill(0);
        self.keycnt = 0;
        self.waitcnt = 0;
        self.postflg = 1;
        self.total_cycles = 0;
    }

    /// Borrow the cartridge header.
    pub const fn header(&self) -> &GbaRomHeader {
        &self.header
    }

    /// Total master clock cycles executed since reset.
    pub const fn total_cycles(&self) -> u64 {
        self.total_cycles
    }

    /// Current active-high 10-bit keypad mask (`GBA_BTN_*`).
    pub const fn key_mask(&self) -> u16 {
        self.key_mask
    }

    /// Current active-low `KEYINPUT` register value (`(!key_mask) & 0x03FF`).
    pub const fn keyinput_raw(&self) -> u16 {
        (!self.key_mask) & GBA_KEY_MASK
    }

    /// Update active-high 10-bit keypad mask (`GBA_BTN_*`) and evaluate `KEYCNT` IRQ.
    pub fn set_key_mask(&mut self, mask: u16) {
        self.key_mask = mask & GBA_KEY_MASK;
        if (self.keycnt & (1 << 14)) != 0 {
            let sel = self.keycnt & GBA_KEY_MASK;
            let and_mode = (self.keycnt & (1 << 15)) != 0;
            let triggered = if and_mode {
                sel != 0 && (self.key_mask & sel) == sel
            } else {
                (self.key_mask & sel) != 0
            };
            if triggered {
                self.sys.irqs.raise(IRQ_KEYPAD);
            }
        }
    }

    /// Read an 8-bit byte from the 32-bit GBA address space.
    pub fn read_u8(&self, addr: u32) -> u8 {
        match addr >> 24 {
            0x00 => {
                let off = (addr as usize) & (BIOS_SIZE - 1);
                self.bios.get(off).copied().unwrap_or(0)
            }
            0x02 => {
                let off = (addr as usize) & (EWRAM_SIZE - 1);
                self.ewram[off]
            }
            0x03 => {
                let off = (addr as usize) & (IWRAM_SIZE - 1);
                self.iwram[off]
            }
            0x04 => {
                let hw = self.read_mmio_u16_lenient(addr & !1);
                if (addr & 1) == 0 {
                    (hw & 0xFF) as u8
                } else {
                    (hw >> 8) as u8
                }
            }
            0x05 => self
                .sys
                .ppu
                .read_pram_u8((addr as usize) & (PRAM_SIZE - 1))
                .unwrap_or(0),
            0x06 => {
                let off = map_vram_offset(addr);
                self.sys.ppu.read_vram_u8(off).unwrap_or(0)
            }
            0x07 => {
                let off = (addr as usize) & (OAM_SIZE - 1);
                let hw = self.sys.ppu.read_oam_u16(off & !1).unwrap_or(0);
                if (addr & 1) == 0 {
                    (hw & 0xFF) as u8
                } else {
                    (hw >> 8) as u8
                }
            }
            0x08..=0x0D => {
                let off = (addr as usize) & 0x01FF_FFFF;
                self.rom.get(off).copied().unwrap_or(0)
            }
            0x0E..=0x0F => {
                let off = (addr as usize) & (SRAM_SIZE - 1);
                self.sram[off]
            }
            _ => 0,
        }
    }

    /// Read a halfword-aligned 16-bit value from the 32-bit GBA address space.
    pub fn read_u16_aligned(&self, addr: u32) -> u16 {
        let aligned = addr & !1;
        match aligned >> 24 {
            0x00 => read_le_u16_slice(&self.bios, (aligned as usize) & (BIOS_SIZE - 1)),
            0x02 => read_le_u16_slice(&self.ewram, (aligned as usize) & (EWRAM_SIZE - 1)),
            0x03 => read_le_u16_slice(&self.iwram, (aligned as usize) & (IWRAM_SIZE - 1)),
            0x04 => self.read_mmio_u16_lenient(aligned),
            0x05 => self
                .sys
                .ppu
                .read_pram_u16((aligned as usize) & (PRAM_SIZE - 1))
                .unwrap_or(0),
            0x06 => self
                .sys
                .ppu
                .read_vram_u16(map_vram_offset(aligned))
                .unwrap_or(0),
            0x07 => self
                .sys
                .ppu
                .read_oam_u16((aligned as usize) & (OAM_SIZE - 1))
                .unwrap_or(0),
            0x08..=0x0D => read_le_u16_slice(&self.rom, (aligned as usize) & 0x01FF_FFFF),
            0x0E..=0x0F => {
                let b = self.sram[(aligned as usize) & (SRAM_SIZE - 1)];
                u16::from(b) | (u16::from(b) << 8)
            }
            _ => 0,
        }
    }

    /// Read a word-aligned 32-bit value from the 32-bit GBA address space.
    pub fn read_u32_aligned(&self, addr: u32) -> u32 {
        let aligned = addr & !3;
        match aligned >> 24 {
            0x00 => read_le_u32_slice(&self.bios, (aligned as usize) & (BIOS_SIZE - 1)),
            0x02 => read_le_u32_slice(&self.ewram, (aligned as usize) & (EWRAM_SIZE - 1)),
            0x03 => read_le_u32_slice(&self.iwram, (aligned as usize) & (IWRAM_SIZE - 1)),
            0x04 => {
                let lo = u32::from(self.read_mmio_u16_lenient(aligned));
                let hi = u32::from(self.read_mmio_u16_lenient(aligned + 2));
                lo | (hi << 16)
            }
            0x05 => self
                .sys
                .ppu
                .read_pram_u32((aligned as usize) & (PRAM_SIZE - 1))
                .unwrap_or(0),
            0x06 => self
                .sys
                .ppu
                .read_vram_u32(map_vram_offset(aligned))
                .unwrap_or(0),
            0x07 => self
                .sys
                .ppu
                .read_oam_u32((aligned as usize) & (OAM_SIZE - 1))
                .unwrap_or(0),
            0x08..=0x0D => read_le_u32_slice(&self.rom, (aligned as usize) & 0x01FF_FFFF),
            0x0E..=0x0F => {
                let b = u32::from(self.sram[(aligned as usize) & (SRAM_SIZE - 1)]);
                b * 0x0101_0101
            }
            _ => 0,
        }
    }

    /// Write an 8-bit value to the 32-bit GBA address space, returning any
    /// immediate DMA bytes triggered by MMIO writes.
    pub fn write_u8(&mut self, addr: u32, val: u8, halted_out: &mut bool) -> u64 {
        match addr >> 24 {
            0x02 => {
                let off = (addr as usize) & (EWRAM_SIZE - 1);
                self.ewram[off] = val;
                0
            }
            0x03 => {
                let off = (addr as usize) & (IWRAM_SIZE - 1);
                self.iwram[off] = val;
                0
            }
            0x04 => {
                if addr == 0x0400_0300 {
                    self.postflg = val & 1;
                    0
                } else if addr == 0x0400_0301 {
                    *halted_out = true;
                    0
                } else {
                    let aligned = addr & !1;
                    let cur = self.read_mmio_u16_lenient(aligned);
                    let next = if (addr & 1) == 0 {
                        (cur & 0xFF00) | u16::from(val)
                    } else {
                        (cur & 0x00FF) | (u16::from(val) << 8)
                    };
                    self.write_mmio_u16_lenient(aligned, next)
                }
            }
            0x05 => {
                let _ = self
                    .sys
                    .ppu
                    .write_pram_u8((addr as usize) & (PRAM_SIZE - 1), val);
                0
            }
            0x06 => {
                let _ = self.sys.ppu.write_vram_u8(map_vram_offset(addr), val);
                0
            }
            0x0E..=0x0F => {
                let off = (addr as usize) & (SRAM_SIZE - 1);
                self.sram[off] = val;
                0
            }
            _ => 0,
        }
    }

    /// Write a halfword-aligned 16-bit value to the 32-bit GBA address space.
    pub fn write_u16_aligned(&mut self, addr: u32, val: u16) -> u64 {
        let aligned = addr & !1;
        match aligned >> 24 {
            0x02 => {
                write_le_u16_slice(&mut self.ewram, (aligned as usize) & (EWRAM_SIZE - 1), val);
                0
            }
            0x03 => {
                write_le_u16_slice(&mut self.iwram, (aligned as usize) & (IWRAM_SIZE - 1), val);
                0
            }
            0x04 => self.write_mmio_u16_lenient(aligned, val),
            0x05 => {
                let _ = self
                    .sys
                    .ppu
                    .write_pram_u16((aligned as usize) & (PRAM_SIZE - 1), val);
                0
            }
            0x06 => {
                let _ = self.sys.ppu.write_vram_u16(map_vram_offset(aligned), val);
                0
            }
            0x07 => {
                let _ = self
                    .sys
                    .ppu
                    .write_oam_u16((aligned as usize) & (OAM_SIZE - 1), val);
                0
            }
            0x0E..=0x0F => {
                let off = (aligned as usize) & (SRAM_SIZE - 1);
                self.sram[off] = (val & 0xFF) as u8;
                0
            }
            _ => 0,
        }
    }

    /// Write a word-aligned 32-bit value to the 32-bit GBA address space.
    pub fn write_u32_aligned(&mut self, addr: u32, val: u32) -> u64 {
        let aligned = addr & !3;
        match aligned >> 24 {
            0x02 => {
                write_le_u32_slice(&mut self.ewram, (aligned as usize) & (EWRAM_SIZE - 1), val);
                0
            }
            0x03 => {
                write_le_u32_slice(&mut self.iwram, (aligned as usize) & (IWRAM_SIZE - 1), val);
                0
            }
            0x04 => self.write_mmio_u32_lenient(aligned, val),
            0x05 => {
                let _ = self
                    .sys
                    .ppu
                    .write_pram_u32((aligned as usize) & (PRAM_SIZE - 1), val);
                0
            }
            0x06 => {
                let _ = self.sys.ppu.write_vram_u32(map_vram_offset(aligned), val);
                0
            }
            0x07 => {
                let _ = self
                    .sys
                    .ppu
                    .write_oam_u32((aligned as usize) & (OAM_SIZE - 1), val);
                0
            }
            0x0E..=0x0F => {
                let off = (aligned as usize) & (SRAM_SIZE - 1);
                self.sram[off] = (val & 0xFF) as u8;
                0
            }
            _ => 0,
        }
    }

    fn read_mmio_u16_lenient(&self, addr: u32) -> u16 {
        if (0x0400_0000..=0x0400_005E).contains(&addr) {
            return self.sys.ppu.read_mmio_u16(addr).unwrap_or(0);
        }
        if (AUDIO_MMIO_BASE..=AUDIO_MMIO_END).contains(&addr) {
            return self.sys.apu.read_u16(addr).unwrap_or(0);
        }
        if (DMA_MMIO_BASE..=DMA_MMIO_END).contains(&addr) {
            return self.sys.dma.read_u16(addr).unwrap_or(0);
        }
        if (TIMER_MMIO_BASE..=TIMER_MMIO_END).contains(&addr) {
            return self.sys.timers.read_u16(addr).unwrap_or(0);
        }
        match addr {
            REG_KEYINPUT => self.keyinput_raw(),
            REG_KEYCNT => self.keycnt,
            REG_WAITCNT => self.waitcnt,
            REG_HALTCNT => u16::from(self.postflg),
            REG_IE..=0x0400_020A => self.sys.irqs.read_u16(addr).unwrap_or(0),
            _ => 0,
        }
    }

    fn write_mmio_u16_lenient(&mut self, addr: u32, value: u16) -> u64 {
        if (0x0400_0000..=0x0400_005E).contains(&addr) {
            let _ = self.sys.ppu.write_mmio_u16(addr, value);
            return 0;
        }
        if (AUDIO_MMIO_BASE..=AUDIO_MMIO_END).contains(&addr) {
            let _ = self.sys.apu.write_u16(addr, value);
            return 0;
        }
        if (DMA_MMIO_BASE..=DMA_MMIO_END).contains(&addr) {
            if self.sys.dma.write_u16(addr, value).is_ok() {
                return self.run_immediate_dma();
            }
            return 0;
        }
        if (TIMER_MMIO_BASE..=TIMER_MMIO_END).contains(&addr) {
            let _ = self.sys.timers.write_u16(addr, value);
            return 0;
        }
        match addr {
            REG_KEYCNT => self.keycnt = value & 0xC3FF,
            REG_WAITCNT => self.waitcnt = value,
            REG_HALTCNT => self.postflg = (value & 1) as u8,
            REG_IE..=0x0400_020A => {
                let _ = self.sys.irqs.write_u16(addr, value);
            }
            _ => {}
        }
        0
    }

    fn write_mmio_u32_lenient(&mut self, addr: u32, value: u32) -> u64 {
        if (AUDIO_MMIO_BASE..=AUDIO_MMIO_END).contains(&addr) {
            let _ = self.sys.apu.write_u32(addr, value);
            return 0;
        }
        if (TIMER_MMIO_BASE..=TIMER_MMIO_END).contains(&addr) {
            let _ = self.sys.timers.write_u32(addr, value);
            return 0;
        }
        if (DMA_MMIO_BASE..=DMA_MMIO_END).contains(&addr) {
            if self.sys.dma.write_u32(addr, value).is_ok() {
                return self.run_immediate_dma();
            }
            return 0;
        }
        let b0 = self.write_mmio_u16_lenient(addr, (value & 0xFFFF) as u16);
        let b1 = self.write_mmio_u16_lenient(addr + 2, (value >> 16) as u16);
        b0.saturating_add(b1)
    }

    fn run_immediate_dma(&mut self) -> u64 {
        let mut dma = self.sys.dma.clone();
        let mut bus = FullGbaDmaBus { mem: self };
        match dma.run_pending_immediate(&mut bus) {
            Ok(summary) => {
                self.sys.irqs.raise(summary.irq_flags);
                self.sys.dma = dma;
                u64::from(summary.bytes_transferred)
            }
            Err(_) => 0,
        }
    }

    /// Advance PPU, VBlank/HBlank DMA, Timers 0-3, DirectSound/DMG APU, and Sound FIFO DMA1/2
    /// by `cycles` with **zero heap allocations**.
    pub fn step_devices_and_audio(
        &mut self,
        cycles: u32,
        out_stereo: &mut [i16],
    ) -> Result<SystemStepSummary, GbaBusError> {
        let ppu_res = self.sys.ppu.step_cycles(cycles)?;
        self.sys.irqs.raise(ppu_res.irq_flags);

        let mut ppu_dma = sim_gba_ppu_dma::DmaRunSummary::default();
        if ppu_res.trigger_hblank_dma {
            let mut dma = self.sys.dma.clone();
            let h_sum = {
                let mut bus = FullGbaDmaBus { mem: self };
                dma.trigger_timing(DmaStartTiming::HBlank, &mut bus)?
            };
            self.sys.dma = dma;
            ppu_dma.channels_run |= h_sum.channels_run;
            ppu_dma.units_transferred = ppu_dma
                .units_transferred
                .saturating_add(h_sum.units_transferred);
            ppu_dma.bytes_transferred = ppu_dma
                .bytes_transferred
                .saturating_add(h_sum.bytes_transferred);
            ppu_dma.irq_flags |= h_sum.irq_flags;
        }
        if ppu_res.trigger_vblank_dma {
            let mut dma = self.sys.dma.clone();
            let v_sum = {
                let mut bus = FullGbaDmaBus { mem: self };
                dma.trigger_timing(DmaStartTiming::VBlank, &mut bus)?
            };
            self.sys.dma = dma;
            ppu_dma.channels_run |= v_sum.channels_run;
            ppu_dma.units_transferred = ppu_dma
                .units_transferred
                .saturating_add(v_sum.units_transferred);
            ppu_dma.bytes_transferred = ppu_dma
                .bytes_transferred
                .saturating_add(v_sum.bytes_transferred);
            ppu_dma.irq_flags |= v_sum.irq_flags;
        }
        self.sys.irqs.raise(ppu_dma.irq_flags);

        let mut audio = sim_gba_audio_timer::AudioStepSummary::default();
        let mut remaining = cycles;
        while remaining > 0 {
            let ev = self.sys.apu.step_single_event(
                &mut self.sys.timers,
                remaining,
                out_stereo,
                audio.stereo_frames_written,
            );
            audio.timers.accumulate(ev.timers);
            self.sys.irqs.raise(ev.timers.irq_flags);

            if ev.req_dma1 {
                audio.dma1_refill_requests = audio.dma1_refill_requests.saturating_add(1);
                let mut dma = self.sys.dma.clone();
                let d_sum = {
                    let mut bus = FullGbaDmaBus { mem: self };
                    dma.trigger_sound_fifo_dma(1, &mut bus)?
                };
                self.sys.dma = dma;
                audio.dma_words_transferred = audio
                    .dma_words_transferred
                    .saturating_add(d_sum.units_transferred);
                audio.dma_irq_flags |= d_sum.irq_flags;
                self.sys.irqs.raise(d_sum.irq_flags);
            }
            if ev.req_dma2 {
                audio.dma2_refill_requests = audio.dma2_refill_requests.saturating_add(1);
                let mut dma = self.sys.dma.clone();
                let d_sum = {
                    let mut bus = FullGbaDmaBus { mem: self };
                    dma.trigger_sound_fifo_dma(2, &mut bus)?
                };
                self.sys.dma = dma;
                audio.dma_words_transferred = audio
                    .dma_words_transferred
                    .saturating_add(d_sum.units_transferred);
                audio.dma_irq_flags |= d_sum.irq_flags;
                self.sys.irqs.raise(d_sum.irq_flags);
            }
            if ev.frame_emitted {
                audio.stereo_frames_written += 1;
            }
            remaining -= ev.cycles_consumed;
        }

        self.total_cycles = self.total_cycles.saturating_add(u64::from(cycles));

        Ok(SystemStepSummary {
            ppu: ppu_res,
            ppu_dma,
            audio,
            irq_pending_for_cpu: false,
        })
    }
}

struct FullGbaDmaBus<'a> {
    mem: &'a mut GbaBusMemory,
}

impl GbaMemoryBus for FullGbaDmaBus<'_> {
    fn read_u16(&mut self, addr: u32) -> Result<u16, GbaError> {
        check_alignment(addr, 2)?;
        match addr >> 24 {
            0x02 | 0x03 | 0x08..=0x0D => Ok(self.mem.read_u16_aligned(addr)),
            0x04 => {
                if (0x0400_0000..=0x0400_005E).contains(&addr) {
                    self.mem.sys.ppu.read_mmio_u16(addr)
                } else if (AUDIO_MMIO_BASE..=AUDIO_MMIO_END).contains(&addr) {
                    self.mem.sys.apu.read_u16(addr)
                } else if (TIMER_MMIO_BASE..=TIMER_MMIO_END).contains(&addr) {
                    self.mem.sys.timers.read_u16(addr)
                } else if (REG_IE..=0x0400_020A).contains(&addr) {
                    self.mem.sys.irqs.read_u16(addr)
                } else {
                    Ok(self.mem.read_mmio_u16_lenient(addr))
                }
            }
            0x05 => self
                .mem
                .sys
                .ppu
                .read_pram_u16((addr as usize) & (PRAM_SIZE - 1)),
            0x06 => self.mem.sys.ppu.read_vram_u16(map_vram_offset(addr)),
            0x07 => self
                .mem
                .sys
                .ppu
                .read_oam_u16((addr as usize) & (OAM_SIZE - 1)),
            _ => Err(GbaError::BusFault { address: addr }),
        }
    }

    fn write_u16(&mut self, addr: u32, value: u16) -> Result<(), GbaError> {
        check_alignment(addr, 2)?;
        match addr >> 24 {
            0x02 | 0x03 => {
                let _ = self.mem.write_u16_aligned(addr, value);
                Ok(())
            }
            0x04 => {
                if (0x0400_0000..=0x0400_005E).contains(&addr) {
                    self.mem.sys.ppu.write_mmio_u16(addr, value)
                } else if (AUDIO_MMIO_BASE..=AUDIO_MMIO_END).contains(&addr) {
                    self.mem.sys.apu.write_u16(addr, value)
                } else if (TIMER_MMIO_BASE..=TIMER_MMIO_END).contains(&addr) {
                    self.mem.sys.timers.write_u16(addr, value)
                } else if (REG_IE..=0x0400_020A).contains(&addr) {
                    self.mem.sys.irqs.write_u16(addr, value)
                } else {
                    Err(GbaError::BusFault { address: addr })
                }
            }
            0x05 => self
                .mem
                .sys
                .ppu
                .write_pram_u16((addr as usize) & (PRAM_SIZE - 1), value),
            0x06 => self
                .mem
                .sys
                .ppu
                .write_vram_u16(map_vram_offset(addr), value),
            0x07 => self
                .mem
                .sys
                .ppu
                .write_oam_u16((addr as usize) & (OAM_SIZE - 1), value),
            _ => Err(GbaError::BusFault { address: addr }),
        }
    }

    fn read_u32(&mut self, addr: u32) -> Result<u32, GbaError> {
        check_alignment(addr, 4)?;
        let lo = u32::from(self.read_u16(addr)?);
        let hi = u32::from(self.read_u16(addr + 2)?);
        Ok(lo | (hi << 16))
    }

    fn write_u32(&mut self, addr: u32, value: u32) -> Result<(), GbaError> {
        check_alignment(addr, 4)?;
        if (AUDIO_MMIO_BASE..=AUDIO_MMIO_END).contains(&addr) {
            return self.mem.sys.apu.write_u32(addr, value);
        }
        if (TIMER_MMIO_BASE..=TIMER_MMIO_END).contains(&addr) {
            return self.mem.sys.timers.write_u32(addr, value);
        }
        self.write_u16(addr, (value & 0xFFFF) as u16)?;
        self.write_u16(addr + 2, (value >> 16) as u16)
    }
}

/// Complete Game Boy Advance console bus combining [`GbaBusMemory`] and [`Arm7TdmiState`].
pub struct GbaConsoleBus {
    /// GBA hardware memory and peripherals (`PPU`, `DMA`, `APU`, `Timers`, `IRQs`, `KEYINPUT`).
    pub mem: GbaBusMemory,
    cpu: Box<Arm7TdmiState>,
    intr_wait_mask: u16,
    vblank_irq_count: u64,
    hblank_irq_count: u64,
    timer_irq_count: u64,
}

impl GbaConsoleBus {
    /// Construct a new [`GbaConsoleBus`] around `cartridge` at `sample_rate_hz`.
    pub fn new(cartridge: GbaCartridge, sample_rate_hz: u32) -> Result<Self, GbaBusError> {
        let mem = GbaBusMemory::new(cartridge, sample_rate_hz)?;
        let mut cpu = Box::new(Arm7TdmiState::default());
        init_gba_cpu_state(&mut cpu);
        Ok(Self {
            mem,
            cpu,
            intr_wait_mask: 0,
            vblank_irq_count: 0,
            hblank_irq_count: 0,
            timer_irq_count: 0,
        })
    }

    /// Reset CPU registers and GBA hardware in place (**zero heap allocations**).
    pub fn hard_reset(&mut self) {
        self.mem.hard_reset();
        init_gba_cpu_state(&mut self.cpu);
        self.intr_wait_mask = 0;
        self.vblank_irq_count = 0;
        self.hblank_irq_count = 0;
        self.timer_irq_count = 0;
    }

    /// Borrow the underlying [`Arm7TdmiState`].
    pub fn cpu_state(&self) -> &Arm7TdmiState {
        &self.cpu
    }

    /// Borrow the underlying [`InterruptController`].
    pub fn irqs(&self) -> &InterruptController {
        &self.mem.sys.irqs
    }

    /// Current ARM7TDMI program counter (`R15`).
    pub const fn pc(&self) -> u32 {
        self.cpu.registers.pc
    }

    /// Current active-high 10-bit keypad mask (`GBA_BTN_*`).
    pub const fn key_mask(&self) -> u16 {
        self.mem.key_mask()
    }

    /// Set the active-high 10-bit keypad mask (`GBA_BTN_*`).
    pub fn set_key_mask(&mut self, mask: u16) {
        self.mem.set_key_mask(mask);
    }

    /// Cumulative VBlank IRQs dispatched.
    pub const fn vblank_count(&self) -> u64 {
        self.vblank_irq_count
    }

    /// Cumulative HBlank IRQs dispatched.
    pub const fn hblank_count(&self) -> u64 {
        self.hblank_irq_count
    }

    /// Cumulative Timer 0-3 IRQs dispatched.
    pub const fn timer_count(&self) -> u64 {
        self.timer_irq_count
    }

    /// Execute one complete GBA LCD frame (`280_896` cycles, bounded by `MAX_FRAME_INSTRUCTIONS`)
    /// with **zero heap allocations**, writing decimated stereo PCM16 frames into `out_stereo`.
    pub fn step_frame(&mut self, out_stereo: &mut [i16]) -> Result<GbaFrameSummary, GbaBusError> {
        let mut summary = GbaFrameSummary::default();
        let mut remaining_cycles = GBA_FRAME_CYCLES;
        let mut stereo_cursor = 0usize;

        while remaining_cycles > 0 {
            self.service_interrupts(&mut summary);

            if !self.cpu.halted && summary.instructions_executed < MAX_FRAME_INSTRUCTIONS {
                let (cycles, dma_bytes) = self.step_one_instruction()?;
                summary.instructions_executed = summary.instructions_executed.saturating_add(1);
                summary.dma_bytes = summary.dma_bytes.saturating_add(dma_bytes);

                let step = cycles.min(remaining_cycles).max(1);
                let dev = self
                    .mem
                    .step_devices_and_audio(step, &mut out_stereo[stereo_cursor..])?;
                stereo_cursor =
                    stereo_cursor.saturating_add(dev.audio.stereo_frames_written.saturating_mul(2));
                summary.dma_bytes = summary
                    .dma_bytes
                    .saturating_add(u64::from(dev.ppu_dma.bytes_transferred))
                    .saturating_add(u64::from(dev.audio.dma_words_transferred).saturating_mul(4));
                summary.cycles_executed = summary.cycles_executed.saturating_add(step);
                remaining_cycles -= step;
            } else {
                // CPU halted (SWI Halt / VBlankIntrWait / HALTCNT) or frame instruction budget hit:
                // step hardware devices and audio in bounded scanline-phase chunks until IRQ wake or frame end.
                let chunk = next_device_chunk(&self.mem, remaining_cycles);
                let dev = self
                    .mem
                    .step_devices_and_audio(chunk, &mut out_stereo[stereo_cursor..])?;
                stereo_cursor =
                    stereo_cursor.saturating_add(dev.audio.stereo_frames_written.saturating_mul(2));
                summary.dma_bytes = summary
                    .dma_bytes
                    .saturating_add(u64::from(dev.ppu_dma.bytes_transferred))
                    .saturating_add(u64::from(dev.audio.dma_words_transferred).saturating_mul(4));
                summary.cycles_executed = summary.cycles_executed.saturating_add(chunk);
                remaining_cycles -= chunk;
            }
        }

        summary.audio_i16_written = stereo_cursor;
        Ok(summary)
    }

    fn service_interrupts(&mut self, summary: &mut GbaFrameSummary) {
        let irqs = &self.mem.sys.irqs;
        let pending_enabled = irqs.ie & irqs.if_reg;
        if pending_enabled != 0 && self.cpu.halted {
            self.cpu.halted = false;
        }
        let irq_unmasked = (self.cpu.cpsr & CPSR_I) == 0;
        if (irqs.ime & 1) != 0 && pending_enabled != 0 && irq_unmasked {
            if (pending_enabled & IRQ_VBLANK) != 0 {
                summary.vblank_irqs = summary.vblank_irqs.saturating_add(1);
                self.vblank_irq_count = self.vblank_irq_count.saturating_add(1);
            }
            if (pending_enabled & IRQ_HBLANK) != 0 {
                summary.hblank_irqs = summary.hblank_irqs.saturating_add(1);
                self.hblank_irq_count = self.hblank_irq_count.saturating_add(1);
            }
            if (pending_enabled & (IRQ_TIMER0 | IRQ_TIMER1 | IRQ_TIMER2 | IRQ_TIMER3)) != 0 {
                summary.timer_irqs = summary.timer_irqs.saturating_add(1);
                self.timer_irq_count = self.timer_irq_count.saturating_add(1);
            }

            let old_cpsr = self.cpu.cpsr;
            let ret_addr = self.cpu.registers.pc.wrapping_add(4);
            self.cpu.spsr_irq = old_cpsr;
            self.cpu.registers.irq_r13_r14[1] = ret_addr;
            self.cpu.cpsr = (old_cpsr & !(CPSR_MODE_MASK | CPSR_T)) | (Mode::Irq as u32) | CPSR_I;
            self.cpu.registers.pc = ARM_IRQ_VECTOR;
            self.cpu.halted = false;
        }
    }

    fn step_one_instruction(&mut self) -> Result<(u32, u64), GbaBusError> {
        let pc = self.cpu.registers.pc;
        let thumb = (self.cpu.cpsr & CPSR_T) != 0;
        let mut dma_bytes = 0u64;
        let base_cycles = if thumb {
            if (pc & 1) != 0 {
                return Err(GbaBusError::Cpu(Arm7TdmiError::MisalignedFetch {
                    pc,
                    alignment: 2,
                }));
            }
            let raw = self.mem.read_u16_aligned(pc);
            self.cpu.registers.pc = pc.wrapping_add(2);
            self.execute_thumb_bus(raw, pc, &mut dma_bytes)?;
            2u32
        } else {
            if (pc & 3) != 0 {
                return Err(GbaBusError::Cpu(Arm7TdmiError::MisalignedFetch {
                    pc,
                    alignment: 4,
                }));
            }
            let raw = self.mem.read_u32_aligned(pc);
            self.cpu.registers.pc = pc.wrapping_add(4);
            self.execute_arm_bus(raw, pc, &mut dma_bytes)?;
            4u32
        };
        // Charge bus-stall cycles proportional to DMA / CpuSet transfers so a loop
        // cannot amplify memory bandwidth beyond GBA frame cycle bounds (CWE-835).
        let stall = dma_bytes.min(u64::from(GBA_FRAME_CYCLES)) as u32;
        Ok((base_cycles.saturating_add(stall), dma_bytes))
    }

    fn execute_swi(&mut self, imm: u32, dma_bytes: &mut u64) -> Result<(), GbaBusError> {
        match imm {
            0x00 | 0x02 => {
                self.cpu.halted = true;
                Ok(())
            }
            0x04 => {
                // IntrWait(discard_old_flags = R0, irq_mask = R1)
                let discard = read_reg(&self.cpu, 0)?;
                let mask = (read_reg(&self.cpu, 1)? & 0xFFFF) as u16;
                if self.intr_wait_mask == 0 && discard != 0 {
                    let cur = self.mem.read_u16_aligned(BIOS_INTR_FLAGS_ADDR);
                    self.mem
                        .write_u16_aligned(BIOS_INTR_FLAGS_ADDR, cur & !mask);
                }
                let flags = self.mem.read_u16_aligned(BIOS_INTR_FLAGS_ADDR);
                if (flags & mask) != 0 {
                    self.mem
                        .write_u16_aligned(BIOS_INTR_FLAGS_ADDR, flags & !mask);
                    self.intr_wait_mask = 0;
                } else {
                    let instr_width = if (self.cpu.cpsr & CPSR_T) != 0 { 2 } else { 4 };
                    self.cpu.registers.pc = self.cpu.registers.pc.wrapping_sub(instr_width);
                    self.intr_wait_mask = mask;
                    self.cpu.halted = true;
                }
                Ok(())
            }
            0x05 => {
                // VBlankIntrWait (equivalent to IntrWait(1, IRQ_VBLANK))
                if self.intr_wait_mask == 0 {
                    let cur = self.mem.read_u16_aligned(BIOS_INTR_FLAGS_ADDR);
                    self.mem
                        .write_u16_aligned(BIOS_INTR_FLAGS_ADDR, cur & !IRQ_VBLANK);
                }
                let flags = self.mem.read_u16_aligned(BIOS_INTR_FLAGS_ADDR);
                if (flags & IRQ_VBLANK) != 0 {
                    self.mem
                        .write_u16_aligned(BIOS_INTR_FLAGS_ADDR, flags & !IRQ_VBLANK);
                    self.intr_wait_mask = 0;
                } else {
                    let instr_width = if (self.cpu.cpsr & CPSR_T) != 0 { 2 } else { 4 };
                    self.cpu.registers.pc = self.cpu.registers.pc.wrapping_sub(instr_width);
                    self.intr_wait_mask = IRQ_VBLANK;
                    self.cpu.halted = true;
                }
                Ok(())
            }
            0x06 => {
                // Div(num = R0, denom = R1) -> (quot = R0, rem = R1, abs_quot = R3)
                let num = read_reg(&self.cpu, 0)? as i32;
                let den = read_reg(&self.cpu, 1)? as i32;
                let (quot, rem) = if den == 0 {
                    (0i32, 0i32)
                } else {
                    (num.wrapping_div(den), num.wrapping_rem(den))
                };
                write_reg(&mut self.cpu, 0, quot as u32)?;
                write_reg(&mut self.cpu, 1, rem as u32)?;
                write_reg(&mut self.cpu, 3, quot.unsigned_abs())?;
                Ok(())
            }
            0x0B | 0x0C => {
                // CpuSet (0x0B) / CpuFastSet (0x0C)
                let mut src = read_reg(&self.cpu, 0)?;
                let mut dst = read_reg(&self.cpu, 1)?;
                let ctrl = read_reg(&self.cpu, 2)?;
                let count = (ctrl & 0x001F_FFFF).min(0x1_0000);
                let fixed = (ctrl & (1 << 24)) != 0;
                let is_32bit = imm == 0x0C || (ctrl & (1 << 26)) != 0;
                if is_32bit {
                    let words = if imm == 0x0C { (count + 7) & !7 } else { count };
                    for _ in 0..words {
                        let v = self.mem.read_u32_aligned(src);
                        let db = self.mem.write_u32_aligned(dst, v);
                        *dma_bytes = dma_bytes.saturating_add(db).saturating_add(4);
                        if !fixed {
                            src = src.wrapping_add(4);
                        }
                        dst = dst.wrapping_add(4);
                    }
                } else {
                    for _ in 0..count {
                        let v = self.mem.read_u16_aligned(src);
                        let db = self.mem.write_u16_aligned(dst, v);
                        *dma_bytes = dma_bytes.saturating_add(db).saturating_add(2);
                        if !fixed {
                            src = src.wrapping_add(2);
                        }
                        dst = dst.wrapping_add(2);
                    }
                }
                Ok(())
            }
            _ => {
                let instr_width = if (self.cpu.cpsr & CPSR_T) != 0 { 2 } else { 4 };
                Err(GbaBusError::Cpu(Arm7TdmiError::UnsupportedException {
                    immediate: imm,
                    pc: self.cpu.registers.pc.wrapping_sub(instr_width),
                }))
            }
        }
    }

    fn execute_arm_bus(
        &mut self,
        raw: u32,
        pc: u32,
        dma_bytes: &mut u64,
    ) -> Result<(), GbaBusError> {
        let cond = (raw >> 28) as u8;
        if cond == 0xF {
            return Err(GbaBusError::Cpu(Arm7TdmiError::UnknownInstruction {
                raw,
                width: 4,
                pc,
            }));
        }
        if !condition_passed(self.cpu.cpsr, cond) {
            return Ok(());
        }

        if (raw >> 24) & 0xF == 0xF {
            return self.execute_swi(raw & 0x00FF_FFFF, dma_bytes);
        }
        if (raw & 0x0FFF_FFF0) == 0x012F_FF10 {
            let rm = (raw & 0xF) as usize;
            let target = arm_operand(&self.cpu, rm, pc);
            bx(&mut self.cpu, target, raw, pc)?;
            return Ok(());
        }
        if (raw & 0x0FFF_FFF0) == 0x012F_FF30 || (raw & 0x0FF0_00F0) == 0x0120_0070 {
            return Err(GbaBusError::Cpu(Arm7TdmiError::UnsupportedInstruction {
                raw,
                width: 4,
                pc,
            }));
        }
        if (raw & 0x0FB0_0FF0) == 0x0100_0090 {
            self.execute_arm_swap(raw, pc, dma_bytes)?;
            return Ok(());
        }
        if (raw & 0x0F80_00F0) == 0x0080_0090 {
            execute_long_multiply(&mut self.cpu, raw, pc)?;
            return Ok(());
        }
        if (raw & 0x0FC0_00F0) == 0x0000_0090 {
            execute_multiply(&mut self.cpu, raw, pc)?;
            return Ok(());
        }
        if (raw & 0x0E00_0090) == 0x0000_0090 {
            self.execute_arm_halfword_transfer(raw, pc, dma_bytes)?;
            return Ok(());
        }
        if (raw & 0x0FBF_0FFF) == 0x010F_0000 {
            execute_mrs(&mut self.cpu, raw)?;
            return Ok(());
        }
        if (raw & 0x0FB0_FFF0) == 0x0120_F000 {
            execute_msr(&mut self.cpu, raw, pc, false)?;
            return Ok(());
        }
        if (raw & 0x0FB0_F000) == 0x0320_F000 {
            execute_msr(&mut self.cpu, raw, pc, true)?;
            return Ok(());
        }

        match (raw >> 25) & 7 {
            0b000 | 0b001 => execute_data_processing(&mut self.cpu, raw, pc)?,
            0b010 | 0b011 => self.execute_arm_single_transfer(raw, pc, dma_bytes)?,
            0b100 => self.execute_arm_block_transfer(raw, pc, dma_bytes)?,
            0b101 => execute_arm_branch(&mut self.cpu, raw, pc)?,
            _ => {
                return Err(GbaBusError::Cpu(Arm7TdmiError::UnsupportedInstruction {
                    raw,
                    width: 4,
                    pc,
                }));
            }
        }
        Ok(())
    }

    fn execute_arm_single_transfer(
        &mut self,
        raw: u32,
        pc: u32,
        dma_bytes: &mut u64,
    ) -> Result<(), GbaBusError> {
        let pre = (raw & (1 << 24)) != 0;
        let up = (raw & (1 << 23)) != 0;
        let byte = (raw & (1 << 22)) != 0;
        let writeback = (raw & (1 << 21)) != 0 || !pre;
        let load = (raw & (1 << 20)) != 0;
        let rn = ((raw >> 16) & 0xF) as usize;
        let rd = ((raw >> 12) & 0xF) as usize;
        if (rn == 15 && writeback) || (load && writeback && rn == rd) {
            return Err(GbaBusError::Cpu(Arm7TdmiError::UnpredictableInstruction {
                raw,
                pc,
            }));
        }
        let base = arm_operand(&self.cpu, rn, pc);
        let offset = arm_addr_offset(&self.cpu, raw, pc)?;
        let indexed = if up {
            base.wrapping_add(offset)
        } else {
            base.wrapping_sub(offset)
        };
        let address = if pre { indexed } else { base };

        if load {
            let value = if byte {
                u32::from(self.mem.read_u8(address))
            } else {
                let word = self.mem.read_u32_aligned(address);
                word.rotate_right((address & 3) * 8)
            };
            if rd == 15 {
                write_pc_preserve(&mut self.cpu, value);
            } else {
                write_reg(&mut self.cpu, rd, value)?;
            }
        } else {
            let value = arm_store_operand(&self.cpu, rd, pc);
            if byte {
                let mut halted = self.cpu.halted;
                let db = self.mem.write_u8(address, value as u8, &mut halted);
                self.cpu.halted = halted;
                *dma_bytes = dma_bytes.saturating_add(db);
            } else {
                let db = self.mem.write_u32_aligned(address, value);
                *dma_bytes = dma_bytes.saturating_add(db);
            }
        }
        if writeback {
            write_reg(&mut self.cpu, rn, indexed)?;
        }
        Ok(())
    }

    fn execute_arm_halfword_transfer(
        &mut self,
        raw: u32,
        pc: u32,
        dma_bytes: &mut u64,
    ) -> Result<(), GbaBusError> {
        let pre = (raw & (1 << 24)) != 0;
        let up = (raw & (1 << 23)) != 0;
        let immediate = (raw & (1 << 22)) != 0;
        let writeback = (raw & (1 << 21)) != 0 || !pre;
        let load = (raw & (1 << 20)) != 0;
        let rn = ((raw >> 16) & 0xF) as usize;
        let rd = ((raw >> 12) & 0xF) as usize;
        let kind = (raw >> 5) & 3;
        if kind == 0
            || rd == 15
            || (rn == 15 && writeback)
            || (load && writeback && rn == rd)
            || (!load && kind != 1)
        {
            return Err(GbaBusError::Cpu(Arm7TdmiError::UnpredictableInstruction {
                raw,
                pc,
            }));
        }
        if !immediate && (raw & 0xF) == 15 {
            return Err(GbaBusError::Cpu(Arm7TdmiError::UnpredictableInstruction {
                raw,
                pc,
            }));
        }
        let offset = if immediate {
            ((raw >> 4) & 0xF0) | (raw & 0xF)
        } else {
            arm_operand(&self.cpu, (raw & 0xF) as usize, pc)
        };
        let base = arm_operand(&self.cpu, rn, pc);
        let indexed = if up {
            base.wrapping_add(offset)
        } else {
            base.wrapping_sub(offset)
        };
        let address = if pre { indexed } else { base };

        if load {
            let value = match kind {
                1 => u32::from(self.mem.read_u16_aligned(address)).rotate_right((address & 1) * 8),
                2 => sign_extend(u32::from(self.mem.read_u8(address)), 8),
                _ => {
                    if (address & 1) != 0 {
                        sign_extend(u32::from(self.mem.read_u8(address)), 8)
                    } else {
                        sign_extend(u32::from(self.mem.read_u16_aligned(address)), 16)
                    }
                }
            };
            write_reg(&mut self.cpu, rd, value)?;
        } else {
            let db = self
                .mem
                .write_u16_aligned(address, arm_store_operand(&self.cpu, rd, pc) as u16);
            *dma_bytes = dma_bytes.saturating_add(db);
        }
        if writeback {
            write_reg(&mut self.cpu, rn, indexed)?;
        }
        Ok(())
    }

    fn execute_arm_block_transfer(
        &mut self,
        raw: u32,
        pc: u32,
        dma_bytes: &mut u64,
    ) -> Result<(), GbaBusError> {
        let pre = (raw & (1 << 24)) != 0;
        let up = (raw & (1 << 23)) != 0;
        let user = (raw & (1 << 22)) != 0;
        let writeback = (raw & (1 << 21)) != 0;
        let load = (raw & (1 << 20)) != 0;
        let rn = ((raw >> 16) & 0xF) as usize;
        let list = raw & 0xFFFF;
        if list == 0 || rn == 15 || (load && writeback && (list & (1 << rn)) != 0) {
            return Err(GbaBusError::Cpu(Arm7TdmiError::UnpredictableInstruction {
                raw,
                pc,
            }));
        }
        let count = list.count_ones();
        let base = read_reg(&self.cpu, rn)?;
        let bytes = count * 4;
        let start = match (up, pre) {
            (true, false) => base,
            (true, true) => base.wrapping_add(4),
            (false, false) => base.wrapping_sub(bytes - 4),
            (false, true) => base.wrapping_sub(bytes),
        };
        let final_base = if up {
            base.wrapping_add(bytes)
        } else {
            base.wrapping_sub(bytes)
        };
        let base_pos = (list & ((1_u32 << rn) - 1)).count_ones();
        let mut loaded = [(0usize, 0u32); 16];
        let mut loaded_count = 0usize;

        for register in 0..16 {
            if (list & (1 << register)) == 0 {
                continue;
            }
            let address = start.wrapping_add((loaded_count as u32) * 4);
            if load {
                loaded[loaded_count] = (register, self.mem.read_u32_aligned(address));
            } else {
                let value = if register == rn && writeback && base_pos != 0 {
                    final_base
                } else {
                    arm_store_operand(&self.cpu, register, pc)
                };
                let db = self.mem.write_u32_aligned(address, value);
                *dma_bytes = dma_bytes.saturating_add(db);
            }
            loaded_count += 1;
        }

        if load {
            let restore_spsr = user && (list & (1 << 15)) != 0;
            for &(register, value) in &loaded[..loaded_count] {
                if register == 15 {
                    if restore_spsr {
                        let restored = spsr(&self.cpu)?;
                        validate_status(restored)?;
                        self.cpu.cpsr = restored;
                    }
                    write_pc_preserve(&mut self.cpu, value);
                } else {
                    write_reg(&mut self.cpu, register, value)?;
                }
            }
        }
        if writeback {
            write_reg(&mut self.cpu, rn, final_base)?;
        }
        Ok(())
    }

    fn execute_arm_swap(
        &mut self,
        raw: u32,
        pc: u32,
        dma_bytes: &mut u64,
    ) -> Result<(), GbaBusError> {
        let byte = (raw & (1 << 22)) != 0;
        let rn = ((raw >> 16) & 0xF) as usize;
        let rd = ((raw >> 12) & 0xF) as usize;
        let rm = (raw & 0xF) as usize;
        if [rn, rd, rm].contains(&15) || rn == rd || rn == rm {
            return Err(GbaBusError::Cpu(Arm7TdmiError::UnpredictableInstruction {
                raw,
                pc,
            }));
        }
        let address = read_reg(&self.cpu, rn)?;
        let replacement = read_reg(&self.cpu, rm)?;
        if byte {
            let old = u32::from(self.mem.read_u8(address));
            let mut halted = self.cpu.halted;
            let db = self.mem.write_u8(address, replacement as u8, &mut halted);
            self.cpu.halted = halted;
            *dma_bytes = dma_bytes.saturating_add(db);
            write_reg(&mut self.cpu, rd, old)?;
        } else {
            let old = self
                .mem
                .read_u32_aligned(address)
                .rotate_right((address & 3) * 8);
            let db = self.mem.write_u32_aligned(address, replacement);
            *dma_bytes = dma_bytes.saturating_add(db);
            write_reg(&mut self.cpu, rd, old)?;
        }
        Ok(())
    }

    fn execute_thumb_bus(
        &mut self,
        raw: u16,
        pc: u32,
        dma_bytes: &mut u64,
    ) -> Result<(), GbaBusError> {
        let word = u32::from(raw);
        if (raw & 0xFF00) == 0xBE00
            || (raw & 0xFFF7) == 0xB650
            || (raw & 0xFFE8) == 0xB660
            || (raw & 0xFF87) == 0x4780
            || (raw & 0xF800) == 0xE800
        {
            return Err(GbaBusError::Cpu(Arm7TdmiError::UnsupportedInstruction {
                raw: word,
                width: 2,
                pc,
            }));
        }
        match raw >> 13 {
            0b000 => execute_thumb_shift_add(&mut self.cpu, raw)?,
            0b001 => execute_thumb_immediate(&mut self.cpu, raw)?,
            0b010 => self.execute_thumb_data_or_register_transfer(raw, pc, dma_bytes)?,
            0b011 => self.execute_thumb_immediate_transfer(raw, false, dma_bytes)?,
            0b100 => {
                if (raw & 0x1000) == 0 {
                    self.execute_thumb_immediate_transfer(raw, true, dma_bytes)?;
                } else {
                    self.execute_thumb_sp_transfer(raw, dma_bytes)?;
                }
            }
            0b101 => self.execute_thumb_misc(raw, pc, dma_bytes)?,
            0b110 => self.execute_thumb_multiple_or_conditional(raw, pc, dma_bytes)?,
            0b111 => execute_thumb_branch_or_link(&mut self.cpu, raw, pc)?,
            _ => {
                return Err(GbaBusError::Cpu(Arm7TdmiError::UnknownInstruction {
                    raw: word,
                    width: 2,
                    pc,
                }));
            }
        }
        Ok(())
    }

    fn execute_thumb_data_or_register_transfer(
        &mut self,
        raw: u16,
        pc: u32,
        dma_bytes: &mut u64,
    ) -> Result<(), GbaBusError> {
        if (raw & 0xFC00) == 0x4000 {
            return execute_thumb_alu(&mut self.cpu, raw);
        }
        if (raw & 0xFC00) == 0x4400 {
            return execute_thumb_high(&mut self.cpu, raw, pc);
        }
        if (raw & 0xF800) == 0x4800 {
            let rd = ((raw >> 8) & 7) as usize;
            let addr = (pc.wrapping_add(4) & !3).wrapping_add(u32::from(raw & 0xFF) << 2);
            let val = self.mem.read_u32_aligned(addr);
            write_reg(&mut self.cpu, rd, val)?;
            return Ok(());
        }
        if (raw & 0xF000) == 0x5000 {
            return self.execute_thumb_register_transfer(raw, dma_bytes);
        }
        Err(GbaBusError::Cpu(Arm7TdmiError::UnknownInstruction {
            raw: u32::from(raw),
            width: 2,
            pc,
        }))
    }

    fn execute_thumb_register_transfer(
        &mut self,
        raw: u16,
        dma_bytes: &mut u64,
    ) -> Result<(), GbaBusError> {
        let op = (raw >> 9) & 7;
        let rm = ((raw >> 6) & 7) as usize;
        let rn = ((raw >> 3) & 7) as usize;
        let rd = (raw & 7) as usize;
        let addr = read_reg(&self.cpu, rn)?.wrapping_add(read_reg(&self.cpu, rm)?);
        match op {
            0 => {
                let db = self.mem.write_u32_aligned(addr, read_reg(&self.cpu, rd)?);
                *dma_bytes = dma_bytes.saturating_add(db);
            }
            1 => {
                let db = self
                    .mem
                    .write_u16_aligned(addr, read_reg(&self.cpu, rd)? as u16);
                *dma_bytes = dma_bytes.saturating_add(db);
            }
            2 => {
                let mut halted = self.cpu.halted;
                let db = self
                    .mem
                    .write_u8(addr, read_reg(&self.cpu, rd)? as u8, &mut halted);
                self.cpu.halted = halted;
                *dma_bytes = dma_bytes.saturating_add(db);
            }
            3 => {
                let v = sign_extend(u32::from(self.mem.read_u8(addr)), 8);
                write_reg(&mut self.cpu, rd, v)?;
            }
            4 => {
                let v = self.mem.read_u32_aligned(addr).rotate_right((addr & 3) * 8);
                write_reg(&mut self.cpu, rd, v)?;
            }
            5 => {
                let v = u32::from(self.mem.read_u16_aligned(addr)).rotate_right((addr & 1) * 8);
                write_reg(&mut self.cpu, rd, v)?;
            }
            6 => {
                write_reg(&mut self.cpu, rd, u32::from(self.mem.read_u8(addr)))?;
            }
            _ => {
                let v = sign_extend(u32::from(self.mem.read_u16_aligned(addr)), 16);
                write_reg(&mut self.cpu, rd, v)?;
            }
        }
        Ok(())
    }

    fn execute_thumb_immediate_transfer(
        &mut self,
        raw: u16,
        halfword: bool,
        dma_bytes: &mut u64,
    ) -> Result<(), GbaBusError> {
        let load = (raw & (1 << 11)) != 0;
        let byte = !halfword && (raw & (1 << 12)) != 0;
        let rn = ((raw >> 3) & 7) as usize;
        let rd = (raw & 7) as usize;
        let shift = if halfword {
            1
        } else if byte {
            0
        } else {
            2
        };
        let addr = read_reg(&self.cpu, rn)?.wrapping_add(u32::from((raw >> 6) & 0x1F) << shift);
        if load {
            let v = if byte {
                u32::from(self.mem.read_u8(addr))
            } else if halfword {
                u32::from(self.mem.read_u16_aligned(addr)).rotate_right((addr & 1) * 8)
            } else {
                self.mem.read_u32_aligned(addr).rotate_right((addr & 3) * 8)
            };
            write_reg(&mut self.cpu, rd, v)?;
        } else if byte {
            let mut halted = self.cpu.halted;
            let db = self
                .mem
                .write_u8(addr, read_reg(&self.cpu, rd)? as u8, &mut halted);
            self.cpu.halted = halted;
            *dma_bytes = dma_bytes.saturating_add(db);
        } else if halfword {
            let db = self
                .mem
                .write_u16_aligned(addr, read_reg(&self.cpu, rd)? as u16);
            *dma_bytes = dma_bytes.saturating_add(db);
        } else {
            let db = self.mem.write_u32_aligned(addr, read_reg(&self.cpu, rd)?);
            *dma_bytes = dma_bytes.saturating_add(db);
        }
        Ok(())
    }

    fn execute_thumb_sp_transfer(
        &mut self,
        raw: u16,
        dma_bytes: &mut u64,
    ) -> Result<(), GbaBusError> {
        let load = (raw & (1 << 11)) != 0;
        let rd = ((raw >> 8) & 7) as usize;
        let addr = read_reg(&self.cpu, 13)?.wrapping_add(u32::from(raw & 0xFF) << 2);
        if load {
            let v = self.mem.read_u32_aligned(addr);
            write_reg(&mut self.cpu, rd, v)?;
        } else {
            let db = self.mem.write_u32_aligned(addr, read_reg(&self.cpu, rd)?);
            *dma_bytes = dma_bytes.saturating_add(db);
        }
        Ok(())
    }

    fn execute_thumb_misc(
        &mut self,
        raw: u16,
        pc: u32,
        dma_bytes: &mut u64,
    ) -> Result<(), GbaBusError> {
        if (raw & 0xF000) == 0xA000 {
            let rd = ((raw >> 8) & 7) as usize;
            let base = if (raw & (1 << 11)) != 0 {
                read_reg(&self.cpu, 13)?
            } else {
                pc.wrapping_add(4) & !3
            };
            write_reg(
                &mut self.cpu,
                rd,
                base.wrapping_add(u32::from(raw & 0xFF) << 2),
            )?;
            return Ok(());
        }
        if (raw & 0xFF00) == 0xB000 {
            let offset = u32::from(raw & 0x7F) << 2;
            let sp = read_reg(&self.cpu, 13)?;
            let next_sp = if (raw & 0x80) != 0 {
                sp.wrapping_sub(offset)
            } else {
                sp.wrapping_add(offset)
            };
            write_reg(&mut self.cpu, 13, next_sp)?;
            return Ok(());
        }
        if (raw & 0xF600) == 0xB400 {
            return self.execute_thumb_push_pop(raw, pc, dma_bytes);
        }
        Err(GbaBusError::Cpu(Arm7TdmiError::UnknownInstruction {
            raw: u32::from(raw),
            width: 2,
            pc,
        }))
    }

    fn execute_thumb_push_pop(
        &mut self,
        raw: u16,
        pc: u32,
        dma_bytes: &mut u64,
    ) -> Result<(), GbaBusError> {
        let pop = (raw & (1 << 11)) != 0;
        let ext = (raw & (1 << 8)) != 0;
        let list = u32::from(raw & 0xFF);
        let count = list.count_ones() + u32::from(ext);
        if count == 0 {
            return Err(GbaBusError::Cpu(Arm7TdmiError::UnpredictableInstruction {
                raw: u32::from(raw),
                pc,
            }));
        }
        let sp = read_reg(&self.cpu, 13)?;
        let start = if pop { sp } else { sp.wrapping_sub(count * 4) };
        let mut idx = 0u32;
        if pop {
            let mut values = [0u32; 8];
            for (reg, slot) in values.iter_mut().enumerate() {
                if (list & (1 << reg)) != 0 {
                    *slot = self.mem.read_u32_aligned(start.wrapping_add(idx * 4));
                    idx += 1;
                }
            }
            let pc_val = if ext {
                self.mem.read_u32_aligned(start.wrapping_add(idx * 4))
            } else {
                0
            };
            for (reg, &val) in values.iter().enumerate() {
                if (list & (1 << reg)) != 0 {
                    write_reg(&mut self.cpu, reg, val)?;
                }
            }
            if ext {
                write_pc_preserve(&mut self.cpu, pc_val);
            }
            write_reg(&mut self.cpu, 13, sp.wrapping_add(count * 4))?;
        } else {
            for reg in 0..8 {
                if (list & (1 << reg)) != 0 {
                    let db = self
                        .mem
                        .write_u32_aligned(start.wrapping_add(idx * 4), read_reg(&self.cpu, reg)?);
                    *dma_bytes = dma_bytes.saturating_add(db);
                    idx += 1;
                }
            }
            if ext {
                let db = self
                    .mem
                    .write_u32_aligned(start.wrapping_add(idx * 4), read_reg(&self.cpu, 14)?);
                *dma_bytes = dma_bytes.saturating_add(db);
            }
            write_reg(&mut self.cpu, 13, start)?;
        }
        Ok(())
    }

    fn execute_thumb_multiple_or_conditional(
        &mut self,
        raw: u16,
        pc: u32,
        dma_bytes: &mut u64,
    ) -> Result<(), GbaBusError> {
        if (raw & 0xF000) == 0xC000 {
            let load = (raw & (1 << 11)) != 0;
            let rn = ((raw >> 8) & 7) as usize;
            let list = u32::from(raw & 0xFF);
            if list == 0 || (load && (list & (1 << rn)) != 0) {
                return Err(GbaBusError::Cpu(Arm7TdmiError::UnpredictableInstruction {
                    raw: u32::from(raw),
                    pc,
                }));
            }
            let base = read_reg(&self.cpu, rn)?;
            let count = list.count_ones();
            let mut idx = 0u32;
            if load {
                let mut values = [0u32; 8];
                for reg in 0..8 {
                    if (list & (1 << reg)) != 0 {
                        values[idx as usize] =
                            self.mem.read_u32_aligned(base.wrapping_add(idx * 4));
                        idx += 1;
                    }
                }
                let mut v_idx = 0usize;
                for reg in 0..8 {
                    if (list & (1 << reg)) != 0 {
                        write_reg(&mut self.cpu, reg, values[v_idx])?;
                        v_idx += 1;
                    }
                }
            } else {
                for reg in 0..8 {
                    if (list & (1 << reg)) != 0 {
                        let db = self.mem.write_u32_aligned(
                            base.wrapping_add(idx * 4),
                            read_reg(&self.cpu, reg)?,
                        );
                        *dma_bytes = dma_bytes.saturating_add(db);
                        idx += 1;
                    }
                }
            }
            write_reg(&mut self.cpu, rn, base.wrapping_add(count * 4))?;
            return Ok(());
        }
        if (raw & 0xF000) == 0xD000 {
            let cond = ((raw >> 8) & 0xF) as u8;
            if cond == 0xF {
                return self.execute_swi(u32::from(raw & 0xFF), dma_bytes);
            }
            if cond == 0xE {
                return Err(GbaBusError::Cpu(Arm7TdmiError::UnknownInstruction {
                    raw: u32::from(raw),
                    width: 2,
                    pc,
                }));
            }
            if condition_passed(self.cpu.cpsr, cond) {
                let target = pc
                    .wrapping_add(4)
                    .wrapping_add(sign_extend(u32::from(raw & 0xFF), 8) << 1);
                self.cpu.registers.pc = target;
            }
            return Ok(());
        }
        Err(GbaBusError::Cpu(Arm7TdmiError::UnknownInstruction {
            raw: u32::from(raw),
            width: 2,
            pc,
        }))
    }
}

fn init_gba_cpu_state(cpu: &mut Arm7TdmiState) {
    cpu.registers = PhysicalRegisters {
        common_r0_r7: [0; 8],
        normal_r8_r12: [0; 5],
        fiq_r8_r14: [0; 7],
        user_r13_r14: [0x0300_7F00, 0],
        irq_r13_r14: [0x0300_7FA0, 0],
        supervisor_r13_r14: [0x0300_7FE0, 0],
        abort_r13_r14: [0x0300_7FE0, 0],
        undefined_r13_r14: [0x0300_7FE0, 0],
        pc: ROM_BASE,
    };
    cpu.cpsr = Mode::System as u32;
    cpu.spsr_fiq = 0;
    cpu.spsr_irq = 0;
    cpu.spsr_supervisor = 0;
    cpu.spsr_abort = 0;
    cpu.spsr_undefined = 0;
    cpu.halted = false;
    cpu.loaded_origin = ROM_BASE;
    cpu.loaded_len = 0;
}

fn install_bios_irq_trampoline(bios: &mut [u8]) {
    // 0x0018: Authentic GBA BIOS IRQ trampoline calling [0x03FF_FFFC] (= 0x0300_7FFC)
    let words: [u32; 8] = [
        0xE92D_500F, // STMFD SP!, {R0-R3, R12, LR}
        0xE3A0_0301, // MOV   R0, #0x04000000
        0xE510_0004, // LDR   R0, [R0, #-4]
        0xE350_0000, // CMP   R0, #0
        0x128F_E000, // ADDNE LR, PC, #0   (LR = 0x0030)
        0x112F_FF10, // BXNE  R0
        0xE8BD_500F, // LDMFD SP!, {R0-R3, R12, LR}
        0xE25E_F004, // SUBS  PC, LR, #4
    ];
    for (idx, word) in words.iter().enumerate() {
        let off = 0x18 + idx * 4;
        bios[off..off + 4].copy_from_slice(&word.to_le_bytes());
    }
}

fn next_device_chunk(mem: &GbaBusMemory, remaining_cycles: u32) -> u32 {
    let dot = u32::from(mem.sys.ppu.dot());
    let to_ppu_boundary = if dot < u32::from(sim_gba_ppu_dma::HDRAW_CYCLES) {
        u32::from(sim_gba_ppu_dma::HDRAW_CYCLES) - dot
    } else {
        CYCLES_PER_SCANLINE.saturating_sub(dot).max(1)
    };
    remaining_cycles.min(to_ppu_boundary).max(1)
}

#[inline]
const fn map_vram_offset(addr: u32) -> usize {
    let off = (addr as usize) & 0x1_FFFF;
    if off >= VRAM_SIZE {
        off - 0x8000
    } else {
        off
    }
}

#[inline]
fn read_le_u16_slice(mem: &[u8], off: usize) -> u16 {
    if off.checked_add(2).is_none_or(|end| end > mem.len()) {
        return 0;
    }
    u16::from_le_bytes([mem[off], mem[off + 1]])
}

#[inline]
fn read_le_u32_slice(mem: &[u8], off: usize) -> u32 {
    if off.checked_add(4).is_none_or(|end| end > mem.len()) {
        return 0;
    }
    u32::from_le_bytes([mem[off], mem[off + 1], mem[off + 2], mem[off + 3]])
}

#[inline]
fn write_le_u16_slice(mem: &mut [u8], off: usize, val: u16) {
    if off.checked_add(2).is_some_and(|end| end <= mem.len()) {
        let b = val.to_le_bytes();
        mem[off] = b[0];
        mem[off + 1] = b[1];
    }
}

#[inline]
fn write_le_u32_slice(mem: &mut [u8], off: usize, val: u32) {
    if off.checked_add(4).is_some_and(|end| end <= mem.len()) {
        let b = val.to_le_bytes();
        mem[off] = b[0];
        mem[off + 1] = b[1];
        mem[off + 2] = b[2];
        mem[off + 3] = b[3];
    }
}

const fn mode_from_cpsr(cpsr: u32) -> Option<Mode> {
    match cpsr & CPSR_MODE_MASK {
        0x10 => Some(Mode::User),
        0x11 => Some(Mode::Fiq),
        0x12 => Some(Mode::Irq),
        0x13 => Some(Mode::Supervisor),
        0x17 => Some(Mode::Abort),
        0x1B => Some(Mode::Undefined),
        0x1F => Some(Mode::System),
        _ => None,
    }
}

fn validate_status(status: u32) -> Result<(), GbaBusError> {
    if (status & !CPSR_ADMITTED) != 0 {
        return Err(GbaBusError::Cpu(Arm7TdmiError::InvalidState {
            reason: "status register contains reserved bits",
        }));
    }
    mode_from_cpsr(status).ok_or(GbaBusError::Cpu(Arm7TdmiError::ReservedMode {
        mode: (status & 0x1F) as u8,
    }))?;
    Ok(())
}

fn read_reg(state: &Arm7TdmiState, reg: usize) -> Result<u32, GbaBusError> {
    let m = mode_from_cpsr(state.cpsr).ok_or(GbaBusError::Cpu(Arm7TdmiError::ReservedMode {
        mode: (state.cpsr & 0x1F) as u8,
    }))?;
    let val = match reg {
        0..=7 => state.registers.common_r0_r7[reg],
        8..=12 if m == Mode::Fiq => state.registers.fiq_r8_r14[reg - 8],
        8..=12 => state.registers.normal_r8_r12[reg - 8],
        13..=14 => match m {
            Mode::User | Mode::System => state.registers.user_r13_r14[reg - 13],
            Mode::Fiq => state.registers.fiq_r8_r14[5 + (reg - 13)],
            Mode::Irq => state.registers.irq_r13_r14[reg - 13],
            Mode::Supervisor => state.registers.supervisor_r13_r14[reg - 13],
            Mode::Abort => state.registers.abort_r13_r14[reg - 13],
            Mode::Undefined => state.registers.undefined_r13_r14[reg - 13],
        },
        15 => state.registers.pc,
        _ => {
            return Err(GbaBusError::Cpu(Arm7TdmiError::InvalidRegister {
                register: reg,
            }))
        }
    };
    Ok(val)
}

fn write_reg(state: &mut Arm7TdmiState, reg: usize, value: u32) -> Result<(), GbaBusError> {
    let m = mode_from_cpsr(state.cpsr).ok_or(GbaBusError::Cpu(Arm7TdmiError::ReservedMode {
        mode: (state.cpsr & 0x1F) as u8,
    }))?;
    match reg {
        0..=7 => state.registers.common_r0_r7[reg] = value,
        8..=12 if m == Mode::Fiq => state.registers.fiq_r8_r14[reg - 8] = value,
        8..=12 => state.registers.normal_r8_r12[reg - 8] = value,
        13..=14 => match m {
            Mode::User | Mode::System => state.registers.user_r13_r14[reg - 13] = value,
            Mode::Fiq => state.registers.fiq_r8_r14[5 + (reg - 13)] = value,
            Mode::Irq => state.registers.irq_r13_r14[reg - 13] = value,
            Mode::Supervisor => state.registers.supervisor_r13_r14[reg - 13] = value,
            Mode::Abort => state.registers.abort_r13_r14[reg - 13] = value,
            Mode::Undefined => state.registers.undefined_r13_r14[reg - 13] = value,
        },
        15 => state.registers.pc = value,
        _ => {
            return Err(GbaBusError::Cpu(Arm7TdmiError::InvalidRegister {
                register: reg,
            }))
        }
    }
    Ok(())
}

fn spsr(state: &Arm7TdmiState) -> Result<u32, GbaBusError> {
    let m = mode_from_cpsr(state.cpsr).ok_or(GbaBusError::Cpu(Arm7TdmiError::ReservedMode {
        mode: (state.cpsr & 0x1F) as u8,
    }))?;
    match m {
        Mode::Fiq => Ok(state.spsr_fiq),
        Mode::Irq => Ok(state.spsr_irq),
        Mode::Supervisor => Ok(state.spsr_supervisor),
        Mode::Abort => Ok(state.spsr_abort),
        Mode::Undefined => Ok(state.spsr_undefined),
        Mode::User | Mode::System => Err(GbaBusError::Cpu(Arm7TdmiError::UnavailableSavedStatus {
            mode: m,
        })),
    }
}

fn set_spsr(state: &mut Arm7TdmiState, value: u32) -> Result<(), GbaBusError> {
    validate_status(value)?;
    let m = mode_from_cpsr(state.cpsr).ok_or(GbaBusError::Cpu(Arm7TdmiError::ReservedMode {
        mode: (state.cpsr & 0x1F) as u8,
    }))?;
    match m {
        Mode::Fiq => state.spsr_fiq = value,
        Mode::Irq => state.spsr_irq = value,
        Mode::Supervisor => state.spsr_supervisor = value,
        Mode::Abort => state.spsr_abort = value,
        Mode::Undefined => state.spsr_undefined = value,
        Mode::User | Mode::System => {
            return Err(GbaBusError::Cpu(Arm7TdmiError::UnavailableSavedStatus {
                mode: m,
            }));
        }
    }
    Ok(())
}

const fn condition_passed(cpsr: u32, cond: u8) -> bool {
    let n = (cpsr & CPSR_N) != 0;
    let z = (cpsr & CPSR_Z) != 0;
    let c = (cpsr & CPSR_C) != 0;
    let v = (cpsr & CPSR_V) != 0;
    match cond {
        0x0 => z,
        0x1 => !z,
        0x2 => c,
        0x3 => !c,
        0x4 => n,
        0x5 => !n,
        0x6 => v,
        0x7 => !v,
        0x8 => c && !z,
        0x9 => !c || z,
        0xA => n == v,
        0xB => n != v,
        0xC => !z && (n == v),
        0xD => z || (n != v),
        0xE => true,
        _ => false,
    }
}

#[inline]
fn set_nz(state: &mut Arm7TdmiState, value: u32) {
    state.cpsr = (state.cpsr & !(CPSR_N | CPSR_Z))
        | if (value & 0x8000_0000) != 0 {
            CPSR_N
        } else {
            0
        }
        | if value == 0 { CPSR_Z } else { 0 };
}

#[inline]
fn set_nzc(state: &mut Arm7TdmiState, value: u32, carry: bool) {
    set_nz(state, value);
    if carry {
        state.cpsr |= CPSR_C;
    } else {
        state.cpsr &= !CPSR_C;
    }
}

#[inline]
fn set_nzcv(state: &mut Arm7TdmiState, value: u32, carry: bool, overflow: bool) {
    set_nzc(state, value, carry);
    if overflow {
        state.cpsr |= CPSR_V;
    } else {
        state.cpsr &= !CPSR_V;
    }
}

#[inline]
const fn add_with_carry(left: u32, right: u32, carry: bool) -> (u32, bool, bool) {
    let wide = (left as u64) + (right as u64) + (carry as u64);
    let result = wide as u32;
    let signed = (left as i32 as i64) + (right as i32 as i64) + (carry as i64);
    (
        result,
        wide > (u32::MAX as u64),
        signed < (i32::MIN as i64) || signed > (i32::MAX as i64),
    )
}

#[inline]
const fn sign_extend(value: u32, bits: u32) -> u32 {
    (((value << (32 - bits)) as i32) >> (32 - bits)) as u32
}

fn arm_operand(state: &Arm7TdmiState, reg: usize, pc: u32) -> u32 {
    if reg == 15 {
        pc.wrapping_add(8)
    } else {
        read_reg(state, reg).unwrap_or(0)
    }
}

fn arm_store_operand(state: &Arm7TdmiState, reg: usize, pc: u32) -> u32 {
    if reg == 15 {
        pc.wrapping_add(12)
    } else {
        read_reg(state, reg).unwrap_or(0)
    }
}

fn thumb_operand(state: &Arm7TdmiState, reg: usize, pc: u32) -> u32 {
    if reg == 15 {
        pc.wrapping_add(4)
    } else {
        read_reg(state, reg).unwrap_or(0)
    }
}

#[inline]
fn write_pc_preserve(state: &mut Arm7TdmiState, value: u32) {
    if (state.cpsr & CPSR_T) == 0 {
        state.registers.pc = value & !3;
    } else {
        state.registers.pc = value & !1;
    }
}

fn bx(state: &mut Arm7TdmiState, target: u32, raw: u32, pc: u32) -> Result<(), GbaBusError> {
    if (target & 3) == 2 {
        return Err(GbaBusError::Cpu(Arm7TdmiError::UnpredictableInstruction {
            raw,
            pc,
        }));
    }
    if (target & 1) != 0 {
        state.cpsr |= CPSR_T;
        state.registers.pc = target & !1;
    } else {
        state.cpsr &= !CPSR_T;
        state.registers.pc = target;
    }
    Ok(())
}

fn shifted(value: u32, kind: u32, amount: u32, immediate: bool, old_carry: bool) -> (u32, bool) {
    match kind {
        0 => {
            if amount == 0 {
                (value, old_carry)
            } else if amount < 32 {
                (value << amount, ((value >> (32 - amount)) & 1) != 0)
            } else if amount == 32 {
                (0, (value & 1) != 0)
            } else {
                (0, false)
            }
        }
        1 => {
            let amount = if immediate && amount == 0 { 32 } else { amount };
            if amount == 0 {
                (value, old_carry)
            } else if amount < 32 {
                (value >> amount, ((value >> (amount - 1)) & 1) != 0)
            } else if amount == 32 {
                (0, (value >> 31) != 0)
            } else {
                (0, false)
            }
        }
        2 => {
            let amount = if immediate && amount == 0 { 32 } else { amount };
            if amount == 0 {
                (value, old_carry)
            } else if amount < 32 {
                (
                    ((value as i32) >> amount) as u32,
                    ((value >> (amount - 1)) & 1) != 0,
                )
            } else {
                let sign = (value >> 31) != 0;
                (if sign { u32::MAX } else { 0 }, sign)
            }
        }
        _ => {
            if immediate && amount == 0 {
                (
                    (u32::from(old_carry) << 31) | (value >> 1),
                    (value & 1) != 0,
                )
            } else if amount == 0 {
                (value, old_carry)
            } else {
                let rotate = amount % 32;
                if rotate == 0 {
                    (value, (value >> 31) != 0)
                } else {
                    (
                        value.rotate_right(rotate),
                        ((value >> (rotate - 1)) & 1) != 0,
                    )
                }
            }
        }
    }
}

fn decode_operand2(state: &Arm7TdmiState, raw: u32, pc: u32) -> (u32, bool) {
    let carry = (state.cpsr & CPSR_C) != 0;
    if (raw & (1 << 25)) != 0 {
        let imm = raw & 0xFF;
        let rot = ((raw >> 8) & 0xF) * 2;
        if rot == 0 {
            (imm, carry)
        } else {
            let val = imm.rotate_right(rot);
            (val, (val >> 31) != 0)
        }
    } else {
        let rm = (raw & 0xF) as usize;
        let kind = (raw >> 5) & 3;
        if (raw & (1 << 4)) == 0 {
            shifted(
                arm_operand(state, rm, pc),
                kind,
                (raw >> 7) & 0x1F,
                true,
                carry,
            )
        } else {
            let rs = ((raw >> 8) & 0xF) as usize;
            let amount = arm_operand(state, rs, pc) & 0xFF;
            let rm_val = if rm == 15 {
                pc.wrapping_add(12)
            } else {
                arm_operand(state, rm, pc)
            };
            shifted(rm_val, kind, amount, false, carry)
        }
    }
}

fn arm_addr_offset(state: &Arm7TdmiState, raw: u32, pc: u32) -> Result<u32, GbaBusError> {
    if (raw & (1 << 25)) == 0 {
        return Ok(raw & 0xFFF);
    }
    if (raw & (1 << 4)) != 0 {
        return Err(GbaBusError::Cpu(Arm7TdmiError::UnknownInstruction {
            raw,
            width: 4,
            pc,
        }));
    }
    let rm = (raw & 0xF) as usize;
    if rm == 15 {
        return Err(GbaBusError::Cpu(Arm7TdmiError::UnpredictableInstruction {
            raw,
            pc,
        }));
    }
    Ok(shifted(
        arm_operand(state, rm, pc),
        (raw >> 5) & 3,
        (raw >> 7) & 0x1F,
        true,
        (state.cpsr & CPSR_C) != 0,
    )
    .0)
}

fn execute_data_processing(
    state: &mut Arm7TdmiState,
    raw: u32,
    pc: u32,
) -> Result<(), GbaBusError> {
    if (raw & 0x0F90_00F0) == 0x0100_0090 {
        return Err(GbaBusError::Cpu(Arm7TdmiError::UnknownInstruction {
            raw,
            width: 4,
            pc,
        }));
    }
    let opcode = ((raw >> 21) & 0xF) as u8;
    let set_flags = (raw & (1 << 20)) != 0;
    let rn = ((raw >> 16) & 0xF) as usize;
    let rd = ((raw >> 12) & 0xF) as usize;
    if (0x8..=0xB).contains(&opcode) && (!set_flags || rd != 0) {
        return Err(GbaBusError::Cpu(Arm7TdmiError::UnpredictableInstruction {
            raw,
            pc,
        }));
    }
    let left = arm_operand(state, rn, pc);
    let (right, shifter_carry) = decode_operand2(state, raw, pc);
    let carry = (state.cpsr & CPSR_C) != 0;
    let mut arithmetic = None;
    let (result, writes) = match opcode {
        0x0 => (left & right, true),
        0x1 => (left ^ right, true),
        0x2 => {
            let x = add_with_carry(left, !right, true);
            arithmetic = Some((x.1, x.2));
            (x.0, true)
        }
        0x3 => {
            let x = add_with_carry(right, !left, true);
            arithmetic = Some((x.1, x.2));
            (x.0, true)
        }
        0x4 => {
            let x = add_with_carry(left, right, false);
            arithmetic = Some((x.1, x.2));
            (x.0, true)
        }
        0x5 => {
            let x = add_with_carry(left, right, carry);
            arithmetic = Some((x.1, x.2));
            (x.0, true)
        }
        0x6 => {
            let x = add_with_carry(left, !right, carry);
            arithmetic = Some((x.1, x.2));
            (x.0, true)
        }
        0x7 => {
            let x = add_with_carry(right, !left, carry);
            arithmetic = Some((x.1, x.2));
            (x.0, true)
        }
        0x8 => (left & right, false),
        0x9 => (left ^ right, false),
        0xA => {
            let x = add_with_carry(left, !right, true);
            arithmetic = Some((x.1, x.2));
            (x.0, false)
        }
        0xB => {
            let x = add_with_carry(left, right, false);
            arithmetic = Some((x.1, x.2));
            (x.0, false)
        }
        0xC => (left | right, true),
        0xD => (right, true),
        0xE => (left & !right, true),
        _ => (!right, true),
    };
    let updates = set_flags || !writes;
    if writes && rd == 15 {
        if set_flags {
            let restored = spsr(state)?;
            validate_status(restored)?;
            state.cpsr = restored;
        }
        write_pc_preserve(state, result);
    } else if writes {
        write_reg(state, rd, result)?;
    }
    if updates && !(writes && rd == 15) {
        if let Some((c, v)) = arithmetic {
            set_nzcv(state, result, c, v);
        } else {
            set_nzc(state, result, shifter_carry);
        }
    }
    Ok(())
}

fn execute_multiply(state: &mut Arm7TdmiState, raw: u32, pc: u32) -> Result<(), GbaBusError> {
    let acc = (raw & (1 << 21)) != 0;
    let set_flags = (raw & (1 << 20)) != 0;
    let rd = ((raw >> 16) & 0xF) as usize;
    let rn = ((raw >> 12) & 0xF) as usize;
    let rs = ((raw >> 8) & 0xF) as usize;
    let rm = (raw & 0xF) as usize;
    if rd == 15 || rn == 15 || rs == 15 || rm == 15 || rd == rm {
        return Err(GbaBusError::Cpu(Arm7TdmiError::UnpredictableInstruction {
            raw,
            pc,
        }));
    }
    let mut result = read_reg(state, rm)?.wrapping_mul(read_reg(state, rs)?);
    if acc {
        result = result.wrapping_add(read_reg(state, rn)?);
    }
    write_reg(state, rd, result)?;
    if set_flags {
        set_nz(state, result);
    }
    Ok(())
}

fn execute_long_multiply(state: &mut Arm7TdmiState, raw: u32, pc: u32) -> Result<(), GbaBusError> {
    let signed = (raw & (1 << 22)) != 0;
    let acc = (raw & (1 << 21)) != 0;
    let set_flags = (raw & (1 << 20)) != 0;
    let hi = ((raw >> 16) & 0xF) as usize;
    let lo = ((raw >> 12) & 0xF) as usize;
    let rs = ((raw >> 8) & 0xF) as usize;
    let rm = (raw & 0xF) as usize;
    if [hi, lo, rs, rm].contains(&15) || hi == lo || hi == rm || lo == rm {
        return Err(GbaBusError::Cpu(Arm7TdmiError::UnpredictableInstruction {
            raw,
            pc,
        }));
    }
    let product = if signed {
        (read_reg(state, rm)? as i32 as i64).wrapping_mul(read_reg(state, rs)? as i32 as i64) as u64
    } else {
        u64::from(read_reg(state, rm)?).wrapping_mul(u64::from(read_reg(state, rs)?))
    };
    let prior = (u64::from(read_reg(state, hi)?) << 32) | u64::from(read_reg(state, lo)?);
    let result = if acc {
        product.wrapping_add(prior)
    } else {
        product
    };
    write_reg(state, lo, result as u32)?;
    write_reg(state, hi, (result >> 32) as u32)?;
    if set_flags {
        state.cpsr = (state.cpsr & !(CPSR_N | CPSR_Z))
            | if (result >> 63) != 0 { CPSR_N } else { 0 }
            | if result == 0 { CPSR_Z } else { 0 };
    }
    Ok(())
}

fn execute_arm_branch(state: &mut Arm7TdmiState, raw: u32, pc: u32) -> Result<(), GbaBusError> {
    let link = (raw & (1 << 24)) != 0;
    let disp = sign_extend(raw & 0x00FF_FFFF, 24).wrapping_shl(2);
    let target = pc.wrapping_add(8).wrapping_add(disp);
    if link {
        write_reg(state, 14, pc.wrapping_add(4))?;
    }
    state.registers.pc = target;
    Ok(())
}

fn execute_mrs(state: &mut Arm7TdmiState, raw: u32) -> Result<(), GbaBusError> {
    let saved = (raw & (1 << 22)) != 0;
    let rd = ((raw >> 12) & 0xF) as usize;
    if rd == 15 {
        return Err(GbaBusError::Cpu(Arm7TdmiError::UnpredictableInstruction {
            raw,
            pc: state.registers.pc.wrapping_sub(4),
        }));
    }
    let value = if saved { spsr(state)? } else { state.cpsr };
    write_reg(state, rd, value)
}

fn execute_msr(
    state: &mut Arm7TdmiState,
    raw: u32,
    pc: u32,
    immediate: bool,
) -> Result<(), GbaBusError> {
    let saved = (raw & (1 << 22)) != 0;
    let fields = (raw >> 16) & 0xF;
    let operand = if immediate {
        (raw & 0xFF).rotate_right(((raw >> 8) & 0xF) * 2)
    } else {
        let rm = (raw & 0xF) as usize;
        if rm == 15 {
            return Err(GbaBusError::Cpu(Arm7TdmiError::UnpredictableInstruction {
                raw,
                pc,
            }));
        }
        read_reg(state, rm)?
    };
    let mut mask = 0u32;
    if (fields & 1) != 0 {
        mask |= 0x0000_00FF;
    }
    if (fields & 2) != 0 {
        mask |= 0x0000_FF00;
    }
    if (fields & 4) != 0 {
        mask |= 0x00FF_0000;
    }
    if (fields & 8) != 0 {
        mask |= 0xFF00_0000;
    }
    mask &= CPSR_ADMITTED;
    if saved {
        let cur = spsr(state)?;
        set_spsr(state, (cur & !mask) | (operand & mask))
    } else {
        if mode_from_cpsr(state.cpsr) == Some(Mode::User) {
            mask &= 0xFF00_0000;
        }
        let val = (state.cpsr & !mask) | (operand & mask);
        if (val & CPSR_T) != (state.cpsr & CPSR_T) {
            return Err(GbaBusError::Cpu(Arm7TdmiError::UnpredictableInstruction {
                raw,
                pc,
            }));
        }
        validate_status(val)?;
        state.cpsr = val;
        Ok(())
    }
}

fn execute_thumb_shift_add(state: &mut Arm7TdmiState, raw: u16) -> Result<(), GbaBusError> {
    let rd = (raw & 7) as usize;
    let rs = ((raw >> 3) & 7) as usize;
    if (raw & 0x1800) != 0x1800 {
        let kind = u32::from((raw >> 11) & 3);
        let amount = u32::from((raw >> 6) & 0x1F);
        let (result, carry) = shifted(
            read_reg(state, rs)?,
            kind,
            amount,
            true,
            (state.cpsr & CPSR_C) != 0,
        );
        write_reg(state, rd, result)?;
        set_nzc(state, result, carry);
        return Ok(());
    }
    let imm = (raw & (1 << 10)) != 0;
    let sub = (raw & (1 << 9)) != 0;
    let right = if imm {
        u32::from((raw >> 6) & 7)
    } else {
        read_reg(state, ((raw >> 6) & 7) as usize)?
    };
    let left = read_reg(state, rs)?;
    let (result, c, v) = if sub {
        add_with_carry(left, !right, true)
    } else {
        add_with_carry(left, right, false)
    };
    write_reg(state, rd, result)?;
    set_nzcv(state, result, c, v);
    Ok(())
}

fn execute_thumb_immediate(state: &mut Arm7TdmiState, raw: u16) -> Result<(), GbaBusError> {
    let op = (raw >> 11) & 3;
    let rd = ((raw >> 8) & 7) as usize;
    let imm = u32::from(raw & 0xFF);
    let left = read_reg(state, rd)?;
    match op {
        0 => {
            write_reg(state, rd, imm)?;
            set_nz(state, imm);
        }
        1 => {
            let (r, c, v) = add_with_carry(left, !imm, true);
            set_nzcv(state, r, c, v);
        }
        2 => {
            let (r, c, v) = add_with_carry(left, imm, false);
            write_reg(state, rd, r)?;
            set_nzcv(state, r, c, v);
        }
        _ => {
            let (r, c, v) = add_with_carry(left, !imm, true);
            write_reg(state, rd, r)?;
            set_nzcv(state, r, c, v);
        }
    }
    Ok(())
}

fn execute_thumb_alu(state: &mut Arm7TdmiState, raw: u16) -> Result<(), GbaBusError> {
    let op = (raw >> 6) & 0xF;
    let rs = ((raw >> 3) & 7) as usize;
    let rd = (raw & 7) as usize;
    let left = read_reg(state, rd)?;
    let right = read_reg(state, rs)?;
    let carry = (state.cpsr & CPSR_C) != 0;
    match op {
        0x0 => {
            let r = left & right;
            write_reg(state, rd, r)?;
            set_nz(state, r);
        }
        0x1 => {
            let r = left ^ right;
            write_reg(state, rd, r)?;
            set_nz(state, r);
        }
        0x2..=0x4 | 0x7 => {
            let kind = match op {
                2 => 0,
                3 => 1,
                4 => 2,
                _ => 3,
            };
            let (r, c) = shifted(left, kind, right & 0xFF, false, carry);
            write_reg(state, rd, r)?;
            set_nzc(state, r, c);
        }
        0x5 => {
            let (r, c, v) = add_with_carry(left, right, carry);
            write_reg(state, rd, r)?;
            set_nzcv(state, r, c, v);
        }
        0x6 => {
            let (r, c, v) = add_with_carry(left, !right, carry);
            write_reg(state, rd, r)?;
            set_nzcv(state, r, c, v);
        }
        0x8 => set_nz(state, left & right),
        0x9 => {
            let (r, c, v) = add_with_carry(0, !right, true);
            write_reg(state, rd, r)?;
            set_nzcv(state, r, c, v);
        }
        0xA => {
            let (r, c, v) = add_with_carry(left, !right, true);
            set_nzcv(state, r, c, v);
        }
        0xB => {
            let (r, c, v) = add_with_carry(left, right, false);
            set_nzcv(state, r, c, v);
        }
        0xC => {
            let r = left | right;
            write_reg(state, rd, r)?;
            set_nz(state, r);
        }
        0xD => {
            let r = left.wrapping_mul(right);
            write_reg(state, rd, r)?;
            set_nz(state, r);
        }
        0xE => {
            let r = left & !right;
            write_reg(state, rd, r)?;
            set_nz(state, r);
        }
        _ => {
            let r = !right;
            write_reg(state, rd, r)?;
            set_nz(state, r);
        }
    }
    Ok(())
}

fn execute_thumb_high(state: &mut Arm7TdmiState, raw: u16, pc: u32) -> Result<(), GbaBusError> {
    let op = (raw >> 8) & 3;
    if op != 3 && (raw & 0x00C0) == 0 {
        return Err(GbaBusError::Cpu(Arm7TdmiError::UnpredictableInstruction {
            raw: u32::from(raw),
            pc,
        }));
    }
    let rd = ((raw & 7) | ((raw >> 4) & 8)) as usize;
    let rs = (((raw >> 3) & 7) | ((raw >> 3) & 8)) as usize;
    let left = thumb_operand(state, rd, pc);
    let right = thumb_operand(state, rs, pc);
    match op {
        0 => {
            let result = left.wrapping_add(right);
            if rd == 15 {
                write_pc_preserve(state, result);
            } else {
                write_reg(state, rd, result)?;
            }
            Ok(())
        }
        1 => {
            let (r, c, v) = add_with_carry(left, !right, true);
            set_nzcv(state, r, c, v);
            Ok(())
        }
        2 => {
            if rd == 15 {
                write_pc_preserve(state, right);
            } else {
                write_reg(state, rd, right)?;
            }
            Ok(())
        }
        _ => {
            if (raw & 0x0087) != 0 {
                return Err(GbaBusError::Cpu(Arm7TdmiError::UnknownInstruction {
                    raw: u32::from(raw),
                    width: 2,
                    pc,
                }));
            }
            bx(state, right, u32::from(raw), pc)
        }
    }
}

fn execute_thumb_branch_or_link(
    state: &mut Arm7TdmiState,
    raw: u16,
    pc: u32,
) -> Result<(), GbaBusError> {
    if (raw & 0xF800) == 0xE000 {
        let target = pc
            .wrapping_add(4)
            .wrapping_add(sign_extend(u32::from(raw & 0x7FF), 11) << 1);
        state.registers.pc = target;
        return Ok(());
    }
    if (raw & 0xF800) == 0xF000 {
        let inter = pc
            .wrapping_add(4)
            .wrapping_add(sign_extend(u32::from(raw & 0x7FF), 11) << 12);
        return write_reg(state, 14, inter);
    }
    if (raw & 0xF800) == 0xF800 {
        let lr = read_reg(state, 14)?;
        let target = lr.wrapping_add(u32::from(raw & 0x7FF) << 1) & !1;
        write_reg(state, 14, pc.wrapping_add(2) | 1)?;
        state.registers.pc = target;
        return Ok(());
    }
    Err(GbaBusError::Cpu(Arm7TdmiError::UnknownInstruction {
        raw: u32::from(raw),
        width: 2,
        pc,
    }))
}

/// Re-export [`InstructionSet`] for callers inspecting CPU state.
pub type GbaInstructionSet = InstructionSet;
