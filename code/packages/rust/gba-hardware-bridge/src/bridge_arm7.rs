//! Separate ARM7TDMI CPU simulator adapter (`bridge_arm7`).
//!
//! `arm7tdmi_simulator::Arm7TdmiSimulator` owns a fixed 64 KiB flat memory
//! (`MEMORY_SIZE = 65_536`) and its `step()` / `read_memory()` methods allocate
//! trace/vector buffers. Keeping the adapter in this separate module isolates
//! `GbaHardwareBridge`'s zero-alloc MMIO/PRAM/VRAM/OAM core from CPU trace
//! allocations while providing bounded ARM7TDMI execution, 32-bit GBA bus
//! dispatch, mailbox synchronization, and `IE`/`IF`/`IME`/`CPSR_I` IRQ
//! vectoring.

use arm7tdmi_simulator::{
    Arm7TdmiSimulator, Arm7TdmiState, InstructionSet, Mode, CPSR_I, CPSR_T, MEMORY_SIZE,
};

use crate::{validate_gba_steps, GbaBridgeError, GbaHardwareBridge, MAX_BRIDGE_STEPS};

/// Standard ARM7TDMI hardware IRQ exception vector address (`0x0000_0018`).
pub const ARM7_IRQ_VECTOR: u32 = 0x0000_0018;

/// Summary of a bounded ARM7TDMI execution run bridged to GBA hardware state.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Arm7RunSummary {
    /// Number of CPU instructions executed before halt or step exhaustion.
    pub steps_executed: u32,
    /// Whether the CPU entered the halted state (`SWI` halt / explicit halt).
    pub halted: bool,
    /// Number of hardware IRQs vectored into `ARM7_IRQ_VECTOR` during the run.
    pub irqs_dispatched: u32,
    /// Final program counter (`R15`) after the run.
    pub final_pc: u32,
}

/// Loads an ARM or Thumb program into `cpu` starting at `origin`.
///
/// # Errors
///
/// Maps any `Arm7TdmiError` into [`GbaBridgeError::Arm7Execution`].
pub fn arm7_load_program(
    cpu: &mut Arm7TdmiSimulator,
    program: &[u8],
    origin: u32,
    instruction_set: InstructionSet,
) -> Result<(), GbaBridgeError> {
    cpu.load(program, origin, instruction_set)
        .map_err(GbaBridgeError::Arm7Execution)
}

/// Returns `true` when GBA `IME` is enabled, `IE & IF != 0`, and CPU `CPSR.I`
/// is clear (interrupts unmasked).
///
/// Zero heap allocation: reads `&Arm7TdmiState` directly without calling
/// `Arm7TdmiSimulator::step()` or `read_memory()`.
pub fn arm7_check_irq_pending(cpu: &Arm7TdmiSimulator, bridge: &GbaHardwareBridge) -> bool {
    let irq_unmasked = (cpu.state().cpsr & CPSR_I) == 0;
    let irqs = bridge.irq_regs();
    irq_unmasked && irqs.ime && (irqs.ie & irqs.irq_flags) != 0
}

/// Vectors `cpu` to [`ARM7_IRQ_VECTOR`] (`0x0018`) if an unmasked GBA IRQ is
/// pending (`IME && (IE & IF != 0) && (CPSR.I == 0)`).
///
/// Returns `Ok(true)` if an IRQ was dispatched, `Ok(false)` otherwise. On
/// error, `cpu` is left untouched.
///
/// # Errors
///
/// Returns [`GbaBridgeError::Arm7Execution`] if restoring the updated CPU
/// state fails validation.
pub fn arm7_dispatch_irq_if_pending(
    cpu: &mut Arm7TdmiSimulator,
    bridge: &GbaHardwareBridge,
) -> Result<bool, GbaBridgeError> {
    if !arm7_check_irq_pending(cpu, bridge) {
        return Ok(false);
    }
    let mut next: Arm7TdmiState = cpu.state().clone();
    let old_cpsr = next.cpsr;
    let return_addr = next.registers.pc.wrapping_add(4);
    next.spsr_irq = old_cpsr;
    next.registers.irq_r13_r14[1] = return_addr;
    next.cpsr = (old_cpsr & !(0x1F | CPSR_T)) | (Mode::Irq as u32) | CPSR_I;
    next.registers.pc = ARM7_IRQ_VECTOR;
    next.halted = false;
    cpu.restore(next).map_err(GbaBridgeError::Arm7Execution)?;
    Ok(true)
}

/// Executes up to `max_steps` instructions on `cpu` (capped by
/// [`MAX_BRIDGE_STEPS`]), checking for pending GBA IRQs after each step.
///
/// Atomic on validation failure: if `max_steps == 0` or `max_steps > MAX_BRIDGE_STEPS`,
/// or if `cpu.step()` fails, both `cpu` and `bridge` are restored to their
/// pre-call state (when a step error occurs).
///
/// # Errors
///
/// Returns [`GbaBridgeError::StepLimitExceeded`] when `max_steps` is outside
/// `1..=MAX_BRIDGE_STEPS`, or [`GbaBridgeError::Arm7Execution`] on CPU fault.
pub fn arm7_step_bounded(
    cpu: &mut Arm7TdmiSimulator,
    bridge: &GbaHardwareBridge,
    max_steps: u32,
) -> Result<Arm7RunSummary, GbaBridgeError> {
    let _ = validate_gba_steps(max_steps)?;
    if max_steps > MAX_BRIDGE_STEPS {
        return Err(GbaBridgeError::StepLimitExceeded {
            requested: max_steps,
            limit: MAX_BRIDGE_STEPS,
        });
    }
    let saved_state = cpu.state().clone();
    let mut steps_executed = 0u32;
    let mut irqs_dispatched = 0u32;

    for _ in 0..max_steps {
        if arm7_dispatch_irq_if_pending(cpu, bridge)? {
            irqs_dispatched = irqs_dispatched.saturating_add(1);
        }
        if cpu.state().halted {
            break;
        }
        if let Err(err) = cpu.step() {
            let _ = cpu.restore(saved_state);
            return Err(GbaBridgeError::Arm7Execution(err));
        }
        steps_executed = steps_executed.saturating_add(1);
        if cpu.state().halted {
            break;
        }
    }

    Ok(Arm7RunSummary {
        steps_executed,
        halted: cpu.state().halted,
        irqs_dispatched,
        final_pc: cpu.state().registers.pc,
    })
}

/// Writes GBA `KEYINPUT` (`0x0400_0130`) state into a 16-bit slot inside
/// `Arm7TdmiSimulator`'s 64 KiB memory so ARM7TDMI programs can poll keys.
///
/// Enforces `CWE-843` halfword alignment (`cpu_addr & 1 == 0`) and 64 KiB bounds.
///
/// # Errors
///
/// Returns [`GbaBridgeError::UnalignedAccess`] if `cpu_addr & 1 != 0`, or
/// [`GbaBridgeError::InvalidBusAddress`] if `cpu_addr + 2 > MEMORY_SIZE`.
pub fn arm7_mirror_keyinput(
    cpu: &mut Arm7TdmiSimulator,
    bridge: &GbaHardwareBridge,
    cpu_addr: u32,
) -> Result<(), GbaBridgeError> {
    if cpu_addr & 1 != 0 {
        return Err(GbaBridgeError::UnalignedAccess {
            addr: cpu_addr,
            width: 2,
        });
    }
    let end = cpu_addr
        .checked_add(2)
        .ok_or(GbaBridgeError::InvalidBusAddress { addr: cpu_addr })?;
    if (end as usize) > MEMORY_SIZE {
        return Err(GbaBridgeError::InvalidBusAddress { addr: cpu_addr });
    }
    let bytes = bridge.keyinput_raw().to_le_bytes();
    cpu.write_memory(cpu_addr, &bytes)
        .map_err(GbaBridgeError::Arm7Execution)
}

/// Copies a 16-bit-aligned staging slice from `cpu`'s 64 KiB memory
/// (`cpu_addr..cpu_addr+byte_len`) into `bridge`'s 32-bit GBA bus starting at
/// `gba_addr` (`MMIO`/`PRAM`/`VRAM`/`OAM`), enforcing `CWE-843` alignment and
/// atomic all-or-nothing validation before mutating `bridge`.
///
/// # Errors
///
/// Returns [`GbaBridgeError::UnalignedAccess`], [`GbaBridgeError::InvalidBusAddress`],
/// or any GBA region address error without mutating `bridge`.
pub fn arm7_sync_staging_to_bridge(
    cpu: &Arm7TdmiSimulator,
    bridge: &mut GbaHardwareBridge,
    cpu_addr: u32,
    gba_addr: u32,
    byte_len: u32,
) -> Result<(), GbaBridgeError> {
    if cpu_addr & 1 != 0 {
        return Err(GbaBridgeError::UnalignedAccess {
            addr: cpu_addr,
            width: 2,
        });
    }
    if gba_addr & 1 != 0 {
        return Err(GbaBridgeError::UnalignedAccess {
            addr: gba_addr,
            width: 2,
        });
    }
    if byte_len & 1 != 0 || byte_len == 0 {
        return Err(GbaBridgeError::UnalignedAccess {
            addr: gba_addr,
            width: 2,
        });
    }
    let cpu_end = cpu_addr
        .checked_add(byte_len)
        .ok_or(GbaBridgeError::InvalidBusAddress { addr: cpu_addr })?;
    if (cpu_end as usize) > MEMORY_SIZE {
        return Err(GbaBridgeError::InvalidBusAddress { addr: cpu_addr });
    }

    // Pre-validate the entire destination GBA bus range before writing any halfword.
    let halfwords = byte_len / 2;
    for i in 0..halfwords {
        let dst = gba_addr
            .checked_add(i * 2)
            .ok_or(GbaBridgeError::InvalidBusAddress { addr: gba_addr })?;
        let _ = bridge.bus_read16(dst)?;
    }

    let mem = &cpu.state().memory;
    for i in 0..halfwords {
        let src_off = (cpu_addr + i * 2) as usize;
        let lo = mem
            .get(src_off)
            .copied()
            .ok_or(GbaBridgeError::InvalidBusAddress { addr: cpu_addr })?;
        let hi = mem
            .get(src_off + 1)
            .copied()
            .ok_or(GbaBridgeError::InvalidBusAddress { addr: cpu_addr })?;
        let val = u16::from_le_bytes([lo, hi]);
        let dst = gba_addr + i * 2;
        bridge.bus_write16(dst, val)?;
    }
    Ok(())
}

/// Dispatches a 16-bit read across CPU RAM (`0x0000..0xFFFF`) or GBA bus
/// (`MMIO`/`PRAM`/`VRAM`/`OAM`), enforcing `CWE-843` alignment (`addr & 1 == 0`).
///
/// # Errors
///
/// Returns [`GbaBridgeError::UnalignedAccess`] or [`GbaBridgeError::InvalidBusAddress`].
pub fn arm7_bus_read16(
    cpu: &Arm7TdmiSimulator,
    bridge: &GbaHardwareBridge,
    addr: u32,
) -> Result<u16, GbaBridgeError> {
    if addr & 1 != 0 {
        return Err(GbaBridgeError::UnalignedAccess { addr, width: 2 });
    }
    if addr
        .checked_add(2)
        .is_some_and(|e| (e as usize) <= MEMORY_SIZE)
    {
        let idx = addr as usize;
        let mem = &cpu.state().memory;
        let lo = mem
            .get(idx)
            .copied()
            .ok_or(GbaBridgeError::InvalidBusAddress { addr })?;
        let hi = mem
            .get(idx + 1)
            .copied()
            .ok_or(GbaBridgeError::InvalidBusAddress { addr })?;
        return Ok(u16::from_le_bytes([lo, hi]));
    }
    bridge.bus_read16(addr)
}

/// Dispatches a 16-bit write across CPU RAM (`0x0000..0xFFFF`) or GBA bus
/// (`MMIO`/`PRAM`/`VRAM`/`OAM`), enforcing `CWE-843` alignment (`addr & 1 == 0`).
///
/// # Errors
///
/// Returns [`GbaBridgeError::UnalignedAccess`] or [`GbaBridgeError::InvalidBusAddress`].
pub fn arm7_bus_write16(
    cpu: &mut Arm7TdmiSimulator,
    bridge: &mut GbaHardwareBridge,
    addr: u32,
    val: u16,
) -> Result<(), GbaBridgeError> {
    if addr & 1 != 0 {
        return Err(GbaBridgeError::UnalignedAccess { addr, width: 2 });
    }
    if addr
        .checked_add(2)
        .is_some_and(|e| (e as usize) <= MEMORY_SIZE)
    {
        return cpu
            .write_memory(addr, &val.to_le_bytes())
            .map_err(GbaBridgeError::Arm7Execution);
    }
    bridge.bus_write16(addr, val)
}

/// Dispatches a 32-bit read across CPU RAM (`0x0000..0xFFFF`) or GBA bus
/// (`MMIO`/`PRAM`/`VRAM`/`OAM`), enforcing `CWE-843` alignment (`addr & 3 == 0`).
///
/// # Errors
///
/// Returns [`GbaBridgeError::UnalignedAccess`] or [`GbaBridgeError::InvalidBusAddress`].
pub fn arm7_bus_read32(
    cpu: &Arm7TdmiSimulator,
    bridge: &GbaHardwareBridge,
    addr: u32,
) -> Result<u32, GbaBridgeError> {
    if addr & 3 != 0 {
        return Err(GbaBridgeError::UnalignedAccess { addr, width: 4 });
    }
    if addr
        .checked_add(4)
        .is_some_and(|e| (e as usize) <= MEMORY_SIZE)
    {
        let idx = addr as usize;
        let mem = &cpu.state().memory;
        let b0 = mem
            .get(idx)
            .copied()
            .ok_or(GbaBridgeError::InvalidBusAddress { addr })?;
        let b1 = mem
            .get(idx + 1)
            .copied()
            .ok_or(GbaBridgeError::InvalidBusAddress { addr })?;
        let b2 = mem
            .get(idx + 2)
            .copied()
            .ok_or(GbaBridgeError::InvalidBusAddress { addr })?;
        let b3 = mem
            .get(idx + 3)
            .copied()
            .ok_or(GbaBridgeError::InvalidBusAddress { addr })?;
        return Ok(u32::from_le_bytes([b0, b1, b2, b3]));
    }
    bridge.bus_read32(addr)
}

/// Dispatches a 32-bit write across CPU RAM (`0x0000..0xFFFF`) or GBA bus
/// (`MMIO`/`PRAM`/`VRAM`/`OAM`), enforcing `CWE-843` alignment (`addr & 3 == 0`).
///
/// # Errors
///
/// Returns [`GbaBridgeError::UnalignedAccess`] or [`GbaBridgeError::InvalidBusAddress`].
pub fn arm7_bus_write32(
    cpu: &mut Arm7TdmiSimulator,
    bridge: &mut GbaHardwareBridge,
    addr: u32,
    val: u32,
) -> Result<(), GbaBridgeError> {
    if addr & 3 != 0 {
        return Err(GbaBridgeError::UnalignedAccess { addr, width: 4 });
    }
    if addr
        .checked_add(4)
        .is_some_and(|e| (e as usize) <= MEMORY_SIZE)
    {
        return cpu
            .write_memory(addr, &val.to_le_bytes())
            .map_err(GbaBridgeError::Arm7Execution);
    }
    bridge.bus_write32(addr, val)
}
