//! Game Boy (LR35902 / DMG) 4-Channel Audio Processing Unit (`$FF10`–`$FF3F`)
//! and Zero-Allocation Deterministic Stereo Decimation.
//!
//! ## Architecture
//!
//! ```text
//!  4.194304 MHz Master Clock (DMG_CPU_HZ)
//!   ├── / 8192 ──► 512 Hz 8-Step Frame Sequencer
//!   │                ├── Steps 0,2,4,6 ──► Length Counters (CH1–CH4)
//!   │                ├── Steps 2,6     ──► CH1 Hardware Frequency Sweep
//!   │                └── Step  7       ──► Volume Envelopes (CH1, CH2, CH4)
//!   └── Channel Synthesis & Box-Average Decimation (8_000..=192_000 Hz)
//!         ├── CH1 ($FF10–$FF14): Pulse + Duty + Sweep (>2047 mute, negate->add quirk)
//!         ├── CH2 ($FF16–$FF19): Pulse + Duty + Envelope
//!         ├── CH3 ($FF1A–$FF1E, $FF30–$FF3F): 32x4-bit Wave RAM (0/100/50/25% shift)
//!         ├── CH4 ($FF20–$FF23): 15/7-bit LFSR Noise (seeded 0x7FFF)
//!         └── NR50/NR51/NR52: Stereo Panning, Master Vol, Power-Off Wave RAM Preservation
//! ```
//!
//! ## Zero-Allocation & Determinism
//!
//! - Uses pure integer fixed-point box averaging (`DMG_CPU_HZ -> sample_rate_hz`),
//!   saturating via [`audio_mixer_realtime::clamp_sample`] (zero `libm`, zero float
//!   non-determinism).
//! - Internal stereo staging buffer (`8,192` stereo frames) is boxed once in
//!   [`GameBoyApu::new`] so `size_of::<GameBoyApu>() < 1 KiB` and
//!   [`GameBoyApu::hard_reset`] resets in place with zero heap allocations.

use audio_mixer_realtime::{clamp_sample, PcmRingBuffer};
use pcm_audio::{PcmAudio, PcmFormat, DEFAULT_FULL_SCALE_VOLTAGE};

use crate::error::ApuMbcError;
use crate::{advance_frame_sequencer_step, validate_sample_rate, validate_step_budget};

/// DMG master clock rate in Hz (`4.194304` MHz).
pub const DMG_CPU_HZ: u32 = 4_194_304;
/// T-cycles per 512 Hz Frame Sequencer tick (`4_194_304 / 512`).
pub const FRAME_SEQUENCER_PERIOD_CYCLES: u16 = 8_192;
/// Minimum validated output sample rate in Hz.
pub const MIN_SAMPLE_RATE_HZ: u32 = 8_000;
/// Maximum validated output sample rate in Hz.
pub const MAX_SAMPLE_RATE_HZ: u32 = 192_000;
/// Default output sample rate in Hz.
pub const DEFAULT_SAMPLE_RATE_HZ: u32 = 44_100;
/// Maximum T-cycles accepted by a single APU step call (CWE-400).
pub const MAX_STEP_CYCLES: u64 = 1_000_000;
/// Capacity of the internal boxed stereo FIFO in stereo L/R frames.
pub const APU_FIFO_CAPACITY_FRAMES: usize = 8_192;

const NOISE_DIVISORS: [u32; 8] = [8, 16, 32, 48, 64, 80, 96, 112];
const DUTY_PATTERNS: [[u8; 8]; 4] = [
    [0, 0, 0, 0, 0, 0, 0, 1], // 12.5%
    [1, 0, 0, 0, 0, 0, 0, 1], // 25%
    [1, 0, 0, 0, 0, 1, 1, 1], // 50%
    [0, 1, 1, 1, 1, 1, 1, 0], // 75%
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
struct SweepState {
    nr10: u8,
    shadow_freq: u16,
    timer: u8,
    enabled: bool,
    negate_used: bool,
}

impl SweepState {
    fn pace(self) -> u8 {
        (self.nr10 >> 4) & 0x07
    }

    fn negate(self) -> bool {
        (self.nr10 & 0x08) != 0
    }

    fn shift(self) -> u8 {
        self.nr10 & 0x07
    }

    fn calc_next_freq(&mut self) -> u16 {
        let delta = self.shadow_freq >> self.shift();
        if self.negate() {
            self.negate_used = true;
            self.shadow_freq.saturating_sub(delta)
        } else {
            self.shadow_freq + delta
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
struct PulseChannel {
    nrx1: u8,
    nrx2: u8,
    nrx3: u8,
    nrx4: u8,
    enabled: bool,
    length_counter: u8,
    timer: u16,
    duty_step: u8,
    volume: u8,
    env_timer: u8,
}

impl PulseChannel {
    const fn dac_enabled(&self) -> bool {
        (self.nrx2 & 0xF8) != 0
    }

    const fn duty(&self) -> usize {
        ((self.nrx1 >> 6) & 0x03) as usize
    }

    const fn length_enable(&self) -> bool {
        (self.nrx4 & 0x40) != 0
    }

    const fn frequency(&self) -> u16 {
        (self.nrx3 as u16) | (((self.nrx4 & 0x07) as u16) << 8)
    }

    fn set_frequency(&mut self, freq: u16) {
        let masked = freq & 0x07FF;
        self.nrx3 = (masked & 0xFF) as u8;
        self.nrx4 = (self.nrx4 & 0xF8) | ((masked >> 8) as u8 & 0x07);
    }

    fn reload_timer(&mut self) {
        let period = (2048u16.saturating_sub(self.frequency())).max(1);
        self.timer = period * 4;
    }

    fn clock_timer(&mut self) {
        if self.timer > 1 {
            self.timer -= 1;
        } else {
            self.reload_timer();
            self.duty_step = (self.duty_step + 1) & 0x07;
        }
    }

    fn clock_length(&mut self) {
        if self.length_enable() && self.length_counter > 0 {
            self.length_counter -= 1;
            if self.length_counter == 0 {
                self.enabled = false;
            }
        }
    }

    fn clock_envelope(&mut self) {
        let period = self.nrx2 & 0x07;
        if period == 0 {
            return;
        }
        if self.env_timer > 0 {
            self.env_timer -= 1;
        }
        if self.env_timer == 0 {
            self.env_timer = period;
            let add = (self.nrx2 & 0x08) != 0;
            if add && self.volume < 15 {
                self.volume += 1;
            } else if !add && self.volume > 0 {
                self.volume -= 1;
            }
        }
    }

    fn trigger_base(&mut self) {
        self.enabled = self.dac_enabled();
        if self.length_counter == 0 {
            self.length_counter = 64;
        }
        self.reload_timer();
        self.volume = (self.nrx2 >> 4) & 0x0F;
        let env_period = self.nrx2 & 0x07;
        self.env_timer = if env_period == 0 { 8 } else { env_period };
    }

    fn dac_sample(&self) -> Option<u8> {
        if !self.dac_enabled() {
            return None;
        }
        if !self.enabled {
            return Some(0);
        }
        let bit = DUTY_PATTERNS[self.duty()][usize::from(self.duty_step)];
        Some(if bit != 0 { self.volume } else { 0 })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct WaveChannel {
    nr30: u8,
    nr31: u8,
    nr32: u8,
    nr33: u8,
    nr34: u8,
    enabled: bool,
    length_counter: u16,
    timer: u16,
    wave_pos: u8,
    wave_ram: [u8; 16],
}

impl Default for WaveChannel {
    fn default() -> Self {
        Self {
            nr30: 0,
            nr31: 0,
            nr32: 0,
            nr33: 0,
            nr34: 0,
            enabled: false,
            length_counter: 0,
            timer: 2,
            wave_pos: 0,
            wave_ram: [0u8; 16],
        }
    }
}

impl WaveChannel {
    const fn dac_enabled(&self) -> bool {
        (self.nr30 & 0x80) != 0
    }

    const fn length_enable(&self) -> bool {
        (self.nr34 & 0x40) != 0
    }

    const fn frequency(&self) -> u16 {
        (self.nr33 as u16) | (((self.nr34 & 0x07) as u16) << 8)
    }

    fn reload_timer(&mut self) {
        let period = (2048u16.saturating_sub(self.frequency())).max(1);
        self.timer = period * 2;
    }

    fn clock_timer(&mut self) {
        if self.timer > 1 {
            self.timer -= 1;
        } else {
            self.reload_timer();
            self.wave_pos = (self.wave_pos + 1) & 0x1F;
        }
    }

    fn clock_length(&mut self) {
        if self.length_enable() && self.length_counter > 0 {
            self.length_counter -= 1;
            if self.length_counter == 0 {
                self.enabled = false;
            }
        }
    }

    fn trigger(&mut self) {
        self.enabled = self.dac_enabled();
        if self.length_counter == 0 {
            self.length_counter = 256;
        }
        self.reload_timer();
        self.wave_pos = 0;
    }

    fn dac_sample(&self) -> Option<u8> {
        if !self.dac_enabled() {
            return None;
        }
        if !self.enabled {
            return Some(0);
        }
        let byte = self.wave_ram[usize::from(self.wave_pos >> 1)];
        let nibble = if (self.wave_pos & 1) == 0 {
            (byte >> 4) & 0x0F
        } else {
            byte & 0x0F
        };
        let shift = match (self.nr32 >> 5) & 0x03 {
            0 => return Some(0), // Mute (0%)
            1 => 0,              // 100%
            2 => 1,              // 50%
            _ => 2,              // 25%
        };
        Some(nibble >> shift)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct NoiseChannel {
    nr41: u8,
    nr42: u8,
    nr43: u8,
    nr44: u8,
    enabled: bool,
    length_counter: u8,
    volume: u8,
    env_timer: u8,
    timer: u32,
    lfsr: u16,
}

impl Default for NoiseChannel {
    fn default() -> Self {
        Self {
            nr41: 0,
            nr42: 0,
            nr43: 0,
            nr44: 0,
            enabled: false,
            length_counter: 0,
            volume: 0,
            env_timer: 0,
            timer: 8,
            lfsr: 0x7FFF,
        }
    }
}

impl NoiseChannel {
    const fn dac_enabled(&self) -> bool {
        (self.nr42 & 0xF8) != 0
    }

    const fn length_enable(&self) -> bool {
        (self.nr44 & 0x40) != 0
    }

    fn period_cycles(&self) -> u32 {
        let divisor_idx = usize::from(self.nr43 & 0x07);
        let divisor = NOISE_DIVISORS[divisor_idx];
        let shift = u32::from((self.nr43 >> 4) & 0x0F);
        divisor << shift
    }

    fn clock_timer(&mut self) {
        let clock_shift = (self.nr43 >> 4) & 0x0F;
        if clock_shift >= 14 {
            return;
        }
        if self.timer > 1 {
            self.timer -= 1;
        } else {
            self.timer = self.period_cycles();
            let xor_bit = (self.lfsr & 1) ^ ((self.lfsr >> 1) & 1);
            self.lfsr = (self.lfsr >> 1) | (xor_bit << 14);
            if (self.nr43 & 0x08) != 0 {
                // 7-bit mode: also copy xor_bit into bit 6
                self.lfsr = (self.lfsr & !(1 << 6)) | (xor_bit << 6);
            }
        }
    }

    fn clock_length(&mut self) {
        if self.length_enable() && self.length_counter > 0 {
            self.length_counter -= 1;
            if self.length_counter == 0 {
                self.enabled = false;
            }
        }
    }

    fn clock_envelope(&mut self) {
        let period = self.nr42 & 0x07;
        if period == 0 {
            return;
        }
        if self.env_timer > 0 {
            self.env_timer -= 1;
        }
        if self.env_timer == 0 {
            self.env_timer = period;
            let add = (self.nr42 & 0x08) != 0;
            if add && self.volume < 15 {
                self.volume += 1;
            } else if !add && self.volume > 0 {
                self.volume -= 1;
            }
        }
    }

    fn trigger(&mut self) {
        self.enabled = self.dac_enabled();
        if self.length_counter == 0 {
            self.length_counter = 64;
        }
        self.timer = self.period_cycles();
        self.volume = (self.nr42 >> 4) & 0x0F;
        let env_period = self.nr42 & 0x07;
        self.env_timer = if env_period == 0 { 8 } else { env_period };
        self.lfsr = 0x7FFF;
    }

    fn dac_sample(&self) -> Option<u8> {
        if !self.dac_enabled() {
            return None;
        }
        if !self.enabled {
            return Some(0);
        }
        let bit = (!self.lfsr) & 1;
        Some(if bit != 0 { self.volume } else { 0 })
    }
}

/// Pure, explicit-state DMG 4-Channel APU with deterministic stereo decimation.
#[derive(Debug, Clone)]
pub struct GameBoyApu {
    sample_rate_hz: u32,
    power_on: bool,
    nr50: u8,
    nr51: u8,
    frame_seq_cycles: u16,
    frame_seq_step: u8,

    ch1: PulseChannel,
    ch1_sweep: SweepState,
    ch2: PulseChannel,
    ch3: WaveChannel,
    ch4: NoiseChannel,

    sample_phase: u64,
    left_accum: i64,
    right_accum: i64,
    accum_cycles: u64,

    stereo_fifo: Box<[i16]>,
    fifo_head: usize,
    fifo_tail: usize,
    fifo_frames: usize,
    fifo_overruns: u64,
    total_cycles: u64,
}

impl GameBoyApu {
    /// Construct a new DMG APU configured for `sample_rate_hz` (`8_000..=192_000` Hz).
    pub fn new(sample_rate_hz: u32) -> Result<Self, ApuMbcError> {
        validate_sample_rate(sample_rate_hz)?;
        let stereo_fifo = vec![0i16; APU_FIFO_CAPACITY_FRAMES * 2].into_boxed_slice();
        Ok(Self {
            sample_rate_hz,
            power_on: false,
            nr50: 0,
            nr51: 0,
            frame_seq_cycles: 0,
            frame_seq_step: 0,
            ch1: PulseChannel::default(),
            ch1_sweep: SweepState::default(),
            ch2: PulseChannel::default(),
            ch3: WaveChannel::default(),
            ch4: NoiseChannel::default(),
            sample_phase: 0,
            left_accum: 0,
            right_accum: 0,
            accum_cycles: 0,
            stereo_fifo,
            fifo_head: 0,
            fifo_tail: 0,
            fifo_frames: 0,
            fifo_overruns: 0,
            total_cycles: 0,
        })
    }

    /// Construct a new DMG APU at [`DEFAULT_SAMPLE_RATE_HZ`] (`44_100` Hz).
    pub fn new_default() -> Self {
        Self {
            sample_rate_hz: DEFAULT_SAMPLE_RATE_HZ,
            power_on: false,
            nr50: 0,
            nr51: 0,
            frame_seq_cycles: 0,
            frame_seq_step: 0,
            ch1: PulseChannel::default(),
            ch1_sweep: SweepState::default(),
            ch2: PulseChannel::default(),
            ch3: WaveChannel::default(),
            ch4: NoiseChannel::default(),
            sample_phase: 0,
            left_accum: 0,
            right_accum: 0,
            accum_cycles: 0,
            stereo_fifo: vec![0i16; APU_FIFO_CAPACITY_FRAMES * 2].into_boxed_slice(),
            fifo_head: 0,
            fifo_tail: 0,
            fifo_frames: 0,
            fifo_overruns: 0,
            total_cycles: 0,
        }
    }

    /// Reset all APU registers, Wave RAM, and FIFO in place with zero heap allocations.
    pub fn hard_reset(&mut self) {
        self.power_off_clear_registers();
        self.power_on = false;
        self.ch3.wave_ram.fill(0);
        self.frame_seq_cycles = 0;
        self.frame_seq_step = 0;
        self.sample_phase = 0;
        self.left_accum = 0;
        self.right_accum = 0;
        self.accum_cycles = 0;
        self.stereo_fifo.fill(0);
        self.fifo_head = 0;
        self.fifo_tail = 0;
        self.fifo_frames = 0;
        self.fifo_overruns = 0;
        self.total_cycles = 0;
    }

    /// Power off the APU (`NR52.7 == 0`), zeroing `$FF10`–`$FF25` while **preserving
    /// Wave RAM `$FF30`–`$FF3F`**.
    fn power_off_clear_registers(&mut self) {
        self.nr50 = 0;
        self.nr51 = 0;
        self.ch1 = PulseChannel::default();
        self.ch1_sweep = SweepState::default();
        self.ch2 = PulseChannel::default();
        let saved_wave = self.ch3.wave_ram;
        self.ch3 = WaveChannel {
            wave_ram: saved_wave,
            ..WaveChannel::default()
        };
        self.ch4 = NoiseChannel::default();
    }

    /// Update the target output sample rate (`8_000..=192_000` Hz) without reallocating.
    pub fn set_sample_rate_hz(&mut self, sample_rate_hz: u32) -> Result<(), ApuMbcError> {
        validate_sample_rate(sample_rate_hz)?;
        self.sample_rate_hz = sample_rate_hz;
        self.sample_phase = 0;
        self.left_accum = 0;
        self.right_accum = 0;
        self.accum_cycles = 0;
        Ok(())
    }

    /// Return configured output sample rate in Hz.
    pub const fn sample_rate_hz(&self) -> u32 {
        self.sample_rate_hz
    }

    /// Return whether master APU power (`NR52.7`) is enabled.
    pub const fn is_powered_on(&self) -> bool {
        self.power_on
    }

    /// Return the current 512 Hz Frame Sequencer step (`0..=7`).
    pub const fn frame_sequencer_step(&self) -> u8 {
        self.frame_seq_step
    }

    /// Return active channel status bits (`CH4<<3 | CH3<<2 | CH2<<1 | CH1`).
    pub const fn active_channel_mask(&self) -> u8 {
        (if self.ch1.enabled { 0x01 } else { 0 })
            | (if self.ch2.enabled { 0x02 } else { 0 })
            | (if self.ch3.enabled { 0x04 } else { 0 })
            | (if self.ch4.enabled { 0x08 } else { 0 })
    }

    /// Return current CH1 11-bit period frequency.
    pub const fn ch1_frequency(&self) -> u16 {
        self.ch1.frequency()
    }

    /// Return current CH4 15-bit LFSR state.
    pub const fn ch4_lfsr(&self) -> u16 {
        self.ch4.lfsr
    }

    /// Return total T-cycles executed by this APU.
    pub const fn total_cycles(&self) -> u64 {
        self.total_cycles
    }

    /// Return number of stereo L/R frames currently buffered in the internal FIFO.
    pub const fn buffered_stereo_frames(&self) -> usize {
        self.fifo_frames
    }

    /// Return number of internal FIFO frame overruns since creation/reset.
    pub const fn fifo_overruns(&self) -> u64 {
        self.fifo_overruns
    }

    /// Read a DMG APU MMIO register or Wave RAM byte (`$FF10..=$FF3F`).
    pub fn read_register(&self, addr: u16) -> Result<u8, ApuMbcError> {
        match addr {
            0xFF10 => Ok(self.ch1_sweep.nr10 | 0x80),
            0xFF11 => Ok(self.ch1.nrx1 | 0x3F),
            0xFF12 => Ok(self.ch1.nrx2),
            0xFF13 => Ok(0xFF),
            0xFF14 => Ok(self.ch1.nrx4 | 0xBF),
            0xFF15 => Ok(0xFF),
            0xFF16 => Ok(self.ch2.nrx1 | 0x3F),
            0xFF17 => Ok(self.ch2.nrx2),
            0xFF18 => Ok(0xFF),
            0xFF19 => Ok(self.ch2.nrx4 | 0xBF),
            0xFF1A => Ok(self.ch3.nr30 | 0x7F),
            0xFF1B => Ok(0xFF),
            0xFF1C => Ok(self.ch3.nr32 | 0x9F),
            0xFF1D => Ok(0xFF),
            0xFF1E => Ok(self.ch3.nr34 | 0xBF),
            0xFF1F | 0xFF20 => Ok(0xFF),
            0xFF21 => Ok(self.ch4.nr42),
            0xFF22 => Ok(self.ch4.nr43),
            0xFF23 => Ok(self.ch4.nr44 | 0xBF),
            0xFF24 => Ok(self.nr50),
            0xFF25 => Ok(self.nr51),
            0xFF26 => {
                let pwr = if self.power_on { 0x80 } else { 0x00 };
                Ok(pwr | 0x70 | self.active_channel_mask())
            }
            0xFF27..=0xFF2F => Ok(0xFF),
            0xFF30..=0xFF3F => Ok(self.ch3.wave_ram[usize::from(addr - 0xFF30)]),
            _ => Err(ApuMbcError::AddressOutOfBounds { addr }),
        }
    }

    /// Write a DMG APU MMIO register or Wave RAM byte (`$FF10..=$FF3F`).
    pub fn write_register(&mut self, addr: u16, value: u8) -> Result<(), ApuMbcError> {
        // Wave RAM ($FF30..=$FF3F) is always writable even when NR52.7 == 0.
        if (0xFF30..=0xFF3F).contains(&addr) {
            self.ch3.wave_ram[usize::from(addr - 0xFF30)] = value;
            return Ok(());
        }
        if !(0xFF10..=0xFF2F).contains(&addr) {
            return Err(ApuMbcError::AddressOutOfBounds { addr });
        }
        if addr == 0xFF26 {
            let new_power = (value & 0x80) != 0;
            if self.power_on && !new_power {
                self.power_off_clear_registers();
                self.power_on = false;
            } else if !self.power_on && new_power {
                self.power_on = true;
                self.frame_seq_step = 0;
                self.frame_seq_cycles = 0;
            }
            return Ok(());
        }
        // When powered off, writes to $FF10..=$FF25 are ignored on DMG.
        if !self.power_on {
            return Ok(());
        }

        match addr {
            0xFF10 => {
                let old_negate = self.ch1_sweep.negate();
                self.ch1_sweep.nr10 = value & 0x7F;
                if old_negate && !self.ch1_sweep.negate() && self.ch1_sweep.negate_used {
                    self.ch1.enabled = false;
                }
            }
            0xFF11 => {
                self.ch1.nrx1 = value;
                self.ch1.length_counter = 64 - (value & 0x3F);
            }
            0xFF12 => {
                self.ch1.nrx2 = value;
                if !self.ch1.dac_enabled() {
                    self.ch1.enabled = false;
                }
            }
            0xFF13 => self.ch1.nrx3 = value,
            0xFF14 => {
                self.ch1.nrx4 = value & 0x47;
                if (value & 0x80) != 0 {
                    self.trigger_ch1();
                }
            }
            0xFF16 => {
                self.ch2.nrx1 = value;
                self.ch2.length_counter = 64 - (value & 0x3F);
            }
            0xFF17 => {
                self.ch2.nrx2 = value;
                if !self.ch2.dac_enabled() {
                    self.ch2.enabled = false;
                }
            }
            0xFF18 => self.ch2.nrx3 = value,
            0xFF19 => {
                self.ch2.nrx4 = value & 0x47;
                if (value & 0x80) != 0 {
                    self.ch2.trigger_base();
                }
            }
            0xFF1A => {
                self.ch3.nr30 = value & 0x80;
                if !self.ch3.dac_enabled() {
                    self.ch3.enabled = false;
                }
            }
            0xFF1B => {
                self.ch3.nr31 = value;
                self.ch3.length_counter = 256 - u16::from(value);
            }
            0xFF1C => self.ch3.nr32 = value & 0x60,
            0xFF1D => self.ch3.nr33 = value,
            0xFF1E => {
                self.ch3.nr34 = value & 0x47;
                if (value & 0x80) != 0 {
                    self.ch3.trigger();
                }
            }
            0xFF20 => {
                self.ch4.nr41 = value & 0x3F;
                self.ch4.length_counter = 64 - (value & 0x3F);
            }
            0xFF21 => {
                self.ch4.nr42 = value;
                if !self.ch4.dac_enabled() {
                    self.ch4.enabled = false;
                }
            }
            0xFF22 => self.ch4.nr43 = value,
            0xFF23 => {
                self.ch4.nr44 = value & 0x40;
                if (value & 0x80) != 0 {
                    self.ch4.trigger();
                }
            }
            0xFF24 => self.nr50 = value,
            0xFF25 => self.nr51 = value,
            _ => {}
        }
        Ok(())
    }

    fn trigger_ch1(&mut self) {
        self.ch1.trigger_base();
        self.ch1_sweep.shadow_freq = self.ch1.frequency();
        let pace = self.ch1_sweep.pace();
        let shift = self.ch1_sweep.shift();
        self.ch1_sweep.timer = if pace == 0 { 8 } else { pace };
        self.ch1_sweep.enabled = pace != 0 || shift != 0;
        self.ch1_sweep.negate_used = false;
        if shift != 0 {
            let next_freq = self.ch1_sweep.calc_next_freq();
            if next_freq > 2047 {
                self.ch1.enabled = false;
            }
        }
    }

    fn clock_ch1_sweep(&mut self) {
        if self.ch1_sweep.timer > 0 {
            self.ch1_sweep.timer -= 1;
        }
        if self.ch1_sweep.timer == 0 {
            let pace = self.ch1_sweep.pace();
            self.ch1_sweep.timer = if pace == 0 { 8 } else { pace };
            if self.ch1_sweep.enabled && pace != 0 {
                let next_freq = self.ch1_sweep.calc_next_freq();
                if next_freq > 2047 {
                    self.ch1.enabled = false;
                } else if self.ch1_sweep.shift() != 0 {
                    self.ch1_sweep.shadow_freq = next_freq;
                    self.ch1.set_frequency(next_freq);
                    let second_check = self.ch1_sweep.calc_next_freq();
                    if second_check > 2047 {
                        self.ch1.enabled = false;
                    }
                }
            }
        }
    }

    fn clock_frame_sequencer(&mut self) {
        match self.frame_seq_step {
            0 | 4 => {
                self.ch1.clock_length();
                self.ch2.clock_length();
                self.ch3.clock_length();
                self.ch4.clock_length();
            }
            2 | 6 => {
                self.ch1.clock_length();
                self.ch2.clock_length();
                self.ch3.clock_length();
                self.ch4.clock_length();
                self.clock_ch1_sweep();
            }
            7 => {
                self.ch1.clock_envelope();
                self.ch2.clock_envelope();
                self.ch4.clock_envelope();
            }
            _ => {}
        }
        if let Ok(next) = advance_frame_sequencer_step(self.frame_seq_step) {
            self.frame_seq_step = next;
        }
    }

    fn instant_stereo_sample(&self) -> (i64, i64) {
        if !self.power_on {
            return (0, 0);
        }

        let to_bipolar = |opt: Option<u8>| -> i64 {
            match opt {
                Some(v) => i64::from(v) * 2 - 15,
                None => 0,
            }
        };

        let s1 = to_bipolar(self.ch1.dac_sample());
        let s2 = to_bipolar(self.ch2.dac_sample());
        let s3 = to_bipolar(self.ch3.dac_sample());
        let s4 = to_bipolar(self.ch4.dac_sample());

        let mut left: i64 = 0;
        let mut right: i64 = 0;

        if (self.nr51 & 0x10) != 0 {
            left += s1;
        }
        if (self.nr51 & 0x20) != 0 {
            left += s2;
        }
        if (self.nr51 & 0x40) != 0 {
            left += s3;
        }
        if (self.nr51 & 0x80) != 0 {
            left += s4;
        }

        if (self.nr51 & 0x01) != 0 {
            right += s1;
        }
        if (self.nr51 & 0x02) != 0 {
            right += s2;
        }
        if (self.nr51 & 0x04) != 0 {
            right += s3;
        }
        if (self.nr51 & 0x08) != 0 {
            right += s4;
        }

        let left_vol = i64::from(((self.nr50 >> 4) & 0x07) + 1);
        let right_vol = i64::from((self.nr50 & 0x07) + 1);
        (left * left_vol, right * right_vol)
    }

    fn step_one_cycle_sample(&mut self) -> Option<(i16, i16)> {
        if self.power_on {
            self.frame_seq_cycles += 1;
            if self.frame_seq_cycles >= FRAME_SEQUENCER_PERIOD_CYCLES {
                self.frame_seq_cycles = 0;
                self.clock_frame_sequencer();
            }
            if self.ch1.enabled {
                self.ch1.clock_timer();
            }
            if self.ch2.enabled {
                self.ch2.clock_timer();
            }
            if self.ch3.enabled {
                self.ch3.clock_timer();
            }
            if self.ch4.enabled {
                self.ch4.clock_timer();
            }
        }

        let (l_inst, r_inst) = self.instant_stereo_sample();
        self.left_accum += l_inst;
        self.right_accum += r_inst;
        self.accum_cycles += 1;
        self.sample_phase += u64::from(self.sample_rate_hz);
        self.total_cycles = self.total_cycles.saturating_add(1);

        let cpu_hz = u64::from(DMG_CPU_HZ);
        if self.sample_phase >= cpu_hz {
            self.sample_phase -= cpu_hz;
            let denom = self.accum_cycles.max(1) as i64;
            // Max magnitude per channel is 15, 4 channels * 8 master vol = 480.
            // Scaling by 64 maps [-480, 480] into [-30_720, 30_720] within i16.
            let out_l = clamp_sample((self.left_accum * 64) / denom);
            let out_r = clamp_sample((self.right_accum * 64) / denom);
            self.left_accum = 0;
            self.right_accum = 0;
            self.accum_cycles = 0;
            Some((out_l, out_r))
        } else {
            None
        }
    }

    fn push_fifo_frame(&mut self, left: i16, right: i16) {
        if self.fifo_frames >= APU_FIFO_CAPACITY_FRAMES {
            self.fifo_overruns = self.fifo_overruns.saturating_add(1);
            return;
        }
        let idx = self.fifo_head * 2;
        if idx + 1 < self.stereo_fifo.len() {
            self.stereo_fifo[idx] = left;
            self.stereo_fifo[idx + 1] = right;
            self.fifo_head = (self.fifo_head + 1) % APU_FIFO_CAPACITY_FRAMES;
            self.fifo_frames += 1;
        }
    }

    /// Predict the exact number of stereo L/R frames that stepping `cycles` T-cycles
    /// from the current decimation phase will produce (overflow-safe `u128` arithmetic
    /// saturating at `usize::MAX`).
    pub const fn predict_stereo_frames(&self, cycles: u64) -> usize {
        let num = (self.sample_phase as u128) + (cycles as u128) * (self.sample_rate_hz as u128);
        let frames = num / (DMG_CPU_HZ as u128);
        if frames > usize::MAX as u128 {
            usize::MAX
        } else {
            frames as usize
        }
    }

    /// Step the APU by `cycles` T-cycles (`<= MAX_STEP_CYCLES`), buffering decimated
    /// stereo PCM frames into the internal zero-allocation FIFO.
    pub fn step_cycles(&mut self, cycles: u64) -> Result<usize, ApuMbcError> {
        validate_step_budget(cycles)?;
        let mut produced = 0usize;
        for _ in 0..cycles {
            if let Some((l, r)) = self.step_one_cycle_sample() {
                self.push_fifo_frame(l, r);
                produced += 1;
            }
        }
        Ok(produced)
    }

    /// Step the APU by `cycles` T-cycles and write decimated interleaved `[L, R, ...]`
    /// samples directly into caller-owned `out_interleaved`, with **zero heap allocations**
    /// and atomic validation before mutating state.
    ///
    /// Returns the number of stereo frames written (`samples_written / 2`).
    pub fn step_and_mix_stereo(
        &mut self,
        cycles: u64,
        out_interleaved: &mut [i16],
    ) -> Result<usize, ApuMbcError> {
        validate_step_budget(cycles)?;
        if (out_interleaved.len() & 1) != 0 {
            return Err(ApuMbcError::InvalidStereoBufferLength {
                length: out_interleaved.len(),
            });
        }
        let needed_frames = self.predict_stereo_frames(cycles);
        let needed_samples = needed_frames * 2;
        if out_interleaved.len() < needed_samples {
            return Err(ApuMbcError::BufferTooSmall {
                required: needed_samples,
                actual: out_interleaved.len(),
            });
        }

        let mut frame_idx = 0usize;
        for _ in 0..cycles {
            if let Some((l, r)) = self.step_one_cycle_sample() {
                let base = frame_idx * 2;
                if base + 1 < out_interleaved.len() {
                    out_interleaved[base] = l;
                    out_interleaved[base + 1] = r;
                    frame_idx += 1;
                }
            }
        }
        Ok(frame_idx)
    }

    /// Drain buffered stereo frames from the internal FIFO into `out_interleaved` (`[L, R, ...]`).
    ///
    /// Performs **zero heap allocations**. Returns the number of stereo frames drained.
    pub fn drain_stereo(&mut self, out_interleaved: &mut [i16]) -> Result<usize, ApuMbcError> {
        if (out_interleaved.len() & 1) != 0 {
            return Err(ApuMbcError::InvalidStereoBufferLength {
                length: out_interleaved.len(),
            });
        }
        let max_frames = out_interleaved.len() / 2;
        let to_drain = self.fifo_frames.min(max_frames);
        for frame_i in 0..to_drain {
            let src = self.fifo_tail * 2;
            let dst = frame_i * 2;
            out_interleaved[dst] = self.stereo_fifo[src];
            out_interleaved[dst + 1] = self.stereo_fifo[src + 1];
            self.fifo_tail = (self.fifo_tail + 1) % APU_FIFO_CAPACITY_FRAMES;
            self.fifo_frames -= 1;
        }
        Ok(to_drain)
    }

    /// Push buffered stereo samples into an `audio-mixer-realtime` [`PcmRingBuffer`]
    /// with **zero heap allocations**.
    pub fn drain_into_ring_buffer<const N: usize>(&mut self, ring: &mut PcmRingBuffer<N>) -> usize {
        let mut drained_frames = 0usize;
        while self.fifo_frames > 0 {
            let src = self.fifo_tail * 2;
            let l = self.stereo_fifo[src];
            let r = self.stereo_fifo[src + 1];
            if ring.push_slice(&[l, r]).is_err() {
                break;
            }
            self.fifo_tail = (self.fifo_tail + 1) % APU_FIFO_CAPACITY_FRAMES;
            self.fifo_frames -= 1;
            drained_frames += 1;
        }
        drained_frames
    }

    /// Drain all buffered stereo frames into an owned stereo 16-bit [`pcm_audio::PcmAudio`]
    /// container.
    pub fn drain_to_pcm_audio(&mut self) -> Result<PcmAudio, ApuMbcError> {
        let count = self.fifo_frames;
        let mut samples = vec![0i16; count * 2];
        self.drain_stereo(&mut samples)?;
        let format = PcmFormat::new(
            f64::from(self.sample_rate_hz),
            2,
            16,
            DEFAULT_FULL_SCALE_VOLTAGE,
        )
        .map_err(|_| ApuMbcError::PcmFormatError)?;
        PcmAudio::from_i16(samples, format, 0.0).map_err(|_| ApuMbcError::PcmFormatError)
    }
}
