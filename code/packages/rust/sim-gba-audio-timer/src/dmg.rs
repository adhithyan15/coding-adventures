//! Legacy DMG Sound Channels 1–4 (`0x0400_0060`–`0x0400_009F`) and `SOUNDCNT_L`/`X`.
//!
//! Implements GBA-clocked (`16.777216 MHz` = 4x DMG `4.194304 MHz`) Pulse 1 with
//! hardware sweep, Pulse 2, dual-bank 32-byte Wave RAM (32/64-sample mode + 75%
//! GBA force-volume bit), 15/7-bit LFSR Noise, 512 Hz 8-step Frame Sequencer,
//! and `SOUNDCNT_X` master power gating (zeroing `0x60..=0x81` while preserving Wave RAM).

use sim_gba_ppu_dma::{check_alignment, GbaError};

use crate::types::{
    DMG_FRAME_SEQ_PERIOD_CYCLES, DMG_FRAME_SEQ_STEPS, REG_SOUND1CNT_H, REG_SOUND1CNT_L,
    REG_SOUND1CNT_X, REG_SOUND2CNT_H, REG_SOUND2CNT_L, REG_SOUND3CNT_H, REG_SOUND3CNT_L,
    REG_SOUND3CNT_X, REG_SOUND4CNT_H, REG_SOUND4CNT_L, REG_SOUNDCNT_L, REG_WAVE_RAM_BASE,
    REG_WAVE_RAM_END,
};

/// 8-step duty cycle waveforms for Pulse 1 and Pulse 2 (`12.5%`, `25%`, `50%`, `75%`).
const DUTY_TABLE: [[u8; 8]; 4] = [
    [0, 0, 0, 0, 0, 0, 0, 1], // 12.5%
    [1, 0, 0, 0, 0, 0, 0, 1], // 25%
    [1, 0, 0, 0, 0, 1, 1, 1], // 50%
    [0, 1, 1, 1, 1, 1, 1, 0], // 75%
];

/// Pulse channel state shared by Channel 1 (with sweep) and Channel 2 (without sweep).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DmgPulseChannel {
    /// Whether the channel is currently active (`SOUNDCNT_X` status bit).
    pub enabled: bool,
    /// Whether the channel DAC is powered (`(NRx2 & 0xF8) != 0`).
    pub dac_enabled: bool,
    /// Duty cycle selector (`0..=3`).
    pub duty: u8,
    /// Current phase index within the 8-step duty waveform (`0..8`).
    pub duty_step: u8,
    /// Remaining length ticks (`0..=64`).
    pub length_counter: u8,
    /// Length timer enable (`NRx4` bit 6 / `SOUNDxCNT` bit 14).
    pub length_enabled: bool,
    /// Envelope period (`0..=7`).
    pub env_period: u8,
    /// Envelope increase (`true`) or decrease (`false`).
    pub env_add: bool,
    /// Initial envelope volume (`0..=15`).
    pub env_initial: u8,
    /// Current envelope timer countdown.
    pub env_timer: u8,
    /// Current channel output volume (`0..=15`).
    pub volume: u8,
    /// 11-bit period/frequency register (`0..=2047`).
    pub frequency: u16,
    /// Cycle accumulator toward next duty step (`0..16*(2048-freq)`).
    pub phase_cycles: u32,
    // Sweep fields (used by Channel 1 only)
    /// Sweep shift (`0..=7`).
    pub sweep_shift: u8,
    /// Sweep negate/decrease (`true` = subtract, `false` = add).
    pub sweep_negate: bool,
    /// Sweep period (`0..=7`).
    pub sweep_period: u8,
    /// Whether sweep unit is active.
    pub sweep_enabled: bool,
    /// Sweep shadow frequency (`0..=2047`).
    pub sweep_shadow: u16,
    /// Current sweep countdown timer.
    pub sweep_timer: u8,
    /// Tracks whether negate mode was executed since last trigger (negate-to-add quirk).
    pub sweep_negate_used: bool,
}

impl DmgPulseChannel {
    /// Resets this pulse channel to zeroed power-off state.
    pub fn reset(&mut self) {
        *self = Self::default();
    }

    #[inline]
    const fn step_period_cycles(&self) -> u32 {
        16 * (2048 - (self.frequency & 0x07FF) as u32)
    }

    fn advance_phase(&mut self, dt: u32) {
        if !self.enabled || !self.dac_enabled {
            return;
        }
        let period = self.step_period_cycles();
        if period == 0 {
            return;
        }
        let total = u64::from(self.phase_cycles) + u64::from(dt);
        let ticks = total / u64::from(period);
        self.phase_cycles = (total % u64::from(period)) as u32;
        self.duty_step = ((u64::from(self.duty_step) + ticks) & 7) as u8;
    }

    fn clock_length(&mut self) {
        if self.length_enabled && self.length_counter > 0 {
            self.length_counter -= 1;
            if self.length_counter == 0 {
                self.enabled = false;
            }
        }
    }

    fn clock_envelope(&mut self) {
        if self.env_period == 0 {
            return;
        }
        if self.env_timer > 0 {
            self.env_timer -= 1;
        }
        if self.env_timer == 0 {
            self.env_timer = self.env_period;
            if self.env_add && self.volume < 15 {
                self.volume += 1;
            } else if !self.env_add && self.volume > 0 {
                self.volume -= 1;
            }
        }
    }

    fn calc_sweep_freq(&mut self) -> u16 {
        let delta = self.sweep_shadow >> (self.sweep_shift & 7);
        if self.sweep_negate {
            self.sweep_negate_used = true;
            self.sweep_shadow.saturating_sub(delta)
        } else {
            self.sweep_shadow.saturating_add(delta)
        }
    }

    fn clock_sweep(&mut self) {
        if self.sweep_timer > 0 {
            self.sweep_timer -= 1;
        }
        if self.sweep_timer == 0 {
            self.sweep_timer = if self.sweep_period == 0 {
                8
            } else {
                self.sweep_period
            };
            if self.sweep_enabled && self.sweep_period != 0 {
                let new_freq = self.calc_sweep_freq();
                if new_freq > 2047 {
                    self.enabled = false;
                } else if (self.sweep_shift & 7) != 0 {
                    self.sweep_shadow = new_freq;
                    self.frequency = new_freq;
                    if self.calc_sweep_freq() > 2047 {
                        self.enabled = false;
                    }
                }
            }
        }
    }

    fn trigger(&mut self, with_sweep: bool) {
        self.enabled = self.dac_enabled;
        if self.length_counter == 0 {
            self.length_counter = 64;
        }
        self.volume = self.env_initial;
        self.env_timer = if self.env_period == 0 {
            8
        } else {
            self.env_period
        };
        self.phase_cycles = 0;

        if with_sweep {
            self.sweep_shadow = self.frequency;
            self.sweep_timer = if self.sweep_period == 0 {
                8
            } else {
                self.sweep_period
            };
            self.sweep_enabled = self.sweep_period != 0 || self.sweep_shift != 0;
            self.sweep_negate_used = false;
            if self.sweep_shift != 0 && self.calc_sweep_freq() > 2047 {
                self.enabled = false;
            }
        }
    }

    /// Returns signed centered amplitude in `-15..=+15`.
    #[inline]
    pub const fn sample_signed(&self) -> i32 {
        if !self.enabled || !self.dac_enabled || self.volume == 0 {
            return 0;
        }
        let bit = DUTY_TABLE[(self.duty & 3) as usize][(self.duty_step & 7) as usize];
        let v = self.volume as i32;
        if bit != 0 {
            v
        } else {
            -v
        }
    }
}

/// Legacy DMG Channel 3 (Dual-Bank Wave RAM) state.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DmgWaveChannel {
    /// Whether the channel is currently active.
    pub enabled: bool,
    /// `SOUND3CNT_L` bit 7 (DAC/playback master enable).
    pub dac_enabled: bool,
    /// `SOUND3CNT_L` bit 5: `false` = 1x32 samples, `true` = 2x32 (64 samples).
    pub dimension_two_banks: bool,
    /// `SOUND3CNT_L` bit 6: currently playing Wave RAM bank (`0` or `1`); CPU accesses `bank ^ 1`.
    pub bank_select: u8,
    /// Current nibble cursor (`0..32`) within the active Wave RAM bank.
    pub sample_index: u8,
    /// Current playback bank (`0` or `1`), alternates automatically in 64-sample mode.
    pub playing_bank: u8,
    /// Remaining length ticks (`0..=256`).
    pub length_counter: u16,
    /// Length timer enable (`SOUND3CNT_X` bit 14).
    pub length_enabled: bool,
    /// Volume code (`0` = mute, `1` = 100%, `2` = 50%, `3` = 25%).
    pub volume_code: u8,
    /// GBA `SOUND3CNT_H` bit 15: force 75% volume override.
    pub force_75_percent: bool,
    /// 11-bit period/frequency register (`0..=2047`).
    pub frequency: u16,
    /// Cycle accumulator toward next sample nibble (`0..8*(2048-freq)`).
    pub phase_cycles: u32,
    /// Dual-bank Wave RAM (`2 x 16` bytes = `32` bytes), preserved across `SOUNDCNT_X` off.
    pub wave_ram: [u8; 32],
}

impl DmgWaveChannel {
    /// Resets channel control registers while **preserving `wave_ram`** (per GBA/DMG spec).
    pub fn reset_registers_preserving_wave_ram(&mut self) {
        let saved_ram = self.wave_ram;
        *self = Self::default();
        self.wave_ram = saved_ram;
    }

    /// Full hard reset clearing Wave RAM as well.
    pub fn hard_reset(&mut self) {
        *self = Self::default();
    }

    #[inline]
    const fn step_period_cycles(&self) -> u32 {
        8 * (2048 - (self.frequency & 0x07FF) as u32)
    }

    fn advance_phase(&mut self, dt: u32) {
        if !self.enabled || !self.dac_enabled {
            return;
        }
        let period = self.step_period_cycles();
        if period == 0 {
            return;
        }
        let total = u64::from(self.phase_cycles) + u64::from(dt);
        let ticks = total / u64::from(period);
        self.phase_cycles = (total % u64::from(period)) as u32;
        if ticks == 0 {
            return;
        }
        let next_pos = u64::from(self.sample_index) + ticks;
        if self.dimension_two_banks {
            let bank_flips = (next_pos / 32) & 1;
            self.playing_bank ^= bank_flips as u8;
        } else {
            self.playing_bank = self.bank_select & 1;
        }
        self.sample_index = (next_pos % 32) as u8;
    }

    fn clock_length(&mut self) {
        if self.length_enabled && self.length_counter > 0 {
            self.length_counter -= 1;
            if self.length_counter == 0 {
                self.enabled = false;
            }
        }
    }

    fn trigger(&mut self) {
        self.enabled = self.dac_enabled;
        if self.length_counter == 0 {
            self.length_counter = 256;
        }
        self.sample_index = 0;
        self.playing_bank = self.bank_select & 1;
        self.phase_cycles = 0;
    }

    /// Reads an aligned 16-bit halfword from the CPU-visible (inactive) Wave RAM bank.
    pub fn read_wave_ram_u16(&self, offset: usize) -> u16 {
        let cpu_bank = usize::from((self.bank_select & 1) ^ 1);
        let base = cpu_bank * 16 + (offset & 0x0E);
        u16::from_le_bytes([self.wave_ram[base], self.wave_ram[base + 1]])
    }

    /// Writes an aligned 16-bit halfword to the CPU-visible (inactive) Wave RAM bank.
    pub fn write_wave_ram_u16(&mut self, offset: usize, value: u16) {
        let cpu_bank = usize::from((self.bank_select & 1) ^ 1);
        let base = cpu_bank * 16 + (offset & 0x0E);
        let b = value.to_le_bytes();
        self.wave_ram[base] = b[0];
        self.wave_ram[base + 1] = b[1];
    }

    /// Returns signed centered amplitude in `-15..=+15`.
    pub const fn sample_signed(&self) -> i32 {
        if !self.enabled || !self.dac_enabled {
            return 0;
        }
        if !self.force_75_percent && self.volume_code == 0 {
            return 0;
        }
        let bank_off = ((self.playing_bank & 1) as usize) * 16;
        let idx = (self.sample_index & 0x1F) as usize;
        let byte = self.wave_ram[bank_off + (idx >> 1)];
        let nibble = if (idx & 1) == 0 {
            (byte >> 4) & 0x0F
        } else {
            byte & 0x0F
        };
        let centered = (nibble as i32) * 2 - 15;
        if self.force_75_percent {
            (centered * 3) / 4
        } else {
            match self.volume_code & 3 {
                1 => centered,
                2 => centered / 2,
                3 => centered / 4,
                _ => 0,
            }
        }
    }
}

/// Legacy DMG Channel 4 (15-bit / 7-bit LFSR Noise) state.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DmgNoiseChannel {
    /// Whether the channel is currently active.
    pub enabled: bool,
    /// Whether the channel DAC is powered (`(NR42 & 0xF8) != 0`).
    pub dac_enabled: bool,
    /// Remaining length ticks (`0..=64`).
    pub length_counter: u8,
    /// Length timer enable (`SOUND4CNT_H` bit 14).
    pub length_enabled: bool,
    /// Envelope period (`0..=7`).
    pub env_period: u8,
    /// Envelope increase (`true`) or decrease (`false`).
    pub env_add: bool,
    /// Initial envelope volume (`0..=15`).
    pub env_initial: u8,
    /// Current envelope timer countdown.
    pub env_timer: u8,
    /// Current channel output volume (`0..=15`).
    pub volume: u8,
    /// Dividing ratio `r` (`0..=7`).
    pub divisor_code: u8,
    /// `true` for 7-bit LFSR width, `false` for 15-bit LFSR width.
    pub width_7bit: bool,
    /// Shift clock frequency `s` (`0..=15`).
    pub shift_clock: u8,
    /// 15-bit Linear Feedback Shift Register (seeded `0x7FFF` on trigger).
    pub lfsr: u16,
    /// Cycle accumulator toward next LFSR shift.
    pub phase_cycles: u32,
}

impl Default for DmgNoiseChannel {
    fn default() -> Self {
        Self {
            enabled: false,
            dac_enabled: false,
            length_counter: 0,
            length_enabled: false,
            env_period: 0,
            env_add: false,
            env_initial: 0,
            env_timer: 0,
            volume: 0,
            divisor_code: 0,
            width_7bit: false,
            shift_clock: 0,
            lfsr: 0x7FFF,
            phase_cycles: 0,
        }
    }
}

impl DmgNoiseChannel {
    /// Resets the noise channel to zeroed power-off state (LFSR `0x7FFF`).
    pub fn reset(&mut self) {
        *self = Self::default();
    }

    #[inline]
    const fn step_period_cycles(&self) -> Option<u32> {
        if self.shift_clock >= 14 {
            return None;
        }
        let div = self.divisor_code & 7;
        let base = if div == 0 {
            32_u32
        } else {
            64_u32 * (div as u32)
        };
        Some(base << self.shift_clock)
    }

    fn advance_phase(&mut self, dt: u32) {
        if !self.enabled || !self.dac_enabled {
            return;
        }
        let Some(period) = self.step_period_cycles() else {
            return;
        };
        let total = u64::from(self.phase_cycles) + u64::from(dt);
        let ticks = (total / u64::from(period)).min(1024);
        self.phase_cycles = (total % u64::from(period)) as u32;
        for _ in 0..ticks {
            let xor_bit = (self.lfsr & 1) ^ ((self.lfsr >> 1) & 1);
            self.lfsr = (self.lfsr >> 1) | (xor_bit << 14);
            if self.width_7bit {
                self.lfsr = (self.lfsr & !(1 << 6)) | (xor_bit << 6);
            }
        }
    }

    fn clock_length(&mut self) {
        if self.length_enabled && self.length_counter > 0 {
            self.length_counter -= 1;
            if self.length_counter == 0 {
                self.enabled = false;
            }
        }
    }

    fn clock_envelope(&mut self) {
        if self.env_period == 0 {
            return;
        }
        if self.env_timer > 0 {
            self.env_timer -= 1;
        }
        if self.env_timer == 0 {
            self.env_timer = self.env_period;
            if self.env_add && self.volume < 15 {
                self.volume += 1;
            } else if !self.env_add && self.volume > 0 {
                self.volume -= 1;
            }
        }
    }

    fn trigger(&mut self) {
        self.enabled = self.dac_enabled;
        if self.length_counter == 0 {
            self.length_counter = 64;
        }
        self.volume = self.env_initial;
        self.env_timer = if self.env_period == 0 {
            8
        } else {
            self.env_period
        };
        self.lfsr = 0x7FFF;
        self.phase_cycles = 0;
    }

    /// Returns signed centered amplitude in `-15..=+15`.
    #[inline]
    pub const fn sample_signed(&self) -> i32 {
        if !self.enabled || !self.dac_enabled || self.volume == 0 {
            return 0;
        }
        let v = self.volume as i32;
        if (self.lfsr & 1) == 0 {
            v
        } else {
            -v
        }
    }
}

/// Complete Legacy DMG 4-Channel Sound Unit (`0x0400_0060`–`0x0400_009F`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DmgSoundUnit {
    /// Channel 1: Pulse with frequency sweep (`SOUND1CNT_L`/`H`/`X`).
    pub ch1: DmgPulseChannel,
    /// Channel 2: Pulse (`SOUND2CNT_L`/`H`).
    pub ch2: DmgPulseChannel,
    /// Channel 3: Dual-bank Wave RAM (`SOUND3CNT_L`/`H`/`X` + `0x0400_0090..=0x0400_009F`).
    pub ch3: DmgWaveChannel,
    /// Channel 4: 15/7-bit LFSR Noise (`SOUND4CNT_L`/`H`).
    pub ch4: DmgNoiseChannel,
    /// `SOUNDCNT_L` (`0x0400_0080`): L/R master volume (`0..=7`) and CH1–CH4 enables.
    pub soundcnt_l: u16,
    /// 512 Hz frame sequencer sub-cycle counter (`0..32_768`).
    pub frame_seq_cycles: u32,
    /// Current 512 Hz frame sequencer step (`0..8`).
    pub frame_seq_step: u8,
    /// Raw register shadow for readback of `0x60..=0x7E`.
    raw_regs: [u16; 16],
}

impl DmgSoundUnit {
    /// Creates a new zeroed DMG sound unit.
    pub const fn new() -> Self {
        Self {
            ch1: DmgPulseChannel {
                enabled: false,
                dac_enabled: false,
                duty: 0,
                duty_step: 0,
                length_counter: 0,
                length_enabled: false,
                env_period: 0,
                env_add: false,
                env_initial: 0,
                env_timer: 0,
                volume: 0,
                frequency: 0,
                phase_cycles: 0,
                sweep_shift: 0,
                sweep_negate: false,
                sweep_period: 0,
                sweep_enabled: false,
                sweep_shadow: 0,
                sweep_timer: 0,
                sweep_negate_used: false,
            },
            ch2: DmgPulseChannel {
                enabled: false,
                dac_enabled: false,
                duty: 0,
                duty_step: 0,
                length_counter: 0,
                length_enabled: false,
                env_period: 0,
                env_add: false,
                env_initial: 0,
                env_timer: 0,
                volume: 0,
                frequency: 0,
                phase_cycles: 0,
                sweep_shift: 0,
                sweep_negate: false,
                sweep_period: 0,
                sweep_enabled: false,
                sweep_shadow: 0,
                sweep_timer: 0,
                sweep_negate_used: false,
            },
            ch3: DmgWaveChannel {
                enabled: false,
                dac_enabled: false,
                dimension_two_banks: false,
                bank_select: 0,
                sample_index: 0,
                playing_bank: 0,
                length_counter: 0,
                length_enabled: false,
                volume_code: 0,
                force_75_percent: false,
                frequency: 0,
                phase_cycles: 0,
                wave_ram: [0; 32],
            },
            ch4: DmgNoiseChannel {
                enabled: false,
                dac_enabled: false,
                length_counter: 0,
                length_enabled: false,
                env_period: 0,
                env_add: false,
                env_initial: 0,
                env_timer: 0,
                volume: 0,
                divisor_code: 0,
                width_7bit: false,
                shift_clock: 0,
                lfsr: 0x7FFF,
                phase_cycles: 0,
            },
            soundcnt_l: 0,
            frame_seq_cycles: 0,
            frame_seq_step: 0,
            raw_regs: [0; 16],
        }
    }

    /// Full hard reset clearing registers and Wave RAM in place (zero-alloc).
    pub fn hard_reset(&mut self) {
        self.ch1.reset();
        self.ch2.reset();
        self.ch3.hard_reset();
        self.ch4.reset();
        self.soundcnt_l = 0;
        self.frame_seq_cycles = 0;
        self.frame_seq_step = 0;
        self.raw_regs.fill(0);
    }

    /// Power-off reset triggered when `SOUNDCNT_X` bit 7 transitions `1 -> 0` (preserves Wave RAM).
    pub fn power_off_dmg(&mut self) {
        self.ch1.reset();
        self.ch2.reset();
        self.ch3.reset_registers_preserving_wave_ram();
        self.ch4.reset();
        self.soundcnt_l = 0;
        self.frame_seq_cycles = 0;
        self.frame_seq_step = 0;
        self.raw_regs.fill(0);
    }

    /// Returns the low 4 status bits (`CH1..CH4` active flags) for `SOUNDCNT_X`.
    #[inline]
    pub const fn status_bits(&self) -> u16 {
        (self.ch1.enabled as u16)
            | ((self.ch2.enabled as u16) << 1)
            | ((self.ch3.enabled as u16) << 2)
            | ((self.ch4.enabled as u16) << 3)
    }

    /// Advances all 4 DMG channels and the 512 Hz frame sequencer by `dt` GBA cycles.
    pub fn advance_cycles(&mut self, dt: u32) {
        if dt == 0 {
            return;
        }
        self.ch1.advance_phase(dt);
        self.ch2.advance_phase(dt);
        self.ch3.advance_phase(dt);
        self.ch4.advance_phase(dt);

        let total = u64::from(self.frame_seq_cycles) + u64::from(dt);
        let ticks = total / u64::from(DMG_FRAME_SEQ_PERIOD_CYCLES);
        self.frame_seq_cycles = (total % u64::from(DMG_FRAME_SEQ_PERIOD_CYCLES)) as u32;
        for _ in 0..ticks {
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
                    self.ch1.clock_sweep();
                }
                7 => {
                    self.ch1.clock_envelope();
                    self.ch2.clock_envelope();
                    self.ch4.clock_envelope();
                }
                _ => {}
            }
            self.frame_seq_step = (self.frame_seq_step + 1) % DMG_FRAME_SEQ_STEPS;
        }
    }

    /// Computes instantaneous mixed DMG stereo output `(left, right)` scaled by `SOUNDCNT_L`.
    pub fn mix_stereo(&self) -> (i32, i32) {
        let s1 = self.ch1.sample_signed();
        let s2 = self.ch2.sample_signed();
        let s3 = self.ch3.sample_signed();
        let s4 = self.ch4.sample_signed();

        let mut left = 0_i32;
        let mut right = 0_i32;
        if (self.soundcnt_l & (1 << 12)) != 0 {
            left += s1;
        }
        if (self.soundcnt_l & (1 << 13)) != 0 {
            left += s2;
        }
        if (self.soundcnt_l & (1 << 14)) != 0 {
            left += s3;
        }
        if (self.soundcnt_l & (1 << 15)) != 0 {
            left += s4;
        }

        if (self.soundcnt_l & (1 << 8)) != 0 {
            right += s1;
        }
        if (self.soundcnt_l & (1 << 9)) != 0 {
            right += s2;
        }
        if (self.soundcnt_l & (1 << 10)) != 0 {
            right += s3;
        }
        if (self.soundcnt_l & (1 << 11)) != 0 {
            right += s4;
        }

        let vol_l = i32::from((self.soundcnt_l >> 4) & 0x7) + 1;
        let vol_r = i32::from(self.soundcnt_l & 0x7) + 1;
        (left * vol_l, right * vol_r)
    }

    /// Reads an aligned 16-bit DMG/Wave RAM register (`0x0400_0060..=0x0400_0080` or `0x0400_0090..=0x0400_009E`).
    pub fn read_u16(&self, addr: u32) -> Result<u16, GbaError> {
        check_alignment(addr, 2)?;
        if (REG_WAVE_RAM_BASE..=REG_WAVE_RAM_END).contains(&addr) {
            return Ok(self
                .ch3
                .read_wave_ram_u16((addr - REG_WAVE_RAM_BASE) as usize));
        }
        match addr {
            REG_SOUNDCNT_L => Ok(self.soundcnt_l),
            REG_SOUND1CNT_L => Ok(self.raw_regs[0] & 0x007F),
            REG_SOUND1CNT_H => Ok(self.raw_regs[1] & 0xFFC0),
            REG_SOUND1CNT_X => Ok(self.raw_regs[2] & 0x4000),
            REG_SOUND2CNT_L => Ok(self.raw_regs[4] & 0xFFC0),
            REG_SOUND2CNT_H => Ok(self.raw_regs[6] & 0x4000),
            REG_SOUND3CNT_L => Ok(self.raw_regs[8] & 0x00E0),
            REG_SOUND3CNT_H => Ok(self.raw_regs[9] & 0xE000),
            REG_SOUND3CNT_X => Ok(self.raw_regs[10] & 0x4000),
            REG_SOUND4CNT_L => Ok(self.raw_regs[12] & 0xFF00),
            REG_SOUND4CNT_H => Ok(self.raw_regs[14] & 0x40FF),
            0x0400_0066 | 0x0400_006A | 0x0400_006E | 0x0400_0076 | 0x0400_007A | 0x0400_007E => {
                Ok(0)
            }
            _ => Err(GbaError::BusFault { address: addr }),
        }
    }

    /// Writes an aligned 16-bit DMG/Wave RAM register. When `master_enabled` is `false`,
    /// writes to `0x0400_0060..=0x0400_0080` are ignored while Wave RAM remains writable.
    pub fn write_u16(
        &mut self,
        addr: u32,
        value: u16,
        master_enabled: bool,
    ) -> Result<(), GbaError> {
        check_alignment(addr, 2)?;
        if (REG_WAVE_RAM_BASE..=REG_WAVE_RAM_END).contains(&addr) {
            self.ch3
                .write_wave_ram_u16((addr - REG_WAVE_RAM_BASE) as usize, value);
            return Ok(());
        }
        if !master_enabled {
            return match addr {
                REG_SOUND1CNT_L..=REG_SOUNDCNT_L => Ok(()),
                _ => Err(GbaError::BusFault { address: addr }),
            };
        }
        match addr {
            REG_SOUND1CNT_L => {
                self.raw_regs[0] = value;
                self.ch1.sweep_shift = (value & 0x7) as u8;
                let new_negate = (value & (1 << 3)) != 0;
                if self.ch1.sweep_negate_used && !new_negate {
                    self.ch1.enabled = false;
                }
                self.ch1.sweep_negate = new_negate;
                self.ch1.sweep_period = ((value >> 4) & 0x7) as u8;
            }
            REG_SOUND1CNT_H => {
                self.raw_regs[1] = value;
                Self::apply_pulse_cnt_h(&mut self.ch1, value);
            }
            REG_SOUND1CNT_X => {
                self.raw_regs[2] = value;
                self.ch1.frequency = value & 0x07FF;
                self.ch1.length_enabled = (value & (1 << 14)) != 0;
                if (value & (1 << 15)) != 0 {
                    self.ch1.trigger(true);
                }
            }
            REG_SOUND2CNT_L => {
                self.raw_regs[4] = value;
                Self::apply_pulse_cnt_h(&mut self.ch2, value);
            }
            REG_SOUND2CNT_H => {
                self.raw_regs[6] = value;
                self.ch2.frequency = value & 0x07FF;
                self.ch2.length_enabled = (value & (1 << 14)) != 0;
                if (value & (1 << 15)) != 0 {
                    self.ch2.trigger(false);
                }
            }
            REG_SOUND3CNT_L => {
                self.raw_regs[8] = value;
                self.ch3.dimension_two_banks = (value & (1 << 5)) != 0;
                self.ch3.bank_select = ((value >> 6) & 1) as u8;
                self.ch3.dac_enabled = (value & (1 << 7)) != 0;
                if !self.ch3.dac_enabled {
                    self.ch3.enabled = false;
                }
            }
            REG_SOUND3CNT_H => {
                self.raw_regs[9] = value;
                self.ch3.length_counter = 256 - (value & 0xFF);
                self.ch3.volume_code = ((value >> 13) & 0x3) as u8;
                self.ch3.force_75_percent = (value & (1 << 15)) != 0;
            }
            REG_SOUND3CNT_X => {
                self.raw_regs[10] = value;
                self.ch3.frequency = value & 0x07FF;
                self.ch3.length_enabled = (value & (1 << 14)) != 0;
                if (value & (1 << 15)) != 0 {
                    self.ch3.trigger();
                }
            }
            REG_SOUND4CNT_L => {
                self.raw_regs[12] = value;
                self.ch4.length_counter = 64 - ((value & 0x3F) as u8);
                let nr42 = (value >> 8) as u8;
                self.ch4.env_period = nr42 & 0x7;
                self.ch4.env_add = (nr42 & (1 << 3)) != 0;
                self.ch4.env_initial = nr42 >> 4;
                self.ch4.dac_enabled = (nr42 & 0xF8) != 0;
                if !self.ch4.dac_enabled {
                    self.ch4.enabled = false;
                }
            }
            REG_SOUND4CNT_H => {
                self.raw_regs[14] = value;
                self.ch4.divisor_code = (value & 0x7) as u8;
                self.ch4.width_7bit = (value & (1 << 3)) != 0;
                self.ch4.shift_clock = ((value >> 4) & 0xF) as u8;
                self.ch4.length_enabled = (value & (1 << 14)) != 0;
                if (value & (1 << 15)) != 0 {
                    self.ch4.trigger();
                }
            }
            REG_SOUNDCNT_L => {
                self.soundcnt_l = value;
            }
            0x0400_0066 | 0x0400_006A | 0x0400_006E | 0x0400_0076 | 0x0400_007A | 0x0400_007E => {}
            _ => return Err(GbaError::BusFault { address: addr }),
        }
        Ok(())
    }

    fn apply_pulse_cnt_h(ch: &mut DmgPulseChannel, value: u16) {
        ch.length_counter = 64 - ((value & 0x3F) as u8);
        ch.duty = ((value >> 6) & 0x3) as u8;
        let nrx2 = (value >> 8) as u8;
        ch.env_period = nrx2 & 0x7;
        ch.env_add = (nrx2 & (1 << 3)) != 0;
        ch.env_initial = nrx2 >> 4;
        ch.dac_enabled = (nrx2 & 0xF8) != 0;
        if !ch.dac_enabled {
            ch.enabled = false;
        }
    }
}
