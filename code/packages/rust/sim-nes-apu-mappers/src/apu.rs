//! # Ricoh 2A03 NES Audio Processing Unit (`$4000`–`$4017`)
//!
//! Cycle-accurate pure-Rust simulation of the NTSC Ricoh 2A03 APU clocked at
//! `1,789,773 Hz` (`1.789773 MHz`), featuring:
//!
//! - **Pulse 1 & Pulse 2 (`$4000`–`$4007`):** 4 duty waveforms (`12.5%`, `25%`,
//!   `50%`, `75%`), 11-bit divider, 32-entry length counter, volume envelope,
//!   and sweep unit implementing the hardware **Pulse 1 one's-complement** vs
//!   **Pulse 2 two's-complement** negate quirk and `< 8` / `> 0x7FF` muting.
//! - **Triangle (`$4008`–`$400B`):** 32-step triangle DAC (`15..=0`, `0..=15`),
//!   7-bit linear counter with reload/control flag, and length counter.
//! - **Noise (`$400C`–`$400F`):** 15-bit LFSR seeded to `1` (never `0`), mode
//!   bit selecting bit-1 (32,767-step) vs bit-6 (93-step metallic loop),
//!   16-entry NTSC period table, envelope, and length counter.
//! - **DMC (`$4010`–`$4013`):** 16-entry NTSC rate table, 7-bit DAC (`0..=127`
//!   clamped `±2`), sample address `$C000 + A*64` wrapping `$FFFF -> $8000`,
//!   length `L*16 + 1`, loop + IRQ flags, and caller-supplied bounded
//!   [`DmcMemoryReader`] returning DMA stall cycles.
//! - **Status (`$4015`) & Frame Counter (`$4017`):** 4-step (60 Hz + IRQ) and
//!   5-step (48 Hz, immediate quarter+half clock, no IRQ) modes.
//! - **Zero-Alloc Deterministic Downsampler:** Integer Bresenham phase
//!   accumulator downsampling `1.789773 MHz` directly into caller-owned
//!   `&mut [f32]` / `&mut [i16]` buffers with **0 heap allocations**.

use crate::error::NesApuMapperError;
use crate::mixer::{mix_2a03_nonlinear, quantize_f32_to_i16, validate_sample_rate, DcBlocker};

/// NTSC Ricoh 2A03 CPU/APU master clock frequency in Hz (`1.789773 MHz`).
pub const NTSC_CPU_CLOCK_HZ: u32 = 1_789_773;

/// Maximum CPU cycles allowed in a single [`Apu2A03::apu_step_cycles`] or
/// render call (CWE-400 / CWE-835 bounded execution guard).
pub const MAX_APU_STEP_CYCLES: u32 = 1_000_000;

/// Default PCM sample rate in Hz (`44,100 Hz`).
pub const DEFAULT_APU_SAMPLE_RATE_HZ: u32 = 44_100;

/// 32-entry hardware length counter reload table (`$4003`/`$4007`/`$400B`/`$400F`).
pub const LENGTH_TABLE: [u8; 32] = [
    10, 254, 20, 2, 40, 4, 80, 6, 160, 8, 60, 10, 14, 12, 26, 14, 12, 16, 24, 18, 48, 20, 96, 22,
    192, 24, 72, 26, 16, 28, 32, 30,
];

/// Four hardware pulse duty-cycle waveforms (`12.5%`, `25%`, `50%`, `75%`).
pub const PULSE_DUTY_TABLE: [[u8; 8]; 4] = [
    [0, 1, 0, 0, 0, 0, 0, 0], // 12.5%
    [0, 1, 1, 0, 0, 0, 0, 0], // 25.0%
    [0, 1, 1, 1, 1, 0, 0, 0], // 50.0%
    [1, 0, 0, 1, 1, 1, 1, 1], // 75.0% (inverted 25%)
];

/// 32-step triangle DAC waveform (`15..=0`, `0..=15`).
pub const TRIANGLE_SEQUENCE: [u8; 32] = [
    15, 14, 13, 12, 11, 10, 9, 8, 7, 6, 5, 4, 3, 2, 1, 0, 0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12,
    13, 14, 15,
];

/// 16-entry NTSC noise timer period table in CPU cycles.
pub const NOISE_PERIOD_TABLE: [u16; 16] = [
    4, 8, 16, 32, 64, 96, 128, 160, 202, 254, 380, 508, 762, 1016, 2034, 4068,
];

/// 16-entry NTSC DMC rate table in CPU cycles per output bit.
pub const DMC_RATE_TABLE: [u16; 16] = [
    428, 380, 340, 320, 286, 254, 226, 214, 190, 160, 142, 128, 106, 84, 72, 54,
];

/// CPU cycle thresholds for the 4-step NTSC frame sequencer (60 Hz).
const FRAME_STEP_CYCLES_4: [u32; 4] = [3_729, 7_457, 11_186, 14_915];

/// CPU cycle thresholds for the 5-step NTSC frame sequencer (48 Hz).
const FRAME_STEP_CYCLES_5: [u32; 5] = [3_729, 7_457, 11_186, 14_915, 18_641];

/// Validates a CPU cycle step budget against [`MAX_APU_STEP_CYCLES`].
///
/// # Errors
///
/// Returns [`NesApuMapperError::StepBudgetExceeded`] if `cycles > MAX_APU_STEP_CYCLES`.
pub const fn validate_apu_step_budget(cycles: u32) -> Result<bool, NesApuMapperError> {
    if cycles <= MAX_APU_STEP_CYCLES {
        Ok(true)
    } else {
        Err(NesApuMapperError::StepBudgetExceeded {
            requested: cycles,
            max: MAX_APU_STEP_CYCLES,
        })
    }
}

/// Computes the initial DMC sample address `$C000 + (reg_val * 64)`.
pub const fn compute_dmc_sample_addr(reg_val: u8) -> u16 {
    0xC000u16.wrapping_add((reg_val as u16) << 6)
}

/// Advances a DMC DMA sample address by 1 byte, wrapping `$FFFF -> $8000`
/// per Ricoh 2A03 hardware.
///
/// # Errors
///
/// Always returns `Ok(next_addr)`; typed with [`Result`] to align with the
/// formal Warrant specification `advance_dmc_address`.
pub const fn advance_dmc_address(addr: u16) -> Result<u16, NesApuMapperError> {
    if addr == 0xFFFF {
        Ok(0x8000)
    } else {
        Ok(addr + 1)
    }
}

/// Advances an explicit APU frame counter step index in 4-step (`0..4`) or
/// 5-step (`0..5`) mode, matching `step_frame_counter_mode` in
/// `code/specs/sim-nes-apu-mappers.warrant`.
///
/// # Errors
///
/// Returns [`NesApuMapperError::InvalidFrameCounterStep`] if `step` is out of range.
pub const fn step_frame_counter_mode(
    step: u8,
    five_step_mode: bool,
) -> Result<u8, NesApuMapperError> {
    if five_step_mode {
        if step >= 5 {
            Err(NesApuMapperError::InvalidFrameCounterStep { step })
        } else if step == 4 {
            Ok(0)
        } else {
            Ok(step + 1)
        }
    } else if step >= 4 {
        Err(NesApuMapperError::InvalidFrameCounterStep { step })
    } else if step == 3 {
        Ok(0)
    } else {
        Ok(step + 1)
    }
}

/// Caller-supplied bounded memory reader for Ricoh 2A03 DMC DMA sample fetches
/// across CPU addresses `$8000`–`$FFFF`.
pub trait DmcMemoryReader {
    /// Reads one byte from 6502 CPU address `addr` (typically `$8000`–`$FFFF`).
    fn read_dmc_byte(&mut self, addr: u16) -> u8;
}

/// Zero-alloc silent DMC reader returning `0x00` for every address.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct NullDmcReader;

impl DmcMemoryReader for NullDmcReader {
    fn read_dmc_byte(&mut self, _addr: u16) -> u8 {
        0
    }
}

/// Zero-alloc bounded DMC memory reader backed by a caller-owned slice mapped
/// from `$8000` (with safe modulo indexing so `$8000..=$FFFF` never reads OOB).
#[derive(Clone, Copy, Debug)]
pub struct SliceDmcReader<'a> {
    data: &'a [u8],
    base_addr: u16,
}

impl<'a> SliceDmcReader<'a> {
    /// Creates a bounded slice reader starting at `base_addr` (e.g. `0x8000` or `0xC000`).
    pub const fn new(data: &'a [u8], base_addr: u16) -> Self {
        Self { data, base_addr }
    }
}

impl DmcMemoryReader for SliceDmcReader<'_> {
    fn read_dmc_byte(&mut self, addr: u16) -> u8 {
        if self.data.is_empty() {
            return 0;
        }
        let offset = addr.wrapping_sub(self.base_addr) as usize;
        self.data[offset % self.data.len()]
    }
}

/// Zero-alloc closure wrapper implementing [`DmcMemoryReader`].
pub struct ClosureDmcReader<F>(pub F);

impl<F> DmcMemoryReader for ClosureDmcReader<F>
where
    F: FnMut(u16) -> u8,
{
    fn read_dmc_byte(&mut self, addr: u16) -> u8 {
        (self.0)(addr)
    }
}

/// Ricoh 2A03 Pulse channel (Pulse 1 or Pulse 2).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PulseChannel {
    /// True for Pulse 1 (one's-complement sweep negate), false for Pulse 2 (two's-complement).
    pub is_pulse1: bool,
    /// Duty waveform selector (`0..=3`).
    pub duty: u8,
    /// Current index within the 8-step duty table (`0..=7`).
    pub duty_pos: u8,
    /// 11-bit hardware timer period (`0..=0x7FF`).
    pub timer_period: u16,
    /// Current timer countdown.
    pub timer_value: u16,
    /// Length counter (`0` silences the channel).
    pub length_counter: u8,
    /// Length counter halt / envelope loop flag.
    pub length_halt: bool,
    /// Channel enable bit from `$4015`.
    pub enabled: bool,
    /// Constant volume flag (`$4000/$4004` bit 4).
    pub constant_volume: bool,
    /// Constant volume or envelope divider period (`0..=15`).
    pub volume_or_period: u8,
    /// Envelope restart flag set on `$4003`/`$4007` writes.
    pub env_start: bool,
    /// Current envelope divider countdown.
    pub env_divider: u8,
    /// Current envelope decay level (`0..=15`).
    pub env_decay: u8,
    /// Sweep enable flag (`$4001/$4005` bit 7).
    pub sweep_enabled: bool,
    /// Sweep divider period (`0..=7`).
    pub sweep_period: u8,
    /// Sweep negate flag (`$4001/$4005` bit 3).
    pub sweep_negate: bool,
    /// Sweep right-shift count (`0..=7`).
    pub sweep_shift: u8,
    /// Sweep divider countdown.
    pub sweep_divider: u8,
    /// Sweep reload flag set on `$4001`/`$4005` writes.
    pub sweep_reload: bool,
}

impl PulseChannel {
    /// Creates a powered-on Pulse channel (`is_pulse1` selects the sweep negate quirk).
    pub const fn new(is_pulse1: bool) -> Self {
        Self {
            is_pulse1,
            duty: 0,
            duty_pos: 0,
            timer_period: 0,
            timer_value: 0,
            length_counter: 0,
            length_halt: false,
            enabled: false,
            constant_volume: false,
            volume_or_period: 0,
            env_start: false,
            env_divider: 0,
            env_decay: 0,
            sweep_enabled: false,
            sweep_period: 0,
            sweep_negate: false,
            sweep_shift: 0,
            sweep_divider: 0,
            sweep_reload: false,
        }
    }

    /// Computes the hardware sweep target period, preserving the authentic
    /// **Pulse 1 one's-complement (`-delta - 1`)** vs **Pulse 2 two's-complement (`-delta`)**
    /// negate quirk.
    pub const fn sweep_target_period(&self) -> i32 {
        let change = (self.timer_period >> self.sweep_shift) as i32;
        let current = self.timer_period as i32;
        if self.sweep_negate {
            if self.is_pulse1 {
                current - change - 1
            } else {
                current - change
            }
        } else {
            current + change
        }
    }

    /// Returns `true` when the sweep unit mutes this channel (`period < 8` or `target > 0x7FF`).
    pub const fn is_sweep_muted(&self) -> bool {
        self.timer_period < 8 || self.sweep_target_period() > 0x07FF
    }

    /// Clocks the pulse timer (called every APU cycle = 2 CPU cycles).
    fn clock_timer(&mut self) {
        if self.timer_value == 0 {
            self.timer_value = self.timer_period;
            self.duty_pos = (self.duty_pos + 1) & 0x07;
        } else {
            self.timer_value -= 1;
        }
    }

    /// Clocks the volume envelope (called on quarter-frame ticks).
    fn clock_envelope(&mut self) {
        if self.env_start {
            self.env_start = false;
            self.env_decay = 15;
            self.env_divider = self.volume_or_period;
        } else if self.env_divider == 0 {
            self.env_divider = self.volume_or_period;
            if self.env_decay > 0 {
                self.env_decay -= 1;
            } else if self.length_halt {
                self.env_decay = 15;
            }
        } else {
            self.env_divider -= 1;
        }
    }

    /// Clocks the length counter and sweep unit (called on half-frame ticks).
    fn clock_length_and_sweep(&mut self) {
        if !self.length_halt && self.length_counter > 0 {
            self.length_counter -= 1;
        }
        let target = self.sweep_target_period();
        let muted = self.timer_period < 8 || target > 0x07FF;
        if self.sweep_divider == 0 && self.sweep_enabled && self.sweep_shift != 0 && !muted {
            self.timer_period = if target < 0 { 0 } else { target as u16 };
        }
        if self.sweep_divider == 0 || self.sweep_reload {
            self.sweep_divider = self.sweep_period;
            self.sweep_reload = false;
        } else {
            self.sweep_divider -= 1;
        }
    }

    /// Returns the instantaneous DAC output in `0..=15`.
    pub const fn output(&self) -> u8 {
        if !self.enabled || self.length_counter == 0 || self.is_sweep_muted() {
            return 0;
        }
        if PULSE_DUTY_TABLE[(self.duty & 0x03) as usize][(self.duty_pos & 0x07) as usize] == 0 {
            return 0;
        }
        if self.constant_volume {
            self.volume_or_period & 0x0F
        } else {
            self.env_decay & 0x0F
        }
    }
}

/// Ricoh 2A03 Triangle channel (`$4008`–`$400B`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TriangleChannel {
    /// Linear counter control / length counter halt flag (`$4008` bit 7).
    pub control_flag: bool,
    /// 7-bit linear counter reload value (`$4008` bits `0..=6`).
    pub linear_reload_value: u8,
    /// Current 7-bit linear counter value.
    pub linear_counter: u8,
    /// Reload flag set by `$400B` writes.
    pub linear_reload_flag: bool,
    /// 11-bit timer period.
    pub timer_period: u16,
    /// Current timer countdown.
    pub timer_value: u16,
    /// Current index into [`TRIANGLE_SEQUENCE`] (`0..=31`).
    pub seq_pos: u8,
    /// Length counter.
    pub length_counter: u8,
    /// Channel enable flag from `$4015`.
    pub enabled: bool,
}

impl Default for TriangleChannel {
    fn default() -> Self {
        Self::new()
    }
}

impl TriangleChannel {
    /// Creates a powered-on Triangle channel.
    pub const fn new() -> Self {
        Self {
            control_flag: false,
            linear_reload_value: 0,
            linear_counter: 0,
            linear_reload_flag: false,
            timer_period: 0,
            timer_value: 0,
            seq_pos: 0,
            length_counter: 0,
            enabled: false,
        }
    }

    /// Clocks the triangle timer (every CPU cycle).
    fn clock_timer(&mut self) {
        if self.timer_value == 0 {
            self.timer_value = self.timer_period;
            if self.length_counter > 0 && self.linear_counter > 0 {
                self.seq_pos = (self.seq_pos + 1) & 31;
            }
        } else {
            self.timer_value -= 1;
        }
    }

    /// Clocks the linear counter (on quarter-frame ticks).
    fn clock_linear_counter(&mut self) {
        if self.linear_reload_flag {
            self.linear_counter = self.linear_reload_value;
        } else if self.linear_counter > 0 {
            self.linear_counter -= 1;
        }
        if !self.control_flag {
            self.linear_reload_flag = false;
        }
    }

    /// Clocks the length counter (on half-frame ticks).
    fn clock_length(&mut self) {
        if !self.control_flag && self.length_counter > 0 {
            self.length_counter -= 1;
        }
    }

    /// Returns the instantaneous 4-bit DAC output in `0..=15`.
    pub const fn output(&self) -> u8 {
        if !self.enabled || self.length_counter == 0 || self.linear_counter == 0 {
            0
        } else {
            TRIANGLE_SEQUENCE[(self.seq_pos & 31) as usize]
        }
    }
}

/// Ricoh 2A03 Noise channel (`$400C`–`$400F`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NoiseChannel {
    /// Length halt / envelope loop flag (`$400C` bit 5).
    pub length_halt: bool,
    /// Constant volume flag (`$400C` bit 4).
    pub constant_volume: bool,
    /// Constant volume or envelope period (`0..=15`).
    pub volume_or_period: u8,
    /// Envelope restart flag.
    pub env_start: bool,
    /// Envelope divider countdown.
    pub env_divider: u8,
    /// Envelope decay level (`0..=15`).
    pub env_decay: u8,
    /// Short-loop mode flag (`false` = bit-1 / 32,767-step, `true` = bit-6 / 93-step).
    pub mode: bool,
    /// Period lookup index (`0..=15`).
    pub period_index: u8,
    /// Current timer countdown.
    pub timer_value: u16,
    /// 15-bit LFSR seeded to `1` (never `0`).
    pub lfsr: u16,
    /// Length counter.
    pub length_counter: u8,
    /// Channel enable flag from `$4015`.
    pub enabled: bool,
}

impl Default for NoiseChannel {
    fn default() -> Self {
        Self::new()
    }
}

impl NoiseChannel {
    /// Creates a powered-on Noise channel with its 15-bit LFSR seeded to `1`.
    pub const fn new() -> Self {
        Self {
            length_halt: false,
            constant_volume: false,
            volume_or_period: 0,
            env_start: false,
            env_divider: 0,
            env_decay: 0,
            mode: false,
            period_index: 0,
            timer_value: NOISE_PERIOD_TABLE[0],
            lfsr: 1,
            length_counter: 0,
            enabled: false,
        }
    }

    /// Clocks the noise timer and shifts the 15-bit LFSR when it expires.
    fn clock_timer(&mut self) {
        if self.timer_value == 0 {
            self.timer_value = NOISE_PERIOD_TABLE[(self.period_index & 0x0F) as usize];
            if (self.lfsr & 0x7FFF) == 0 {
                self.lfsr = 1;
            }
            let tap = if self.mode { 6 } else { 1 };
            let feedback = (self.lfsr ^ (self.lfsr >> tap)) & 0x0001;
            self.lfsr = ((self.lfsr >> 1) | (feedback << 14)) & 0x7FFF;
        } else {
            self.timer_value -= 1;
        }
    }

    /// Clocks the volume envelope (quarter-frame).
    fn clock_envelope(&mut self) {
        if self.env_start {
            self.env_start = false;
            self.env_decay = 15;
            self.env_divider = self.volume_or_period;
        } else if self.env_divider == 0 {
            self.env_divider = self.volume_or_period;
            if self.env_decay > 0 {
                self.env_decay -= 1;
            } else if self.length_halt {
                self.env_decay = 15;
            }
        } else {
            self.env_divider -= 1;
        }
    }

    /// Clocks the length counter (half-frame).
    fn clock_length(&mut self) {
        if !self.length_halt && self.length_counter > 0 {
            self.length_counter -= 1;
        }
    }

    /// Returns the instantaneous 4-bit DAC output in `0..=15`.
    pub const fn output(&self) -> u8 {
        if !self.enabled || self.length_counter == 0 || (self.lfsr & 0x0001) != 0 {
            return 0;
        }
        if self.constant_volume {
            self.volume_or_period & 0x0F
        } else {
            self.env_decay & 0x0F
        }
    }
}

/// Ricoh 2A03 Delta Modulation Channel (`$4010`–`$4013`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DmcChannel {
    /// IRQ enable flag (`$4010` bit 7).
    pub irq_enable: bool,
    /// Sample loop flag (`$4010` bit 6).
    pub loop_flag: bool,
    /// NTSC rate table index (`0..=15`).
    pub rate_index: u8,
    /// Current rate timer countdown.
    pub timer_value: u16,
    /// 7-bit DAC level (`0..=127`).
    pub dac_level: u8,
    /// Raw `$4012` sample address register (`$C000 + A*64`).
    pub sample_addr_reg: u8,
    /// Raw `$4013` sample length register (`L*16 + 1`).
    pub sample_len_reg: u8,
    /// Current 16-bit DMA fetch cursor (`$8000..=$FFFF`).
    pub current_addr: u16,
    /// Remaining sample bytes in the active playback pass.
    pub bytes_remaining: u16,
    /// 1-byte DMA sample buffer awaiting load into the shift register.
    pub sample_buffer: Option<u8>,
    /// 8-bit delta shift register.
    pub shift_register: u8,
    /// Remaining bits in `shift_register` (`1..=8`).
    pub bits_remaining: u8,
    /// True when no sample byte was available at the last 8-bit reload.
    pub silence_flag: bool,
    /// Latched DMC IRQ flag.
    pub dmc_irq: bool,
    /// Cumulative CPU stall cycles incurred by DMC DMA fetches.
    pub dma_stall_cycles_total: u64,
}

impl Default for DmcChannel {
    fn default() -> Self {
        Self::new()
    }
}

impl DmcChannel {
    /// Creates a powered-on DMC channel.
    pub const fn new() -> Self {
        Self {
            irq_enable: false,
            loop_flag: false,
            rate_index: 0,
            timer_value: DMC_RATE_TABLE[0],
            dac_level: 0,
            sample_addr_reg: 0,
            sample_len_reg: 0,
            current_addr: 0xC000,
            bytes_remaining: 0,
            sample_buffer: None,
            shift_register: 0,
            bits_remaining: 8,
            silence_flag: true,
            dmc_irq: false,
            dma_stall_cycles_total: 0,
        }
    }

    fn restart_sample(&mut self) {
        self.current_addr = compute_dmc_sample_addr(self.sample_addr_reg);
        self.bytes_remaining = (self.sample_len_reg as u16) * 16 + 1;
    }

    /// Performs a bounded DMA sample fetch if the 1-byte sample buffer is empty
    /// and `bytes_remaining > 0`, returning the CPU stall cycles (`0` or `4`).
    fn fill_sample_buffer_if_needed(&mut self, reader: &mut dyn DmcMemoryReader) -> u16 {
        if self.sample_buffer.is_some() || self.bytes_remaining == 0 {
            return 0;
        }
        let byte = reader.read_dmc_byte(self.current_addr);
        self.sample_buffer = Some(byte);
        self.current_addr = if self.current_addr == 0xFFFF {
            0x8000
        } else {
            self.current_addr + 1
        };
        self.bytes_remaining -= 1;
        self.dma_stall_cycles_total = self.dma_stall_cycles_total.saturating_add(4);
        if self.bytes_remaining == 0 {
            if self.loop_flag {
                self.restart_sample();
            } else if self.irq_enable {
                self.dmc_irq = true;
            }
        }
        4
    }

    /// Clocks the DMC output unit by 1 CPU cycle and returns any DMA stall cycles.
    fn clock_cycle(&mut self, reader: &mut dyn DmcMemoryReader) -> u16 {
        let stall = self.fill_sample_buffer_if_needed(reader);
        if self.timer_value == 0 {
            self.timer_value = DMC_RATE_TABLE[(self.rate_index & 0x0F) as usize];
            if !self.silence_flag {
                if (self.shift_register & 0x01) != 0 {
                    if self.dac_level <= 125 {
                        self.dac_level += 2;
                    }
                } else if self.dac_level >= 2 {
                    self.dac_level -= 2;
                }
            }
            self.shift_register >>= 1;
            if self.bits_remaining <= 1 {
                self.bits_remaining = 8;
                if let Some(next_byte) = self.sample_buffer.take() {
                    self.shift_register = next_byte;
                    self.silence_flag = false;
                } else {
                    self.silence_flag = true;
                }
            } else {
                self.bits_remaining -= 1;
            }
        } else {
            self.timer_value -= 1;
        }
        stall
    }

    /// Returns the instantaneous 7-bit DAC level (`0..=127`).
    pub const fn output(&self) -> u8 {
        self.dac_level & 0x7F
    }
}

/// Telemetry returned by [`Apu2A03::apu_step_cycles`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ApuStepReport {
    /// CPU cycles executed.
    pub cpu_cycles_executed: u32,
    /// DMA stall cycles incurred by DMC fetches during this step.
    pub dmc_dma_stall_cycles: u32,
    /// Whether either Frame IRQ or DMC IRQ is pending at the end of the step.
    pub irq_pending: bool,
    /// Instantaneous `$4015` status flags (non-mutating snapshot).
    pub status_bits: u8,
}

/// Telemetry returned by [`Apu2A03::apu_render_f32`] and [`Apu2A03::apu_render_i16`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ApuRenderReport {
    /// CPU cycles executed.
    pub cpu_cycles_executed: u32,
    /// Number of downsampled audio samples written into the caller slice.
    pub samples_written: usize,
    /// DMA stall cycles incurred by DMC fetches during rendering.
    pub dmc_dma_stall_cycles: u32,
    /// Whether either Frame IRQ or DMC IRQ is pending after rendering.
    pub irq_pending: bool,
}

/// Cycle-accurate Ricoh 2A03 NES Audio Processing Unit simulator (`$4000`–`$4017`).
#[derive(Clone, Debug, PartialEq)]
pub struct Apu2A03 {
    pulse1: PulseChannel,
    pulse2: PulseChannel,
    triangle: TriangleChannel,
    noise: NoiseChannel,
    dmc: DmcChannel,

    frame_five_step: bool,
    frame_irq_inhibit: bool,
    frame_irq: bool,
    frame_cycle: u32,
    frame_step: u8,
    total_cpu_cycles: u64,

    sample_rate_hz: u32,
    phase_acc: u64,
    bucket_sum: f64,
    bucket_count: u32,
    dc_blocker: DcBlocker,
}

impl Default for Apu2A03 {
    fn default() -> Self {
        Self {
            pulse1: PulseChannel::new(true),
            pulse2: PulseChannel::new(false),
            triangle: TriangleChannel::new(),
            noise: NoiseChannel::new(),
            dmc: DmcChannel::new(),
            frame_five_step: false,
            frame_irq_inhibit: false,
            frame_irq: false,
            frame_cycle: 0,
            frame_step: 0,
            total_cpu_cycles: 0,
            sample_rate_hz: DEFAULT_APU_SAMPLE_RATE_HZ,
            phase_acc: 0,
            bucket_sum: 0.0,
            bucket_count: 0,
            dc_blocker: DcBlocker::new(),
        }
    }
}

impl Apu2A03 {
    /// Creates a powered-on Ricoh 2A03 APU configured for `sample_rate_hz`
    /// (`8_000..=192_000` Hz).
    ///
    /// # Errors
    ///
    /// Returns [`NesApuMapperError::InvalidSampleRate`] if `sample_rate_hz` is
    /// outside `8_000..=192_000` Hz.
    pub fn new_apu(sample_rate_hz: u32) -> Result<Self, NesApuMapperError> {
        validate_sample_rate(sample_rate_hz)?;
        Ok(Self {
            sample_rate_hz,
            ..Self::default()
        })
    }

    /// Performs a soft console reset (disables `$4015`, clears `frame_irq`, keeps sample rate).
    pub fn apu_reset(&mut self) {
        self.write_status(0x00);
        self.frame_irq = false;
        self.frame_cycle = 0;
        self.frame_step = 0;
        self.phase_acc = 0;
        self.bucket_sum = 0.0;
        self.bucket_count = 0;
        self.dc_blocker.reset();
    }

    /// Performs a full power-on hard reset while preserving configured `sample_rate_hz`.
    pub fn apu_hard_reset(&mut self) {
        let rate = self.sample_rate_hz;
        *self = Self {
            sample_rate_hz: rate,
            ..Self::default()
        };
    }

    /// Returns the configured output sample rate in Hz.
    pub const fn sample_rate_hz(&self) -> u32 {
        self.sample_rate_hz
    }

    /// Updates the output sample rate after validating `8_000..=192_000` Hz.
    ///
    /// # Errors
    ///
    /// Returns [`NesApuMapperError::InvalidSampleRate`] if invalid (preserving prior rate).
    pub fn set_sample_rate_hz(&mut self, sample_rate_hz: u32) -> Result<(), NesApuMapperError> {
        validate_sample_rate(sample_rate_hz)?;
        self.sample_rate_hz = sample_rate_hz;
        self.phase_acc = 0;
        self.bucket_sum = 0.0;
        self.bucket_count = 0;
        Ok(())
    }

    /// Returns a read-only reference to Pulse 1.
    pub const fn pulse1(&self) -> &PulseChannel {
        &self.pulse1
    }

    /// Returns a read-only reference to Pulse 2.
    pub const fn pulse2(&self) -> &PulseChannel {
        &self.pulse2
    }

    /// Returns a read-only reference to the Triangle channel.
    pub const fn triangle(&self) -> &TriangleChannel {
        &self.triangle
    }

    /// Returns a read-only reference to the Noise channel.
    pub const fn noise(&self) -> &NoiseChannel {
        &self.noise
    }

    /// Returns a read-only reference to the DMC channel.
    pub const fn dmc(&self) -> &DmcChannel {
        &self.dmc
    }

    /// Returns whether the Frame Counter IRQ is asserted.
    pub const fn frame_irq(&self) -> bool {
        self.frame_irq
    }

    /// Returns whether the DMC IRQ is asserted.
    pub const fn dmc_irq(&self) -> bool {
        self.dmc.dmc_irq
    }

    /// Returns whether either Frame IRQ or DMC IRQ is currently pending.
    pub const fn apu_irq_pending(&self) -> bool {
        self.frame_irq || self.dmc.dmc_irq
    }

    /// Returns the current 5-step frame mode flag (`$4017` bit 7).
    pub const fn frame_five_step(&self) -> bool {
        self.frame_five_step
    }

    /// Returns the current frame step index (`0..4` or `0..5`).
    pub const fn frame_step(&self) -> u8 {
        self.frame_step
    }

    /// Returns total CPU cycles clocked into the APU.
    pub const fn total_cpu_cycles(&self) -> u64 {
        self.total_cpu_cycles
    }

    /// Non-mutating snapshot of `$4015` status flags.
    pub const fn peek_status(&self) -> u8 {
        let mut s = 0u8;
        if self.pulse1.length_counter > 0 {
            s |= 0x01;
        }
        if self.pulse2.length_counter > 0 {
            s |= 0x02;
        }
        if self.triangle.length_counter > 0 {
            s |= 0x04;
        }
        if self.noise.length_counter > 0 {
            s |= 0x08;
        }
        if self.dmc.bytes_remaining > 0 {
            s |= 0x10;
        }
        if self.frame_irq {
            s |= 0x40;
        }
        if self.dmc.dmc_irq {
            s |= 0x80;
        }
        s
    }

    /// Returns the raw non-linear unipolar 2A03 DAC output (`[0.0, 1.0]`).
    pub fn instantaneous_mix_f32(&self) -> f32 {
        mix_2a03_nonlinear(
            self.pulse1.output(),
            self.pulse2.output(),
            self.triangle.output(),
            self.noise.output(),
            self.dmc.output(),
        )
    }

    /// Reads an APU MMIO register (`$4000`–`$4017`). Reading `$4015` clears
    /// `frame_irq` (while leaving `dmc_irq` intact).
    pub fn apu_mmio_read(&mut self, addr: u16) -> u8 {
        if addr == 0x4015 {
            let status = self.peek_status();
            self.frame_irq = false;
            status
        } else {
            0
        }
    }

    /// Checked APU MMIO read requiring `addr` to lie within `$4000..=$4017`.
    ///
    /// # Errors
    ///
    /// Returns [`NesApuMapperError::InvalidRegisterAddress`] if outside `$4000..=$4017`.
    pub fn apu_mmio_read_checked(&mut self, addr: u16) -> Result<u8, NesApuMapperError> {
        if !(0x4000..=0x4017).contains(&addr) {
            return Err(NesApuMapperError::InvalidRegisterAddress { addr });
        }
        Ok(self.apu_mmio_read(addr))
    }

    /// Writes a byte to an APU MMIO register (`$4000`–`$4017`).
    ///
    /// Zero heap allocation.
    pub fn apu_mmio_write(&mut self, addr: u16, val: u8) {
        match addr {
            0x4000 => Self::write_pulse_ctrl(&mut self.pulse1, val),
            0x4001 => Self::write_pulse_sweep(&mut self.pulse1, val),
            0x4002 => Self::write_pulse_timer_lo(&mut self.pulse1, val),
            0x4003 => Self::write_pulse_timer_hi(&mut self.pulse1, val),

            0x4004 => Self::write_pulse_ctrl(&mut self.pulse2, val),
            0x4005 => Self::write_pulse_sweep(&mut self.pulse2, val),
            0x4006 => Self::write_pulse_timer_lo(&mut self.pulse2, val),
            0x4007 => Self::write_pulse_timer_hi(&mut self.pulse2, val),

            0x4008 => {
                self.triangle.control_flag = (val & 0x80) != 0;
                self.triangle.linear_reload_value = val & 0x7F;
            }
            0x400A => {
                self.triangle.timer_period = (self.triangle.timer_period & 0x0700) | (val as u16);
            }
            0x400B => {
                self.triangle.timer_period =
                    (self.triangle.timer_period & 0x00FF) | (((val & 0x07) as u16) << 8);
                if self.triangle.enabled {
                    self.triangle.length_counter = LENGTH_TABLE[((val >> 3) & 0x1F) as usize];
                }
                self.triangle.linear_reload_flag = true;
            }

            0x400C => {
                self.noise.length_halt = (val & 0x20) != 0;
                self.noise.constant_volume = (val & 0x10) != 0;
                self.noise.volume_or_period = val & 0x0F;
            }
            0x400E => {
                self.noise.mode = (val & 0x80) != 0;
                self.noise.period_index = val & 0x0F;
            }
            0x400F => {
                if self.noise.enabled {
                    self.noise.length_counter = LENGTH_TABLE[((val >> 3) & 0x1F) as usize];
                }
                self.noise.env_start = true;
            }

            0x4010 => {
                self.dmc.irq_enable = (val & 0x80) != 0;
                if !self.dmc.irq_enable {
                    self.dmc.dmc_irq = false;
                }
                self.dmc.loop_flag = (val & 0x40) != 0;
                self.dmc.rate_index = val & 0x0F;
            }
            0x4011 => {
                self.dmc.dac_level = val & 0x7F;
            }
            0x4012 => {
                self.dmc.sample_addr_reg = val;
            }
            0x4013 => {
                self.dmc.sample_len_reg = val;
            }

            0x4015 => self.write_status(val),
            0x4017 => self.write_frame_counter(val),
            _ => {}
        }
    }

    /// Checked APU MMIO write requiring `addr` to lie within `$4000..=$4017`.
    ///
    /// # Errors
    ///
    /// Returns [`NesApuMapperError::InvalidRegisterAddress`] if outside `$4000..=$4017`.
    pub fn apu_mmio_write_checked(&mut self, addr: u16, val: u8) -> Result<(), NesApuMapperError> {
        if !(0x4000..=0x4017).contains(&addr) {
            return Err(NesApuMapperError::InvalidRegisterAddress { addr });
        }
        self.apu_mmio_write(addr, val);
        Ok(())
    }

    /// Advances the APU by `cycles` CPU cycles (bounded by [`MAX_APU_STEP_CYCLES`])
    /// without generating downsampled PCM buffers.
    ///
    /// Zero heap allocation.
    ///
    /// # Errors
    ///
    /// Returns [`NesApuMapperError::StepBudgetExceeded`] if `cycles > MAX_APU_STEP_CYCLES`.
    pub fn apu_step_cycles(
        &mut self,
        cycles: u32,
        reader: &mut dyn DmcMemoryReader,
    ) -> Result<ApuStepReport, NesApuMapperError> {
        validate_apu_step_budget(cycles)?;
        let mut stall_total = 0u32;
        for _ in 0..cycles {
            stall_total = stall_total.saturating_add(self.step_single_cpu_cycle(reader) as u32);
        }
        Ok(ApuStepReport {
            cpu_cycles_executed: cycles,
            dmc_dma_stall_cycles: stall_total,
            irq_pending: self.apu_irq_pending(),
            status_bits: self.peek_status(),
        })
    }

    /// Computes the exact number of output samples [`Apu2A03::apu_render_f32`] /
    /// [`Apu2A03::apu_render_i16`] will emit for `cycles` CPU cycles at the
    /// configured sample rate.
    pub fn projected_sample_count(&self, cycles: u32) -> Result<usize, NesApuMapperError> {
        validate_apu_step_budget(cycles)?;
        validate_sample_rate(self.sample_rate_hz)?;
        let inc = (cycles as u64)
            .checked_mul(self.sample_rate_hz as u64)
            .ok_or(NesApuMapperError::ArithmeticOverflow {
                context: "projected_sample_count multiply",
            })?;
        let total =
            self.phase_acc
                .checked_add(inc)
                .ok_or(NesApuMapperError::ArithmeticOverflow {
                    context: "projected_sample_count add",
                })?;
        Ok((total / (NTSC_CPU_CLOCK_HZ as u64)) as usize)
    }

    /// Advances the APU by `cycles` CPU cycles and downsamples bipolar finite
    /// `f32` audio into caller-owned `out` with **zero heap allocation**.
    ///
    /// Validates `cycles`, `sample_rate_hz`, and `out.len() >= projected`
    /// **before** mutating APU state or `out`.
    ///
    /// # Errors
    ///
    /// Returns [`NesApuMapperError::StepBudgetExceeded`],
    /// [`NesApuMapperError::InvalidSampleRate`], or
    /// [`NesApuMapperError::BufferTooSmall`] atomically without mutating state.
    pub fn apu_render_f32(
        &mut self,
        cycles: u32,
        reader: &mut dyn DmcMemoryReader,
        out: &mut [f32],
    ) -> Result<ApuRenderReport, NesApuMapperError> {
        let needed = self.projected_sample_count(cycles)?;
        if out.len() < needed {
            return Err(NesApuMapperError::BufferTooSmall {
                required: needed,
                actual: out.len(),
            });
        }
        let mut written = 0usize;
        let mut stall_total = 0u32;
        for _ in 0..cycles {
            stall_total = stall_total.saturating_add(self.step_single_cpu_cycle(reader) as u32);
            self.bucket_sum += self.instantaneous_mix_f32() as f64;
            self.bucket_count += 1;
            self.phase_acc += self.sample_rate_hz as u64;
            if self.phase_acc >= NTSC_CPU_CLOCK_HZ as u64 {
                self.phase_acc -= NTSC_CPU_CLOCK_HZ as u64;
                let avg = if self.bucket_count > 0 {
                    (self.bucket_sum / (self.bucket_count as f64)) as f32
                } else {
                    0.0
                };
                self.bucket_sum = 0.0;
                self.bucket_count = 0;
                let centered = self.dc_blocker.process(avg);
                if written < out.len() {
                    out[written] = centered;
                    written += 1;
                }
            }
        }
        Ok(ApuRenderReport {
            cpu_cycles_executed: cycles,
            samples_written: written,
            dmc_dma_stall_cycles: stall_total,
            irq_pending: self.apu_irq_pending(),
        })
    }

    /// Advances the APU by `cycles` CPU cycles and downsamples signed 16-bit
    /// PCM audio into caller-owned `out` with **zero heap allocation**.
    ///
    /// Validates `cycles`, `sample_rate_hz`, and `out.len() >= projected`
    /// **before** mutating APU state or `out`.
    ///
    /// # Errors
    ///
    /// Returns [`NesApuMapperError::StepBudgetExceeded`],
    /// [`NesApuMapperError::InvalidSampleRate`], or
    /// [`NesApuMapperError::BufferTooSmall`] atomically without mutating state.
    pub fn apu_render_i16(
        &mut self,
        cycles: u32,
        reader: &mut dyn DmcMemoryReader,
        out: &mut [i16],
    ) -> Result<ApuRenderReport, NesApuMapperError> {
        let needed = self.projected_sample_count(cycles)?;
        if out.len() < needed {
            return Err(NesApuMapperError::BufferTooSmall {
                required: needed,
                actual: out.len(),
            });
        }
        let mut written = 0usize;
        let mut stall_total = 0u32;
        for _ in 0..cycles {
            stall_total = stall_total.saturating_add(self.step_single_cpu_cycle(reader) as u32);
            self.bucket_sum += self.instantaneous_mix_f32() as f64;
            self.bucket_count += 1;
            self.phase_acc += self.sample_rate_hz as u64;
            if self.phase_acc >= NTSC_CPU_CLOCK_HZ as u64 {
                self.phase_acc -= NTSC_CPU_CLOCK_HZ as u64;
                let avg = if self.bucket_count > 0 {
                    (self.bucket_sum / (self.bucket_count as f64)) as f32
                } else {
                    0.0
                };
                self.bucket_sum = 0.0;
                self.bucket_count = 0;
                let centered = self.dc_blocker.process(avg);
                let sample_i16 = quantize_f32_to_i16(centered)?;
                if written < out.len() {
                    out[written] = sample_i16;
                    written += 1;
                }
            }
        }
        Ok(ApuRenderReport {
            cpu_cycles_executed: cycles,
            samples_written: written,
            dmc_dma_stall_cycles: stall_total,
            irq_pending: self.apu_irq_pending(),
        })
    }

    // -----------------------------------------------------------------------
    // Internal register and clocking helpers
    // -----------------------------------------------------------------------

    fn write_pulse_ctrl(ch: &mut PulseChannel, val: u8) {
        ch.duty = (val >> 6) & 0x03;
        ch.length_halt = (val & 0x20) != 0;
        ch.constant_volume = (val & 0x10) != 0;
        ch.volume_or_period = val & 0x0F;
    }

    fn write_pulse_sweep(ch: &mut PulseChannel, val: u8) {
        ch.sweep_enabled = (val & 0x80) != 0;
        ch.sweep_period = (val >> 4) & 0x07;
        ch.sweep_negate = (val & 0x08) != 0;
        ch.sweep_shift = val & 0x07;
        ch.sweep_reload = true;
    }

    fn write_pulse_timer_lo(ch: &mut PulseChannel, val: u8) {
        ch.timer_period = (ch.timer_period & 0x0700) | (val as u16);
    }

    fn write_pulse_timer_hi(ch: &mut PulseChannel, val: u8) {
        ch.timer_period = (ch.timer_period & 0x00FF) | (((val & 0x07) as u16) << 8);
        if ch.enabled {
            ch.length_counter = LENGTH_TABLE[((val >> 3) & 0x1F) as usize];
        }
        ch.duty_pos = 0;
        ch.env_start = true;
    }

    fn write_status(&mut self, val: u8) {
        self.pulse1.enabled = (val & 0x01) != 0;
        if !self.pulse1.enabled {
            self.pulse1.length_counter = 0;
        }
        self.pulse2.enabled = (val & 0x02) != 0;
        if !self.pulse2.enabled {
            self.pulse2.length_counter = 0;
        }
        self.triangle.enabled = (val & 0x04) != 0;
        if !self.triangle.enabled {
            self.triangle.length_counter = 0;
        }
        self.noise.enabled = (val & 0x08) != 0;
        if !self.noise.enabled {
            self.noise.length_counter = 0;
        }
        if (val & 0x10) == 0 {
            self.dmc.bytes_remaining = 0;
        } else if self.dmc.bytes_remaining == 0 {
            self.dmc.restart_sample();
        }
        self.dmc.dmc_irq = false;
    }

    fn write_frame_counter(&mut self, val: u8) {
        self.frame_five_step = (val & 0x80) != 0;
        self.frame_irq_inhibit = (val & 0x40) != 0;
        if self.frame_irq_inhibit {
            self.frame_irq = false;
        }
        self.frame_cycle = 0;
        self.frame_step = 0;
        if self.frame_five_step {
            self.clock_quarter_frame();
            self.clock_half_frame();
        }
    }

    fn clock_quarter_frame(&mut self) {
        self.pulse1.clock_envelope();
        self.pulse2.clock_envelope();
        self.triangle.clock_linear_counter();
        self.noise.clock_envelope();
    }

    fn clock_half_frame(&mut self) {
        self.pulse1.clock_length_and_sweep();
        self.pulse2.clock_length_and_sweep();
        self.triangle.clock_length();
        self.noise.clock_length();
    }

    fn clock_frame_sequencer(&mut self) {
        self.frame_cycle = self.frame_cycle.saturating_add(1);
        if self.frame_five_step {
            let idx = (self.frame_step as usize).min(4);
            if self.frame_cycle >= FRAME_STEP_CYCLES_5[idx] {
                match self.frame_step {
                    0 | 2 => self.clock_quarter_frame(),
                    1 => {
                        self.clock_quarter_frame();
                        self.clock_half_frame();
                    }
                    3 => {}
                    _ => {
                        self.clock_quarter_frame();
                        self.clock_half_frame();
                        self.frame_cycle = 0;
                    }
                }
                self.frame_step = if self.frame_step >= 4 {
                    0
                } else {
                    self.frame_step + 1
                };
            }
        } else {
            let idx = (self.frame_step as usize).min(3);
            if self.frame_cycle >= FRAME_STEP_CYCLES_4[idx] {
                match self.frame_step {
                    0 | 2 => self.clock_quarter_frame(),
                    1 => {
                        self.clock_quarter_frame();
                        self.clock_half_frame();
                    }
                    _ => {
                        self.clock_quarter_frame();
                        self.clock_half_frame();
                        if !self.frame_irq_inhibit {
                            self.frame_irq = true;
                        }
                        self.frame_cycle = 0;
                    }
                }
                self.frame_step = if self.frame_step >= 3 {
                    0
                } else {
                    self.frame_step + 1
                };
            }
        }
    }

    fn step_single_cpu_cycle(&mut self, reader: &mut dyn DmcMemoryReader) -> u16 {
        let is_apu_cycle = (self.total_cpu_cycles & 1) == 0;
        self.total_cpu_cycles = self.total_cpu_cycles.saturating_add(1);

        // Triangle clocks every CPU cycle; Pulse/Noise clock every 2 CPU cycles.
        self.triangle.clock_timer();
        if is_apu_cycle {
            self.pulse1.clock_timer();
            self.pulse2.clock_timer();
            self.noise.clock_timer();
        }
        let stall = self.dmc.clock_cycle(reader);
        self.clock_frame_sequencer();
        stall
    }
}
