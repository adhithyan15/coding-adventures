//! GBA Audio Processing Unit (`GbaApu`): DirectSound FIFO A/B, Legacy DMG 1–4,
//! `SOUNDCNT_H`/`X`, `SOUNDBIAS` (`0x0400_0088`), zero-alloc stereo mixing, and
//! deterministic integer decimation from `16.78 MHz` (`16_777_216` Hz) to `8_000..=192_000` Hz.

use audio_mixer_realtime::{mix_channels_into, PcmRingBuffer, RealtimeMixerState};
use pcm_audio::{clamp_to_pcm16, PcmAudio, PcmFormat, DEFAULT_FULL_SCALE_VOLTAGE};
use sim_gba_ppu_dma::{check_alignment, DmaController, GbaError, GbaMemoryBus};

use crate::dmg::DmgSoundUnit;
use crate::fifo::DirectSoundFifo;
use crate::timers::{GbaTimers, TimerStepResult};
use crate::types::{
    clamp_soundbias_register, GbaAudioError, AUDIO_MMIO_BASE, AUDIO_MMIO_END,
    DEFAULT_SAMPLE_RATE_HZ, DEFAULT_SOUNDBIAS, GBA_CLOCK_HZ, MAX_SAMPLE_RATE_HZ, MAX_STEP_CYCLES,
    MIN_SAMPLE_RATE_HZ, REG_FIFO_A, REG_FIFO_B, REG_SOUNDBIAS, REG_SOUNDCNT_H, REG_SOUNDCNT_X,
    SOUNDBIAS_MAX,
};

/// Summary returned by [`GbaApu::step_and_decimate_into`] and [`GbaApu::step_with_dma_into`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct AudioStepSummary {
    /// Timer overflow counts and IRQ flags (`IF` bits `3..=6`) from this step.
    pub timers: TimerStepResult,
    /// Number of stereo sample frames `(L, R)` written to caller output buffer (`2 * frames` `i16`s).
    pub stereo_frames_written: usize,
    /// Number of times FIFO A popped on its selected timer and reported depth `<= 16`.
    pub dma1_refill_requests: u32,
    /// Number of times FIFO B popped on its selected timer and reported depth `<= 16`.
    pub dma2_refill_requests: u32,
    /// Total DMA words transferred by `trigger_sound_fifo_dma` (when stepped with DMA).
    pub dma_words_transferred: u32,
    /// DMA IRQ flags (`IRQ_DMA1` / `IRQ_DMA2`) raised during Sound FIFO refills.
    pub dma_irq_flags: u16,
}

/// Outcome of advancing one bounded audio/timer event inside [`GbaApu::step_single_event`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SingleEventOutcome {
    /// CPU cycles consumed by this event (`1..=remaining`).
    pub cycles_consumed: u32,
    /// Timer overflow summary for this event.
    pub timers: TimerStepResult,
    /// Whether FIFO A popped and requested a DMA1 refill (`depth <= 16`).
    pub req_dma1: bool,
    /// Whether FIFO B popped and requested a DMA2 refill (`depth <= 16`).
    pub req_dma2: bool,
    /// Whether one decimated stereo PCM frame was emitted into `out_stereo`.
    pub frame_emitted: bool,
}

/// Complete GBA Sound Controller (`0x0400_0060`–`0x0400_00AF`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GbaApu {
    /// Legacy DMG channels 1–4 + `SOUNDCNT_L` + dual-bank Wave RAM.
    pub dmg: DmgSoundUnit,
    /// DirectSound Channel A 32-byte signed 8-bit PCM circular FIFO (`0x0400_00A0`).
    pub fifo_a: DirectSoundFifo,
    /// DirectSound Channel B 32-byte signed 8-bit PCM circular FIFO (`0x0400_00A4`).
    pub fifo_b: DirectSoundFifo,
    /// `SOUNDCNT_H` (`0x0400_0082`): DirectSound control & DMG volume ratio.
    pub soundcnt_h: u16,
    /// `SOUNDCNT_X` bit 7 master sound enable.
    pub master_enabled: bool,
    /// `SOUNDBIAS` (`0x0400_0088`), bias clamped to `0..=0x03FF` + resolution bits `14..=15`.
    pub soundbias: u16,
    /// Validated stereo output sample rate in Hz (`8_000..=192_000`).
    pub sample_rate_hz: u32,
    /// Bresenham integer decimation phase accumulator (`0..GBA_CLOCK_HZ`).
    sample_phase_accum: u64,
    /// Cycle-weighted left channel accumulator for anti-aliased decimation.
    decim_acc_left: i64,
    /// Cycle-weighted right channel accumulator for anti-aliased decimation.
    decim_acc_right: i64,
    /// Cycle count accumulated into `decim_acc_left`/`decim_acc_right`.
    decim_acc_cycles: u64,
}

impl Default for GbaApu {
    fn default() -> Self {
        Self::default_32khz()
    }
}

impl GbaApu {
    /// Creates a new GBA APU targeting `sample_rate_hz` (`8_000..=192_000`).
    pub const fn new(sample_rate_hz: u32) -> Result<Self, GbaAudioError> {
        if sample_rate_hz < MIN_SAMPLE_RATE_HZ || sample_rate_hz > MAX_SAMPLE_RATE_HZ {
            return Err(GbaAudioError::InvalidSampleRate {
                rate: sample_rate_hz,
            });
        }
        Ok(Self {
            dmg: DmgSoundUnit::new(),
            fifo_a: DirectSoundFifo::new(),
            fifo_b: DirectSoundFifo::new(),
            soundcnt_h: 0,
            master_enabled: false,
            soundbias: DEFAULT_SOUNDBIAS,
            sample_rate_hz,
            sample_phase_accum: 0,
            decim_acc_left: 0,
            decim_acc_right: 0,
            decim_acc_cycles: 0,
        })
    }

    /// Creates a new GBA APU at the hardware default `32,768 Hz` sample rate.
    pub const fn default_32khz() -> Self {
        Self {
            dmg: DmgSoundUnit::new(),
            fifo_a: DirectSoundFifo::new(),
            fifo_b: DirectSoundFifo::new(),
            soundcnt_h: 0,
            master_enabled: false,
            soundbias: DEFAULT_SOUNDBIAS,
            sample_rate_hz: DEFAULT_SAMPLE_RATE_HZ,
            sample_phase_accum: 0,
            decim_acc_left: 0,
            decim_acc_right: 0,
            decim_acc_cycles: 0,
        }
    }

    /// Updates the validated stereo output sample rate (`8_000..=192_000` Hz), atomic on `Err`.
    pub fn set_sample_rate_hz(&mut self, sample_rate_hz: u32) -> Result<(), GbaAudioError> {
        if !(MIN_SAMPLE_RATE_HZ..=MAX_SAMPLE_RATE_HZ).contains(&sample_rate_hz) {
            return Err(GbaAudioError::InvalidSampleRate {
                rate: sample_rate_hz,
            });
        }
        self.sample_rate_hz = sample_rate_hz;
        self.sample_phase_accum = 0;
        self.decim_acc_left = 0;
        self.decim_acc_right = 0;
        self.decim_acc_cycles = 0;
        Ok(())
    }

    /// Resets the APU, FIFOs, DMG channels, and decimation state in place (zero-alloc).
    pub fn reset(&mut self) {
        self.dmg.hard_reset();
        self.fifo_a.reset();
        self.fifo_b.reset();
        self.soundcnt_h = 0;
        self.master_enabled = false;
        self.soundbias = DEFAULT_SOUNDBIAS;
        self.sample_phase_accum = 0;
        self.decim_acc_left = 0;
        self.decim_acc_right = 0;
        self.decim_acc_cycles = 0;
    }

    /// Returns the 10-bit `SOUNDBIAS` level clamped to `0..=0x03FF`.
    #[inline]
    pub const fn soundbias_level(&self) -> u16 {
        let lvl = self.soundbias & SOUNDBIAS_MAX;
        if lvl > SOUNDBIAS_MAX {
            SOUNDBIAS_MAX
        } else {
            lvl
        }
    }

    /// Returns the timer index (`0` or `1`) selected for DirectSound FIFO A (`SOUNDCNT_H` bit 10).
    #[inline]
    pub const fn fifo_a_timer(&self) -> usize {
        ((self.soundcnt_h >> 10) & 1) as usize
    }

    /// Returns the timer index (`0` or `1`) selected for DirectSound FIFO B (`SOUNDCNT_H` bit 14).
    #[inline]
    pub const fn fifo_b_timer(&self) -> usize {
        ((self.soundcnt_h >> 14) & 1) as usize
    }

    /// Returns `true` if DirectSound A is routed to Left or Right output.
    #[inline]
    pub const fn fifo_a_enabled(&self) -> bool {
        (self.soundcnt_h & (0x3 << 8)) != 0
    }

    /// Returns `true` if DirectSound B is routed to Left or Right output.
    #[inline]
    pub const fn fifo_b_enabled(&self) -> bool {
        (self.soundcnt_h & (0x3 << 12)) != 0
    }

    /// Reads an aligned 16-bit audio MMIO register (`0x0400_0060..=0x0400_00AE`).
    pub fn read_u16(&self, addr: u32) -> Result<u16, GbaError> {
        check_alignment(addr, 2)?;
        if !(AUDIO_MMIO_BASE..=AUDIO_MMIO_END).contains(&addr) {
            return Err(GbaError::BusFault { address: addr });
        }
        match addr {
            REG_SOUNDCNT_H => Ok(self.soundcnt_h & 0x770F),
            REG_SOUNDCNT_X => {
                let master = if self.master_enabled { 1 << 7 } else { 0 };
                Ok(master | self.dmg.status_bits())
            }
            REG_SOUNDBIAS => Ok(self.soundbias),
            // Write-only FIFOs and unused gaps read 0.
            0x0400_0086 | 0x0400_008A..=0x0400_008E | REG_FIFO_A..=0x0400_00AE => Ok(0),
            _ => self.dmg.read_u16(addr),
        }
    }

    /// Writes an aligned 16-bit audio MMIO or FIFO register (`CWE-843` enforced).
    pub fn write_u16(&mut self, addr: u32, value: u16) -> Result<(), GbaError> {
        check_alignment(addr, 2)?;
        if !(AUDIO_MMIO_BASE..=AUDIO_MMIO_END).contains(&addr) {
            return Err(GbaError::BusFault { address: addr });
        }
        match addr {
            REG_SOUNDCNT_H => {
                if (value & (1 << 11)) != 0 {
                    self.fifo_a.clear_queue();
                }
                if (value & (1 << 15)) != 0 {
                    self.fifo_b.clear_queue();
                }
                self.soundcnt_h = value & 0x770F;
                Ok(())
            }
            REG_SOUNDCNT_X => {
                let next_master = (value & (1 << 7)) != 0;
                if self.master_enabled && !next_master {
                    self.dmg.power_off_dmg();
                }
                self.master_enabled = next_master;
                Ok(())
            }
            REG_SOUNDBIAS => {
                self.soundbias = clamp_soundbias_register(value);
                Ok(())
            }
            REG_FIFO_A | 0x0400_00A2 => {
                self.fifo_a.push_halfword_mmio(value);
                Ok(())
            }
            REG_FIFO_B | 0x0400_00A6 => {
                self.fifo_b.push_halfword_mmio(value);
                Ok(())
            }
            0x0400_0086 | 0x0400_008A..=0x0400_008E | 0x0400_00A8..=0x0400_00AE => Ok(()),
            _ => self.dmg.write_u16(addr, value, self.master_enabled),
        }
    }

    /// Reads an aligned 32-bit audio MMIO register (`CWE-843` enforced).
    pub fn read_u32(&self, addr: u32) -> Result<u32, GbaError> {
        check_alignment(addr, 4)?;
        let lo = u32::from(self.read_u16(addr)?);
        let hi = u32::from(self.read_u16(addr + 2)?);
        Ok(lo | (hi << 16))
    }

    /// Writes an aligned 32-bit audio MMIO or DirectSound FIFO register (`CWE-843` enforced).
    pub fn write_u32(&mut self, addr: u32, value: u32) -> Result<(), GbaError> {
        check_alignment(addr, 4)?;
        if !(AUDIO_MMIO_BASE..=AUDIO_MMIO_END).contains(&addr) {
            return Err(GbaError::BusFault { address: addr });
        }
        match addr {
            REG_FIFO_A => {
                self.fifo_a.push_word_mmio(value);
                Ok(())
            }
            REG_FIFO_B => {
                self.fifo_b.push_word_mmio(value);
                Ok(())
            }
            _ => {
                self.write_u16(addr, (value & 0xFFFF) as u16)?;
                self.write_u16(addr + 2, (value >> 16) as u16)
            }
        }
    }

    /// Processes a single overflow of Timer `0` or Timer `1`, popping selected DirectSound FIFOs
    /// and returning `(request_dma1_fifo_a, request_dma2_fifo_b)` when depth `<= 16`.
    pub fn on_timer_overflow(&mut self, timer_idx: usize) -> (bool, bool) {
        if !self.master_enabled || timer_idx > 1 {
            return (false, false);
        }
        let req_a = if self.fifo_a_enabled() && self.fifo_a_timer() == timer_idx {
            let (_sample, needs_dma) = self.fifo_a.pop_on_timer_overflow();
            needs_dma
        } else {
            false
        };
        let req_b = if self.fifo_b_enabled() && self.fifo_b_timer() == timer_idx {
            let (_sample, needs_dma) = self.fifo_b.pop_on_timer_overflow();
            needs_dma
        } else {
            false
        };
        (req_a, req_b)
    }

    /// Computes instantaneous pre-bias raw mixed stereo pair `(left, right)` in integer domain.
    pub fn mix_raw_stereo(&self) -> (i32, i32) {
        if !self.master_enabled {
            return (0, 0);
        }
        let (dmg_l, dmg_r) = self.dmg.mix_stereo();
        // SOUNDCNT_H bits 0..=1: DMG volume (0=25%, 1=50%, 2=100%, 3=muted).
        let (dmg_scaled_l, dmg_scaled_r) = match self.soundcnt_h & 0x3 {
            0 => (dmg_l / 16, dmg_r / 16),
            1 => (dmg_l / 8, dmg_r / 8),
            2 => (dmg_l / 4, dmg_r / 4),
            _ => (0, 0),
        };

        let mut ds_l = 0_i32;
        let mut ds_r = 0_i32;

        // DirectSound A: bit 2 = volume (0=50%, 1=100%), bit 8 = Right, bit 9 = Left.
        let sample_a = i32::from(self.fifo_a.latched_sample);
        let scaled_a = if (self.soundcnt_h & (1 << 2)) != 0 {
            sample_a * 2
        } else {
            sample_a
        };
        if (self.soundcnt_h & (1 << 9)) != 0 {
            ds_l += scaled_a;
        }
        if (self.soundcnt_h & (1 << 8)) != 0 {
            ds_r += scaled_a;
        }

        // DirectSound B: bit 3 = volume (0=50%, 1=100%), bit 12 = Right, bit 13 = Left.
        let sample_b = i32::from(self.fifo_b.latched_sample);
        let scaled_b = if (self.soundcnt_h & (1 << 3)) != 0 {
            sample_b * 2
        } else {
            sample_b
        };
        if (self.soundcnt_h & (1 << 13)) != 0 {
            ds_l += scaled_b;
        }
        if (self.soundcnt_h & (1 << 12)) != 0 {
            ds_r += scaled_b;
        }

        (dmg_scaled_l + ds_l, dmg_scaled_r + ds_r)
    }

    /// Applies `SOUNDBIAS` (`0..=0x03FF` clamp) and scales raw stereo sum to signed 16-bit PCM.
    #[inline]
    pub fn apply_soundbias_pcm16(&self, raw_l: i32, raw_r: i32) -> (i16, i16) {
        if !self.master_enabled {
            return (0, 0);
        }
        let bias = i32::from(self.soundbias_level());
        let biased_l = (raw_l + bias).clamp(0, i32::from(SOUNDBIAS_MAX));
        let biased_r = (raw_r + bias).clamp(0, i32::from(SOUNDBIAS_MAX));
        let pcm_l = clamp_to_pcm16(i64::from(biased_l - bias) * 64);
        let pcm_r = clamp_to_pcm16(i64::from(biased_r - bias) * 64);
        (pcm_l, pcm_r)
    }

    /// Computes instantaneous `SOUNDBIAS`-clamped stereo PCM16 sample `(left, right)`.
    #[inline]
    pub fn mix_instant_stereo(&self) -> (i16, i16) {
        let (raw_l, raw_r) = self.mix_raw_stereo();
        self.apply_soundbias_pcm16(raw_l, raw_r)
    }

    /// Advances `timers` and `self` by one bounded event chunk (`<= remaining`), writing at most
    /// one decimated stereo frame into `out_stereo` if a sample boundary is reached.
    ///
    /// Returning after each timer overflow lets callers (`step_with_dma_into` and `bridge_arm7`)
    /// execute `DmaController::trigger_sound_fifo_dma` immediately against `self.fifo_a`/`fifo_b`
    /// with zero heap allocations.
    pub fn step_single_event(
        &mut self,
        timers: &mut GbaTimers,
        remaining: u32,
        out_stereo: &mut [i16],
        frames_written: usize,
    ) -> SingleEventOutcome {
        let next_sample = self.cycles_until_next_sample();
        let step = match timers.cycles_to_next_overflow() {
            Some(t_ovf) => remaining.min(next_sample).min(t_ovf),
            None => remaining.min(next_sample),
        };

        let (inst_l, inst_r) = self.mix_raw_stereo();
        self.decim_acc_left = self
            .decim_acc_left
            .saturating_add(i64::from(inst_l).saturating_mul(i64::from(step)));
        self.decim_acc_right = self
            .decim_acc_right
            .saturating_add(i64::from(inst_r).saturating_mul(i64::from(step)));
        self.decim_acc_cycles = self.decim_acc_cycles.saturating_add(u64::from(step));

        self.dmg.advance_cycles(step);
        let t_ev = timers.advance_bounded_event(step);

        let mut req_dma1 = false;
        let mut req_dma2 = false;
        for (t_idx, &overflows) in t_ev.overflow_counts.iter().enumerate().take(2) {
            if overflows > 0 {
                let (a, b) = self.on_timer_overflow(t_idx);
                req_dma1 |= a;
                req_dma2 |= b;
            }
        }

        let mut frame_emitted = false;
        let clock = u64::from(GBA_CLOCK_HZ);
        let rate = u64::from(
            self.sample_rate_hz
                .clamp(MIN_SAMPLE_RATE_HZ, MAX_SAMPLE_RATE_HZ),
        );
        self.sample_phase_accum += u64::from(step) * rate;
        if self.sample_phase_accum >= clock {
            self.sample_phase_accum -= clock;
            let denom = self.decim_acc_cycles.max(1) as i64;
            let avg_l = (self.decim_acc_left / denom) as i32;
            let avg_r = (self.decim_acc_right / denom) as i32;
            self.decim_acc_left = 0;
            self.decim_acc_right = 0;
            self.decim_acc_cycles = 0;

            let max_frames = out_stereo.len() / 2;
            if frames_written < max_frames {
                let (pcm_l, pcm_r) = self.apply_soundbias_pcm16(avg_l, avg_r);
                let idx = frames_written * 2;
                out_stereo[idx] = pcm_l;
                out_stereo[idx + 1] = pcm_r;
                frame_emitted = true;
            }
        }

        SingleEventOutcome {
            cycles_consumed: step,
            timers: t_ev,
            req_dma1,
            req_dma2,
            frame_emitted,
        }
    }

    /// Advances `timers` and `self` by `cycles` (`1..=MAX_STEP_CYCLES`), deterministically
    /// decimating 16.78 MHz stereo audio into caller-owned interleaved `out_stereo` (`[L, R, ...]`).
    ///
    /// Executes with **zero heap allocations** (`max_alloc_bytes: Some(0)`) and is atomic on `Err`.
    pub fn step_and_decimate_into(
        &mut self,
        timers: &mut GbaTimers,
        cycles: u32,
        out_stereo: &mut [i16],
    ) -> Result<AudioStepSummary, GbaAudioError> {
        self.validate_step_args(cycles, out_stereo)?;
        let mut summary = AudioStepSummary::default();
        let mut remaining = cycles;
        while remaining > 0 {
            let ev = self.step_single_event(
                timers,
                remaining,
                out_stereo,
                summary.stereo_frames_written,
            );
            summary.timers.accumulate(ev.timers);
            if ev.req_dma1 {
                summary.dma1_refill_requests = summary.dma1_refill_requests.saturating_add(1);
            }
            if ev.req_dma2 {
                summary.dma2_refill_requests = summary.dma2_refill_requests.saturating_add(1);
            }
            if ev.frame_emitted {
                summary.stereo_frames_written += 1;
            }
            remaining -= ev.cycles_consumed;
        }
        Ok(summary)
    }

    /// Advances `timers`, `self`, and fires `GAME29a`'s [`DmaController::trigger_sound_fifo_dma`]
    /// hook on `DMA1`/`DMA2` whenever FIFO A/B depth drops to `<= 16` bytes on timer tick.
    ///
    /// Writes to `0x0400_00A0` (`FIFO_A`) and `0x0400_00A4` (`FIFO_B`) performed by `DMA1`/`DMA2`
    /// refill `self.fifo_a` and `self.fifo_b` directly; all source reads and any other addresses
    /// delegate to `bus` with **zero heap allocations**.
    pub fn step_with_dma_into(
        &mut self,
        timers: &mut GbaTimers,
        dma: &mut DmaController,
        bus: &mut dyn GbaMemoryBus,
        cycles: u32,
        out_stereo: &mut [i16],
    ) -> Result<AudioStepSummary, GbaAudioError> {
        self.validate_step_args(cycles, out_stereo)?;
        let mut summary = AudioStepSummary::default();
        let mut remaining = cycles;
        while remaining > 0 {
            let ev = self.step_single_event(
                timers,
                remaining,
                out_stereo,
                summary.stereo_frames_written,
            );
            summary.timers.accumulate(ev.timers);
            if ev.req_dma1 {
                summary.dma1_refill_requests = summary.dma1_refill_requests.saturating_add(1);
                let mut redirect = SoundFifoRedirectBus {
                    inner: bus,
                    fifo_a: &mut self.fifo_a,
                    fifo_b: &mut self.fifo_b,
                };
                let d_sum = dma.trigger_sound_fifo_dma(1, &mut redirect)?;
                summary.dma_words_transferred = summary
                    .dma_words_transferred
                    .saturating_add(d_sum.units_transferred);
                summary.dma_irq_flags |= d_sum.irq_flags;
            }
            if ev.req_dma2 {
                summary.dma2_refill_requests = summary.dma2_refill_requests.saturating_add(1);
                let mut redirect = SoundFifoRedirectBus {
                    inner: bus,
                    fifo_a: &mut self.fifo_a,
                    fifo_b: &mut self.fifo_b,
                };
                let d_sum = dma.trigger_sound_fifo_dma(2, &mut redirect)?;
                summary.dma_words_transferred = summary
                    .dma_words_transferred
                    .saturating_add(d_sum.units_transferred);
                summary.dma_irq_flags |= d_sum.irq_flags;
            }
            if ev.frame_emitted {
                summary.stereo_frames_written += 1;
            }
            remaining -= ev.cycles_consumed;
        }
        Ok(summary)
    }

    /// Steps `timers` + `self` by `cycles` and pushes decimated stereo PCM into caller-owned
    /// `audio_mixer_realtime::PcmRingBuffer` left/right channels with **zero heap allocations**.
    pub fn push_stereo_to_ring_buffers<const N: usize>(
        &mut self,
        timers: &mut GbaTimers,
        cycles: u32,
        left_ring: &mut PcmRingBuffer<N>,
        right_ring: &mut PcmRingBuffer<N>,
    ) -> Result<AudioStepSummary, GbaAudioError> {
        if cycles == 0 || cycles > MAX_STEP_CYCLES {
            return Err(GbaAudioError::InvalidStepCycles { cycles });
        }
        if !(MIN_SAMPLE_RATE_HZ..=MAX_SAMPLE_RATE_HZ).contains(&self.sample_rate_hz) {
            return Err(GbaAudioError::InvalidSampleRate {
                rate: self.sample_rate_hz,
            });
        }
        let mut scratch = [0_i16; 128];
        let mut total = AudioStepSummary::default();
        let mut remaining = cycles;
        while remaining > 0 {
            let chunk = remaining.min(4_096);
            let sub = self.step_and_decimate_into(timers, chunk, &mut scratch)?;
            total.timers.accumulate(sub.timers);
            total.dma1_refill_requests = total
                .dma1_refill_requests
                .saturating_add(sub.dma1_refill_requests);
            total.dma2_refill_requests = total
                .dma2_refill_requests
                .saturating_add(sub.dma2_refill_requests);
            for frame_idx in 0..sub.stereo_frames_written {
                let l = scratch[frame_idx * 2];
                let r = scratch[frame_idx * 2 + 1];
                let _ = left_ring.push(l);
                let _ = right_ring.push(r);
            }
            total.stereo_frames_written = total
                .stereo_frames_written
                .saturating_add(sub.stereo_frames_written);
            remaining -= chunk;
        }
        Ok(total)
    }

    /// Exports interleaved stereo PCM16 samples into a [`pcm_audio::PcmAudio`] container.
    pub fn export_stereo_pcm_audio(
        interleaved_stereo: &[i16],
        sample_rate_hz: u32,
    ) -> Result<PcmAudio, GbaAudioError> {
        if !(MIN_SAMPLE_RATE_HZ..=MAX_SAMPLE_RATE_HZ).contains(&sample_rate_hz) {
            return Err(GbaAudioError::InvalidSampleRate {
                rate: sample_rate_hz,
            });
        }
        if !interleaved_stereo.len().is_multiple_of(2) {
            return Err(GbaAudioError::InvalidOutputBuffer {
                element_count: interleaved_stereo.len(),
            });
        }
        let format = PcmFormat::new(f64::from(sample_rate_hz), 2, 16, DEFAULT_FULL_SCALE_VOLTAGE)
            .map_err(|_| GbaAudioError::InvalidSampleRate {
            rate: sample_rate_hz,
        })?;
        PcmAudio::from_i16(interleaved_stereo.to_vec(), format, 0.0).map_err(|_| {
            GbaAudioError::InvalidOutputBuffer {
                element_count: interleaved_stereo.len(),
            }
        })
    }

    /// Zero-alloc bridge into [`audio_mixer_realtime::mix_channels_into`] for combining GBA
    /// audio channels with external real-time mixer voices.
    pub fn mix_with_realtime_mixer(
        state: &mut RealtimeMixerState,
        sources: &[&[i16]],
        out_mono: &mut [i16],
    ) -> Result<usize, GbaAudioError> {
        mix_channels_into(state, sources, out_mono).map_err(|_| GbaAudioError::InvalidSampleRate {
            rate: state.sample_rate_hz,
        })
    }

    fn validate_step_args(&self, cycles: u32, out_stereo: &[i16]) -> Result<(), GbaAudioError> {
        if cycles == 0 || cycles > MAX_STEP_CYCLES {
            return Err(GbaAudioError::InvalidStepCycles { cycles });
        }
        if !(MIN_SAMPLE_RATE_HZ..=MAX_SAMPLE_RATE_HZ).contains(&self.sample_rate_hz) {
            return Err(GbaAudioError::InvalidSampleRate {
                rate: self.sample_rate_hz,
            });
        }
        if !out_stereo.len().is_multiple_of(2) {
            return Err(GbaAudioError::InvalidOutputBuffer {
                element_count: out_stereo.len(),
            });
        }
        Ok(())
    }

    fn cycles_until_next_sample(&self) -> u32 {
        let clock = u64::from(GBA_CLOCK_HZ);
        let rate = u64::from(
            self.sample_rate_hz
                .clamp(MIN_SAMPLE_RATE_HZ, MAX_SAMPLE_RATE_HZ),
        );
        let deficit = clock.saturating_sub(self.sample_phase_accum);
        let cycles = deficit.div_ceil(rate);
        cycles.clamp(1, u64::from(u32::MAX)) as u32
    }
}

struct SoundFifoRedirectBus<'a> {
    inner: &'a mut dyn GbaMemoryBus,
    fifo_a: &'a mut DirectSoundFifo,
    fifo_b: &'a mut DirectSoundFifo,
}

impl GbaMemoryBus for SoundFifoRedirectBus<'_> {
    fn read_u16(&mut self, addr: u32) -> Result<u16, GbaError> {
        self.inner.read_u16(addr)
    }

    fn write_u16(&mut self, addr: u32, value: u16) -> Result<(), GbaError> {
        check_alignment(addr, 2)?;
        match addr {
            REG_FIFO_A | 0x0400_00A2 => {
                self.fifo_a.push_halfword_mmio(value);
                Ok(())
            }
            REG_FIFO_B | 0x0400_00A6 => {
                self.fifo_b.push_halfword_mmio(value);
                Ok(())
            }
            _ => self.inner.write_u16(addr, value),
        }
    }

    fn read_u32(&mut self, addr: u32) -> Result<u32, GbaError> {
        self.inner.read_u32(addr)
    }

    fn write_u32(&mut self, addr: u32, value: u32) -> Result<(), GbaError> {
        check_alignment(addr, 4)?;
        match addr {
            REG_FIFO_A => {
                self.fifo_a.push_word_mmio(value);
                Ok(())
            }
            REG_FIFO_B => {
                self.fifo_b.push_word_mmio(value);
                Ok(())
            }
            _ => self.inner.write_u32(addr, value),
        }
    }
}
