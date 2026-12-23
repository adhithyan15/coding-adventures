//! 50/60 Hz Harmonic De-Hummer (`DeHummer`, `AUD03 §4`).
//!
//! ## Literate Design Overview
//!
//! Mains AC interference couples into analog recordings at `50.0 Hz` (Europe/Asia)
//! or `60.0 Hz` (North America) together with odd/even harmonics `2*f0, ..., K*f0`.
//!
//! [`DeHummer`] builds a self-contained cascade of up to `MAX_HUM_HARMONICS = 10`
//! 2nd-order DFII-T RBJ biquad notch filters (zero `dsp-filters/` dependency):
//!
//! ```text
//!   w0 = 2 * pi * (h * f0) / fs,   alpha = sin(w0) / (2 * Q)
//!   H_h(z) = (1 - 2*cos(w0)*z^-1 + z^-2) / ((1+alpha) - 2*cos(w0)*z^-1 + (1-alpha)*z^-2)
//! ```
//!
//! Every harmonic with `h * f0 < 0.495 * sample_rate_hz` is verified against the
//! Jury stability triangle and exact pole-radius bound `max(|p1|, |p2|) < 1.0`.

use std::f64::consts::PI;

use crate::error::{
    finalize_biquad, finish_output_sample, flush_denormal_unchecked, validate_channels,
    validate_mono_samples_with_budget, validate_positive_nonzero, validate_sample_rate,
    BiquadCoeffs, BiquadState, RestorationError, WorkBudget, MAX_HUM_HARMONICS,
    NYQUIST_GUARD_RATIO,
};

/// Mains hum fundamental frequency (`50.0 Hz` or `60.0 Hz`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HumFrequency {
    /// 50 Hz mains fundamental.
    Hz50,
    /// 60 Hz mains fundamental.
    Hz60,
}

impl HumFrequency {
    /// Fundamental frequency in Hertz.
    #[inline]
    pub const fn hz(self) -> f64 {
        match self {
            Self::Hz50 => 50.0,
            Self::Hz60 => 60.0,
        }
    }
}

/// Configuration for [`DeHummer`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DeHummerConfig {
    /// Mains fundamental (`50.0 Hz` or `60.0 Hz`).
    pub fundamental: HumFrequency,
    /// Number of harmonics `1..=10` (default `5`).
    pub harmonics: usize,
    /// Notch filter Q factor in `[1.0, 100.0]` (default `30.0`).
    pub q: f64,
}

impl Default for DeHummerConfig {
    fn default() -> Self {
        Self {
            fundamental: HumFrequency::Hz60,
            harmonics: 5,
            q: 30.0,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
struct NotchStage {
    freq_hz: f64,
    coeffs: BiquadCoeffs,
    states: Vec<BiquadState>,
}

/// Self-contained pole-checked harmonic notch cascade (`AUD03 §4`).
#[derive(Debug, Clone, PartialEq)]
pub struct DeHummer {
    sample_rate_hz: f64,
    channels: usize,
    config: DeHummerConfig,
    stages: Vec<NotchStage>,
}

impl DeHummer {
    /// Construct a pole-checked [`DeHummer`] for `sample_rate_hz` and `channels`.
    pub fn new(
        sample_rate_hz: f64,
        channels: usize,
        config: DeHummerConfig,
    ) -> Result<Self, RestorationError> {
        let sr = validate_sample_rate(sample_rate_hz)?;
        let ch = validate_channels(channels)?;
        if config.harmonics == 0 {
            return Err(RestorationError::ZeroDimension { field: "harmonics" });
        }
        if config.harmonics > MAX_HUM_HARMONICS {
            return Err(RestorationError::LimitExceeded {
                limit: "MAX_HUM_HARMONICS",
                actual: config.harmonics as u64,
                max: MAX_HUM_HARMONICS as u64,
            });
        }
        let q = validate_positive_nonzero("q", config.q, 1.0, 100.0)?;

        let nyquist_limit = NYQUIST_GUARD_RATIO * sr;
        let f0 = config.fundamental.hz();
        let mut stages = Vec::with_capacity(config.harmonics);
        for h in 1..=config.harmonics {
            let freq_hz = f0 * (h as f64);
            if freq_hz >= nyquist_limit {
                break;
            }
            let w0 = (2.0 * PI * freq_hz) / sr;
            let cos_w0 = w0.cos();
            let sin_w0 = w0.sin();
            let alpha = sin_w0 / (2.0 * q);
            if !alpha.is_finite() || alpha <= 0.0 {
                return Err(RestorationError::UnstableFilter {
                    detail: format!("invalid notch alpha for harmonic {h} ({freq_hz} Hz)"),
                });
            }
            let coeffs = finalize_biquad(
                1.0,
                -2.0 * cos_w0,
                1.0,
                1.0 + alpha,
                -2.0 * cos_w0,
                1.0 - alpha,
            )?;
            stages.push(NotchStage {
                freq_hz,
                coeffs,
                states: vec![BiquadState::default(); ch],
            });
        }

        Ok(Self {
            sample_rate_hz: sr,
            channels: ch,
            config: DeHummerConfig { q, ..config },
            stages,
        })
    }

    /// Configured sample rate in Hertz.
    #[inline]
    pub fn sample_rate_hz(&self) -> f64 {
        self.sample_rate_hz
    }

    /// Configured channel count.
    #[inline]
    pub fn channels(&self) -> usize {
        self.channels
    }

    /// Number of active notch stages below Nyquist (`1..=MAX_HUM_HARMONICS`).
    #[inline]
    pub fn stage_count(&self) -> usize {
        self.stages.len()
    }

    /// Center frequency of notch stage `index` in Hertz.
    pub fn stage_freq_hz(&self, index: usize) -> Option<f64> {
        self.stages.get(index).map(|s| s.freq_hz)
    }

    /// Proven maximum discrete pole radius `max(|p1|, |p2|) < 1.0` for stage `index`.
    pub fn stage_max_pole_radius(&self, index: usize) -> Option<f64> {
        self.stages.get(index).map(|s| s.coeffs.max_pole_radius)
    }

    /// Configured parameters.
    #[inline]
    pub fn config(&self) -> DeHummerConfig {
        self.config
    }

    /// Reset all harmonic notch delay states to zero.
    pub fn reset(&mut self) {
        for stage in &mut self.stages {
            stage.states.fill(BiquadState::default());
        }
    }

    /// Process a single channel slice, returning a filtered buffer (atomic on error).
    pub fn process(&mut self, channel_idx: usize, input: &[f64]) -> Result<Vec<f64>, RestorationError> {
        let mut out = input.to_vec();
        let mut budget = WorkBudget::default();
        self.process_channel_with_budget(channel_idx, &mut out, &mut budget)?;
        Ok(out)
    }

    /// Process a single channel slice in-place atomically.
    pub fn process_inplace(
        &mut self,
        channel_idx: usize,
        samples: &mut [f64],
    ) -> Result<(), RestorationError> {
        let mut budget = WorkBudget::default();
        self.process_channel_with_budget(channel_idx, samples, &mut budget)
    }

    pub(crate) fn process_channel_with_budget(
        &mut self,
        channel_idx: usize,
        samples: &mut [f64],
        budget: &mut WorkBudget,
    ) -> Result<(), RestorationError> {
        if channel_idx >= self.channels {
            return Err(RestorationError::ShapeMismatch {
                detail: format!(
                    "channel index {channel_idx} out of range ({} channels)",
                    self.channels
                ),
            });
        }
        validate_mono_samples_with_budget(samples, "sample", budget)?;
        if samples.is_empty() {
            return Ok(());
        }

        let mut staged_states: Vec<BiquadState> =
            self.stages.iter().map(|s| s.states[channel_idx]).collect();
        let mut staged_out = Vec::with_capacity(samples.len());

        for &raw in samples.iter() {
            let mut x = flush_denormal_unchecked(raw);
            if self.stages.is_empty() {
                budget.charge(1)?;
            } else {
                for (stage, st) in self.stages.iter().zip(staged_states.iter_mut()) {
                    budget.charge(1)?;
                    x = st.process_sample(&stage.coeffs, x)?;
                }
            }
            staged_out.push(finish_output_sample(x)?);
        }

        for (stage, st) in self.stages.iter_mut().zip(staged_states) {
            stage.states[channel_idx] = st;
        }
        samples.copy_from_slice(&staged_out);
        Ok(())
    }
}
