//! DC Offset Removal (`DcRemover`) and offline Neumaier mean subtraction (`AUD03 §6`).
//!
//! ## Literate Design Overview
//!
//! A DC offset shifts an audio waveform vertically away from zero, wasting
//! headroom and introducing clicks at edit boundaries.
//!
//! [`DcRemover`] implements a self-contained passive 1-pole DC-blocking
//! high-pass filter (zero `dsp-filters/` dependency):
//!
//! ```text
//!   y[n] = g * (x[n] - x[n - 1]) + R * y[n - 1]
//!   where R in [0.95, 0.9999], g = 0.5 * (1.0 + R)
//! ```
//!
//! - Zero at `z = 1` (`DC = 0 Hz`): exact `0.0` DC transmission.
//! - Real pole at `z = R`: strictly inside the unit circle (`|p| = R < 1.0`)
//!   with `1 - R in [1.0e-4, 0.05]` bounded away from zero.
//! - Passive gain normalization `g = 0.5 * (1 + R)`: at Nyquist (`z = -1`),
//!   `|H(-1)| = 0.5 * (1 + R) * 2 / (1 + R) = 1.0`, so `|H(e^{j\omega})| <= 1.0`
//!   at every frequency.
//!
//! For offline whole-buffer correction without high-pass phase shift,
//! [`remove_dc_mean`] and [`remove_dc_mean_inplace`] subtract the exact
//! Neumaier-compensated arithmetic mean.

use crate::error::{
    canonicalize_sample, finish_output_sample, flush_denormal_unchecked, validate_channels,
    validate_finite_range, validate_mono_samples_with_budget, RestorationError, WorkBudget,
    MAX_DC_POLE_R, MIN_DC_POLE_R,
};

/// Configuration for [`DcRemover`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DcRemoverConfig {
    /// Pole radius `R` in `[0.95, 0.9999]` (default `0.995`).
    pub pole_r: f64,
}

impl Default for DcRemoverConfig {
    fn default() -> Self {
        Self { pole_r: 0.995 }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Default)]
struct DcChannelState {
    x_prev: f64,
    y_prev: f64,
}

/// Self-contained passive 1-pole DC-blocking high-pass filter (`AUD03 §6`).
#[derive(Debug, Clone, PartialEq)]
pub struct DcRemover {
    pole_r: f64,
    gain: f64,
    channels: usize,
    states: Vec<DcChannelState>,
}

impl DcRemover {
    /// Construct a [`DcRemover`] for `channels` (`1..=MAX_CHANNELS`) with validated `pole_r`.
    pub fn new(channels: usize, config: DcRemoverConfig) -> Result<Self, RestorationError> {
        let ch = validate_channels(channels)?;
        let r = validate_finite_range("pole_r", config.pole_r, MIN_DC_POLE_R, MAX_DC_POLE_R)?;
        let one_minus_r = 1.0 - r;
        if !one_minus_r.is_finite() || one_minus_r <= 0.0 {
            return Err(RestorationError::UnstableFilter {
                detail: format!("1 - R must be strictly positive, got {one_minus_r}"),
            });
        }
        let gain = 0.5 * (1.0 + r);
        Ok(Self {
            pole_r: r,
            gain,
            channels: ch,
            states: vec![DcChannelState::default(); ch],
        })
    }

    /// Configured pole radius `R` (`|p| < 1.0`).
    #[inline]
    pub fn pole_r(&self) -> f64 {
        self.pole_r
    }

    /// Configured channel count.
    #[inline]
    pub fn channels(&self) -> usize {
        self.channels
    }

    /// Zero all filter delay memory.
    pub fn reset(&mut self) {
        self.states.fill(DcChannelState::default());
    }

    /// Process a single channel slice, returning a new buffer (transactional on error).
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

    /// Process a single channel slice in-place charging an external [`WorkBudget`].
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

        let mut st = self.states[channel_idx];
        let mut staged = Vec::with_capacity(samples.len());
        for &raw in samples.iter() {
            budget.charge(1)?;
            let x = flush_denormal_unchecked(raw);
            let y_raw = self.gain * (x - st.x_prev) + self.pole_r * st.y_prev;
            let y = finish_output_sample(y_raw)?;
            st.x_prev = x;
            st.y_prev = y;
            staged.push(y);
        }

        self.states[channel_idx] = st;
        samples.copy_from_slice(&staged);
        Ok(())
    }
}

/// Subtract the Neumaier-compensated mean from a mono slice in-place, returning
/// the subtracted mean (atomic on error).
pub fn remove_dc_mean_inplace(samples: &mut [f64]) -> Result<f64, RestorationError> {
    let mut budget = WorkBudget::default();
    remove_dc_mean_with_budget(samples, &mut budget)
}

/// Return a DC-centered copy of `samples` via Neumaier-compensated mean subtraction.
pub fn remove_dc_mean(samples: &[f64]) -> Result<Vec<f64>, RestorationError> {
    let mut out = samples.to_vec();
    let _ = remove_dc_mean_inplace(&mut out)?;
    Ok(out)
}

pub(crate) fn remove_dc_mean_with_budget(
    samples: &mut [f64],
    budget: &mut WorkBudget,
) -> Result<f64, RestorationError> {
    validate_mono_samples_with_budget(samples, "sample", budget)?;
    if samples.is_empty() {
        return Ok(0.0);
    }

    // Pass 1: Neumaier compensated sum to avoid catastrophic cancellation on large blocks.
    let mut sum = 0.0_f64;
    let mut c = 0.0_f64;
    for &raw in samples.iter() {
        budget.charge(1)?;
        let x = canonicalize_sample("sample", raw)?;
        let t = sum + x;
        if sum.abs() >= x.abs() {
            c += (sum - t) + x;
        } else {
            c += (x - t) + sum;
        }
        sum = t;
    }
    let total = sum + c;
    if !total.is_finite() {
        return Err(RestorationError::NonFiniteOutput);
    }
    let mean = flush_denormal_unchecked(total / (samples.len() as f64));
    if !mean.is_finite() {
        return Err(RestorationError::NonFiniteOutput);
    }

    // Pass 2: subtract mean into staged buffer before committing.
    let mut staged = Vec::with_capacity(samples.len());
    for &raw in samples.iter() {
        budget.charge(1)?;
        let x = flush_denormal_unchecked(raw);
        staged.push(finish_output_sample(x - mean)?);
    }
    samples.copy_from_slice(&staged);
    Ok(mean)
}
