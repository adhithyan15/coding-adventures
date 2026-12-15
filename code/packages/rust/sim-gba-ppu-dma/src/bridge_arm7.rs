//! Zero-allocation `ARM7TDMI` + GBA PPU/DMA/IRQ hardware bridge (`bridge_arm7`).
//!
//! `Arm7TdmiSimulator` owns a fixed `64 KiB` flat address space (`0x0000..=0xFFFF`)
//! whose `step()` and `read_memory()` methods allocate snapshots. This bridge keeps
//! all device MMIO (`0x0400_0000`), PRAM (`0x0500_0000`), VRAM (`0x0600_0000`),
//! OAM (`0x0700_0000`), DMA transfers, and `IE`/`IF`/`IME`/`CPSR_I` pending checks
//! **zero-allocation** by accessing `cpu.state()` and `cpu.write_memory(...)`
//! directly.

use arm7tdmi_simulator::{Arm7TdmiError, Arm7TdmiSimulator, Mode, CPSR_I, CPSR_T, MEMORY_SIZE};

use crate::dma::{DmaController, DmaRunSummary, GbaMemoryBus, DMA_MMIO_BASE, DMA_MMIO_END};
use crate::ppu::{GbaPpu, PpuStepResult};
use crate::types::{
    check_alignment, DmaStartTiming, GbaError, OAM_BASE, OAM_SIZE, PRAM_BASE, PRAM_SIZE, REG_IE,
    REG_IF, REG_IME, VRAM_BASE, VRAM_SIZE,
};

/// ARMv4T hardware IRQ exception vector address (`0x0000_0018`).
pub const ARM_IRQ_VECTOR: u32 = 0x0000_0018;

/// GBA interrupt controller state (`IE`, `IF`, `IME`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct InterruptController {
    /// Interrupt Enable (`0x0400_0200`).
    pub ie: u16,
    /// Interrupt Request flags (`0x0400_0202`, write-1-to-clear).
    pub if_reg: u16,
    /// Interrupt Master Enable (`0x0400_0208`, bit 0).
    pub ime: u16,
}

impl InterruptController {
    /// Resets `IE`, `IF`, and `IME` to zero.
    pub fn reset(&mut self) {
        self.ie = 0;
        self.if_reg = 0;
        self.ime = 0;
    }

    /// Raises interrupt request bits (`IF |= flags`).
    #[inline]
    pub fn raise(&mut self, flags: u16) {
        self.if_reg |= flags;
    }

    /// Returns `true` when `IME & 1 != 0` and `(IE & IF) != 0`.
    #[inline]
    pub const fn any_enabled_pending(&self) -> bool {
        (self.ime & 1) != 0 && (self.ie & self.if_reg) != 0
    }

    /// Reads an aligned 16-bit interrupt register (`REG_IE`, `REG_IF`, `REG_IME`).
    pub fn read_u16(&self, addr: u32) -> Result<u16, GbaError> {
        check_alignment(addr, 2)?;
        match addr {
            REG_IE => Ok(self.ie),
            REG_IF => Ok(self.if_reg),
            REG_IME => Ok(self.ime),
            0x0400_0204 | 0x0400_0206 | 0x0400_020A => Ok(0),
            _ => Err(GbaError::BusFault { address: addr }),
        }
    }

    /// Writes an aligned 16-bit interrupt register (`IF` uses write-1-to-clear semantics).
    pub fn write_u16(&mut self, addr: u32, value: u16) -> Result<(), GbaError> {
        check_alignment(addr, 2)?;
        match addr {
            REG_IE => self.ie = value,
            REG_IF => self.if_reg &= !value,
            REG_IME => self.ime = value & 0x0001,
            0x0400_0204 | 0x0400_0206 | 0x0400_020A => {}
            _ => return Err(GbaError::BusFault { address: addr }),
        }
        Ok(())
    }
}

/// Combined summary from stepping the GBA PPU, DMA controller, and IRQ lines.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct BridgeStepSummary {
    /// PPU timing and scanline event summary.
    pub ppu: PpuStepResult,
    /// DMA transfers executed during VBlank/HBlank in this step.
    pub dma: DmaRunSummary,
    /// `true` if an IRQ is enabled, pending in `IE & IF`, and unmasked by `CPSR.I`.
    pub irq_pending_for_cpu: bool,
}

/// Combined GBA video, DMA, and interrupt controller hardware state (`size_of <= 8 KiB`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct GbaHardware {
    /// GBA Picture Processing Unit (`Modes 0-5`, OAM, windowing, blending).
    pub ppu: GbaPpu,
    /// 4-channel GBA DMA controller (`DMA0`–`DMA3`).
    pub dma: DmaController,
    /// Interrupt controller (`IE`, `IF`, `IME`).
    pub irqs: InterruptController,
}

impl GbaHardware {
    /// Creates a new GBA PPU + DMA + IRQ hardware unit with boxed PPU memories.
    pub fn new() -> Self {
        Self {
            ppu: GbaPpu::new_ppu(),
            dma: DmaController::new(),
            irqs: InterruptController::default(),
        }
    }

    /// Resets PPU, DMA, and IRQ controllers in place with **zero heap allocations**.
    pub fn gba_hard_reset(&mut self) {
        self.ppu.gba_hard_reset();
        self.dma.reset();
        self.irqs.reset();
    }

    /// Returns `true` if `(IME & 1) != 0`, `(IE & IF) != 0`, and `CPSR.I == 0`.
    ///
    /// Executes with **zero heap allocations**.
    #[inline]
    pub fn bridge_irq_pending(&self, cpu: &Arm7TdmiSimulator) -> bool {
        self.irqs.any_enabled_pending() && (cpu.state().cpsr & CPSR_I) == 0
    }

    /// Acknowledges (`IF &= !mask`) interrupt request bits without allocating.
    #[inline]
    pub fn bridge_ack_irq(&mut self, mask: u16) {
        self.irqs.if_reg &= !mask;
    }

    /// Zero-allocation aligned 16-bit read across CPU RAM (`0x0000..=0xFFFE`),
    /// MMIO (`0x0400_0000..=0x0400_020A`), PRAM, VRAM, and OAM.
    pub fn bridge_read_u16(&self, cpu: &Arm7TdmiSimulator, addr: u32) -> Result<u16, GbaError> {
        check_alignment(addr, 2)?;
        if addr < MEMORY_SIZE as u32 {
            let idx = addr as usize;
            let mem = &cpu.state().memory;
            if idx + 1 >= mem.len() {
                return Err(GbaError::BusFault { address: addr });
            }
            return Ok(u16::from_le_bytes([mem[idx], mem[idx + 1]]));
        }
        if (0x0400_0000..=0x0400_005E).contains(&addr) {
            return self.ppu.read_mmio_u16(addr);
        }
        if (DMA_MMIO_BASE..=DMA_MMIO_END).contains(&addr) {
            return self.dma.read_u16(addr);
        }
        if (REG_IE..=0x0400_020A).contains(&addr) {
            return self.irqs.read_u16(addr);
        }
        if (PRAM_BASE..PRAM_BASE + PRAM_SIZE as u32).contains(&addr) {
            return self.ppu.read_pram_u16((addr - PRAM_BASE) as usize);
        }
        if (VRAM_BASE..VRAM_BASE + VRAM_SIZE as u32).contains(&addr) {
            return self.ppu.read_vram_u16((addr - VRAM_BASE) as usize);
        }
        if (OAM_BASE..OAM_BASE + OAM_SIZE as u32).contains(&addr) {
            return self.ppu.read_oam_u16((addr - OAM_BASE) as usize);
        }
        Err(GbaError::BusFault { address: addr })
    }

    /// Zero-allocation aligned 16-bit write across CPU RAM, MMIO, PRAM, VRAM, and OAM.
    ///
    /// Automatically runs any newly armed `Immediate` DMA transfer over the same bus.
    pub fn bridge_write_u16(
        &mut self,
        cpu: &mut Arm7TdmiSimulator,
        addr: u32,
        value: u16,
    ) -> Result<(), GbaError> {
        check_alignment(addr, 2)?;
        if addr < MEMORY_SIZE as u32 {
            return cpu
                .write_memory(addr, &value.to_le_bytes())
                .map_err(|_| GbaError::BusFault { address: addr });
        }
        if (0x0400_0000..=0x0400_005E).contains(&addr) {
            return self.ppu.write_mmio_u16(addr, value);
        }
        if (DMA_MMIO_BASE..=DMA_MMIO_END).contains(&addr) {
            let saved_dma = self.dma.clone();
            if let Err(err) = self.dma.write_u16(addr, value) {
                self.dma = saved_dma;
                return Err(err);
            }
            let mut bus = Arm7DeviceBus {
                ppu: &mut self.ppu,
                irqs: &mut self.irqs,
                cpu,
            };
            match self.dma.run_pending_immediate(&mut bus) {
                Ok(summary) => {
                    self.irqs.raise(summary.irq_flags);
                    return Ok(());
                }
                Err(err) => {
                    self.dma = saved_dma;
                    return Err(err);
                }
            }
        }
        if (REG_IE..=0x0400_020A).contains(&addr) {
            return self.irqs.write_u16(addr, value);
        }
        if (PRAM_BASE..PRAM_BASE + PRAM_SIZE as u32).contains(&addr) {
            return self.ppu.write_pram_u16((addr - PRAM_BASE) as usize, value);
        }
        if (VRAM_BASE..VRAM_BASE + VRAM_SIZE as u32).contains(&addr) {
            return self.ppu.write_vram_u16((addr - VRAM_BASE) as usize, value);
        }
        if (OAM_BASE..OAM_BASE + OAM_SIZE as u32).contains(&addr) {
            return self.ppu.write_oam_u16((addr - OAM_BASE) as usize, value);
        }
        Err(GbaError::BusFault { address: addr })
    }

    /// Zero-allocation aligned 32-bit read across CPU RAM, MMIO, PRAM, VRAM, and OAM.
    pub fn bridge_read_u32(&self, cpu: &Arm7TdmiSimulator, addr: u32) -> Result<u32, GbaError> {
        check_alignment(addr, 4)?;
        let lo = u32::from(self.bridge_read_u16(cpu, addr)?);
        let hi = u32::from(self.bridge_read_u16(cpu, addr + 2)?);
        Ok(lo | (hi << 16))
    }

    /// Zero-allocation aligned 32-bit write across CPU RAM, MMIO, PRAM, VRAM, and OAM.
    pub fn bridge_write_u32(
        &mut self,
        cpu: &mut Arm7TdmiSimulator,
        addr: u32,
        value: u32,
    ) -> Result<(), GbaError> {
        check_alignment(addr, 4)?;
        if (DMA_MMIO_BASE..=DMA_MMIO_END).contains(&addr) {
            let saved_dma = self.dma.clone();
            if let Err(err) = self.dma.write_u32(addr, value) {
                self.dma = saved_dma;
                return Err(err);
            }
            let mut bus = Arm7DeviceBus {
                ppu: &mut self.ppu,
                irqs: &mut self.irqs,
                cpu,
            };
            match self.dma.run_pending_immediate(&mut bus) {
                Ok(summary) => {
                    self.irqs.raise(summary.irq_flags);
                    return Ok(());
                }
                Err(err) => {
                    self.dma = saved_dma;
                    return Err(err);
                }
            }
        }
        self.bridge_write_u16(cpu, addr, (value & 0xFFFF) as u16)?;
        self.bridge_write_u16(cpu, addr + 2, (value >> 16) as u16)?;
        Ok(())
    }

    /// Advances PPU timing by `cycles`, latches `IF` flags, and triggers VBlank/HBlank DMA
    /// over `Arm7TdmiSimulator` memory + PPU regions with **zero heap allocations**.
    ///
    /// Safe to execute inside `tests/runtime_capability.rs` Phase B and `tests/microbenchmarks.rs`.
    pub fn bridge_step_devices(
        &mut self,
        cpu: &mut Arm7TdmiSimulator,
        cycles: u32,
    ) -> Result<BridgeStepSummary, GbaError> {
        let ppu_res = self.ppu.step_cycles(cycles)?;
        self.irqs.raise(ppu_res.irq_flags);

        let mut dma_total = DmaRunSummary::default();
        if ppu_res.trigger_hblank_dma {
            let mut bus = Arm7DeviceBus {
                ppu: &mut self.ppu,
                irqs: &mut self.irqs,
                cpu,
            };
            let h_sum = self.dma.trigger_timing(DmaStartTiming::HBlank, &mut bus)?;
            dma_total.channels_run |= h_sum.channels_run;
            dma_total.units_transferred = dma_total
                .units_transferred
                .saturating_add(h_sum.units_transferred);
            dma_total.bytes_transferred = dma_total
                .bytes_transferred
                .saturating_add(h_sum.bytes_transferred);
            dma_total.irq_flags |= h_sum.irq_flags;
        }
        if ppu_res.trigger_vblank_dma {
            let mut bus = Arm7DeviceBus {
                ppu: &mut self.ppu,
                irqs: &mut self.irqs,
                cpu,
            };
            let v_sum = self.dma.trigger_timing(DmaStartTiming::VBlank, &mut bus)?;
            dma_total.channels_run |= v_sum.channels_run;
            dma_total.units_transferred = dma_total
                .units_transferred
                .saturating_add(v_sum.units_transferred);
            dma_total.bytes_transferred = dma_total
                .bytes_transferred
                .saturating_add(v_sum.bytes_transferred);
            dma_total.irq_flags |= v_sum.irq_flags;
        }
        self.irqs.raise(dma_total.irq_flags);

        let irq_pending_for_cpu = self.bridge_irq_pending(cpu);
        Ok(BridgeStepSummary {
            ppu: ppu_res,
            dma: dma_total,
            irq_pending_for_cpu,
        })
    }

    /// Vectors `cpu` to [`ARM_IRQ_VECTOR`] (`0x0000_0018`) in `Mode::Irq` if an IRQ is
    /// enabled, pending, and `CPSR.I == 0`.
    ///
    /// Note: `Arm7TdmiSimulator::restore` clones `Arm7TdmiState` (64 KiB `Vec<u8>`),
    /// so do NOT call this inside `tests/runtime_capability.rs` Phase B.
    pub fn bridge_vector_irq_if_pending(
        &mut self,
        cpu: &mut Arm7TdmiSimulator,
    ) -> Result<bool, GbaError> {
        if !self.bridge_irq_pending(cpu) {
            return Ok(false);
        }
        let mut st = cpu.get_state();
        let old_cpsr = st.cpsr;
        let ret_addr = st.registers.pc.wrapping_add(4);
        st.spsr_irq = old_cpsr;
        st.registers.irq_r13_r14[1] = ret_addr;
        st.cpsr = (old_cpsr & !0x3F) | (Mode::Irq as u32) | CPSR_I;
        // Ensure ARM state (`CPSR.T == 0`) at IRQ vector.
        st.cpsr &= !CPSR_T;
        st.registers.pc = ARM_IRQ_VECTOR;
        cpu.restore(st).map_err(|_| GbaError::BusFault {
            address: ARM_IRQ_VECTOR,
        })?;
        Ok(true)
    }

    /// Executes one ARM7TDMI instruction (plus optional IRQ entry) and advances PPU/DMA
    /// devices by `cycles_per_instr`.
    ///
    /// Note: `Arm7TdmiSimulator::step()` allocates `StepTrace`; do NOT call this inside
    /// `tests/runtime_capability.rs` Phase B.
    pub fn bridge_step_cpu_and_devices(
        &mut self,
        cpu: &mut Arm7TdmiSimulator,
        cycles_per_instr: u32,
    ) -> Result<BridgeStepSummary, Arm7ErrorOrGba> {
        crate::validate_step_cycles(cycles_per_instr).map_err(Arm7ErrorOrGba::Gba)?;
        let _ = self
            .bridge_vector_irq_if_pending(cpu)
            .map_err(Arm7ErrorOrGba::Gba)?;
        cpu.step().map_err(Arm7ErrorOrGba::Cpu)?;
        self.bridge_step_devices(cpu, cycles_per_instr)
            .map_err(Arm7ErrorOrGba::Gba)
    }
}

/// Combined error returned when stepping both `Arm7TdmiSimulator` and GBA hardware.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Arm7ErrorOrGba {
    /// CPU execution error from `arm7tdmi-simulator`.
    Cpu(Arm7TdmiError),
    /// Device / bus / alignment / bound error from `sim-gba-ppu-dma`.
    Gba(GbaError),
}

struct Arm7DeviceBus<'a> {
    ppu: &'a mut GbaPpu,
    irqs: &'a mut InterruptController,
    cpu: &'a mut Arm7TdmiSimulator,
}

impl GbaMemoryBus for Arm7DeviceBus<'_> {
    fn read_u16(&mut self, addr: u32) -> Result<u16, GbaError> {
        check_alignment(addr, 2)?;
        if addr < MEMORY_SIZE as u32 {
            let idx = addr as usize;
            let mem = &self.cpu.state().memory;
            if idx + 1 >= mem.len() {
                return Err(GbaError::BusFault { address: addr });
            }
            return Ok(u16::from_le_bytes([mem[idx], mem[idx + 1]]));
        }
        if (0x0400_0000..=0x0400_005E).contains(&addr) {
            return self.ppu.read_mmio_u16(addr);
        }
        if (REG_IE..=0x0400_020A).contains(&addr) {
            return self.irqs.read_u16(addr);
        }
        if (PRAM_BASE..PRAM_BASE + PRAM_SIZE as u32).contains(&addr) {
            return self.ppu.read_pram_u16((addr - PRAM_BASE) as usize);
        }
        if (VRAM_BASE..VRAM_BASE + VRAM_SIZE as u32).contains(&addr) {
            return self.ppu.read_vram_u16((addr - VRAM_BASE) as usize);
        }
        if (OAM_BASE..OAM_BASE + OAM_SIZE as u32).contains(&addr) {
            return self.ppu.read_oam_u16((addr - OAM_BASE) as usize);
        }
        Err(GbaError::BusFault { address: addr })
    }

    fn write_u16(&mut self, addr: u32, value: u16) -> Result<(), GbaError> {
        check_alignment(addr, 2)?;
        if addr < MEMORY_SIZE as u32 {
            return self
                .cpu
                .write_memory(addr, &value.to_le_bytes())
                .map_err(|_| GbaError::BusFault { address: addr });
        }
        if (0x0400_0000..=0x0400_005E).contains(&addr) {
            return self.ppu.write_mmio_u16(addr, value);
        }
        if (REG_IE..=0x0400_020A).contains(&addr) {
            return self.irqs.write_u16(addr, value);
        }
        if (PRAM_BASE..PRAM_BASE + PRAM_SIZE as u32).contains(&addr) {
            return self.ppu.write_pram_u16((addr - PRAM_BASE) as usize, value);
        }
        if (VRAM_BASE..VRAM_BASE + VRAM_SIZE as u32).contains(&addr) {
            return self.ppu.write_vram_u16((addr - VRAM_BASE) as usize, value);
        }
        if (OAM_BASE..OAM_BASE + OAM_SIZE as u32).contains(&addr) {
            return self.ppu.write_oam_u16((addr - OAM_BASE) as usize, value);
        }
        Err(GbaError::BusFault { address: addr })
    }

    fn read_u32(&mut self, addr: u32) -> Result<u32, GbaError> {
        check_alignment(addr, 4)?;
        let lo = u32::from(self.read_u16(addr)?);
        let hi = u32::from(self.read_u16(addr + 2)?);
        Ok(lo | (hi << 16))
    }

    fn write_u32(&mut self, addr: u32, value: u32) -> Result<(), GbaError> {
        check_alignment(addr, 4)?;
        self.write_u16(addr, (value & 0xFFFF) as u16)?;
        self.write_u16(addr + 2, (value >> 16) as u16)?;
        Ok(())
    }
}
