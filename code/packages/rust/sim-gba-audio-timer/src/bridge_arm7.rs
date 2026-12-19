//! Zero-allocation `ARM7TDMI` + GBA PPU + DMA + DirectSound APU + Timer 0–3 bridge (`bridge_arm7`).
//!
//! Combines `GAME29a` (`GbaPpu`, `DmaController`, `InterruptController`) and `GAME29b`
//! (`GbaApu`, `GbaTimers`) over the `Arm7TdmiSimulator` memory space (`0x0000..=0xFFFF`)
//! with strict `CWE-843` alignment enforcement and zero heap allocations in all device,
//! DMA, FIFO refill, mixing, and IRQ-pending hot paths.

use arm7tdmi_simulator::{Arm7TdmiError, Arm7TdmiSimulator, Mode, CPSR_I, CPSR_T, MEMORY_SIZE};
use sim_gba_ppu_dma::dma::{DMA_MMIO_BASE, DMA_MMIO_END};
use sim_gba_ppu_dma::{
    check_alignment, DmaController, DmaRunSummary, DmaStartTiming, GbaError, GbaMemoryBus, GbaPpu,
    InterruptController, PpuStepResult, ARM_IRQ_VECTOR, OAM_BASE, OAM_SIZE, PRAM_BASE, PRAM_SIZE,
    REG_IE, VRAM_BASE, VRAM_SIZE,
};

use crate::apu::{AudioStepSummary, GbaApu};
use crate::timers::GbaTimers;
use crate::types::{
    GbaAudioError, AUDIO_MMIO_BASE, AUDIO_MMIO_END, MAX_SAMPLE_RATE_HZ, MAX_STEP_CYCLES,
    MIN_SAMPLE_RATE_HZ, TIMER_MMIO_BASE, TIMER_MMIO_END,
};

/// Combined summary from stepping GBA PPU, DMA, DirectSound APU, Timers 0–3, and IRQs.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SystemStepSummary {
    /// PPU timing and scanline summary.
    pub ppu: PpuStepResult,
    /// VBlank/HBlank DMA summary.
    pub ppu_dma: DmaRunSummary,
    /// Audio decimation, Timer 0–3 overflows, and Sound FIFO DMA1/DMA2 summary.
    pub audio: AudioStepSummary,
    /// `true` if `(IME & 1) != 0`, `(IE & IF) != 0`, and `CPSR.I == 0`.
    pub irq_pending_for_cpu: bool,
}

/// Combined error returned when stepping both `Arm7TdmiSimulator` and GBA system hardware.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Arm7AudioError {
    /// CPU execution error from `arm7tdmi-simulator`.
    Cpu(Arm7TdmiError),
    /// Device, audio, timer, DMA, or alignment error.
    Audio(GbaAudioError),
}

/// Integrated GBA PPU + DMA + DirectSound APU + Timer 0–3 + IRQ system (`size_of <= 8 KiB`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GbaAudioTimerSystem {
    /// `GAME29a` Picture Processing Unit.
    pub ppu: GbaPpu,
    /// `GAME29a` 4-channel DMA controller.
    pub dma: DmaController,
    /// Interrupt controller (`IE`, `IF`, `IME`).
    pub irqs: InterruptController,
    /// `GAME29b` DirectSound FIFO A/B + Legacy DMG 1–4 APU.
    pub apu: GbaApu,
    /// `GAME29b` Cascading Hardware Timers 0–3.
    pub timers: GbaTimers,
}

impl Default for GbaAudioTimerSystem {
    fn default() -> Self {
        Self::default_32khz()
    }
}

impl GbaAudioTimerSystem {
    /// Creates a new integrated GBA system targeting `sample_rate_hz` (`8_000..=192_000`).
    pub fn new(sample_rate_hz: u32) -> Result<Self, GbaAudioError> {
        let apu = GbaApu::new(sample_rate_hz)?;
        Ok(Self {
            ppu: GbaPpu::new_ppu(),
            dma: DmaController::new(),
            irqs: InterruptController::default(),
            apu,
            timers: GbaTimers::new(),
        })
    }

    /// Creates a new integrated GBA system at the hardware default `32,768 Hz` sample rate.
    pub fn default_32khz() -> Self {
        Self {
            ppu: GbaPpu::new_ppu(),
            dma: DmaController::new(),
            irqs: InterruptController::default(),
            apu: GbaApu::default_32khz(),
            timers: GbaTimers::new(),
        }
    }

    /// Resets all GBA video, audio, timer, DMA, and IRQ hardware in place (zero-alloc).
    pub fn gba_hard_reset(&mut self) {
        self.ppu.gba_hard_reset();
        self.dma.reset();
        self.irqs.reset();
        self.apu.reset();
        self.timers.reset();
    }

    /// Returns `true` if `(IME & 1) != 0`, `(IE & IF) != 0`, and `CPSR.I == 0` (zero-alloc).
    #[inline]
    pub fn bridge_irq_pending(&self, cpu: &Arm7TdmiSimulator) -> bool {
        self.irqs.any_enabled_pending() && (cpu.state().cpsr & CPSR_I) == 0
    }

    /// Acknowledges (`IF &= !mask`) interrupt request bits without allocating.
    #[inline]
    pub fn bridge_ack_irq(&mut self, mask: u16) {
        self.irqs.if_reg &= !mask;
    }

    /// Zero-allocation aligned 16-bit read across CPU RAM, PPU, Audio, DMA, Timers, IRQs, PRAM, VRAM, OAM.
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
        if (AUDIO_MMIO_BASE..=AUDIO_MMIO_END).contains(&addr) {
            return self.apu.read_u16(addr);
        }
        if (DMA_MMIO_BASE..=DMA_MMIO_END).contains(&addr) {
            return self.dma.read_u16(addr);
        }
        if (TIMER_MMIO_BASE..=TIMER_MMIO_END).contains(&addr) {
            return self.timers.read_u16(addr);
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

    /// Zero-allocation aligned 16-bit write across CPU RAM, PPU, Audio/FIFOs, DMA, Timers, IRQs, PRAM, VRAM, OAM.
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
        if (AUDIO_MMIO_BASE..=AUDIO_MMIO_END).contains(&addr) {
            return self.apu.write_u16(addr, value);
        }
        if (DMA_MMIO_BASE..=DMA_MMIO_END).contains(&addr) {
            let saved_dma = self.dma.clone();
            if let Err(err) = self.dma.write_u16(addr, value) {
                self.dma = saved_dma;
                return Err(err);
            }
            let mut bus = Arm7FullDeviceBus {
                ppu: &mut self.ppu,
                apu: &mut self.apu,
                timers: &mut self.timers,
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
        if (TIMER_MMIO_BASE..=TIMER_MMIO_END).contains(&addr) {
            return self.timers.write_u16(addr, value);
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

    /// Zero-allocation aligned 32-bit read across the full GBA system bus.
    pub fn bridge_read_u32(&self, cpu: &Arm7TdmiSimulator, addr: u32) -> Result<u32, GbaError> {
        check_alignment(addr, 4)?;
        let lo = u32::from(self.bridge_read_u16(cpu, addr)?);
        let hi = u32::from(self.bridge_read_u16(cpu, addr + 2)?);
        Ok(lo | (hi << 16))
    }

    /// Zero-allocation aligned 32-bit write across the full GBA system bus (including 32-bit
    /// `FIFO_A` / `FIFO_B`, `TMxCNT`, and `DMA` writes).
    pub fn bridge_write_u32(
        &mut self,
        cpu: &mut Arm7TdmiSimulator,
        addr: u32,
        value: u32,
    ) -> Result<(), GbaError> {
        check_alignment(addr, 4)?;
        if (AUDIO_MMIO_BASE..=AUDIO_MMIO_END).contains(&addr) {
            return self.apu.write_u32(addr, value);
        }
        if (TIMER_MMIO_BASE..=TIMER_MMIO_END).contains(&addr) {
            return self.timers.write_u32(addr, value);
        }
        if (DMA_MMIO_BASE..=DMA_MMIO_END).contains(&addr) {
            let saved_dma = self.dma.clone();
            if let Err(err) = self.dma.write_u32(addr, value) {
                self.dma = saved_dma;
                return Err(err);
            }
            let mut bus = Arm7FullDeviceBus {
                ppu: &mut self.ppu,
                apu: &mut self.apu,
                timers: &mut self.timers,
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

    /// Advances PPU, VBlank/HBlank DMA, Timers 0–3, DirectSound/DMG APU, Sound FIFO DMA1/DMA2
    /// refills, and IRQ flags (`IF` bits `0..=11`) by `cycles` with **zero heap allocations**.
    ///
    /// Safe to execute inside `tests/runtime_capability.rs` Phase B and `tests/microbenchmarks.rs`.
    pub fn bridge_step_devices_and_audio(
        &mut self,
        cpu: &mut Arm7TdmiSimulator,
        cycles: u32,
        out_stereo: &mut [i16],
    ) -> Result<SystemStepSummary, GbaAudioError> {
        if cycles == 0 || cycles > MAX_STEP_CYCLES {
            return Err(GbaAudioError::InvalidStepCycles { cycles });
        }
        if !(MIN_SAMPLE_RATE_HZ..=MAX_SAMPLE_RATE_HZ).contains(&self.apu.sample_rate_hz) {
            return Err(GbaAudioError::InvalidSampleRate {
                rate: self.apu.sample_rate_hz,
            });
        }
        if !out_stereo.len().is_multiple_of(2) {
            return Err(GbaAudioError::InvalidOutputBuffer {
                element_count: out_stereo.len(),
            });
        }

        let ppu_res = self.ppu.step_cycles(cycles)?;
        self.irqs.raise(ppu_res.irq_flags);

        let mut ppu_dma = DmaRunSummary::default();
        if ppu_res.trigger_hblank_dma {
            let mut bus = Arm7FullDeviceBus {
                ppu: &mut self.ppu,
                apu: &mut self.apu,
                timers: &mut self.timers,
                irqs: &mut self.irqs,
                cpu,
            };
            let h_sum = self.dma.trigger_timing(DmaStartTiming::HBlank, &mut bus)?;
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
            let mut bus = Arm7FullDeviceBus {
                ppu: &mut self.ppu,
                apu: &mut self.apu,
                timers: &mut self.timers,
                irqs: &mut self.irqs,
                cpu,
            };
            let v_sum = self.dma.trigger_timing(DmaStartTiming::VBlank, &mut bus)?;
            ppu_dma.channels_run |= v_sum.channels_run;
            ppu_dma.units_transferred = ppu_dma
                .units_transferred
                .saturating_add(v_sum.units_transferred);
            ppu_dma.bytes_transferred = ppu_dma
                .bytes_transferred
                .saturating_add(v_sum.bytes_transferred);
            ppu_dma.irq_flags |= v_sum.irq_flags;
        }
        self.irqs.raise(ppu_dma.irq_flags);

        let mut audio = AudioStepSummary::default();
        let mut remaining = cycles;
        while remaining > 0 {
            let ev = self.apu.step_single_event(
                &mut self.timers,
                remaining,
                out_stereo,
                audio.stereo_frames_written,
            );
            audio.timers.accumulate(ev.timers);
            self.irqs.raise(ev.timers.irq_flags);

            if ev.req_dma1 {
                audio.dma1_refill_requests = audio.dma1_refill_requests.saturating_add(1);
                let mut bus = Arm7FullDeviceBus {
                    ppu: &mut self.ppu,
                    apu: &mut self.apu,
                    timers: &mut self.timers,
                    irqs: &mut self.irqs,
                    cpu,
                };
                let d_sum = self.dma.trigger_sound_fifo_dma(1, &mut bus)?;
                audio.dma_words_transferred = audio
                    .dma_words_transferred
                    .saturating_add(d_sum.units_transferred);
                audio.dma_irq_flags |= d_sum.irq_flags;
                self.irqs.raise(d_sum.irq_flags);
            }
            if ev.req_dma2 {
                audio.dma2_refill_requests = audio.dma2_refill_requests.saturating_add(1);
                let mut bus = Arm7FullDeviceBus {
                    ppu: &mut self.ppu,
                    apu: &mut self.apu,
                    timers: &mut self.timers,
                    irqs: &mut self.irqs,
                    cpu,
                };
                let d_sum = self.dma.trigger_sound_fifo_dma(2, &mut bus)?;
                audio.dma_words_transferred = audio
                    .dma_words_transferred
                    .saturating_add(d_sum.units_transferred);
                audio.dma_irq_flags |= d_sum.irq_flags;
                self.irqs.raise(d_sum.irq_flags);
            }
            if ev.frame_emitted {
                audio.stereo_frames_written += 1;
            }
            remaining -= ev.cycles_consumed;
        }

        let irq_pending_for_cpu = self.bridge_irq_pending(cpu);
        Ok(SystemStepSummary {
            ppu: ppu_res,
            ppu_dma,
            audio,
            irq_pending_for_cpu,
        })
    }

    /// Vectors `cpu` to [`ARM_IRQ_VECTOR`] (`0x0000_0018`) in `Mode::Irq` if an IRQ is enabled,
    /// pending, and `CPSR.I == 0`.
    ///
    /// Note: `Arm7TdmiSimulator::restore` clones `Arm7TdmiState` (64 KiB `Vec<u8>`); do NOT call
    /// inside `tests/runtime_capability.rs` Phase B.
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
        st.cpsr &= !CPSR_T;
        st.registers.pc = ARM_IRQ_VECTOR;
        cpu.restore(st).map_err(|_| GbaError::BusFault {
            address: ARM_IRQ_VECTOR,
        })?;
        Ok(true)
    }

    /// Executes one ARM7TDMI instruction (plus optional IRQ entry) and advances all GBA devices
    /// (PPU, DMA, DirectSound APU, Timers 0–3) by `cycles_per_instr`.
    ///
    /// Note: `Arm7TdmiSimulator::step()` allocates `StepTrace`; do NOT call inside
    /// `tests/runtime_capability.rs` Phase B.
    pub fn bridge_step_cpu_and_devices(
        &mut self,
        cpu: &mut Arm7TdmiSimulator,
        cycles_per_instr: u32,
        out_stereo: &mut [i16],
    ) -> Result<SystemStepSummary, Arm7AudioError> {
        if cycles_per_instr == 0 || cycles_per_instr > MAX_STEP_CYCLES {
            return Err(Arm7AudioError::Audio(GbaAudioError::InvalidStepCycles {
                cycles: cycles_per_instr,
            }));
        }
        if !(MIN_SAMPLE_RATE_HZ..=MAX_SAMPLE_RATE_HZ).contains(&self.apu.sample_rate_hz) {
            return Err(Arm7AudioError::Audio(GbaAudioError::InvalidSampleRate {
                rate: self.apu.sample_rate_hz,
            }));
        }
        if !out_stereo.len().is_multiple_of(2) {
            return Err(Arm7AudioError::Audio(GbaAudioError::InvalidOutputBuffer {
                element_count: out_stereo.len(),
            }));
        }
        let _ = self
            .bridge_vector_irq_if_pending(cpu)
            .map_err(|e| Arm7AudioError::Audio(e.into()))?;
        cpu.step().map_err(Arm7AudioError::Cpu)?;
        self.bridge_step_devices_and_audio(cpu, cycles_per_instr, out_stereo)
            .map_err(Arm7AudioError::Audio)
    }
}

struct Arm7FullDeviceBus<'a> {
    ppu: &'a mut GbaPpu,
    apu: &'a mut GbaApu,
    timers: &'a mut GbaTimers,
    irqs: &'a mut InterruptController,
    cpu: &'a mut Arm7TdmiSimulator,
}

impl GbaMemoryBus for Arm7FullDeviceBus<'_> {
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
        if (AUDIO_MMIO_BASE..=AUDIO_MMIO_END).contains(&addr) {
            return self.apu.read_u16(addr);
        }
        if (TIMER_MMIO_BASE..=TIMER_MMIO_END).contains(&addr) {
            return self.timers.read_u16(addr);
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
        if (AUDIO_MMIO_BASE..=AUDIO_MMIO_END).contains(&addr) {
            return self.apu.write_u16(addr, value);
        }
        if (TIMER_MMIO_BASE..=TIMER_MMIO_END).contains(&addr) {
            return self.timers.write_u16(addr, value);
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
        if (AUDIO_MMIO_BASE..=AUDIO_MMIO_END).contains(&addr) {
            return self.apu.write_u32(addr, value);
        }
        if (TIMER_MMIO_BASE..=TIMER_MMIO_END).contains(&addr) {
            return self.timers.write_u32(addr, value);
        }
        self.write_u16(addr, (value & 0xFFFF) as u16)?;
        self.write_u16(addr + 2, (value >> 16) as u16)
    }
}
