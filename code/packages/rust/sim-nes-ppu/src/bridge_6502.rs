//! # MOS 6502 CPU ↔ Ricoh 2C02 PPU Bridge (`07j` ↔ `GAME27a`)
//!
//! Connects [`mos6502_simulator::Mos6502Simulator`] to [`Ppu2C02`] without
//! introducing heap allocations into the PPU core (`VER07`):
//!
//! - **MMIO Sync (`$2000`–`$3FFF`):** Routes 6502 memory-mapped register reads
//!   and writes through [`Ppu2C02::ppu_mmio_read_checked`] and
//!   [`Ppu2C02::ppu_mmio_write_checked`].
//! - **OAM DMA (`$4014`):** Copies a 256-byte page from `sim.mem` into PPU OAM
//!   with zero heap allocation and applies authentic `513`/`514` CPU stall cycles.
//! - **Authentic 6502 NMI Dispatch (`$FFFA`/`$FFFB`):** On PPU NMI edge,
//!   pushes `PC` high, `PC` low, and `P` (with `B = 0`, bit 5 = 1) onto stack
//!   page `$0100 + S`, sets `I = 1`, and vectors `PC` through `$FFFA/$FFFB`.

use mos6502_simulator::decode::fetch_decode;
use mos6502_simulator::flags::pack_p;
use mos6502_simulator::opcodes::AddrMode;
use mos6502_simulator::Mos6502Simulator;

use crate::chr::ChrBus;
use crate::ppu::{Ppu2C02, PpuError, PRIMARY_OAM_BYTES};

/// Maximum instructions allowed in a single [`bridge_run_instructions`] call
/// (CWE-400 / CWE-835 bounded execution guard).
pub const MAX_BRIDGE_INSTRUCTIONS: u32 = 100_000;

/// CPU address of the OAM DMA register (`$4014`).
pub const OAM_DMA_ADDR: u16 = 0x4014;

/// 6502 NMI vector low byte address (`$FFFA`).
pub const NMI_VECTOR_LO: u16 = 0xFFFA;

/// 6502 NMI vector high byte address (`$FFFB`).
pub const NMI_VECTOR_HI: u16 = 0xFFFB;

/// Outcome of stepping one 6502 instruction coupled to [`Ppu2C02`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BridgeStepOutcome {
    /// CPU cycles consumed by the instruction (including DMA & NMI cycles).
    pub cpu_cycles: u16,
    /// PPU dots advanced (`cpu_cycles * 3`).
    pub ppu_dots: u32,
    /// OAM DMA stall cycles (`0`, `513`, or `514`).
    pub dma_stall_cycles: u16,
    /// Whether an NMI was dispatched to `$FFFA/$FFFB` after stepping.
    pub nmi_dispatched: bool,
    /// NMI target address if `nmi_dispatched` is true.
    pub nmi_vector: Option<u16>,
}

/// Reads a PPU MMIO register (`$2000`–`$3FFF`) on behalf of the CPU bus.
///
/// Zero heap allocation.
///
/// # Errors
///
/// Returns [`PpuError::InvalidRegisterAddress`] if `addr` is outside `$2000..=$3FFF`.
pub fn bridge_ppu_read(ppu: &mut Ppu2C02, chr: &mut dyn ChrBus, addr: u16) -> Result<u8, PpuError> {
    ppu.ppu_mmio_read_checked(addr, chr)
}

/// Writes a PPU MMIO register (`$2000`–`$3FFF`) on behalf of the CPU bus.
///
/// Zero heap allocation.
///
/// # Errors
///
/// Returns [`PpuError::InvalidRegisterAddress`] if `addr` is outside `$2000..=$3FFF`.
pub fn bridge_ppu_write(
    ppu: &mut Ppu2C02,
    chr: &mut dyn ChrBus,
    addr: u16,
    val: u8,
) -> Result<(), PpuError> {
    ppu.ppu_mmio_write_checked(addr, val, chr)
}

/// Copies a 256-byte page `(page as u16) << 8` from `sim.mem` into `ppu` OAM
/// starting at `ppu.ppu_oam_addr()` (wrapping mod 256), returning the
/// hardware stall cycle count (`513` even / `514` odd).
///
/// Zero heap allocation.
///
/// # Errors
///
/// Propagates [`PpuError`] if OAM transfer validation fails.
pub fn bridge_oam_dma_from_cpu(
    ppu: &mut Ppu2C02,
    sim: &Mos6502Simulator,
    page: u8,
    odd_cpu_cycle: bool,
) -> Result<u16, PpuError> {
    let mut buf = [0u8; PRIMARY_OAM_BYTES];
    let base = (page as usize) << 8;
    for (offset, slot) in buf.iter_mut().enumerate() {
        *slot = sim.mem.read_byte(base + offset);
    }
    ppu.ppu_oam_dma(&buf, odd_cpu_cycle)
}

/// Dispatches a hardware NMI on `sim` through the 6502 vector `$FFFA/$FFFB`:
///
/// 1. Pushes `PC` high byte to `$0100 + S`, decrements `S`.
/// 2. Pushes `PC` low byte to `$0100 + S`, decrements `S`.
/// 3. Pushes `P` with `B = 0` and bit 5 = 1 to `$0100 + S`, decrements `S`.
/// 4. Sets `I = 1` (`sim.flag_i = true`).
/// 5. Loads `PC` from `$FFFA` (low) and `$FFFB` (high).
///
/// Zero heap allocation.
///
/// # Errors
///
/// Returns [`PpuError::CpuBridgeError`] if `sim.halted` is true.
pub fn bridge_trigger_nmi(sim: &mut Mos6502Simulator) -> Result<u16, PpuError> {
    if sim.halted {
        return Err(PpuError::CpuBridgeError {
            reason: "cannot dispatch NMI to halted 6502 CPU",
        });
    }
    let pc_hi = ((sim.pc >> 8) & 0xFF) as u8;
    let pc_lo = (sim.pc & 0xFF) as u8;
    let status = pack_p(
        sim.flag_n, sim.flag_v, false, sim.flag_d, sim.flag_i, sim.flag_z, sim.flag_c,
    );

    sim.mem.write_byte(0x0100 + sim.s as usize, pc_hi);
    sim.s = sim.s.wrapping_sub(1);
    sim.mem.write_byte(0x0100 + sim.s as usize, pc_lo);
    sim.s = sim.s.wrapping_sub(1);
    sim.mem.write_byte(0x0100 + sim.s as usize, status);
    sim.s = sim.s.wrapping_sub(1);

    sim.flag_i = true;
    let vec_lo = sim.mem.read_byte(NMI_VECTOR_LO as usize) as u16;
    let vec_hi = sim.mem.read_byte(NMI_VECTOR_HI as usize) as u16;
    let vector = (vec_hi << 8) | vec_lo;
    sim.pc = vector;
    Ok(vector)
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
    if matches!(mnemonic.as_bytes(), b"JSR") {
        return 6;
    }
    if matches!(mnemonic.as_bytes(), b"RTS" | b"RTI") {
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
        AddrMode::Imp | AddrMode::Acc | AddrMode::Imm => 2,
        AddrMode::Zp => {
            if rmw {
                5
            } else {
                3
            }
        }
        AddrMode::Zpx | AddrMode::Zpy => {
            if rmw {
                6
            } else {
                4
            }
        }
        AddrMode::Abs => {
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
        AddrMode::Rel => 2,
    }
}

/// Steps one 6502 instruction on `sim` synchronized with `ppu`, intercepting
/// `$2000`–`$3FFF` PPU MMIO reads/writes, `$4014` OAM DMA, advancing the PPU
/// by `3` dots per CPU cycle, and dispatching pending NMI edges through
/// `$FFFA/$FFFB`.
///
/// Note: [`Mos6502Simulator::step`] internally allocates a `StepTrace`; use
/// [`Ppu2C02`] core methods and [`bridge_ppu_read`]/[`bridge_ppu_write`]/
/// [`bridge_oam_dma_from_cpu`]/[`bridge_trigger_nmi`] directly when strict
/// zero-allocation execution is required (`VER07`).
///
/// # Errors
///
/// Returns [`PpuError::CpuBridgeError`] if `sim` is halted or executes an
/// illegal opcode, or propagates [`PpuError`] from PPU stepping.
pub fn bridge_step_instruction(
    ppu: &mut Ppu2C02,
    chr: &mut dyn ChrBus,
    sim: &mut Mos6502Simulator,
    total_cpu_cycles: &mut u64,
) -> Result<BridgeStepOutcome, PpuError> {
    if sim.halted {
        return Err(PpuError::CpuBridgeError {
            reason: "CPU is halted",
        });
    }

    let mut peek_pc = sim.pc;
    let decoded = fetch_decode(&sim.mem, &mut peek_pc, sim.x, sim.y).map_err(|_| {
        PpuError::CpuBridgeError {
            reason: "unknown 6502 opcode",
        }
    })?;

    let is_mem_operand = !matches!(
        decoded.mode,
        AddrMode::Imp | AddrMode::Acc | AddrMode::Imm | AddrMode::Rel
    );

    if is_mem_operand && is_memory_read_mnemonic(decoded.mnemonic) {
        if let Some(addr) = decoded.addr {
            if (0x2000..=0x3FFF).contains(&addr) {
                let val = ppu.ppu_mmio_read(addr, chr);
                sim.mem.write_byte(addr as usize, val);
            }
        }
    }

    sim.step().map_err(|_| PpuError::CpuBridgeError {
        reason: "6502 step execution failed",
    })?;

    let mut dma_stall_cycles = 0u16;
    if is_mem_operand && is_memory_write_mnemonic(decoded.mnemonic) {
        if let Some(addr) = decoded.addr {
            if (0x2000..=0x3FFF).contains(&addr) {
                let val = sim.mem.read_byte(addr as usize);
                ppu.ppu_mmio_write(addr, val, chr);
            } else if addr == OAM_DMA_ADDR {
                let page = sim.mem.read_byte(OAM_DMA_ADDR as usize);
                let odd_cycle = (*total_cpu_cycles & 1) != 0;
                dma_stall_cycles = bridge_oam_dma_from_cpu(ppu, sim, page, odd_cycle)?;
            }
        }
    }

    let instr_cycles = base_instruction_cycles(decoded.mode, decoded.mnemonic);
    let mut cpu_cycles = instr_cycles.saturating_add(dma_stall_cycles);
    let mut ppu_dots = (cpu_cycles as u32) * 3;
    ppu.ppu_step_dots(ppu_dots, chr)?;
    *total_cpu_cycles = total_cpu_cycles.saturating_add(cpu_cycles as u64);

    let mut nmi_dispatched = false;
    let mut nmi_vector = None;
    if ppu.ppu_take_nmi() && !sim.halted {
        let vec = bridge_trigger_nmi(sim)?;
        nmi_dispatched = true;
        nmi_vector = Some(vec);
        // Authentic 7-cycle 6502 NMI interrupt sequence
        ppu.ppu_step_dots(21, chr)?;
        cpu_cycles = cpu_cycles.saturating_add(7);
        ppu_dots = ppu_dots.saturating_add(21);
        *total_cpu_cycles = total_cpu_cycles.saturating_add(7);
    }

    Ok(BridgeStepOutcome {
        cpu_cycles,
        ppu_dots,
        dma_stall_cycles,
        nmi_dispatched,
        nmi_vector,
    })
}

/// Runs up to `max_instructions` synchronized CPU+PPU steps (bounded by
/// [`MAX_BRIDGE_INSTRUCTIONS`]), stopping early if `sim.halted` becomes true.
///
/// Returns the number of instructions executed.
///
/// # Errors
///
/// Returns [`PpuError::StepBudgetExceeded`] if `max_instructions > MAX_BRIDGE_INSTRUCTIONS`,
/// or propagates [`PpuError`] from [`bridge_step_instruction`].
pub fn bridge_run_instructions(
    ppu: &mut Ppu2C02,
    chr: &mut dyn ChrBus,
    sim: &mut Mos6502Simulator,
    max_instructions: u32,
    total_cpu_cycles: &mut u64,
) -> Result<u32, PpuError> {
    if max_instructions > MAX_BRIDGE_INSTRUCTIONS {
        return Err(PpuError::StepBudgetExceeded {
            requested: max_instructions,
            max: MAX_BRIDGE_INSTRUCTIONS,
        });
    }
    let mut executed = 0u32;
    while executed < max_instructions && !sim.halted {
        let _ = bridge_step_instruction(ppu, chr, sim, total_cpu_cycles)?;
        executed += 1;
    }
    Ok(executed)
}
