//! Sample-accurate 6-stage DAHDSR envelope generator (`DAW01`).
//!
//! ```text
//!   note_on() ──► Delay ──► Attack ──► Hold ──► Decay ──► Sustain (held)
//!                                                              │
//!   Idle ◄──────────────────────── Release ◄───── note_off() ──┘
//! ```

use crate::curve::{shape_unit, CurveShape};
use crate::error::{
    checked_sum_samples, duration_to_samples, flush_denormal_unchecked, validate_block_len,
    validate_sample_rate, validate_unit_interval, EnvelopeLfoError,
};

/// Active phase of a [`DahdsrEnvelope`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DahdsrStage {
    Idle,
    Delay,
    Attack,
    Hold,
    Decay,
    Sustain,
    Release,
}

/// How [`DahdsrEnvelope::note_on`] behaves when a voice is already active.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TriggerMode {
    /// Reset level to `0.0` and restart from `Delay`.
    #[default]
    Retrigger,
    /// Preserve active envelope progression (`Delay`..`Sustain`) without
    /// re-attacking; if releasing, re-attack smoothly from the current level.
    Legato,
    /// Start a new `Delay`/`Attack` cycle anchored at the current output level
    /// so voice stealing avoids discontinuous clicks.
    Steal,
}

/// Parameters configuring a [`DahdsrEnvelope`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DahdsrConfig {
    pub delay_seconds: f64,
    pub attack_seconds: f64,
    pub hold_seconds: f64,
    pub decay_seconds: f64,
    pub sustain_level: f64,
    pub release_seconds: f64,
    pub attack_curve: CurveShape,
    pub decay_curve: CurveShape,
    pub release_curve: CurveShape,
    pub trigger_mode: TriggerMode,
}

impl Default for DahdsrConfig {
    fn default() -> Self {
        Self {
            delay_seconds: 0.0,
            attack_seconds: 0.01,
            hold_seconds: 0.0,
            decay_seconds: 0.1,
            sustain_level: 0.7,
            release_seconds: 0.2,
            attack_curve: CurveShape::Linear,
            decay_curve: CurveShape::Logarithmic,
            release_curve: CurveShape::Logarithmic,
            trigger_mode: TriggerMode::Retrigger,
        }
    }
}

/// Sample-accurate DAHDSR envelope generator.
#[derive(Debug, Clone)]
pub struct DahdsrEnvelope {
    sample_rate_hz: f64,
    config: DahdsrConfig,
    delay_samples: u64,
    attack_samples: u64,
    hold_samples: u64,
    decay_samples: u64,
    release_samples: u64,
    stage: DahdsrStage,
    stage_sample: u64,
    level: f64,
    attack_start_level: f64,
    release_start_level: f64,
}

impl DahdsrEnvelope {
    /// Construct a validated [`DahdsrEnvelope`] initialized in [`DahdsrStage::Idle`].
    pub fn new(sample_rate_hz: f64, config: DahdsrConfig) -> Result<Self, EnvelopeLfoError> {
        let rate = validate_sample_rate(sample_rate_hz)?;
        let (clean, counts) = Self::validate_config(rate, config)?;
        Ok(Self {
            sample_rate_hz: rate,
            config: clean,
            delay_samples: counts[0],
            attack_samples: counts[1],
            hold_samples: counts[2],
            decay_samples: counts[3],
            release_samples: counts[4],
            stage: DahdsrStage::Idle,
            stage_sample: 0,
            level: 0.0,
            attack_start_level: 0.0,
            release_start_level: 0.0,
        })
    }

    fn validate_config(
        sample_rate_hz: f64,
        config: DahdsrConfig,
    ) -> Result<(DahdsrConfig, [u64; 5]), EnvelopeLfoError> {
        let sustain = validate_unit_interval("sustain_level", config.sustain_level)?;
        let delay = duration_to_samples("delay_seconds", config.delay_seconds, sample_rate_hz)?;
        let attack = duration_to_samples("attack_seconds", config.attack_seconds, sample_rate_hz)?;
        let hold = duration_to_samples("hold_seconds", config.hold_seconds, sample_rate_hz)?;
        let decay = duration_to_samples("decay_seconds", config.decay_seconds, sample_rate_hz)?;
        let release =
            duration_to_samples("release_seconds", config.release_seconds, sample_rate_hz)?;
        let _total = checked_sum_samples(&[delay, attack, hold, decay, release])?;
        let clean = DahdsrConfig {
            delay_seconds: flush_denormal_unchecked(config.delay_seconds),
            attack_seconds: flush_denormal_unchecked(config.attack_seconds),
            hold_seconds: flush_denormal_unchecked(config.hold_seconds),
            decay_seconds: flush_denormal_unchecked(config.decay_seconds),
            sustain_level: sustain,
            release_seconds: flush_denormal_unchecked(config.release_seconds),
            ..config
        };
        Ok((clean, [delay, attack, hold, decay, release]))
    }

    /// Update the envelope configuration after validating all fields.
    pub fn set_config(&mut self, config: DahdsrConfig) -> Result<(), EnvelopeLfoError> {
        let (clean, counts) = Self::validate_config(self.sample_rate_hz, config)?;
        self.config = clean;
        self.delay_samples = counts[0];
        self.attack_samples = counts[1];
        self.hold_samples = counts[2];
        self.decay_samples = counts[3];
        self.release_samples = counts[4];
        Ok(())
    }

    /// Update the sample rate and recompute discrete stage lengths.
    pub fn set_sample_rate(&mut self, sample_rate_hz: f64) -> Result<(), EnvelopeLfoError> {
        let rate = validate_sample_rate(sample_rate_hz)?;
        let (_, counts) = Self::validate_config(rate, self.config)?;
        self.sample_rate_hz = rate;
        self.delay_samples = counts[0];
        self.attack_samples = counts[1];
        self.hold_samples = counts[2];
        self.decay_samples = counts[3];
        self.release_samples = counts[4];
        Ok(())
    }

    /// Current envelope stage.
    #[inline]
    pub fn stage(&self) -> DahdsrStage {
        self.stage
    }

    /// Current output level in `[0.0, 1.0]`.
    #[inline]
    pub fn level(&self) -> f64 {
        self.level
    }

    /// Configured sample rate in Hertz.
    #[inline]
    pub fn sample_rate_hz(&self) -> f64 {
        self.sample_rate_hz
    }

    /// Reset immediately to [`DahdsrStage::Idle`] with output `0.0`.
    pub fn reset(&mut self) {
        self.stage = DahdsrStage::Idle;
        self.stage_sample = 0;
        self.level = 0.0;
        self.attack_start_level = 0.0;
        self.release_start_level = 0.0;
    }

    /// Trigger note-on according to the configured [`TriggerMode`].
    pub fn note_on(&mut self) {
        match self.config.trigger_mode {
            TriggerMode::Retrigger => {
                self.level = 0.0;
                self.attack_start_level = 0.0;
                self.enter_stage(DahdsrStage::Delay);
            }
            TriggerMode::Legato => match self.stage {
                DahdsrStage::Idle => {
                    self.level = 0.0;
                    self.attack_start_level = 0.0;
                    self.enter_stage(DahdsrStage::Delay);
                }
                DahdsrStage::Release => {
                    self.attack_start_level = self.level;
                    self.enter_stage(DahdsrStage::Attack);
                }
                DahdsrStage::Delay
                | DahdsrStage::Attack
                | DahdsrStage::Hold
                | DahdsrStage::Decay
                | DahdsrStage::Sustain => {}
            },
            TriggerMode::Steal => {
                self.attack_start_level = self.level;
                self.enter_stage(DahdsrStage::Delay);
            }
        }
    }

    /// Trigger note-off, transitioning into [`DahdsrStage::Release`] if active.
    pub fn note_off(&mut self) {
        match self.stage {
            DahdsrStage::Idle | DahdsrStage::Release => {}
            _ => {
                self.release_start_level = self.level;
                self.enter_stage(DahdsrStage::Release);
            }
        }
    }

    /// Enter `target` and skip any zero-duration stages iteratively (at most 5 steps).
    fn enter_stage(&mut self, mut target: DahdsrStage) {
        for _ in 0..6 {
            self.stage_sample = 0;
            match target {
                DahdsrStage::Delay => {
                    if self.delay_samples > 0 {
                        self.stage = DahdsrStage::Delay;
                        return;
                    }
                    target = DahdsrStage::Attack;
                }
                DahdsrStage::Attack => {
                    if self.attack_samples > 0 {
                        self.stage = DahdsrStage::Attack;
                        return;
                    }
                    self.level = 1.0;
                    target = DahdsrStage::Hold;
                }
                DahdsrStage::Hold => {
                    if self.hold_samples > 0 {
                        self.level = 1.0;
                        self.stage = DahdsrStage::Hold;
                        return;
                    }
                    target = DahdsrStage::Decay;
                }
                DahdsrStage::Decay => {
                    if self.decay_samples > 0 {
                        self.stage = DahdsrStage::Decay;
                        return;
                    }
                    self.level = self.config.sustain_level;
                    target = DahdsrStage::Sustain;
                }
                DahdsrStage::Sustain => {
                    self.level = self.config.sustain_level;
                    self.stage = DahdsrStage::Sustain;
                    return;
                }
                DahdsrStage::Release => {
                    if self.release_samples > 0 {
                        self.stage = DahdsrStage::Release;
                        return;
                    }
                    self.level = 0.0;
                    target = DahdsrStage::Idle;
                }
                DahdsrStage::Idle => {
                    self.level = 0.0;
                    self.stage = DahdsrStage::Idle;
                    return;
                }
            }
        }
    }

    /// Advance the envelope by one sample and return the output in `[0.0, 1.0]`.
    pub fn next_sample(&mut self) -> f64 {
        match self.stage {
            DahdsrStage::Idle => {
                self.level = 0.0;
                0.0
            }
            DahdsrStage::Delay => {
                let out = self.attack_start_level;
                self.level = out;
                self.stage_sample += 1;
                if self.stage_sample >= self.delay_samples {
                    self.enter_stage(DahdsrStage::Attack);
                }
                out
            }
            DahdsrStage::Attack => {
                let n = self.attack_samples.max(1);
                let next_idx = self.stage_sample + 1;
                let u = (next_idx as f64) / (n as f64);
                let shaped = shape_unit(u, self.config.attack_curve);
                let val = self.attack_start_level + (1.0 - self.attack_start_level) * shaped;
                let out = flush_denormal_unchecked(val.clamp(0.0, 1.0));
                self.level = out;
                self.stage_sample = next_idx;
                if self.stage_sample >= self.attack_samples {
                    self.level = 1.0;
                    self.enter_stage(DahdsrStage::Hold);
                }
                out
            }
            DahdsrStage::Hold => {
                let out = 1.0;
                self.level = out;
                self.stage_sample += 1;
                if self.stage_sample >= self.hold_samples {
                    self.enter_stage(DahdsrStage::Decay);
                }
                out
            }
            DahdsrStage::Decay => {
                let n = self.decay_samples.max(1);
                let next_idx = self.stage_sample + 1;
                let u = (next_idx as f64) / (n as f64);
                let shaped = shape_unit(u, self.config.decay_curve);
                let val = 1.0 + (self.config.sustain_level - 1.0) * shaped;
                let out = flush_denormal_unchecked(val.clamp(0.0, 1.0));
                self.level = out;
                self.stage_sample = next_idx;
                if self.stage_sample >= self.decay_samples {
                    self.level = self.config.sustain_level;
                    self.enter_stage(DahdsrStage::Sustain);
                }
                out
            }
            DahdsrStage::Sustain => {
                self.level = self.config.sustain_level;
                self.level
            }
            DahdsrStage::Release => {
                let n = self.release_samples.max(1);
                let next_idx = self.stage_sample + 1;
                let u = (next_idx as f64) / (n as f64);
                let shaped = shape_unit(u, self.config.release_curve);
                let val = self.release_start_level * (1.0 - shaped);
                let out = flush_denormal_unchecked(val.clamp(0.0, 1.0));
                self.level = out;
                self.stage_sample = next_idx;
                if self.stage_sample >= self.release_samples {
                    self.level = 0.0;
                    self.enter_stage(DahdsrStage::Idle);
                }
                out
            }
        }
    }

    /// Fill `output` with sample-accurate envelope values, guarding against oversized blocks (**CWE-400**).
    pub fn process_block(&mut self, output: &mut [f64]) -> Result<(), EnvelopeLfoError> {
        validate_block_len(output.len())?;
        for slot in output.iter_mut() {
            *slot = self.next_sample();
        }
        Ok(())
    }
}
