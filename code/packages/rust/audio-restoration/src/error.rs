//! Security bounds, numeric hygiene, shared `WorkBudget`, and fail-closed
//! error taxonomy for `audio-restoration` (`AUD03`).
//!
//! Every public constructor, processor, and chain operation enforces upfront
//! bounds and checked arithmetic against:
//! - **CWE-20**: Non-finite floats (`NaN`, `±Inf`), out-of-range parameters,
//!   excessive sample amplitudes (`|x| > MAX_SAMPLE_AMPLITUDE`), `-0.0`, and
//!   subnormals (`|x| < SUBNORMAL_THRESHOLD`).
//! - **CWE-190 / CWE-191**: Checked `u64` / `usize` arithmetic before any
//!   buffer allocation.
//! - **CWE-369**: Zero sample rate, zero Q, zero ratio, and division by tiny
//!   OLA window sums (`ola_norm <= COLA_NORM_FLOOR`).
//! - **CWE-400 / CWE-407**: Strict caps on channels (`16`), input frames
//!   (`1_048_576`), FFT size (`8_192`), click/clip runs (`128`), hum harmonics
//!   (`10`), chain stages (`16`), and per-call `WorkBudget` (`268_435_456`).
//! - **CWE-674**: Zero recursion across all modules.

use std::fmt;

/// Minimum supported channel count (`1`).
pub const MIN_CHANNELS: usize = 1;

/// Maximum supported channel count (**CWE-400**: `16`).
pub const MAX_CHANNELS: usize = 16;

/// Minimum supported audio sample rate in Hertz (**CWE-20**: `8,000` Hz).
pub const MIN_SAMPLE_RATE_HZ: f64 = 8_000.0;

/// Maximum supported audio sample rate in Hertz (**CWE-400**: `384,000` Hz).
pub const MAX_SAMPLE_RATE_HZ: f64 = 384_000.0;

/// Maximum frames processed per call (**CWE-400**: `1,048,576` = `2^20`).
pub const MAX_INPUT_FRAMES: usize = 1_048_576;

/// Maximum absolute audio sample amplitude accepted (**CWE-20**: `1.0e6`).
pub const MAX_SAMPLE_AMPLITUDE: f64 = 1.0e6;

/// Flush-to-Zero (FTZ) canonicalization threshold (**CWE-20**: `1.0e-30`).
pub const SUBNORMAL_THRESHOLD: f64 = 1.0e-30;

/// Safe COLA overlap-add normalization floor (`1.0e-3`).
///
/// Prevents dividing `f32` IFFT roundoff noise (`~1e-7`) by tiny boundary
/// `sum(w^2)` values on silent edges.
pub const COLA_NORM_FLOOR: f64 = 1.0e-3;

/// Minimum STFT FFT size (`64`).
pub const MIN_FFT_SIZE: usize = 64;

/// Maximum STFT FFT size (**CWE-400**: `8,192`).
pub const MAX_FFT_SIZE: usize = 8_192;

/// Maximum spectral noise reduction in decibels (`[0.0, 48.0]`).
pub const MAX_REDUCTION_DB: f64 = 48.0;

/// Maximum one-sided spectral frequency smoothing radius in bins (`<= 15`).
pub const MAX_FREQ_SMOOTHING_BINS: usize = 15;

/// Maximum strided frames sampled for median noise floor estimation (**CWE-400**).
pub const MAX_NOISE_STAT_FRAMES: usize = 512;

/// Maximum contiguous click run length repaired by [`crate::DeClicker`] (**CWE-400**: `128`).
pub const MAX_CLICK_RUN: usize = 128;

/// Maximum odd sliding-window width for [`crate::DeClicker`] (**CWE-400**: `65`).
pub const MAX_CLICK_WINDOW: usize = 65;

/// Maximum contiguous clipped run length repaired by [`crate::DeClipper`] (**CWE-400**: `128`).
pub const MAX_CLIP_RUN: usize = 128;

/// Minimum peak clipping threshold (`0.1`).
pub const MIN_CLIP_THRESHOLD: f64 = 0.1;

/// Maximum peak clipping threshold (`1.0`).
pub const MAX_CLIP_THRESHOLD: f64 = 1.0;

/// Maximum harmonic count for [`crate::DeHummer`] (`1..=10`).
pub const MAX_HUM_HARMONICS: usize = 10;

/// Minimum de-esser sibilance center frequency in Hertz (`2,000.0` Hz).
pub const MIN_DEESS_FREQ_HZ: f64 = 2_000.0;

/// Maximum de-esser sibilance center frequency in Hertz (`12,000.0` Hz).
pub const MAX_DEESS_FREQ_HZ: f64 = 12_000.0;

/// Minimum de-esser compression ratio (`1.0:1`).
pub const MIN_DEESS_RATIO: f64 = 1.0;

/// Maximum de-esser compression ratio (`20.0:1`).
pub const MAX_DEESS_RATIO: f64 = 20.0;

/// Minimum 1-pole DC blocker pole radius `R` (`0.95`).
pub const MIN_DC_POLE_R: f64 = 0.95;

/// Maximum 1-pole DC blocker pole radius `R` (`0.9999`, bounding `1 - R >= 1e-4`).
pub const MAX_DC_POLE_R: f64 = 0.9999;

/// Maximum processing stages in [`crate::RestorationChain`] (**CWE-400**: `16`).
pub const MAX_CHAIN_STAGES: usize = 16;

/// Shared per-call loop work budget (**CWE-400 / CWE-407**: `2^28 = 268,435,456`).
pub const MAX_WORK_BUDGET: u64 = 268_435_456;

/// Nyquist safety guard ratio (`freq_hz < 0.495 * sample_rate_hz`).
pub(crate) const NYQUIST_GUARD_RATIO: f64 = 0.495;

/// Fail-closed error taxonomy for `audio-restoration` (`AUD03`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RestorationError {
    /// Non-finite (`NaN` or `±Inf`) scalar or sample (**CWE-20**).
    NonFiniteInput { field: &'static str },
    /// Scalar parameter or sample magnitude outside allowed domain (**CWE-20**).
    InvalidParameter {
        field: &'static str,
        reason: String,
    },
    /// Zero divisor (`sample_rate_hz`, `q`, `ratio`, `a0`, etc.) (**CWE-369**).
    ZeroDivision { field: &'static str },
    /// Zero channel count or required non-empty dimension (**CWE-20 / CWE-369**).
    ZeroDimension { field: &'static str },
    /// Structural or `WorkBudget` cap exceeded (**CWE-400 / CWE-407**).
    LimitExceeded {
        limit: &'static str,
        actual: u64,
        max: u64,
    },
    /// Checked `u64` / `usize` arithmetic overflowed or underflowed (**CWE-190 / CWE-191**).
    ArithmeticOverflow { context: &'static str },
    /// Filter Jury triangle or pole-radius stability check failed (`|p| >= 1`) (**CWE-20**).
    UnstableFilter { detail: String },
    /// Multi-channel buffer shape mismatch against processor configuration.
    ShapeMismatch { detail: String },
    /// [`crate::SpectralDenoiser::process`] called before [`crate::SpectralDenoiser::capture_noise_profile`].
    MissingNoiseProfile,
    /// DSP computation produced a non-finite output value.
    NonFiniteOutput,
}

impl fmt::Display for RestorationError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NonFiniteInput { field } => {
                write!(f, "non-finite input (NaN/Inf) for '{field}'")
            }
            Self::InvalidParameter { field, reason } => {
                write!(f, "invalid parameter '{field}': {reason}")
            }
            Self::ZeroDivision { field } => {
                write!(f, "zero divisor rejected for '{field}'")
            }
            Self::ZeroDimension { field } => {
                write!(f, "zero dimension rejected for '{field}'")
            }
            Self::LimitExceeded { limit, actual, max } => {
                write!(f, "limit '{limit}' exceeded: {actual} > {max}")
            }
            Self::ArithmeticOverflow { context } => {
                write!(f, "arithmetic overflow during {context}")
            }
            Self::UnstableFilter { detail } => {
                write!(f, "filter failed pole stability check: {detail}")
            }
            Self::ShapeMismatch { detail } => {
                write!(f, "audio buffer shape mismatch: {detail}")
            }
            Self::MissingNoiseProfile => {
                write!(f, "spectral denoiser has no captured noise profile")
            }
            Self::NonFiniteOutput => {
                write!(f, "DSP computation produced non-finite output")
            }
        }
    }
}

impl std::error::Error for RestorationError {}

/// Shared per-call computational work budget (**CWE-400 / CWE-407**).
///
/// Every outer and inner loop charges `WorkBudget` so that multi-stage chains
/// and multi-channel calls fail closed deterministically instead of amplifying
/// into unbounded CPU consumption.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WorkBudget {
    remaining: u64,
    limit: u64,
}

impl WorkBudget {
    /// Create a fresh [`WorkBudget`] with the given maximum work units.
    pub fn new(limit: u64) -> Self {
        Self {
            remaining: limit,
            limit,
        }
    }

    /// Remaining work units before hitting `limit`.
    #[inline]
    pub fn remaining(&self) -> u64 {
        self.remaining
    }

    /// Maximum budget limit.
    #[inline]
    pub fn limit(&self) -> u64 {
        self.limit
    }

    /// Charge `units` against the remaining budget, failing closed with
    /// [`RestorationError::LimitExceeded`] on exhaustion.
    #[inline]
    pub fn charge(&mut self, units: u64) -> Result<(), RestorationError> {
        if units > self.remaining {
            let used = self.limit.saturating_sub(self.remaining);
            let actual = used.saturating_add(units);
            return Err(RestorationError::LimitExceeded {
                limit: "MAX_WORK_BUDGET",
                actual,
                max: self.limit,
            });
        }
        self.remaining -= units;
        Ok(())
    }
}

impl Default for WorkBudget {
    fn default() -> Self {
        Self::new(MAX_WORK_BUDGET)
    }
}

/// Flush `-0.0` and subnormal magnitudes (`|x| < SUBNORMAL_THRESHOLD`) to `+0.0`.
#[inline]
pub fn flush_denormal_unchecked(x: f64) -> f64 {
    if !x.is_finite() || x == 0.0 || x.abs() < SUBNORMAL_THRESHOLD {
        0.0
    } else {
        x
    }
}

/// Validate a finite scalar and canonicalize `-0.0` / subnormals to `+0.0`.
#[inline]
pub fn canonicalize_scalar(field: &'static str, x: f64) -> Result<f64, RestorationError> {
    if !x.is_finite() {
        return Err(RestorationError::NonFiniteInput { field });
    }
    Ok(flush_denormal_unchecked(x))
}

/// Validate a finite audio sample within `[-MAX_SAMPLE_AMPLITUDE, MAX_SAMPLE_AMPLITUDE]`
/// and canonicalize `-0.0` / subnormals to `+0.0`.
#[inline]
pub fn canonicalize_sample(field: &'static str, x: f64) -> Result<f64, RestorationError> {
    if !x.is_finite() {
        return Err(RestorationError::NonFiniteInput { field });
    }
    if x.abs() > MAX_SAMPLE_AMPLITUDE {
        return Err(RestorationError::InvalidParameter {
            field,
            reason: format!("|{x}| exceeds MAX_SAMPLE_AMPLITUDE ({MAX_SAMPLE_AMPLITUDE})"),
        });
    }
    Ok(flush_denormal_unchecked(x))
}

/// Validate a finite scalar within `[lo, hi]`.
#[inline]
pub fn validate_finite_range(
    field: &'static str,
    value: f64,
    lo: f64,
    hi: f64,
) -> Result<f64, RestorationError> {
    if !value.is_finite() {
        return Err(RestorationError::NonFiniteInput { field });
    }
    if !(lo..=hi).contains(&value) {
        return Err(RestorationError::InvalidParameter {
            field,
            reason: format!("{value} out of range [{lo}, {hi}]"),
        });
    }
    Ok(flush_denormal_unchecked(value))
}

/// Validate a positive non-zero scalar (`0.0` -> `ZeroDivision`, outside `[lo, hi]` -> `InvalidParameter`).
#[inline]
pub fn validate_positive_nonzero(
    field: &'static str,
    value: f64,
    lo: f64,
    hi: f64,
) -> Result<f64, RestorationError> {
    if !value.is_finite() {
        return Err(RestorationError::NonFiniteInput { field });
    }
    if value == 0.0 {
        return Err(RestorationError::ZeroDivision { field });
    }
    if !(lo..=hi).contains(&value) {
        return Err(RestorationError::InvalidParameter {
            field,
            reason: format!("{value} out of range [{lo}, {hi}]"),
        });
    }
    Ok(value)
}

/// Validate sample rate in `[MIN_SAMPLE_RATE_HZ, MAX_SAMPLE_RATE_HZ]` (`[8000, 384000]`).
#[inline]
pub fn validate_sample_rate(sample_rate_hz: f64) -> Result<f64, RestorationError> {
    let sr = validate_positive_nonzero(
        "sample_rate_hz",
        sample_rate_hz,
        MIN_SAMPLE_RATE_HZ,
        MAX_SAMPLE_RATE_HZ,
    )?;
    if !(1.0 / sr).is_finite() {
        return Err(RestorationError::InvalidParameter {
            field: "sample_rate_hz",
            reason: "reciprocal sample rate is non-finite".to_string(),
        });
    }
    Ok(sr)
}

/// Validate channel count in `[MIN_CHANNELS, MAX_CHANNELS]` (`1..=16`).
#[inline]
pub fn validate_channels(channels: usize) -> Result<usize, RestorationError> {
    if channels < MIN_CHANNELS {
        return Err(RestorationError::ZeroDimension { field: "channels" });
    }
    if channels > MAX_CHANNELS {
        return Err(RestorationError::LimitExceeded {
            limit: "MAX_CHANNELS",
            actual: channels as u64,
            max: MAX_CHANNELS as u64,
        });
    }
    Ok(channels)
}

/// Validate mono input slice length (`<= MAX_INPUT_FRAMES`) and sample finiteness/amplitude,
/// charging `budget` before scanning.
pub(crate) fn validate_mono_samples_with_budget(
    samples: &[f64],
    field: &'static str,
    budget: &mut WorkBudget,
) -> Result<(), RestorationError> {
    if samples.len() > MAX_INPUT_FRAMES {
        return Err(RestorationError::LimitExceeded {
            limit: "MAX_INPUT_FRAMES",
            actual: samples.len() as u64,
            max: MAX_INPUT_FRAMES as u64,
        });
    }
    budget.charge(samples.len() as u64)?;
    for &x in samples {
        let _ = canonicalize_sample(field, x)?;
    }
    Ok(())
}

/// Validate mutable multi-channel block shape and sample finiteness/amplitude,
/// charging `budget` BEFORE scanning samples or allocating staging buffers.
pub(crate) fn validate_mutable_audio_block_with_budget(
    expected_channels: usize,
    channels: &mut [&mut [f64]],
    budget: &mut WorkBudget,
) -> Result<usize, RestorationError> {
    if channels.len() != expected_channels {
        return Err(RestorationError::ShapeMismatch {
            detail: format!(
                "expected {expected_channels} channels, got {}",
                channels.len()
            ),
        });
    }
    let frames = channels.first().map_or(0, |ch| ch.len());
    if frames > MAX_INPUT_FRAMES {
        return Err(RestorationError::LimitExceeded {
            limit: "MAX_INPUT_FRAMES",
            actual: frames as u64,
            max: MAX_INPUT_FRAMES as u64,
        });
    }
    for (idx, ch) in channels.iter().enumerate() {
        if ch.len() != frames {
            return Err(RestorationError::ShapeMismatch {
                detail: format!(
                    "channel {idx} length {} does not match channel 0 length {frames}",
                    ch.len()
                ),
            });
        }
    }
    let total_samples = (expected_channels as u64)
        .checked_mul(frames as u64)
        .ok_or(RestorationError::ArithmeticOverflow {
            context: "audio_block_samples",
        })?;
    budget.charge(total_samples)?;
    for ch in channels.iter() {
        for &s in ch.iter() {
            let _ = canonicalize_sample("sample", s)?;
        }
    }
    Ok(frames)
}

/// Checked `usize` multiplication helper (**CWE-190 / CWE-789**).
#[inline]
pub(crate) fn checked_mul_usize(
    a: usize,
    b: usize,
    context: &'static str,
) -> Result<usize, RestorationError> {
    a.checked_mul(b)
        .ok_or(RestorationError::ArithmeticOverflow { context })
}

/// Checked `usize` addition helper (**CWE-190**).
#[inline]
pub(crate) fn checked_add_usize(
    a: usize,
    b: usize,
    context: &'static str,
) -> Result<usize, RestorationError> {
    a.checked_add(b)
        .ok_or(RestorationError::ArithmeticOverflow { context })
}

/// Normalized DFII-T 2nd-order biquad coefficients (`a0 = 1.0`) with proven pole radius.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct BiquadCoeffs {
    pub b0: f64,
    pub b1: f64,
    pub b2: f64,
    pub a1: f64,
    pub a2: f64,
    pub max_pole_radius: f64,
}

/// Per-channel DFII-T filter delay memory.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub(crate) struct BiquadState {
    pub z1: f64,
    pub z2: f64,
}

impl BiquadState {
    #[inline]
    pub fn process_sample(
        &mut self,
        c: &BiquadCoeffs,
        x: f64,
    ) -> Result<f64, RestorationError> {
        let out = c.b0 * x + self.z1;
        let next_z1 = c.b1 * x - c.a1 * out + self.z2;
        let next_z2 = c.b2 * x - c.a2 * out;
        if !out.is_finite() || !next_z1.is_finite() || !next_z2.is_finite() {
            return Err(RestorationError::NonFiniteOutput);
        }
        self.z1 = flush_denormal_unchecked(next_z1);
        self.z2 = flush_denormal_unchecked(next_z2);
        Ok(flush_denormal_unchecked(out))
    }
}

/// Verify the Jury stability triangle (`|a2| < 1`, `1 + a1 + a2 > 0`, `1 - a1 + a2 > 0`)
/// and return exact maximum discrete pole magnitude `max(|p1|, |p2|) < 1.0`.
pub(crate) fn verify_biquad_poles(a1: f64, a2: f64) -> Result<f64, RestorationError> {
    if !a1.is_finite() || !a2.is_finite() {
        return Err(RestorationError::UnstableFilter {
            detail: "non-finite denominator coefficients".to_string(),
        });
    }
    if a2.abs() >= 1.0 || (1.0 + a1 + a2) <= 0.0 || (1.0 - a1 + a2) <= 0.0 {
        return Err(RestorationError::UnstableFilter {
            detail: format!("Jury stability triangle violated (a1={a1}, a2={a2})"),
        });
    }
    let disc = a1 * a1 - 4.0 * a2;
    let max_radius = if disc < 0.0 {
        if a2 < 0.0 {
            return Err(RestorationError::UnstableFilter {
                detail: "negative a2 with negative discriminant".to_string(),
            });
        }
        a2.sqrt()
    } else {
        (a1.abs() + disc.sqrt()) * 0.5
    };
    if !max_radius.is_finite() || max_radius >= 1.0 {
        return Err(RestorationError::UnstableFilter {
            detail: format!("pole radius {max_radius} >= 1.0"),
        });
    }
    Ok(max_radius)
}

/// Normalize raw RBJ biquad coefficients (`b0, b1, b2, a0, a1, a2`) and prove `|p| < 1.0`.
pub(crate) fn finalize_biquad(
    b0: f64,
    b1: f64,
    b2: f64,
    a0: f64,
    a1: f64,
    a2: f64,
) -> Result<BiquadCoeffs, RestorationError> {
    if !a0.is_finite() || a0 == 0.0 {
        return Err(RestorationError::ZeroDivision { field: "a0" });
    }
    let inv_a0 = 1.0 / a0;
    let b0n = b0 * inv_a0;
    let b1n = b1 * inv_a0;
    let b2n = b2 * inv_a0;
    let a1n = a1 * inv_a0;
    let a2n = a2 * inv_a0;
    if !b0n.is_finite() || !b1n.is_finite() || !b2n.is_finite() {
        return Err(RestorationError::UnstableFilter {
            detail: "non-finite biquad numerator coefficients".to_string(),
        });
    }
    let max_pole_radius = verify_biquad_poles(a1n, a2n)?;
    Ok(BiquadCoeffs {
        b0: b0n,
        b1: b1n,
        b2: b2n,
        a1: a1n,
        a2: a2n,
        max_pole_radius,
    })
}

/// Finalize an output sample: verify finiteness, clamp/check within `MAX_SAMPLE_AMPLITUDE`,
/// and flush `-0.0` / subnormals to `+0.0`.
#[inline]
pub(crate) fn finish_output_sample(x: f64) -> Result<f64, RestorationError> {
    if !x.is_finite() {
        return Err(RestorationError::NonFiniteOutput);
    }
    Ok(flush_denormal_unchecked(
        x.clamp(-MAX_SAMPLE_AMPLITUDE, MAX_SAMPLE_AMPLITUDE),
    ))
}

/// Convert decibels in `[-120.0, 0.0]` to linear gain in `(0.0, 1.0]`.
#[inline]
pub(crate) fn db_to_linear_clamped(db: f64) -> f64 {
    10.0_f64.powf(db / 20.0).clamp(0.0, 1.0)
}
