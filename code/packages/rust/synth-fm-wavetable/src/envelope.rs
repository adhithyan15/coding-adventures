//! 5-stage DX-style / ADSR operator envelopes and per-voice LFO.
//!
//! All stage durations are converted to per-sample increments with an explicit
//! `effective_samples <= 1.0 -> step = 1.0` guard so ultra-short non-zero times
//! (such as `1e-309 s`) never overflow `1.0 / (t * sr)` to `+Inf` and collapse
//! via `flush_coeff` into a permanent `0.0` envelope lockup.

use std::f64::consts::TAU;

use crate::error::{
    convex_mix, flush_coeff, flush_denormal, validate_range, validate_sample_rate, validate_unit,
    SynthError, MAX_ENV_SECONDS, MAX_LFO_HZ, SUBNORMAL_THRESHOLD,
};

/// Stages of the 5-stage DX-style / ADSR operator envelope.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EnvelopeStage {
    Idle,
    Delay,
    Attack,
    Decay1,
    Decay2,
    Sustain,
    Release,
}

/// Configuration for a 5-stage operator envelope (or classic 4-stage ADSR).
///
/// ```text
/// Level
///  1.0 |          /\
///      |         /  \  Decay1
/// brk  |        /    \______
///      |       /            \ Decay2
/// sus  |      /              \___________
///      |_____/                           \ Release
///  0.0 +-----+---+----+------+-----------+-----> Time
///      Delay  Atk            Sustain
/// ```
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct OperatorEnvelopeConfig {
    /// Initial pre-attack silence in seconds (`0.0..=120.0`).
    pub delay_seconds: f64,
    /// Attack ramp time from `0.0` to `1.0` in seconds (`0.0..=120.0`).
    pub attack_seconds: f64,
    /// First decay ramp time from `1.0` to `break_level` (`0.0..=120.0`).
    pub decay1_seconds: f64,
    /// Intermediate breakpoint level between `Decay1` and `Decay2` (`0.0..=1.0`).
    pub break_level: f64,
    /// Second decay ramp time from `break_level` to `sustain_level` (`0.0..=120.0`).
    pub decay2_seconds: f64,
    /// Held sustain level (`0.0..=1.0`).
    pub sustain_level: f64,
    /// Release ramp time from current level to `0.0` (`0.0..=120.0`).
    pub release_seconds: f64,
}

impl Default for OperatorEnvelopeConfig {
    fn default() -> Self {
        Self::adsr(0.005, 0.25, 0.7, 0.2)
    }
}

impl OperatorEnvelopeConfig {
    /// Convenience constructor for a standard 4-stage ADSR envelope.
    #[must_use]
    pub const fn adsr(
        attack_seconds: f64,
        decay_seconds: f64,
        sustain_level: f64,
        release_seconds: f64,
    ) -> Self {
        Self {
            delay_seconds: 0.0,
            attack_seconds,
            decay1_seconds: decay_seconds,
            break_level: sustain_level,
            decay2_seconds: 0.0,
            sustain_level,
            release_seconds,
        }
    }

    /// Validate all envelope durations and levels.
    pub fn validate(&self) -> Result<(), SynthError> {
        validate_range("delay_seconds", self.delay_seconds, 0.0, MAX_ENV_SECONDS)?;
        validate_range("attack_seconds", self.attack_seconds, 0.0, MAX_ENV_SECONDS)?;
        validate_range("decay1_seconds", self.decay1_seconds, 0.0, MAX_ENV_SECONDS)?;
        validate_unit("break_level", self.break_level)?;
        validate_range("decay2_seconds", self.decay2_seconds, 0.0, MAX_ENV_SECONDS)?;
        validate_unit("sustain_level", self.sustain_level)?;
        validate_range("release_seconds", self.release_seconds, 0.0, MAX_ENV_SECONDS)?;
        Ok(())
    }
}

/// Real-time-safe envelope state machine (zero allocations).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct OperatorEnvelope {
    config: OperatorEnvelopeConfig,
    sample_rate_hz: f64,
    rate_scale: f64,
    stage: EnvelopeStage,
    level: f64,
    stage_pos: f64,
    stage_start_level: f64,
    delay_remaining: u64,
    attack_inc: f64,
    decay1_inc: f64,
    decay2_inc: f64,
    release_inc: f64,
}

impl OperatorEnvelope {
    /// Construct an idle envelope validated at `sample_rate_hz`.
    pub fn new(
        sample_rate_hz: f64,
        config: OperatorEnvelopeConfig,
    ) -> Result<Self, SynthError> {
        let sr = validate_sample_rate(sample_rate_hz)?;
        config.validate()?;
        let mut env = Self {
            config,
            sample_rate_hz: sr,
            rate_scale: 1.0,
            stage: EnvelopeStage::Idle,
            level: 0.0,
            stage_pos: 0.0,
            stage_start_level: 0.0,
            delay_remaining: 0,
            attack_inc: 1.0,
            decay1_inc: 1.0,
            decay2_inc: 1.0,
            release_inc: 1.0,
        };
        env.recompute_steps();
        Ok(env)
    }

    /// Compute a normalized progress increment `1.0 / samples` for `(duration / rate_scale) * sr`.
    ///
    /// Because `duration <= 120.0`, `sr <= 384_000.0`, and `rate_scale >= 0.125`,
    /// `1.0 / samples >= 2.71e-9 >> ULP(1.0)` for all valid non-zero durations,
    /// eliminating IEEE-754 absorption (`level - tiny_step == level`) and skipping
    /// zero-delta peak-hold stages only when `samples <= 1.0`.
    #[inline]
    fn compute_inc(duration_seconds: f64, sr: f64, rate_scale: f64) -> f64 {
        let samples = (duration_seconds / rate_scale) * sr;
        if !samples.is_finite() || samples <= 1.0 {
            1.0
        } else {
            flush_coeff(1.0 / samples).max(SUBNORMAL_THRESHOLD)
        }
    }

    fn recompute_steps(&mut self) {
        let sr = self.sample_rate_hz;
        let rs = self.rate_scale;
        self.attack_inc = Self::compute_inc(self.config.attack_seconds, sr, rs);
        self.decay1_inc = Self::compute_inc(self.config.decay1_seconds, sr, rs);
        self.decay2_inc = Self::compute_inc(self.config.decay2_seconds, sr, rs);
        self.release_inc = Self::compute_inc(self.config.release_seconds, sr, rs);
    }

    /// Update configuration without losing sample rate (validates first).
    pub fn set_config(&mut self, config: OperatorEnvelopeConfig) -> Result<(), SynthError> {
        config.validate()?;
        self.config = config;
        self.recompute_steps();
        Ok(())
    }

    /// Update sample rate (validates first).
    pub fn set_sample_rate(&mut self, sample_rate_hz: f64) -> Result<(), SynthError> {
        self.sample_rate_hz = validate_sample_rate(sample_rate_hz)?;
        self.recompute_steps();
        Ok(())
    }

    /// Trigger note-on with optional key-rate scaling (`key_rate_scaling in [0.0, 1.0]`).
    pub fn trigger(&mut self, midi_note: u8, key_rate_scaling: f64) {
        let krs = if key_rate_scaling.is_finite() {
            key_rate_scaling.clamp(0.0, 1.0)
        } else {
            0.0
        };
        let note_offset = f64::from(midi_note.min(127)) - 60.0;
        self.rate_scale = 2.0_f64.powf(krs * note_offset / 24.0).clamp(0.125, 8.0);
        self.recompute_steps();

        self.stage_pos = 0.0;
        self.stage_start_level = 0.0;
        self.level = 0.0;
        let delay_samples = (self.config.delay_seconds / self.rate_scale) * self.sample_rate_hz;
        if delay_samples.is_finite() && delay_samples > 1.0 {
            self.delay_remaining = delay_samples.round().min(u64::MAX as f64) as u64;
            self.stage = EnvelopeStage::Delay;
        } else {
            self.delay_remaining = 0;
            self.stage = EnvelopeStage::Attack;
        }
    }

    /// Trigger release phase from the current level.
    pub fn release(&mut self) {
        if self.stage == EnvelopeStage::Idle {
            return;
        }
        self.release_inc =
            Self::compute_inc(self.config.release_seconds, self.sample_rate_hz, self.rate_scale);
        if self.level <= 0.0 || self.release_inc >= 1.0 {
            self.level = 0.0;
            self.stage_pos = 0.0;
            self.stage_start_level = 0.0;
            self.stage = EnvelopeStage::Idle;
        } else {
            self.stage_start_level = self.level;
            self.stage_pos = 0.0;
            self.stage = EnvelopeStage::Release;
        }
    }

    /// Reset envelope immediately to idle `0.0`.
    pub fn reset(&mut self) {
        self.stage = EnvelopeStage::Idle;
        self.level = 0.0;
        self.stage_pos = 0.0;
        self.stage_start_level = 0.0;
        self.delay_remaining = 0;
    }

    /// Current envelope stage.
    #[must_use]
    pub const fn stage(&self) -> EnvelopeStage {
        self.stage
    }

    /// Current envelope level in `[0.0, 1.0]`.
    #[must_use]
    pub const fn current_level(&self) -> f64 {
        self.level
    }

    /// Whether the envelope is still producing non-idle output.
    #[must_use]
    pub const fn is_active(&self) -> bool {
        !matches!(self.stage, EnvelopeStage::Idle)
    }

    /// Advance one sample and return the flushed level in `[0.0, 1.0]`.
    pub fn next_sample(&mut self) -> f64 {
        match self.stage {
            EnvelopeStage::Idle => {
                self.level = 0.0;
            }
            EnvelopeStage::Delay => {
                if self.delay_remaining > 1 {
                    self.delay_remaining -= 1;
                    self.level = 0.0;
                } else {
                    self.delay_remaining = 0;
                    self.stage = EnvelopeStage::Attack;
                    self.stage_pos = 0.0;
                    self.stage_start_level = 0.0;
                    self.level = 0.0;
                }
            }
            EnvelopeStage::Attack => {
                self.stage_pos = (self.stage_pos + self.attack_inc).min(1.0);
                self.level = convex_mix(self.stage_start_level, 1.0, self.stage_pos);
                if self.stage_pos >= 1.0 {
                    self.level = 1.0;
                    self.advance_from_attack();
                }
            }
            EnvelopeStage::Decay1 => {
                self.stage_pos = (self.stage_pos + self.decay1_inc).min(1.0);
                self.level = convex_mix(1.0, self.config.break_level, self.stage_pos);
                if self.stage_pos >= 1.0 {
                    self.level = self.config.break_level;
                    self.advance_from_decay1();
                }
            }
            EnvelopeStage::Decay2 => {
                self.stage_pos = (self.stage_pos + self.decay2_inc).min(1.0);
                self.level = convex_mix(
                    self.config.break_level,
                    self.config.sustain_level,
                    self.stage_pos,
                );
                if self.stage_pos >= 1.0 {
                    self.level = self.config.sustain_level;
                    self.stage_pos = 0.0;
                    self.stage = EnvelopeStage::Sustain;
                }
            }
            EnvelopeStage::Sustain => {
                self.level = self.config.sustain_level;
            }
            EnvelopeStage::Release => {
                self.stage_pos = (self.stage_pos + self.release_inc).min(1.0);
                self.level = convex_mix(self.stage_start_level, 0.0, self.stage_pos);
                if self.stage_pos >= 1.0 {
                    self.level = 0.0;
                    self.stage_pos = 0.0;
                    self.stage_start_level = 0.0;
                    self.stage = EnvelopeStage::Idle;
                }
            }
        }
        self.level = flush_denormal(self.level).clamp(0.0, 1.0);
        self.level
    }

    #[inline]
    fn advance_from_attack(&mut self) {
        self.stage_pos = 0.0;
        self.stage_start_level = 1.0;
        if self.decay1_inc >= 1.0 {
            self.advance_from_decay1();
        } else {
            self.stage = EnvelopeStage::Decay1;
        }
    }

    #[inline]
    fn advance_from_decay1(&mut self) {
        self.stage_pos = 0.0;
        self.stage_start_level = self.config.break_level;
        if self.decay2_inc >= 1.0 {
            self.stage = EnvelopeStage::Sustain;
        } else {
            self.stage = EnvelopeStage::Decay2;
        }
    }
}

/// Supported LFO waveforms.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LfoWaveform {
    Sine,
    Triangle,
    Saw,
    Square,
}

/// Configuration for the per-voice LFO.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LfoConfig {
    pub waveform: LfoWaveform,
    /// Rate in Hz (`0.0..=200.0`).
    pub rate_hz: f64,
    /// Initial phase on trigger (`0.0..=1.0`).
    pub initial_phase: f64,
}

impl Default for LfoConfig {
    fn default() -> Self {
        Self {
            waveform: LfoWaveform::Sine,
            rate_hz: 4.5,
            initial_phase: 0.0,
        }
    }
}

impl LfoConfig {
    /// Validate LFO configuration bounds.
    pub fn validate(&self) -> Result<(), SynthError> {
        validate_range("lfo_rate_hz", self.rate_hz, 0.0, MAX_LFO_HZ)?;
        validate_unit("lfo_initial_phase", self.initial_phase)?;
        Ok(())
    }
}

/// Deterministic zero-allocation per-voice LFO.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Lfo {
    config: LfoConfig,
    sample_rate_hz: f64,
    phase: f64,
    phase_inc: f64,
}

impl Lfo {
    /// Construct an LFO validated at `sample_rate_hz`.
    pub fn new(sample_rate_hz: f64, config: LfoConfig) -> Result<Self, SynthError> {
        let sr = validate_sample_rate(sample_rate_hz)?;
        config.validate()?;
        let mut lfo = Self {
            config,
            sample_rate_hz: sr,
            phase: config.initial_phase.rem_euclid(1.0),
            phase_inc: 0.0,
        };
        lfo.recompute_inc();
        Ok(lfo)
    }

    fn recompute_inc(&mut self) {
        if self.config.rate_hz <= 0.0 || self.config.rate_hz >= 0.495 * self.sample_rate_hz {
            self.phase_inc = 0.0;
        } else {
            self.phase_inc = self.config.rate_hz / self.sample_rate_hz;
        }
    }

    /// Update configuration without losing sample rate.
    pub fn set_config(&mut self, config: LfoConfig) -> Result<(), SynthError> {
        config.validate()?;
        self.config = config;
        self.recompute_inc();
        Ok(())
    }

    /// Reset phase to `initial_phase`.
    pub fn trigger(&mut self) {
        self.phase = self.config.initial_phase.rem_euclid(1.0);
    }

    /// Advance one sample and emit a bipolar value in `[-1.0, 1.0]`.
    pub fn next_sample(&mut self) -> f64 {
        let p = self.phase;
        let out = match self.config.waveform {
            LfoWaveform::Sine => (p * TAU).sin(),
            LfoWaveform::Triangle => {
                if p < 0.25 {
                    4.0 * p
                } else if p < 0.75 {
                    2.0 - 4.0 * p
                } else {
                    4.0 * p - 4.0
                }
            }
            LfoWaveform::Saw => 2.0 * p - 1.0,
            LfoWaveform::Square => {
                if p < 0.5 {
                    1.0
                } else {
                    -1.0
                }
            }
        };
        self.phase = (self.phase + self.phase_inc).rem_euclid(1.0);
        if !self.phase.is_finite() {
            self.phase = 0.0;
        }
        flush_denormal(out)
    }
}
