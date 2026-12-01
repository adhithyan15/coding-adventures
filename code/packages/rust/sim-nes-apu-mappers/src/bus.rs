//! # Integrated NES Console Bus (`Ppu2C02` + `Apu2A03` + `Cartridge` + `Mos6502Simulator`)
//!
//! Connects the Ricoh 2C02 PPU (`GAME27a`), Ricoh 2A03 APU, hardened cartridge
//! mappers (`NROM`/`MMC1`/`MMC3`), 2 KiB internal CPU RAM (`$0000`–`$07FF`,
//! mirrored through `$1FFF`), controller latches (`$4016`–`$4017`), and
//! [`mos6502_simulator::Mos6502Simulator`] (`07j`) into a cohesive console bus:
//!
//! - **Compact Boxed Storage:** `Ppu2C02`, `Apu2A03`, `Mos6502Simulator`, and
//!   the 2 KiB RAM array are heap-boxed once at construction so
//!   `size_of::<NesConsoleBus>() <= 8 KiB` (avoiding debug stack overflow).
//! - **Zero-Alloc Core Stepping (`VER07`):** Direct bus MMIO reads/writes,
//!   `$4014` OAM DMA, DMC DMA, cycle stepping, audio rendering, and NMI/IRQ
//!   vector dispatch allocate **0 heap bytes**.
//! - **Unified Interrupt & DMA Routing:** PPU VBlank NMI (`$FFFA/$FFFB`), APU
//!   Frame/DMC IRQ (`$FFFE/$FFFF`), MMC3 PPU A12 scanline IRQ (`$FFFE/$FFFF`),
//!   and `$4014` OAM DMA (`513`/`514` CPU cycles) + DMC DMA (`4` CPU cycles).

use core::fmt;

use mos6502_simulator::decode::fetch_decode;
use mos6502_simulator::flags::pack_p;
use mos6502_simulator::opcodes::AddrMode;
use mos6502_simulator::Mos6502Simulator;
use sim_nes_ppu::{Ppu2C02, PRIMARY_OAM_BYTES};

use crate::apu::{Apu2A03, MAX_APU_STEP_CYCLES};
use crate::error::NesApuMapperError;
use crate::mappers::Cartridge;

/// Size of internal NES CPU work RAM in bytes (2 KiB, mirrored `$0000`–`$1FFF`).
pub const CPU_RAM_BYTES: usize = 2048;

/// Maximum instructions permitted in [`NesConsoleBus::bus_run_instructions`]
/// (CWE-400 / CWE-835 bounded execution guard).
pub const MAX_CONSOLE_INSTRUCTIONS: u32 = 100_000;

/// 6502 NMI vector address (`$FFFA`/`$FFFB`).
pub const NMI_VECTOR_ADDR: u16 = 0xFFFA;

/// 6502 RESET vector address (`$FFFC`/`$FFFD`).
pub const RESET_VECTOR_ADDR: u16 = 0xFFFC;

/// 6502 IRQ/BRK vector address (`$FFFE`/`$FFFF`).
pub const IRQ_VECTOR_ADDR: u16 = 0xFFFE;

/// Outcome of stepping one CPU-synchronized cycle batch on [`NesConsoleBus`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ConsoleStepReport {
    /// CPU cycles executed (including any DMC DMA stall cycles).
    pub cpu_cycles_executed: u32,
    /// PPU dots executed (`cpu_cycles_executed * 3`).
    pub ppu_dots_executed: u32,
    /// PPU NMI edges observed during this step.
    pub nmi_edges: u32,
    /// Whether an APU or MMC3 IRQ is currently pending.
    pub irq_pending: bool,
    /// Total DMC DMA stall cycles incurred.
    pub dmc_dma_stall_cycles: u32,
}

/// Outcome of rendering downsampled PCM audio from [`NesConsoleBus`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ConsoleRenderReport {
    /// CPU cycles executed.
    pub cpu_cycles_executed: u32,
    /// Samples written into the caller slice.
    pub samples_written: usize,
    /// PPU dots executed.
    pub ppu_dots_executed: u32,
    /// Whether an APU or MMC3 IRQ is currently pending.
    pub irq_pending: bool,
}

/// Outcome of stepping one 6502 instruction on [`NesConsoleBus`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ConsoleInstructionOutcome {
    /// Total CPU cycles consumed (instruction + OAM DMA + DMC DMA + interrupt).
    pub cpu_cycles: u32,
    /// PPU dots executed (`cpu_cycles * 3`).
    pub ppu_dots: u32,
    /// `$4014` OAM DMA stall cycles (`0`, `513`, or `514`).
    pub oam_dma_stall_cycles: u16,
    /// DMC DMA stall cycles incurred during this step.
    pub dmc_dma_stall_cycles: u32,
    /// Whether an NMI was dispatched to `$FFFA/$FFFB`.
    pub nmi_dispatched: bool,
    /// Whether an IRQ was dispatched to `$FFFE/$FFFF`.
    pub irq_dispatched: bool,
}

/// Integrated NES console bus combining CPU, PPU, APU, 2 KiB RAM, and Cartridge.
pub struct NesConsoleBus {
    /// Boxed Ricoh 2C02 PPU (`GAME27a`).
    pub ppu: Box<Ppu2C02>,
    /// Boxed Ricoh 2A03 APU (`GAME27b`).
    pub apu: Box<Apu2A03>,
    /// Loaded cartridge (`NROM`, `MMC1`, or `MMC3`).
    pub cartridge: Cartridge,
    /// Boxed 2 KiB internal CPU RAM (`$0000`–`$07FF`).
    ram: Box<[u8]>,
    /// Boxed MOS 6502 CPU simulator (`07j`).
    pub cpu: Box<Mos6502Simulator>,
    /// Controller 1 live button state byte (A, B, Select, Start, Up, Down, Left, Right).
    controller1_state: u8,
    /// Controller 2 live button state byte.
    controller2_state: u8,
    /// Controller 1 shift register.
    controller1_shift: u8,
    /// Controller 2 shift register.
    controller2_shift: u8,
    /// Controller strobe latch (`$4016` bit 0).
    controller_strobe: bool,
    /// Cumulative CPU cycles executed by the console.
    total_cpu_cycles: u64,
}

impl fmt::Debug for NesConsoleBus {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("NesConsoleBus")
            .field("ppu", &self.ppu)
            .field("apu", &self.apu)
            .field("cartridge", &self.cartridge)
            .field("ram_len", &self.ram.len())
            .field("cpu_pc", &self.cpu.pc)
            .field("cpu_halted", &self.cpu.halted)
            .field("total_cpu_cycles", &self.total_cpu_cycles)
            .finish()
    }
}

impl NesConsoleBus {
    /// Constructs a new [`NesConsoleBus`] around `cartridge` at `sample_rate_hz`.
    ///
    /// Performs all internal heap boxing once during construction so steady-state
    /// stepping, MMIO, DMA, and audio rendering execute with zero heap allocations
    /// and `size_of::<NesConsoleBus>() <= 8 KiB`.
    ///
    /// # Errors
    ///
    /// Returns [`NesApuMapperError::InvalidSampleRate`] if `sample_rate_hz` is
    /// outside `8_000..=192_000` Hz.
    pub fn new(cartridge: Cartridge, sample_rate_hz: u32) -> Result<Self, NesApuMapperError> {
        let apu = Box::new(Apu2A03::new_apu(sample_rate_hz)?);
        let ppu = Box::new(Ppu2C02::new_ppu(cartridge.mirroring()));
        let ram = vec![0u8; CPU_RAM_BYTES].into_boxed_slice();
        let cpu = Box::new(Mos6502Simulator::new(65_536));

        let mut bus = Self {
            ppu,
            apu,
            cartridge,
            ram,
            cpu,
            controller1_state: 0,
            controller2_state: 0,
            controller1_shift: 0,
            controller2_shift: 0,
            controller_strobe: false,
            total_cpu_cycles: 0,
        };
        bus.bus_reset();
        Ok(bus)
    }

    /// Performs a hardware console reset: resets PPU, APU, mapper mirroring,
    /// synchronizes CPU memory view, and vectors `cpu.pc` through `$FFFC/$FFFD`.
    pub fn bus_reset(&mut self) {
        self.ppu.ppu_hard_reset();
        self.ppu.ppu_set_mirroring(self.cartridge.mirroring());
        self.apu.apu_reset();
        self.cartridge.reset_mapper();
        self.controller_strobe = false;
        self.controller1_shift = self.controller1_state;
        self.controller2_shift = self.controller2_state;
        self.total_cpu_cycles = 0;

        self.cpu.a = 0;
        self.cpu.x = 0;
        self.cpu.y = 0;
        self.cpu.s = 0xFD;
        self.cpu.flag_n = false;
        self.cpu.flag_v = false;
        self.cpu.flag_b = false;
        self.cpu.flag_d = false;
        self.cpu.flag_i = true;
        self.cpu.flag_z = false;
        self.cpu.flag_c = false;
        self.cpu.halted = false;

        self.bus_sync_cpu_memory();
        let lo = self.cartridge.cpu_read(RESET_VECTOR_ADDR) as u16;
        let hi = self.cartridge.cpu_read(RESET_VECTOR_ADDR + 1) as u16;
        self.cpu.pc = (hi << 8) | lo;
    }

    /// Synchronizes internal 2 KiB RAM mirrors and cartridge PRG-RAM/ROM view
    /// into `self.cpu.mem` with **zero heap allocation**.
    pub fn bus_sync_cpu_memory(&mut self) {
        for offset in 0..CPU_RAM_BYTES {
            let val = self.ram[offset];
            self.cpu.mem.write_byte(offset, val);
            self.cpu.mem.write_byte(0x0800 + offset, val);
            self.cpu.mem.write_byte(0x1000 + offset, val);
            self.cpu.mem.write_byte(0x1800 + offset, val);
        }
        for addr in 0x6000u32..=0xFFFFu32 {
            let byte = self.cartridge.cpu_read(addr as u16);
            self.cpu.mem.write_byte(addr as usize, byte);
        }
    }

    /// Synchronizes only the cartridge ROM/RAM view (`$6000`–`$FFFF`) into
    /// `self.cpu.mem` (called after mapper bank writes). Zero heap allocation.
    pub fn bus_sync_prg_view(&mut self) {
        for addr in 0x6000u32..=0xFFFFu32 {
            let byte = self.cartridge.cpu_read(addr as u16);
            self.cpu.mem.write_byte(addr as usize, byte);
        }
    }

    /// Sets live controller button bitmasks for Joypad 1 (`$4016`) and Joypad 2 (`$4017`).
    pub fn set_controllers(&mut self, pad1: u8, pad2: u8) {
        self.controller1_state = pad1;
        self.controller2_state = pad2;
        if self.controller_strobe {
            self.controller1_shift = pad1;
            self.controller2_shift = pad2;
        }
    }

    /// Returns total CPU cycles elapsed on this console bus.
    pub const fn total_cpu_cycles(&self) -> u64 {
        self.total_cpu_cycles
    }

    /// Returns `true` if either APU (Frame/DMC) or Cartridge (MMC3 A12) asserts IRQ.
    pub const fn bus_irq_pending(&self) -> bool {
        self.apu.apu_irq_pending() || self.cartridge.irq_pending()
    }

    /// Reads one byte from 2 KiB internal CPU RAM (`addr & 0x07FF`).
    pub fn read_ram(&self, addr: u16) -> u8 {
        self.ram[(addr as usize) & (CPU_RAM_BYTES - 1)]
    }

    /// Writes one byte to 2 KiB internal CPU RAM (`addr & 0x07FF`).
    pub fn write_ram(&mut self, addr: u16, val: u8) {
        let idx = (addr as usize) & (CPU_RAM_BYTES - 1);
        self.ram[idx] = val;
        self.cpu.mem.write_byte(idx, val);
        self.cpu.mem.write_byte(0x0800 + idx, val);
        self.cpu.mem.write_byte(0x1000 + idx, val);
        self.cpu.mem.write_byte(0x1800 + idx, val);
    }

    /// Reads one byte across the full 64 KiB NES CPU bus with **zero heap allocation**.
    pub fn bus_cpu_read(&mut self, addr: u16) -> u8 {
        match addr {
            0x0000..=0x1FFF => self.read_ram(addr),
            0x2000..=0x3FFF => self.ppu.ppu_mmio_read(addr, &mut self.cartridge),
            0x4015 => self.apu.apu_mmio_read(0x4015),
            0x4016 => {
                let bit = self.controller1_shift & 0x01;
                if !self.controller_strobe {
                    self.controller1_shift = (self.controller1_shift >> 1) | 0x80;
                }
                0x40 | bit
            }
            0x4017 => {
                let bit = self.controller2_shift & 0x01;
                if !self.controller_strobe {
                    self.controller2_shift = (self.controller2_shift >> 1) | 0x80;
                }
                0x40 | bit
            }
            0x4000..=0x401F => 0,
            0x4020..=0x5FFF => 0,
            0x6000..=0xFFFF => self.cartridge.cpu_read(addr),
        }
    }

    /// Writes one byte across the full 64 KiB NES CPU bus with **zero heap allocation**.
    ///
    /// Note: writes to `$4014` perform OAM DMA directly from internal RAM/CPU
    /// memory (`bus_oam_dma`) and return no stall count here; use
    /// [`Self::bus_oam_dma`] when stall cycles are needed.
    pub fn bus_cpu_write(&mut self, addr: u16, val: u8) {
        match addr {
            0x0000..=0x1FFF => self.write_ram(addr, val),
            0x2000..=0x3FFF => {
                self.ppu.ppu_mmio_write(addr, val, &mut self.cartridge);
            }
            0x4014 => {
                let _ = self.bus_oam_dma(val);
            }
            0x4016 => {
                let next_strobe = (val & 0x01) != 0;
                if self.controller_strobe || next_strobe {
                    self.controller1_shift = self.controller1_state;
                    self.controller2_shift = self.controller2_state;
                }
                self.controller_strobe = next_strobe;
            }
            0x4000..=0x4013 | 0x4015 | 0x4017 => {
                self.apu.apu_mmio_write(addr, val);
            }
            0x4018..=0x5FFF => {}
            0x6000..=0xFFFF => {
                self.cartridge.cpu_write(addr, val);
                self.ppu.ppu_set_mirroring(self.cartridge.mirroring());
            }
        }
    }

    /// Executes a `$4014` 256-byte OAM DMA transfer from `(page as u16) << 8`
    /// into [`Ppu2C02`], returning `513` or `514` CPU stall cycles.
    ///
    /// Zero heap allocation.
    ///
    /// # Errors
    ///
    /// Propagates [`NesApuMapperError::PpuBridgeError`] if OAM DMA validation fails.
    pub fn bus_oam_dma(&mut self, page: u8) -> Result<u16, NesApuMapperError> {
        let mut buf = [0u8; PRIMARY_OAM_BYTES];
        let base = (page as u16) << 8;
        for (idx, slot) in buf.iter_mut().enumerate() {
            let src_addr = base.wrapping_add(idx as u16);
            *slot = if src_addr < 0x2000 {
                self.read_ram(src_addr)
            } else if src_addr >= 0x6000 {
                self.cartridge.cpu_read(src_addr)
            } else {
                self.cpu.mem.read_byte(src_addr as usize)
            };
        }
        let odd_cycle = (self.total_cpu_cycles & 1) != 0;
        let stall = self.ppu.ppu_oam_dma(&buf, odd_cycle)?;
        Ok(stall)
    }

    /// Dispatches a 6502 NMI via vector `$FFFA/$FFFB` with **zero heap allocation**.
    ///
    /// # Errors
    ///
    /// Returns [`NesApuMapperError::CpuBridgeError`] if `self.cpu.halted` is true.
    pub fn bus_trigger_nmi(&mut self) -> Result<u16, NesApuMapperError> {
        self.dispatch_interrupt(NMI_VECTOR_ADDR)
    }

    /// Dispatches a 6502 IRQ via vector `$FFFE/$FFFF` with **zero heap allocation**.
    ///
    /// # Errors
    ///
    /// Returns [`NesApuMapperError::CpuBridgeError`] if `self.cpu.halted` is true.
    pub fn bus_trigger_irq(&mut self) -> Result<u16, NesApuMapperError> {
        self.dispatch_interrupt(IRQ_VECTOR_ADDR)
    }

    fn dispatch_interrupt(&mut self, vector_addr: u16) -> Result<u16, NesApuMapperError> {
        if self.cpu.halted {
            return Err(NesApuMapperError::CpuBridgeError {
                reason: "cannot dispatch interrupt to halted 6502 CPU",
            });
        }
        let pc_hi = ((self.cpu.pc >> 8) & 0xFF) as u8;
        let pc_lo = (self.cpu.pc & 0xFF) as u8;
        let status = pack_p(
            self.cpu.flag_n,
            self.cpu.flag_v,
            false,
            self.cpu.flag_d,
            self.cpu.flag_i,
            self.cpu.flag_z,
            self.cpu.flag_c,
        );

        let s0 = 0x0100 + (self.cpu.s as u16);
        self.write_ram(s0, pc_hi);
        self.cpu.s = self.cpu.s.wrapping_sub(1);

        let s1 = 0x0100 + (self.cpu.s as u16);
        self.write_ram(s1, pc_lo);
        self.cpu.s = self.cpu.s.wrapping_sub(1);

        let s2 = 0x0100 + (self.cpu.s as u16);
        self.write_ram(s2, status);
        self.cpu.s = self.cpu.s.wrapping_sub(1);

        self.cpu.flag_i = true;
        let vec_lo = self.cartridge.cpu_read(vector_addr) as u16;
        let vec_hi = self.cartridge.cpu_read(vector_addr.wrapping_add(1)) as u16;
        let target = (vec_hi << 8) | vec_lo;
        self.cpu.pc = target;
        Ok(target)
    }

    /// Advances both the APU (using [`Cartridge`] for DMC DMA) and PPU (using
    /// [`Cartridge`] as [`sim_nes_ppu::ChrBus`]) by `cycles` CPU cycles with
    /// **zero heap allocation**.
    ///
    /// # Errors
    ///
    /// Returns [`NesApuMapperError::StepBudgetExceeded`] if `cycles > MAX_APU_STEP_CYCLES`.
    pub fn bus_step_cpu_cycles(
        &mut self,
        cycles: u32,
    ) -> Result<ConsoleStepReport, NesApuMapperError> {
        if cycles > MAX_APU_STEP_CYCLES {
            return Err(NesApuMapperError::StepBudgetExceeded {
                requested: cycles,
                max: MAX_APU_STEP_CYCLES,
            });
        }
        let apu_rep = self.apu.apu_step_cycles(cycles, &mut self.cartridge)?;
        let total_cpu = cycles.saturating_add(apu_rep.dmc_dma_stall_cycles);
        let ppu_rep = self.step_ppu_cpu_cycles_chunked(total_cpu)?;
        self.total_cpu_cycles = self.total_cpu_cycles.saturating_add(total_cpu as u64);

        Ok(ConsoleStepReport {
            cpu_cycles_executed: total_cpu,
            ppu_dots_executed: ppu_rep.0,
            nmi_edges: ppu_rep.1,
            irq_pending: self.bus_irq_pending(),
            dmc_dma_stall_cycles: apu_rep.dmc_dma_stall_cycles,
        })
    }

    /// Advances the console by `cycles` CPU cycles and downsamples `i16` PCM
    /// into caller-owned `out` with **zero heap allocation**.
    ///
    /// Validates `cycles` and `out.len()` before mutating console state or `out`.
    ///
    /// # Errors
    ///
    /// Propagates [`NesApuMapperError`] atomically on validation failure.
    pub fn bus_render_audio_i16(
        &mut self,
        cycles: u32,
        out: &mut [i16],
    ) -> Result<ConsoleRenderReport, NesApuMapperError> {
        let apu_rep = self.apu.apu_render_i16(cycles, &mut self.cartridge, out)?;
        let total_cpu = cycles.saturating_add(apu_rep.dmc_dma_stall_cycles);
        let ppu_rep = self.step_ppu_cpu_cycles_chunked(total_cpu)?;
        self.total_cpu_cycles = self.total_cpu_cycles.saturating_add(total_cpu as u64);

        Ok(ConsoleRenderReport {
            cpu_cycles_executed: total_cpu,
            samples_written: apu_rep.samples_written,
            ppu_dots_executed: ppu_rep.0,
            irq_pending: self.bus_irq_pending(),
        })
    }

    /// Advances the console by `cycles` CPU cycles and downsamples `f32` PCM
    /// into caller-owned `out` with **zero heap allocation**.
    ///
    /// # Errors
    ///
    /// Propagates [`NesApuMapperError`] atomically on validation failure.
    pub fn bus_render_audio_f32(
        &mut self,
        cycles: u32,
        out: &mut [f32],
    ) -> Result<ConsoleRenderReport, NesApuMapperError> {
        let apu_rep = self.apu.apu_render_f32(cycles, &mut self.cartridge, out)?;
        let total_cpu = cycles.saturating_add(apu_rep.dmc_dma_stall_cycles);
        let ppu_rep = self.step_ppu_cpu_cycles_chunked(total_cpu)?;
        self.total_cpu_cycles = self.total_cpu_cycles.saturating_add(total_cpu as u64);

        Ok(ConsoleRenderReport {
            cpu_cycles_executed: total_cpu,
            samples_written: apu_rep.samples_written,
            ppu_dots_executed: ppu_rep.0,
            irq_pending: self.bus_irq_pending(),
        })
    }

    /// Steps one 6502 instruction on `self.cpu`, routing reads/writes through the
    /// console bus, synchronizing PPU + APU + DMC DMA + OAM DMA, and dispatching
    /// pending NMI (`$FFFA/$FFFB`) or IRQ (`$FFFE/$FFFF`) interrupts.
    ///
    /// Note: [`Mos6502Simulator::step`] internally allocates a `StepTrace`; use
    /// [`Self::bus_cpu_read`], [`Self::bus_cpu_write`], [`Self::bus_step_cpu_cycles`],
    /// and [`Self::bus_render_audio_i16`] when strict zero-allocation execution is required.
    ///
    /// # Errors
    ///
    /// Returns [`NesApuMapperError::CpuBridgeError`] if the CPU is halted or
    /// encounters an unknown opcode, or propagates PPU/APU errors.
    pub fn bus_step_instruction(&mut self) -> Result<ConsoleInstructionOutcome, NesApuMapperError> {
        if self.cpu.halted {
            return Err(NesApuMapperError::CpuBridgeError {
                reason: "CPU is halted",
            });
        }

        let mut peek_pc = self.cpu.pc;
        let decoded =
            fetch_decode(&self.cpu.mem, &mut peek_pc, self.cpu.x, self.cpu.y).map_err(|_| {
                NesApuMapperError::CpuBridgeError {
                    reason: "unknown 6502 opcode",
                }
            })?;

        let is_mem_operand = !matches!(
            decoded.mode,
            AddrMode::Imp | AddrMode::Acc | AddrMode::Imm | AddrMode::Rel
        );

        if is_mem_operand && is_memory_read_mnemonic(decoded.mnemonic) {
            if let Some(addr) = decoded.addr {
                let val = self.bus_cpu_read(addr);
                self.cpu.mem.write_byte(addr as usize, val);
            }
        }

        self.cpu
            .step()
            .map_err(|_| NesApuMapperError::CpuBridgeError {
                reason: "6502 step execution failed",
            })?;

        // Sync stack page mutations back into console RAM if stack pointer moved.
        for s_off in 0x0100usize..=0x01FFusize {
            let b = self.cpu.mem.read_byte(s_off);
            if self.ram[s_off] != b {
                self.ram[s_off] = b;
                self.cpu.mem.write_byte(0x0800 + s_off, b);
                self.cpu.mem.write_byte(0x1000 + s_off, b);
                self.cpu.mem.write_byte(0x1800 + s_off, b);
            }
        }

        let mut oam_dma_stall_cycles = 0u16;
        if is_mem_operand && is_memory_write_mnemonic(decoded.mnemonic) {
            if let Some(addr) = decoded.addr {
                let val = self.cpu.mem.read_byte(addr as usize);
                if addr == 0x4014 {
                    oam_dma_stall_cycles = self.bus_oam_dma(val)?;
                } else {
                    self.bus_cpu_write(addr, val);
                    if addr >= 0x8000 {
                        self.bus_sync_prg_view();
                    }
                }
            }
        }

        let base_cycles = base_instruction_cycles(decoded.mode, decoded.mnemonic) as u32;
        let step_cycles = base_cycles.saturating_add(oam_dma_stall_cycles as u32);
        let step_rep = self.bus_step_cpu_cycles(step_cycles)?;
        let mut cpu_cycles = step_rep.cpu_cycles_executed;
        let mut ppu_dots = step_rep.ppu_dots_executed;
        let mut dmc_dma_stall_cycles = step_rep.dmc_dma_stall_cycles;

        let mut nmi_dispatched = false;
        let mut irq_dispatched = false;

        if self.ppu.ppu_take_nmi() && !self.cpu.halted {
            let _ = self.bus_trigger_nmi()?;
            nmi_dispatched = true;
            let int_rep = self.bus_step_cpu_cycles(7)?;
            cpu_cycles = cpu_cycles.saturating_add(int_rep.cpu_cycles_executed);
            ppu_dots = ppu_dots.saturating_add(int_rep.ppu_dots_executed);
            dmc_dma_stall_cycles =
                dmc_dma_stall_cycles.saturating_add(int_rep.dmc_dma_stall_cycles);
        } else if !self.cpu.flag_i && self.bus_irq_pending() && !self.cpu.halted {
            let _ = self.bus_trigger_irq()?;
            irq_dispatched = true;
            let int_rep = self.bus_step_cpu_cycles(7)?;
            cpu_cycles = cpu_cycles.saturating_add(int_rep.cpu_cycles_executed);
            ppu_dots = ppu_dots.saturating_add(int_rep.ppu_dots_executed);
            dmc_dma_stall_cycles =
                dmc_dma_stall_cycles.saturating_add(int_rep.dmc_dma_stall_cycles);
        }

        Ok(ConsoleInstructionOutcome {
            cpu_cycles,
            ppu_dots,
            oam_dma_stall_cycles,
            dmc_dma_stall_cycles,
            nmi_dispatched,
            irq_dispatched,
        })
    }

    /// Executes up to `max_instructions` synchronized console steps, stopping
    /// early if `self.cpu.halted` becomes true.
    ///
    /// # Errors
    ///
    /// Returns [`NesApuMapperError::StepBudgetExceeded`] if
    /// `max_instructions > MAX_CONSOLE_INSTRUCTIONS`, or propagates errors from
    /// [`Self::bus_step_instruction`].
    pub fn bus_run_instructions(
        &mut self,
        max_instructions: u32,
    ) -> Result<u32, NesApuMapperError> {
        if max_instructions > MAX_CONSOLE_INSTRUCTIONS {
            return Err(NesApuMapperError::StepBudgetExceeded {
                requested: max_instructions,
                max: MAX_CONSOLE_INSTRUCTIONS,
            });
        }
        let mut count = 0u32;
        while count < max_instructions && !self.cpu.halted {
            let _ = self.bus_step_instruction()?;
            count += 1;
        }
        Ok(count)
    }

    fn step_ppu_cpu_cycles_chunked(
        &mut self,
        mut cycles: u32,
    ) -> Result<(u32, u32), NesApuMapperError> {
        let mut dots_total = 0u32;
        let mut nmi_total = 0u32;
        while cycles > 0 {
            let chunk = cycles.min(sim_nes_ppu::MAX_STEP_CPU_CYCLES);
            let rep = self.ppu.ppu_step_cpu_cycles(chunk, &mut self.cartridge)?;
            dots_total = dots_total.saturating_add(rep.dots_executed);
            nmi_total = nmi_total.saturating_add(rep.nmi_edges);
            cycles -= chunk;
        }
        Ok((dots_total, nmi_total))
    }
}

const fn is_memory_read_mnemonic(mnemonic: &str) -> bool {
    matches!(
        mnemonic.as_bytes(),
        b"LDA"
            | b"LDX"
            | b"LDY"
            | b"BIT"
            | b"CMP"
            | b"CPX"
            | b"CPY"
            | b"ADC"
            | b"SBC"
            | b"AND"
            | b"ORA"
            | b"EOR"
            | b"ASL"
            | b"LSR"
            | b"ROL"
            | b"ROR"
            | b"INC"
            | b"DEC"
    )
}

const fn is_memory_write_mnemonic(mnemonic: &str) -> bool {
    matches!(
        mnemonic.as_bytes(),
        b"STA" | b"STX" | b"STY" | b"ASL" | b"LSR" | b"ROL" | b"ROR" | b"INC" | b"DEC"
    )
}

const fn base_instruction_cycles(mode: AddrMode, mnemonic: &str) -> u16 {
    if matches!(mnemonic.as_bytes(), b"JSR" | b"RTS" | b"RTI") {
        return 6;
    }
    if matches!(mnemonic.as_bytes(), b"PHA" | b"PHP") {
        return 3;
    }
    if matches!(mnemonic.as_bytes(), b"PLA" | b"PLP") {
        return 4;
    }
    if matches!(mnemonic.as_bytes(), b"JMP") {
        return match mode {
            AddrMode::Ind => 5,
            _ => 3,
        };
    }
    let rmw = matches!(
        mnemonic.as_bytes(),
        b"ASL" | b"LSR" | b"ROL" | b"ROR" | b"INC" | b"DEC"
    );
    match mode {
        AddrMode::Imp | AddrMode::Acc | AddrMode::Imm | AddrMode::Rel => 2,
        AddrMode::Zp => {
            if rmw {
                5
            } else {
                3
            }
        }
        AddrMode::Zpx | AddrMode::Zpy | AddrMode::Abs => {
            if rmw {
                6
            } else {
                4
            }
        }
        AddrMode::Abx | AddrMode::Aby => {
            if rmw {
                7
            } else {
                4
            }
        }
        AddrMode::Inx => 6,
        AddrMode::Iny => 5,
        AddrMode::Ind => 5,
    }
}
