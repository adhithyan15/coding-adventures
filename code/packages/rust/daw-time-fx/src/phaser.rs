//! All-Pass Phaser (`Phaser`, `PhaserConfig`).
//!
//! Cascades `1..=MAX_STAGES` (`16`) bilinear 1st-order all-pass stages per
//! channel swept exponentially by an LFO across a bounded Hz range strictly
//! below Nyquist (`0 < min_freq_hz <= max_freq_hz < 0.495 * sample_rate_hz`),
//! with bounded feedback (`|g| <= 0.995`) and FTZ denormal flushing.

use std::f64::consts::{PI, TAU};

use crate::error::{
    advance_phase, convex_mix, flush_denormal, validate_block_mutable, validate_channels,
    validate_feedback, validate_nyquist_freq, validate_range, validate_sample_rate, TimeFxError,
    MAX_LFO_RATE_HZ, MAX_STAGES,
};

/// Configuration for [`Phaser`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PhaserConfig {
    /// Number of cascaded 1st-order all-pass stages (`1..=MAX_STAGES`).
    pub stages: usize,
    /// Lower LFO sweep break frequency in Hz (`> 0.0`).
    pub min_freq_hz: f64,
    /// Upper LFO sweep break frequency in Hz (`>= min_freq_hz`, `< 0.495 * sample_rate_hz`).
    pub max_freq_hz: f64,
    /// LFO sweep rate in Hz (`0.0..=MAX_LFO_RATE_HZ`).
    pub rate_hz: f64,
    /// Outer feedback gain `g` in `[-MAX_FEEDBACK, MAX_FEEDBACK]` (`|g| <= 0.995`).
    pub feedback: f64,
    /// Stereo LFO phase spread across channels in `[0.0, 1.0]`.
    pub phase_spread: f64,
    /// Dry/wet mix in `[0.0, 1.0]` (`0.5` yields classic deep notch cancellation).
    pub mix: f64,
}

impl Default for PhaserConfig {
    fn default() -> Self {
        Self {
            stages: 6,
            min_freq_hz: 250.0,
            max_freq_hz: 2_400.0,
            rate_hz: 0.5,
            feedback: 0.5,
            phase_spread: 0.25,
            mix: 0.5,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
struct PhaserChannelState {
    stages: Vec<f64>,
    prev_out: f64,
}

/// Cascaded 1st-order All-Pass Phaser processor (`DAW06`).
#[derive(Debug, Clone, PartialEq)]
pub struct Phaser {
    sample_rate_hz: f64,
    channels: usize,
    config: PhaserConfig,
    state: Vec<PhaserChannelState>,
    lfo_phase: f64,
}

impl Phaser {
    /// Creates a new [`Phaser`] processor.
    pub fn new(
        sample_rate_hz: f64,
        channels: usize,
        config: PhaserConfig,
    ) -> Result<Self, TimeFxError> {
        let sr = validate_sample_rate(sample_rate_hz)?;
        let ch = validate_channels(channels)?;
        validate_phaser_config(sr, &config)?;

        let state = vec![
            PhaserChannelState {
                stages: vec![0.0; config.stages],
                prev_out: 0.0,
            };
            ch
        ];

        Ok(Self {
            sample_rate_hz: sr,
            channels: ch,
            config,
            state,
            lfo_phase: 0.0,
        })
    }

    /// Resets all all-pass filter states and LFO phase to zero.
    pub fn reset(&mut self) {
        for ch in &mut self.state {
            ch.stages.fill(0.0);
            ch.prev_out = 0.0;
        }
        self.lfo_phase = 0.0;
    }

    /// Returns the configured sample rate in Hz.
    pub fn sample_rate_hz(&self) -> f64 {
        self.sample_rate_hz
    }

    /// Returns the channel count.
    pub fn channels(&self) -> usize {
        self.channels
    }

    /// Returns the active configuration.
    pub fn config(&self) -> PhaserConfig {
        self.config
    }

    /// Processes a multichannel block in-place with strict transactional error atomicity.
    pub fn process_block(&mut self, channels: &mut [&mut [f64]]) -> Result<(), TimeFxError> {
        let frames = validate_block_mutable(channels, self.channels)?;
        if frames == 0 {
            return Ok(());
        }

        let mut next_state = self.state.clone();
        let mut phase = self.lfo_phase;
        let mut staged_out = vec![vec![0.0; frames]; self.channels];

        let min_hz = self.config.min_freq_hz;
        let ratio = self.config.max_freq_hz / min_hz;
        let fb = self.config.feedback;
        let mix = self.config.mix;

        for f in 0..frames {
            for (c, ch_state) in next_state.iter_mut().enumerate() {
                let dry = channels[c][f];
                let ch_phase = if self.channels > 1 {
                    phase
                        + self.config.phase_spread * TAU * (c as f64) / (self.channels as f64)
                } else {
                    phase
                };
                let lfo_u = 0.5 * (1.0 + ch_phase.sin());
                let fc = min_hz * ratio.powf(lfo_u);
                let t = (PI * fc / self.sample_rate_hz).tan();
                let a = (t - 1.0) / (t + 1.0);

                let mut sig = flush_denormal(dry + fb * ch_state.prev_out)?;
                for s_reg in &mut ch_state.stages {
                    let y = flush_denormal(a * sig + *s_reg)?;
                    *s_reg = flush_denormal(sig - a * y)?;
                    sig = y;
                }
                ch_state.prev_out = sig;
                staged_out[c][f] = convex_mix(dry, sig, mix)?;
            }

            phase = advance_phase(phase, self.config.rate_hz, self.sample_rate_hz);
        }

        for (c, ch_out) in staged_out.iter().enumerate() {
            channels[c].copy_from_slice(ch_out);
        }
        self.state = next_state;
        self.lfo_phase = phase;
        Ok(())
    }
}

/// Validates [`PhaserConfig`].
fn validate_phaser_config(
    sample_rate_hz: f64,
    config: &PhaserConfig,
) -> Result<(), TimeFxError> {
    if config.stages == 0 {
        return Err(TimeFxError::ZeroDimension { field: "stages" });
    }
    if config.stages > MAX_STAGES {
        return Err(TimeFxError::LimitExceeded {
            limit: "MAX_STAGES",
            actual: config.stages,
            max: MAX_STAGES,
        });
    }
    let min_hz = validate_nyquist_freq("min_freq_hz", config.min_freq_hz, sample_rate_hz)?;
    let max_hz = validate_nyquist_freq("max_freq_hz", config.max_freq_hz, sample_rate_hz)?;
    if min_hz > max_hz {
        return Err(TimeFxError::OutOfRange {
            field: "min_freq_hz",
            detail: format!("min_freq_hz ({min_hz}) > max_freq_hz ({max_hz})"),
        });
    }
    validate_range("rate_hz", config.rate_hz, 0.0, MAX_LFO_RATE_HZ)?;
    validate_feedback("feedback", config.feedback)?;
    validate_range("phase_spread", config.phase_spread, 0.0, 1.0)?;
    validate_range("mix", config.mix, 0.0, 1.0)?;
    Ok(())
}
