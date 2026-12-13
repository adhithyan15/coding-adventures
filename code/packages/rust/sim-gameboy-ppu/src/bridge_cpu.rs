//! Z80 / LR35902 CPU bridge for DMG PPU MMIO (`$FF40`–`$FF4B`), `$FF46` OAM DMA,
//! and `VBlank` (`$0040`) / `STAT` (`$0048`) interrupt dispatch.

use z80_simulator::Z80Simulator;

use crate::ppu::{GameBoyPpu, GameBoyPpuError, PpuStepOutcome, OAM_SIZE};
use crate::validate_step_budget;

/// Game Boy `IF` (Interrupt Flag) register address.
pub const REG_IF: u16 = 0xFF0F;
/// Game Boy `IE` (Interrupt Enable) register address.
pub const REG_IE: u16 = 0xFFFF;
/// Game Boy VBlank interrupt handler vector (`IF` bit 0).
pub const VECTOR_VBLANK: u16 = 0x0040;
/// Game Boy LCD `STAT` interrupt handler vector (`IF` bit 1).
pub const VECTOR_STAT: u16 = 0x0048;

const VRAM_START: u16 = 0x8000;
const VRAM_END: u16 = 0x9FFF;
const OAM_START: u16 = 0xFE00;
const OAM_END: u16 = 0xFE9F;
const MMIO_START: u16 = 0xFF40;
const MMIO_DMA: u16 = 0xFF46;
const MMIO_END: u16 = 0xFF4B;

/// Hardware interrupt vectors routed from the DMG PPU to the CPU bridge.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GameBoyInterrupt {
    /// Vertical blanking interrupt (`$0040`, `IF` bit 0).
    VBlank,
    /// LCD status interrupt (`$0048`, `IF` bit 1).
    Stat,
}

/// Outcome of stepping the bridged Z80 CPU + DMG PPU together.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BridgeStepOutcome {
    /// PPU cycles advanced during this step.
    pub ppu_outcome: PpuStepOutcome,
    /// Interrupt dispatched to the CPU at the end of the step, if any.
    pub dispatched_interrupt: Option<GameBoyInterrupt>,
}

/// Read a byte through the CPU-to-PPU memory bus (`$8000..=$9FFF`, `$FE00..=$FE9F`,
/// `$FF40..=$FF4B`), falling back to `cpu.mem` for non-PPU addresses.
///
/// Performs **zero heap allocations**.
pub fn bridge_ppu_read(ppu: &GameBoyPpu, cpu: &Z80Simulator, addr: u16) -> u8 {
    if (VRAM_START..=VRAM_END).contains(&addr)
        || (OAM_START..=OAM_END).contains(&addr)
        || (MMIO_START..=MMIO_END).contains(&addr)
    {
        ppu.ppu_cpu_read(addr).unwrap_or(0xFF)
    } else {
        cpu.mem.read_byte(usize::from(addr))
    }
}

/// Write a byte through the CPU-to-PPU memory bus (`$8000..=$9FFF`, `$FE00..=$FE9F`,
/// `$FF40..=$FF4B`), executing `$FF46` OAM DMA from `cpu.mem` and mirroring registers.
///
/// Performs **zero heap allocations**.
pub fn bridge_ppu_write(
    ppu: &mut GameBoyPpu,
    cpu: &mut Z80Simulator,
    addr: u16,
    value: u8,
) -> Result<(), GameBoyPpuError> {
    if addr == MMIO_DMA {
        return bridge_oam_dma_from_cpu(ppu, cpu, value);
    }
    if (MMIO_START..=MMIO_END).contains(&addr) {
        ppu.ppu_mmio_write(addr, value)?;
        let effective = ppu.ppu_mmio_read(addr)?;
        cpu.mem.write_byte(usize::from(addr), effective);
        return Ok(());
    }
    if (VRAM_START..=VRAM_END).contains(&addr) || (OAM_START..=OAM_END).contains(&addr) {
        ppu.ppu_cpu_write(addr, value)?;
        if let Ok(effective) = ppu.ppu_cpu_read(addr) {
            if effective == value {
                cpu.mem.write_byte(usize::from(addr), value);
            }
        }
        return Ok(());
    }
    cpu.mem.write_byte(usize::from(addr), value);
    Ok(())
}

/// Perform an `$FF46` OAM DMA transfer copying 160 bytes from `cpu.mem` starting at
/// `(page << 8)` into PPU OAM (and mirroring into `cpu.mem` `$FE00..=$FE9F`).
///
/// Performs **zero heap allocations**.
pub fn bridge_oam_dma_from_cpu(
    ppu: &mut GameBoyPpu,
    cpu: &mut Z80Simulator,
    page: u8,
) -> Result<(), GameBoyPpuError> {
    let base = u16::from(page) << 8;
    let mut staging = [0u8; OAM_SIZE];
    for (idx, slot) in staging.iter_mut().enumerate() {
        let src_addr = base.wrapping_add(idx as u16);
        *slot = cpu.mem.read_byte(usize::from(src_addr));
    }
    ppu.ppu_oam_dma(page, &staging)?;
    cpu.mem.write_byte(usize::from(MMIO_DMA), page);
    for (idx, byte) in staging.iter().copied().enumerate() {
        cpu.mem.write_byte(usize::from(OAM_START) + idx, byte);
    }
    Ok(())
}

/// Mirror PPU MMIO registers (`$FF40..=$FF4B`) into `cpu.mem` and latch any pending
/// `VBlank` (bit 0) / `STAT` (bit 1) interrupt requests into `IF` (`$FF0F`).
///
/// Performs **zero heap allocations**.
pub fn bridge_sync_ppu_to_cpu(ppu: &mut GameBoyPpu, cpu: &mut Z80Simulator) {
    for addr in MMIO_START..=MMIO_END {
        if let Ok(val) = ppu.ppu_mmio_read(addr) {
            cpu.mem.write_byte(usize::from(addr), val);
        }
    }
    let mut if_reg = cpu.mem.read_byte(usize::from(REG_IF));
    if ppu.take_vblank_irq() {
        if_reg |= 0x01;
    }
    if ppu.take_stat_irq() {
        if_reg |= 0x02;
    }
    cpu.mem.write_byte(usize::from(REG_IF), if_reg);
}

/// Check `cpu.iff1`, `IF` (`$FF0F`), and `IE` (`$FFFF`); if a VBlank (`$0040`) or
/// STAT (`$0048`) interrupt is pending and enabled, push `cpu.pc` onto the Z80 stack,
/// clear `iff1`/`iff2`/`halted` and the serviced `IF` bit, and jump to the vector.
///
/// Performs **zero heap allocations**.
pub fn bridge_dispatch_interrupt(cpu: &mut Z80Simulator) -> Option<GameBoyInterrupt> {
    if !cpu.iff1 {
        return None;
    }
    let if_reg = cpu.mem.read_byte(usize::from(REG_IF));
    let ie_reg = cpu.mem.read_byte(usize::from(REG_IE));
    let pending = if_reg & ie_reg;

    let (bit_mask, vector, kind) = if (pending & 0x01) != 0 {
        (0x01u8, VECTOR_VBLANK, GameBoyInterrupt::VBlank)
    } else if (pending & 0x02) != 0 {
        (0x02u8, VECTOR_STAT, GameBoyInterrupt::Stat)
    } else {
        return None;
    };

    cpu.mem.write_byte(usize::from(REG_IF), if_reg & !bit_mask);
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
    cpu.pc = vector;
    Some(kind)
}

/// Execute one Z80 instruction in `cpu`, advance `ppu` by `ppu_cycles_per_step`,
/// mirror PPU registers/IRQs to `cpu.mem`, and dispatch any enabled VBlank/STAT IRQ.
///
/// Atomically validates `ppu_cycles_per_step` before executing the CPU instruction.
/// Note: `Z80Simulator::step()` allocates internal state snapshots; callers requiring
/// strict zero-allocation execution should use [`bridge_ppu_read`], [`bridge_ppu_write`],
/// [`bridge_oam_dma_from_cpu`], [`bridge_sync_ppu_to_cpu`], and
/// [`bridge_dispatch_interrupt`].
pub fn bridge_step_instruction(
    ppu: &mut GameBoyPpu,
    cpu: &mut Z80Simulator,
    ppu_cycles_per_step: u64,
) -> Result<BridgeStepOutcome, GameBoyPpuError> {
    validate_step_budget(ppu_cycles_per_step)?;
    bridge_sync_ppu_to_cpu(ppu, cpu);
    cpu.step()
        .map_err(|_| GameBoyPpuError::CpuExecutionFailed)?;
    let ppu_outcome = ppu.ppu_step_cycles(ppu_cycles_per_step)?;
    bridge_sync_ppu_to_cpu(ppu, cpu);
    let dispatched_interrupt = bridge_dispatch_interrupt(cpu);
    Ok(BridgeStepOutcome {
        ppu_outcome,
        dispatched_interrupt,
    })
}
