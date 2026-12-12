//! Per-voice ADSR envelope generator and LFO modulation source with FTZ
//! denormal hygiene (`1e-30`) and zero-duration / zero-sample-rate guards.

use std::f64::consts::TAU;

use crate::error::{
    flush_coeff, validate_range, validate_sample_rate, validate_unit, SplitMix64, SynthError,
    MAX_ADSR_SECONDS, MAX_LFO_RATE_HZ,
};

/// Natural logarithm of 1000 (`-60 dB` decay time-constant scaling).
const LN_1000: f64 = 6.907_755_278_982_137;

/// Envelope completion threshold below which release snaps cleanly to `0.0` (`Idle`).
const ENV_IDLE_EPSILON: f64 = 1.0e-6;

/// Configuration for [`AdsrEnvelope`].
#[derive(Debug, Clone, PartialEq)]
pub struct AdsrConfig {
    /// Attack ramp time in seconds (`0.0..=60.0`).
    pub attack_seconds: f64,
    /// Decay time (`-60 dB`) in seconds (`0.0..=60.0`).
    pub decay_seconds: f64,
    /// Sustain amplitude level (`0.0..=1.0`).
    pub sustain_level: f64,
    /// Release time (`-60 dB`) in seconds (`0.0..=60.0`).
    pub release_seconds: f64,
}

impl Default for AdsrConfig {
    fn default() -> Self {
        Self {
            attack_seconds: 0.005,
            decay_seconds: 0.15,
            sustain_level: 0.7,
            release_seconds: 0.25,
        }
    }
}

/// Active stage of an [`AdsrEnvelope`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AdsrStage {
    /// Envelope is inactive and outputs `0.0`.
    Idle,
    /// Linear ramp from current level up to `1.0`.
    Attack,
    /// Exponential decay from `1.0` down to `sustain_level`.
    Decay,
    /// Holding at `sustain_level` while key is held.
    Sustain,
    /// Exponential decay toward `0.0` after key release.
    Release,
}

/// Sample-accurate ADSR envelope generator with FTZ coefficient hygiene.
#[derive(Debug, Clone)]
pub struct AdsrEnvelope {
    sample_rate_hz: f64,
    config: AdsrConfig,
    stage: AdsrStage,
    level: f64,
    attack_rate: f64,
    decay_coeff: f64,
    release_coeff: f64,
}

impl AdsrEnvelope {
    /// Creates a validated [`AdsrEnvelope`].
    pub fn new(sample_rate_hz: f64, config: AdsrConfig) -> Result<Self, SynthError> {
        let sr = validate_sample_rate(sample_rate_hz)?;
        validate_range("attack_seconds", config.attack_seconds, 0.0, MAX_ADSR_SECONDS)?;
        validate_range("decay_seconds", config.decay_seconds, 0.0, MAX_ADSR_SECONDS)?;
        validate_unit("sustain_level", config.sustain_level)?;
        validate_range(
            "release_seconds",
            config.release_seconds,
            0.0,
            MAX_ADSR_SECONDS,
        )?;

        let mut env = Self {
            sample_rate_hz: sr,
            config,
            stage: AdsrStage::Idle,
            level: 0.0,
            attack_rate: 0.0,
            decay_coeff: 0.0,
            release_coeff: 0.0,
        };
        env.recompute_coeffs();
        Ok(env)
    }

    fn recompute_coeffs(&mut self) {
        let attack_samples = self.config.attack_seconds * self.sample_rate_hz;
        self.attack_rate = if attack_samples <= 1.0 {
            1.0
        } else {
            flush_coeff(1.0 / attack_samples)
        };
        let decay_samples = self.config.decay_seconds * self.sample_rate_hz;
        self.decay_coeff = if decay_samples <= 1.0e-12 {
            0.0
        } else {
            let tau = self.config.decay_seconds / LN_1000;
            flush_coeff((-1.0 / (tau * self.sample_rate_hz)).exp())
        };
        let release_samples = self.config.release_seconds * self.sample_rate_hz;
        self.release_coeff = if release_samples <= 1.0e-12 {
            0.0
        } else {
            let tau = self.config.release_seconds / LN_1000;
            flush_coeff((-1.0 / (tau * self.sample_rate_hz)).exp())
        };
    }

    /// Updates ADSR parameters (**CWE-20**).
    pub fn set_config(&mut self, config: AdsrConfig) -> Result<(), SynthError> {
        validate_range("attack_seconds", config.attack_seconds, 0.0, MAX_ADSR_SECONDS)?;
        validate_range("decay_seconds", config.decay_seconds, 0.0, MAX_ADSR_SECONDS)?;
        validate_unit("sustain_level", config.sustain_level)?;
        validate_range(
            "release_seconds",
            config.release_seconds,
            0.0,
            MAX_ADSR_SECONDS,
        )?;
        self.config = config;
        self.recompute_coeffs();
        Ok(())
    }

    /// Triggers the envelope (`Attack` stage). When `reset_level` is true, restarts from `0.0`.
    pub fn trigger(&mut self, reset_level: bool) {
        if reset_level {
            self.level = 0.0;
        }
        if self.attack_rate >= 1.0 {
            self.level = 1.0;
            self.enter_decay_or_sustain();
        } else {
            self.stage = AdsrStage::Attack;
        }
    }

    /// Releases the envelope (`Release` stage).
    pub fn release(&mut self) {
        if self.stage == AdsrStage::Idle {
            return;
        }
        if self.release_coeff == 0.0 || self.level <= ENV_IDLE_EPSILON {
            self.level = 0.0;
            self.stage = AdsrStage::Idle;
        } else {
            self.stage = AdsrStage::Release;
        }
    }

    /// Immediately resets the envelope to [`AdsrStage::Idle`] with level `0.0`.
    pub fn reset(&mut self) {
        self.stage = AdsrStage::Idle;
        self.level = 0.0;
    }

    /// Returns the current stage.
    #[must_use]
    pub const fn stage(&self) -> AdsrStage {
        self.stage
    }

    /// Returns true if the envelope is currently [`AdsrStage::Idle`].
    #[must_use]
    pub const fn is_idle(&self) -> bool {
        matches!(self.stage, AdsrStage::Idle)
    }

    /// Returns the current envelope amplitude in `[0.0, 1.0]`.
    #[must_use]
    pub const fn level(&self) -> f64 {
        self.level
    }

    fn enter_decay_or_sustain(&mut self) {
        if self.decay_coeff == 0.0 {
            self.level = flush_coeff(self.config.sustain_level);
            self.stage = AdsrStage::Sustain;
        } else {
            self.stage = AdsrStage::Decay;
        }
    }

    /// Advances the envelope by one sample and returns a value in `[0.0, 1.0]`.
    #[inline]
    pub fn next_sample(&mut self) -> f64 {
        match self.stage {
            AdsrStage::Idle => {
                self.level = 0.0;
            }
            AdsrStage::Attack => {
                let next = self.level + self.attack_rate;
                if next >= 1.0 {
                    self.level = 1.0;
                    self.enter_decay_or_sustain();
                } else {
                    self.level = flush_coeff(next);
                }
            }
            AdsrStage::Decay => {
                let target = self.config.sustain_level;
                let next = target + self.decay_coeff * (self.level - target);
                if (next - target).abs() <= ENV_IDLE_EPSILON {
                    self.level = flush_coeff(target);
                    self.stage = AdsrStage::Sustain;
                } else {
                    self.level = flush_coeff(next.clamp(0.0, 1.0));
                }
            }
            AdsrStage::Sustain => {
                self.level = flush_coeff(self.config.sustain_level);
            }
            AdsrStage::Release => {
                let next = self.release_coeff * self.level;
                if next <= ENV_IDLE_EPSILON {
                    self.level = 0.0;
                    self.stage = AdsrStage::Idle;
                } else {
                    self.level = flush_coeff(next);
                }
            }
        }
        self.level
    }
}

/// Low-frequency oscillator waveform shape.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LfoWaveform {
    /// Sinusoidal LFO.
    Sine,
    /// Symmetric triangle LFO.
    Triangle,
    /// Rising sawtooth LFO.
    Saw,
    /// 50% square LFO.
    Square,
    /// Deterministic `SplitMix64` stepped Sample-and-Hold LFO.
    SampleAndHold,
}

/// Configuration for [`Lfo`].
#[derive(Debug, Clone, PartialEq)]
pub struct LfoConfig {
    /// LFO waveform shape.
    pub waveform: LfoWaveform,
    /// Oscillation rate in Hertz (`0.0..=100.0`).
    pub rate_hz: f64,
    /// When `true`, outputs `[-1.0, 1.0]`; when `false`, outputs `[0.0, 1.0]`.
    pub bipolar: bool,
    /// Seed for [`LfoWaveform::SampleAndHold`].
    pub seed: u64,
}

impl Default for LfoConfig {
    fn default() -> Self {
        Self {
            waveform: LfoWaveform::Sine,
            rate_hz: 2.0,
            bipolar: true,
            seed: 0x4C46_4F5F_5359_4E31,
        }
    }
}

/// Deterministic per-voice Low-Frequency Oscillator (`Lfo`).
#[derive(Debug, Clone)]
pub struct Lfo {
    sample_rate_hz: f64,
    config: LfoConfig,
    phase: f64,
    dt: f64,
    rng: SplitMix64,
    held_sample: f64,
}

impl Lfo {
    /// Creates a validated [`Lfo`].
    pub fn new(sample_rate_hz: f64, config: LfoConfig) -> Result<Self, SynthError> {
        let sr = validate_sample_rate(sample_rate_hz)?;
        validate_range("rate_hz", config.rate_hz, 0.0, MAX_LFO_RATE_HZ)?;
        let dt = flush_coeff(config.rate_hz / sr);
        let mut rng = SplitMix64::new(config.seed);
        let held_sample = rng.next_bipolar_f64();
        Ok(Self {
            sample_rate_hz: sr,
            config,
            phase: 0.0,
            dt,
            rng,
            held_sample,
        })
    }

    /// Resets LFO phase and sample-and-hold PRNG deterministically.
    pub fn reset(&mut self) {
        self.phase = 0.0;
        self.rng = SplitMix64::new(self.config.seed);
        self.held_sample = self.rng.next_bipolar_f64();
    }

    /// Updates LFO configuration (**CWE-20**).
    pub fn set_config(&mut self, config: LfoConfig) -> Result<(), SynthError> {
        validate_range("rate_hz", config.rate_hz, 0.0, MAX_LFO_RATE_HZ)?;
        self.dt = flush_coeff(config.rate_hz / self.sample_rate_hz);
        self.config = config;
        Ok(())
    }

    /// Advances the LFO by one sample and returns `[-1.0, 1.0]` (bipolar) or `[0.0, 1.0]` (unipolar).
    #[inline]
    pub fn next_sample(&mut self) -> f64 {
        let p = self.phase;
        let bipolar = match self.config.waveform {
            LfoWaveform::Sine => (TAU * p).sin(),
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
            LfoWaveform::SampleAndHold => self.held_sample,
        };

        let out = if self.config.bipolar {
            bipolar
        } else {
            0.5 * (bipolar + 1.0)
        };

        let mut next_p = p + self.dt;
        if next_p >= 1.0 {
            next_p -= 1.0;
            if matches!(self.config.waveform, LfoWaveform::SampleAndHold) {
                self.held_sample = self.rng.next_bipolar_f64();
            }
        }
        self.phase = next_p;
        flush_coeff(out)
    }
}
