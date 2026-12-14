//! Integrated Game Boy (LR35902 / DMG) Console Bus & `z80-simulator` Bridge.
//!
//! Combines:
//! - [`GameBoyPpu`] (`$8000..=$9FFF` VRAM, `$FE00..=$FE9F` OAM, `$FF40..=$FF4B` LCD/DMA)
//! - [`GameBoyApu`] (`$FF10..=$FF3F` 4-channel DMG audio + Wave RAM)
//! - [`GameBoyTimer`] (`$FF04..=$FF07` `DIV`/`TIMA`/`TMA`/`TAC`)
//! - [`GameBoyCartridge`] (`$0000..=$7FFF` banked ROM, `$A000..=$BFFF` banked RAM/RTC)
//! - 8 KiB Work RAM (`$C000..=$DFFF`) + Echo RAM (`$E000..=$FDFF`)
//! - 127 B High RAM (`$FF80..=$FFFE`)
//! - Interrupt registers `IF` (`$FF0F`) and `IE` (`$FFFF`) routing VBlank (`$0040`),
//!   STAT (`$0048`), and Timer (`$0050`) IRQs to [`Z80Simulator`].
//!
//! ## Stack Hygiene
//!
//! The 8 KiB WRAM (`Box<[u8]>`) and cartridge ROM/RAM are heap-boxed once at construction
//! so `size_of::<GameBoyConsoleBus>() <= 8_192` bytes, preventing debug stack overflows,
//! and [`GameBoyConsoleBus::hard_reset`] clears state in place with zero allocations.

use sim_gameboy_ppu::{GameBoyPpu, OAM_SIZE, REG_IE, REG_IF, VECTOR_STAT, VECTOR_VBLANK};
use z80_simulator::Z80Simulator;

use crate::apu::GameBoyApu;
use crate::cartridge::GameBoyCartridge;
use crate::error::ApuMbcError;
use crate::timer::{GameBoyTimer, IRQ_BIT_TIMER, VECTOR_TIMER};
use crate::validate_step_budget;

/// Size of DMG Work RAM (`$C000..=$DFFF`) in bytes (`8 KiB`).
pub const WRAM_SIZE: usize = 8_192;
/// Size of DMG High RAM (`$FF80..=$FFFE`) in bytes (`127` B).
pub const HRAM_SIZE: usize = 127;

/// Hardware interrupt lines routed by [`GameBoyConsoleBus`] into [`Z80Simulator`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConsoleInterrupt {
    /// VBlank interrupt (`IF` bit 0, vector `$0040`).
    VBlank,
    /// LCD `STAT` interrupt (`IF` bit 1, vector `$0048`).
    Stat,
    /// Hardware Timer overflow interrupt (`IF` bit 2, vector `$0050`).
    Timer,
}

impl ConsoleInterrupt {
    /// Return the DMG hardware interrupt vector address.
    pub const fn vector(self) -> u16 {
        match self {
            Self::VBlank => VECTOR_VBLANK,
            Self::Stat => VECTOR_STAT,
            Self::Timer => VECTOR_TIMER,
        }
    }

    /// Return the `IF`/`IE` bit mask (`0x01`, `0x02`, or `0x04`).
    pub const fn bit_mask(self) -> u8 {
        match self {
            Self::VBlank => 0x01,
            Self::Stat => 0x02,
            Self::Timer => IRQ_BIT_TIMER,
        }
    }
}

/// Summary of stepping the integrated DMG console bus by `cycles` T-cycles.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ConsoleStepOutcome {
    /// T-cycles advanced.
    pub cycles_advanced: u64,
    /// Complete PPU frames finished during this step.
    pub frames_completed: u32,
    /// True if VBlank IRQ (`IF` bit 0) was latched during this step.
    pub vblank_irq: bool,
    /// True if STAT IRQ (`IF` bit 1) was latched during this step.
    pub stat_irq: bool,
    /// True if Timer IRQ (`IF` bit 2) was latched during this step.
    pub timer_irq: bool,
    /// Number of stereo audio frames emitted by the APU during this step.
    pub audio_frames_emitted: usize,
}

/// Integrated Game Boy (LR35902 / DMG) Console Bus.
#[derive(Debug, Clone)]
pub struct GameBoyConsoleBus {
    /// DMG Pixel Processing Unit (`$8000..=$9FFF`, `$FE00..=$FE9F`, `$FF40..=$FF4B`).
    pub ppu: GameBoyPpu,
    /// DMG 4-Channel Audio Processing Unit (`$FF10..=$FF3F`).
    pub apu: GameBoyApu,
    /// DMG Hardware Timer (`$FF04..=$FF07`).
    pub timer: GameBoyTimer,
    /// Loaded Game Boy Cartridge (`$0000..=$7FFF`, `$A000..=$BFFF`).
    pub cartridge: GameBoyCartridge,
    wram: Box<[u8]>,
    hram: [u8; HRAM_SIZE],
    joypad: u8,
    serial_data: u8,
    serial_ctrl: u8,
    if_reg: u8,
    ie_reg: u8,
    total_cycles: u64,
}

impl GameBoyConsoleBus {
    /// Construct a new integrated DMG console bus from a validated cartridge and audio sample rate.
    pub fn new(cartridge: GameBoyCartridge, sample_rate_hz: u32) -> Result<Self, ApuMbcError> {
        let apu = GameBoyApu::new(sample_rate_hz)?;
        Ok(Self {
            ppu: GameBoyPpu::new_ppu(),
            apu,
            timer: GameBoyTimer::new(),
            cartridge,
            wram: vec![0u8; WRAM_SIZE].into_boxed_slice(),
            hram: [0u8; HRAM_SIZE],
            joypad: 0xFF,
            serial_data: 0,
            serial_ctrl: 0x7E,
            if_reg: 0xE0,
            ie_reg: 0x00,
            total_cycles: 0,
        })
    }

    /// Construct an empty console bus (`ROM-only` cartridge, `44_100` Hz audio).
    pub fn new_empty() -> Self {
        Self {
            ppu: GameBoyPpu::new_ppu(),
            apu: GameBoyApu::new_default(),
            timer: GameBoyTimer::new(),
            cartridge: GameBoyCartridge::empty_rom_only(),
            wram: vec![0u8; WRAM_SIZE].into_boxed_slice(),
            hram: [0u8; HRAM_SIZE],
            joypad: 0xFF,
            serial_data: 0,
            serial_ctrl: 0x7E,
            if_reg: 0xE0,
            ie_reg: 0x00,
            total_cycles: 0,
        }
    }

    /// Reset all bus subsystems, WRAM, HRAM, and IRQ flags in place with **zero heap allocations**.
    pub fn hard_reset(&mut self) {
        self.ppu.ppu_hard_reset();
        self.apu.hard_reset();
        self.timer.hard_reset();
        self.cartridge.reset_state_in_place();
        self.wram.fill(0);
        self.hram.fill(0);
        self.joypad = 0xFF;
        self.serial_data = 0;
        self.serial_ctrl = 0x7E;
        self.if_reg = 0xE0;
        self.ie_reg = 0x00;
        self.total_cycles = 0;
    }

    /// Return current `IF` (`$FF0F`) register byte (`0xE0 | (if_reg & 0x1F)`).
    pub const fn if_reg(&self) -> u8 {
        0xE0 | (self.if_reg & 0x1F)
    }

    /// Return current `IE` (`$FFFF`) register byte.
    pub const fn ie_reg(&self) -> u8 {
        self.ie_reg
    }

    /// Return total T-cycles executed by the console bus.
    pub const fn total_cycles(&self) -> u64 {
        self.total_cycles
    }

    /// Read one byte from the 16-bit DMG console memory map (`$0000..=$FFFF`).
    ///
    /// Performs **zero heap allocations**.
    pub fn bus_read(&self, addr: u16) -> u8 {
        match addr {
            0x0000..=0x7FFF => self.cartridge.read_rom(addr).unwrap_or(0xFF),
            0x8000..=0x9FFF => self.ppu.ppu_cpu_read(addr).unwrap_or(0xFF),
            0xA000..=0xBFFF => self.cartridge.read_ram(addr).unwrap_or(0xFF),
            0xC000..=0xDFFF => self.wram[usize::from(addr - 0xC000)],
            0xE000..=0xFDFF => self.wram[usize::from(addr - 0xE000)],
            0xFE00..=0xFE9F => self.ppu.ppu_cpu_read(addr).unwrap_or(0xFF),
            0xFEA0..=0xFEFF => 0xFF,
            0xFF00 => 0xCF | (self.joypad & 0x30),
            0xFF01 => self.serial_data,
            0xFF02 => self.serial_ctrl | 0x7E,
            0xFF04..=0xFF07 => self.timer.read_register(addr).unwrap_or(0xFF),
            0xFF0F => self.if_reg(),
            0xFF10..=0xFF3F => self.apu.read_register(addr).unwrap_or(0xFF),
            0xFF40..=0xFF4B => self.ppu.ppu_mmio_read(addr).unwrap_or(0xFF),
            0xFF80..=0xFFFE => self.hram[usize::from(addr - 0xFF80)],
            0xFFFF => self.ie_reg,
            _ => 0xFF,
        }
    }

    /// Write one byte to the 16-bit DMG console memory map (`$0000..=$FFFF`).
    ///
    /// Performs `$FF46` OAM DMA across the full console bus and performs **zero heap allocations**.
    pub fn bus_write(&mut self, addr: u16, value: u8) -> Result<(), ApuMbcError> {
        match addr {
            0x0000..=0x7FFF => self.cartridge.write_rom_control(addr, value),
            0x8000..=0x9FFF => {
                self.ppu.ppu_cpu_write(addr, value)?;
                Ok(())
            }
            0xA000..=0xBFFF => self.cartridge.write_ram(addr, value),
            0xC000..=0xDFFF => {
                self.wram[usize::from(addr - 0xC000)] = value;
                Ok(())
            }
            0xE000..=0xFDFF => {
                self.wram[usize::from(addr - 0xE000)] = value;
                Ok(())
            }
            0xFE00..=0xFE9F => {
                self.ppu.ppu_cpu_write(addr, value)?;
                Ok(())
            }
            0xFEA0..=0xFEFF => Ok(()),
            0xFF00 => {
                self.joypad = (self.joypad & 0x0F) | (value & 0x30);
                Ok(())
            }
            0xFF01 => {
                self.serial_data = value;
                Ok(())
            }
            0xFF02 => {
                self.serial_ctrl = value & 0x81;
                Ok(())
            }
            0xFF04..=0xFF07 => self.timer.write_register(addr, value),
            0xFF0F => {
                self.if_reg = 0xE0 | (value & 0x1F);
                Ok(())
            }
            0xFF10..=0xFF3F => self.apu.write_register(addr, value),
            0xFF46 => {
                let base = u16::from(value) << 8;
                let mut staging = [0u8; OAM_SIZE];
                for (idx, slot) in staging.iter_mut().enumerate() {
                    *slot = self.bus_read(base.wrapping_add(idx as u16));
                }
                self.ppu.ppu_oam_dma(value, &staging)?;
                Ok(())
            }
            0xFF40..=0xFF4B => {
                self.ppu.ppu_mmio_write(addr, value)?;
                Ok(())
            }
            0xFF80..=0xFFFE => {
                self.hram[usize::from(addr - 0xFF80)] = value;
                Ok(())
            }
            0xFFFF => {
                self.ie_reg = value;
                Ok(())
            }
            _ => Ok(()),
        }
    }

    /// Advance PPU, Timer, and APU together by `cycles` T-cycles (`<= MAX_STEP_CYCLES`)
    /// and latch any VBlank, STAT, or Timer IRQs into `IF` (`$FF0F`).
    ///
    /// Performs **zero heap allocations** and rejects oversized budgets atomically.
    pub fn step_cycles(&mut self, cycles: u64) -> Result<ConsoleStepOutcome, ApuMbcError> {
        validate_step_budget(cycles)?;
        let ppu_out = self.ppu.ppu_step_cycles(cycles)?;
        let _ = self.timer.step_cycles(cycles)?;
        let audio_frames_emitted = self.apu.step_cycles(cycles)?;

        let vblank_irq = self.ppu.take_vblank_irq();
        let stat_irq = self.ppu.take_stat_irq();
        let timer_irq = self.timer.take_timer_irq();

        if vblank_irq {
            self.if_reg |= 0x01;
        }
        if stat_irq {
            self.if_reg |= 0x02;
        }
        if timer_irq {
            self.if_reg |= IRQ_BIT_TIMER;
        }
        self.total_cycles = self.total_cycles.saturating_add(cycles);

        Ok(ConsoleStepOutcome {
            cycles_advanced: cycles,
            frames_completed: ppu_out.frames_completed,
            vblank_irq,
            stat_irq,
            timer_irq,
            audio_frames_emitted,
        })
    }

    /// Mirror `$FF04..=$FF07`, `$FF0F`, `$FF10..=$FF4B`, and `$FFFF` into `cpu.mem`
    /// and copy cartridge ROM `$0000..=$7FFF` + WRAM/HRAM views when requested.
    ///
    /// Performs **zero heap allocations**.
    pub fn sync_mmio_to_cpu(&self, cpu: &mut Z80Simulator) {
        for addr in 0xFF04..=0xFF07u16 {
            cpu.mem.write_byte(usize::from(addr), self.bus_read(addr));
        }
        cpu.mem.write_byte(usize::from(REG_IF), self.if_reg());
        for addr in 0xFF10..=0xFF4Bu16 {
            cpu.mem.write_byte(usize::from(addr), self.bus_read(addr));
        }
        cpu.mem.write_byte(usize::from(REG_IE), self.ie_reg);
    }
}

/// Read a byte through the integrated console bus (zero-alloc Z80 bridge).
pub fn bridge_console_read(bus: &GameBoyConsoleBus, addr: u16) -> u8 {
    bus.bus_read(addr)
}

/// Write a byte through the integrated console bus and mirror into `cpu.mem` (zero-alloc Z80 bridge).
pub fn bridge_console_write(
    bus: &mut GameBoyConsoleBus,
    cpu: &mut Z80Simulator,
    addr: u16,
    value: u8,
) -> Result<(), ApuMbcError> {
    bus.bus_write(addr, value)?;
    if addr >= 0x8000 {
        cpu.mem.write_byte(usize::from(addr), bus.bus_read(addr));
    }
    Ok(())
}

/// Synchronize console bus IRQs and MMIO registers into `cpu.mem` (zero-alloc Z80 bridge).
pub fn bridge_sync_console_to_cpu(bus: &mut GameBoyConsoleBus, cpu: &mut Z80Simulator) {
    if bus.ppu.take_vblank_irq() {
        bus.if_reg |= 0x01;
    }
    if bus.ppu.take_stat_irq() {
        bus.if_reg |= 0x02;
    }
    if bus.timer.take_timer_irq() {
        bus.if_reg |= IRQ_BIT_TIMER;
    }
    // Preserve any bit set directly on cpu.mem IF/IE by caller
    let cpu_if = cpu.mem.read_byte(usize::from(REG_IF)) & 0x1F;
    bus.if_reg = 0xE0 | (bus.if_reg & 0x1F) | cpu_if;
    bus.ie_reg = cpu.mem.read_byte(usize::from(REG_IE));
    bus.sync_mmio_to_cpu(cpu);
}

/// Dispatch the highest-priority pending & enabled console interrupt (`VBlank` `$0040`,
/// `STAT` `$0048`, or `Timer` `$0050`) to `cpu`, pushing `cpu.pc` onto the Z80 stack.
///
/// Performs **zero heap allocations**.
pub fn bridge_dispatch_console_interrupt(
    bus: &mut GameBoyConsoleBus,
    cpu: &mut Z80Simulator,
) -> Option<ConsoleInterrupt> {
    if !cpu.iff1 {
        return None;
    }
    let pending = bus.if_reg() & bus.ie_reg;
    let kind = if (pending & 0x01) != 0 {
        ConsoleInterrupt::VBlank
    } else if (pending & 0x02) != 0 {
        ConsoleInterrupt::Stat
    } else if (pending & IRQ_BIT_TIMER) != 0 {
        ConsoleInterrupt::Timer
    } else {
        return None;
    };

    bus.if_reg = 0xE0 | ((bus.if_reg & 0x1F) & !kind.bit_mask());
    cpu.mem.write_byte(usize::from(REG_IF), bus.if_reg());

    cpu.iff1 = false;
    cpu.iff2 = false;
    cpu.halted = false;

    let return_pc = cpu.pc;
    cpu.regs.sp = cpu.regs.sp.wrapping_sub(2);
    cpu.mem
        .write_byte(usize::from(cpu.regs.sp), (return_pc & 0xFF) as u8);
    cpu.mem.write_byte(
        usize::from(cpu.regs.sp.wrapping_add(1)),
        (return_pc >> 8) as u8,
    );
    cpu.pc = kind.vector();
    Some(kind)
}

/// Execute one Z80 instruction in `cpu`, advance the integrated `GameBoyConsoleBus`
/// (`PPU`, `APU`, `Timer`) by `cycles_per_step`, sync MMIO/IRQs, and dispatch any
/// enabled VBlank (`$0040`), STAT (`$0048`), or Timer (`$0050`) interrupt.
///
/// Atomically validates `cycles_per_step` before stepping `cpu`.
pub fn bridge_console_step_instruction(
    bus: &mut GameBoyConsoleBus,
    cpu: &mut Z80Simulator,
    cycles_per_step: u64,
) -> Result<(ConsoleStepOutcome, Option<ConsoleInterrupt>), ApuMbcError> {
    validate_step_budget(cycles_per_step)?;
    bridge_sync_console_to_cpu(bus, cpu);
    cpu.step().map_err(|_| ApuMbcError::CpuExecutionFailed)?;
    let outcome = bus.step_cycles(cycles_per_step)?;
    bridge_sync_console_to_cpu(bus, cpu);
    let irq = bridge_dispatch_console_interrupt(bus, cpu);
    Ok((outcome, irq))
}
