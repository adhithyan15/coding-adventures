//! Security bounds, numeric hygiene, shared [`WorkBudget`], and fail-closed
//! error taxonomy for `audio-spectral-editor` (`AUD04`).
//!
//! Every public constructor, analyzer, spectral editor, finder, and loudness
//! routine enforces upfront caps and checked arithmetic against:
//! - **CWE-20**: Non-finite floats (`NaN`, `±Inf`), out-of-range parameters,
//!   excessive sample amplitudes (`|x| > MAX_SAMPLE_AMPLITUDE`), `-0.0`, and
//!   subnormals (`|x| < SUBNORMAL_THRESHOLD`).
//! - **CWE-190 / CWE-191 / CWE-789**: Checked `u64` / `usize` arithmetic before
//!   every buffer allocation.
//! - **CWE-369**: Zero sample rate, zero dimensions, zero divisors, and
//!   division by tiny OLA window weights (`ola_norm <= COLA_NORM_FLOOR`) or
//!   zero-energy correlation denominators (`denom <= SUBNORMAL_THRESHOLD`).
//! - **CWE-400 / CWE-407**: Strict caps on channels (`16`), input frames
//!   (`1_048_576`), output frames (`4_194_304`), spectral masks (`256`),
//!   feather radii (`64` bins / `32` frames), spot-heal radius (`16`),
//!   FFT size (`8_192`), and per-call `WorkBudget` (`268_435_456`).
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

/// Maximum input frames processed per call (**CWE-400**: `1,048,576` = `2^20`).
pub const MAX_INPUT_FRAMES: usize = 1_048_576;

/// Maximum output frames emitted per call (**CWE-400**: `4,194,304` = `2^22`).
pub const MAX_OUTPUT_FRAMES: usize = 4_194_304;

/// Maximum number of 2D spectral masks per call (**CWE-400**: `256`).
pub const MAX_MASKS: usize = 256;

/// Maximum one-sided frequency feather radius in STFT bins (`<= 64`).
pub const MAX_FEATHER_BINS: usize = 64;

/// Maximum one-sided time feather radius in STFT frames (`<= 32`).
pub const MAX_FEATHER_FRAMES: usize = 32;

/// Maximum spot-healing neighborhood radius in bins/frames (`1..=16`).
pub const MAX_SPOT_RADIUS: usize = 16;

/// Minimum 2D spectral mask gain in decibels (`-96.0` dB).
pub const MIN_GAIN_DB: f64 = -96.0;

/// Maximum 2D spectral mask gain in decibels (`+24.0` dB).
pub const MAX_GAIN_DB: f64 = 24.0;

/// Minimum peak clipping threshold (`0.1`).
pub const MIN_CLIP_THRESHOLD: f64 = 0.1;

/// Maximum peak clipping threshold (`1.0`).
pub const MAX_CLIP_THRESHOLD: f64 = 1.0;

/// Minimum STFT FFT size (`64`).
pub const MIN_FFT_SIZE: usize = 64;

/// Maximum STFT FFT size (**CWE-400**: `8,192`).
pub const MAX_FFT_SIZE: usize = 8_192;

/// Safe COLA overlap-add normalization floor (`1.0e-3`).
///
/// Prevents dividing `f32` IFFT roundoff noise (`~1e-7`) by tiny boundary
/// `sum(w^2)` weights on silent edges.
pub const COLA_NORM_FLOOR: f64 = 1.0e-3;

/// Maximum absolute audio sample amplitude accepted (**CWE-20**: `1.0e6`).
pub const MAX_SAMPLE_AMPLITUDE: f64 = 1.0e6;

/// Flush-to-Zero (FTZ) canonicalization & zero-energy guard threshold (`1.0e-30`).
pub const SUBNORMAL_THRESHOLD: f64 = 1.0e-30;

/// Shared per-call computational work budget (**CWE-400 / CWE-407**: `2^28 = 268,435,456`).
pub const MAX_WORK_BUDGET: u64 = 268_435_456;

/// Minimum dBFS threshold accepted by finders and silence truncation (`-120.0` dB).
pub const MIN_DB_THRESHOLD: f64 = -120.0;

/// Maximum dBFS threshold accepted by finders and silence truncation (`+24.0` dB).
pub const MAX_DB_THRESHOLD: f64 = 24.0;

/// Maximum minimum-duration parameter in milliseconds (`600,000.0` ms = 10 min).
pub const MAX_MIN_DURATION_MS: f64 = 600_000.0;

/// Maximum splice crossfade duration in milliseconds (`5,000.0` ms).
pub const MAX_CROSSFADE_MS: f64 = 5_000.0;

/// Minimum target LUFS for loudness normalization (`-70.0` LUFS).
pub const MIN_LUFS: f64 = -70.0;

/// Maximum target LUFS for loudness normalization (`0.0` LUFS).
pub const MAX_LUFS: f64 = 0.0;

/// Minimum true-peak ceiling in dBTP (`-48.0` dBTP).
pub const MIN_TRUE_PEAK_DBTP: f64 = -48.0;

/// Maximum true-peak ceiling in dBTP (`0.0` dBTP).
pub const MAX_TRUE_PEAK_DBTP: f64 = 0.0;

/// Maximum detected regions returned by a single finder call (**CWE-400**: `65,536`).
pub const MAX_FINDER_REGIONS: usize = 65_536;

/// Fail-closed error taxonomy for `audio-spectral-editor` (`AUD04`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SpectralEditorError {
    /// Non-finite (`NaN` or `±Inf`) scalar or sample (**CWE-20**).
    NonFiniteInput { field: &'static str },
    /// Scalar parameter or sample magnitude outside allowed domain (**CWE-20**).
    InvalidParameter {
        field: &'static str,
        reason: String,
    },
    /// Zero divisor (`sample_rate_hz`, `compression_ratio`, `a0`, etc.) (**CWE-369**).
    ZeroDivision { field: &'static str },
    /// Zero channel count, empty frame buffer, or required non-zero dimension (**CWE-369**).
    ZeroDimension { field: &'static str },
    /// Security bound or `WorkBudget` exceeded (**CWE-400 / CWE-407**).
    LimitExceeded {
        limit: &'static str,
        actual: u64,
        max: u64,
    },
    /// Checked integer arithmetic overflow (**CWE-190 / CWE-191**).
    ArithmeticOverflow { context: &'static str },
    /// Multi-channel buffer shape mismatch (**CWE-20**).
    ShapeMismatch { detail: String },
    /// IIR K-weighting filter failed Jury stability or pole-radius check (**CWE-20**).
    UnstableFilter { detail: String },
    /// Signal below BS.1770-4 absolute gate (`-70 LKFS`), preventing loudness normalization.
    InsufficientSignal { detail: String },
    /// Internal DSP step produced a non-finite value (**CWE-20**).
    NonFiniteOutput,
}

impl fmt::Display for SpectralEditorError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NonFiniteInput { field } => {
                write!(f, "non-finite input in field '{field}'")
            }
            Self::InvalidParameter { field, reason } => {
                write!(f, "invalid parameter '{field}': {reason}")
            }
            Self::ZeroDivision { field } => {
                write!(f, "zero divisor in field '{field}'")
            }
            Self::ZeroDimension { field } => {
                write!(f, "zero dimension in field '{field}'")
            }
            Self::LimitExceeded { limit, actual, max } => {
                write!(f, "limit '{limit}' exceeded: {actual} > {max}")
            }
            Self::ArithmeticOverflow { context } => {
                write!(f, "arithmetic overflow during {context}")
            }
            Self::ShapeMismatch { detail } => {
                write!(f, "audio buffer shape mismatch: {detail}")
            }
            Self::UnstableFilter { detail } => {
                write!(f, "filter failed pole stability check: {detail}")
            }
            Self::InsufficientSignal { detail } => {
                write!(f, "insufficient signal for operation: {detail}")
            }
            Self::NonFiniteOutput => {
                write!(f, "DSP computation produced non-finite output")
            }
        }
    }
}

impl std::error::Error for SpectralEditorError {}

/// Shared per-call computational work budget (**CWE-400 / CWE-407**).
///
/// Charged **upfront** on `channels * frames` and on every outer and inner loop
/// (masks, STFT frames, frequency bins, spot-healing neighborhood pixels,
/// finder samples, and K-weighting / 4x true-peak samples) so adversarial inputs
/// fail closed deterministically.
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

    /// Configured maximum work budget.
    #[inline]
    pub fn limit(&self) -> u64 {
        self.limit
    }

    /// Charge `units` against the remaining budget, failing closed with
    /// [`SpectralEditorError::LimitExceeded`] on exhaustion.
    #[inline]
    pub fn charge(&mut self, units: u64) -> Result<(), SpectralEditorError> {
        if units > self.remaining {
            let used = self.limit.saturating_sub(self.remaining);
            let actual = used.saturating_add(units);
            return Err(SpectralEditorError::LimitExceeded {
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
pub fn canonicalize_scalar(field: &'static str, value: f64) -> Result<f64, SpectralEditorError> {
    if !value.is_finite() {
        return Err(SpectralEditorError::NonFiniteInput { field });
    }
    Ok(flush_denormal_unchecked(value))
}

/// Validate an audio sample (`is_finite`, `|x| <= MAX_SAMPLE_AMPLITUDE`) and
/// canonicalize `-0.0` / subnormals to `+0.0`.
#[inline]
pub fn canonicalize_sample(field: &'static str, value: f64) -> Result<f64, SpectralEditorError> {
    if !value.is_finite() {
        return Err(SpectralEditorError::NonFiniteInput { field });
    }
    if value.abs() > MAX_SAMPLE_AMPLITUDE {
        return Err(SpectralEditorError::InvalidParameter {
            field,
            reason: format!("sample magnitude {} exceeds MAX_SAMPLE_AMPLITUDE ({MAX_SAMPLE_AMPLITUDE})", value.abs()),
        });
    }
    Ok(flush_denormal_unchecked(value))
}

/// Validate audio sample rate in `[8_000.0, 384_000.0]` Hz (rejecting `0.0` as `ZeroDivision`).
pub fn validate_sample_rate(rate_hz: f64) -> Result<f64, SpectralEditorError> {
    let clean = canonicalize_scalar("sample_rate_hz", rate_hz)?;
    if clean == 0.0 {
        return Err(SpectralEditorError::ZeroDivision {
            field: "sample_rate_hz",
        });
    }
    if !(MIN_SAMPLE_RATE_HZ..=MAX_SAMPLE_RATE_HZ).contains(&clean) {
        return Err(SpectralEditorError::InvalidParameter {
            field: "sample_rate_hz",
            reason: format!(
                "sample_rate_hz {clean} must be in [{MIN_SAMPLE_RATE_HZ}, {MAX_SAMPLE_RATE_HZ}]"
            ),
        });
    }
    Ok(clean)
}

/// Validate channel count in `1..=MAX_CHANNELS` (`16`).
pub fn validate_channels(channels: usize) -> Result<usize, SpectralEditorError> {
    if channels == 0 {
        return Err(SpectralEditorError::ZeroDimension { field: "channels" });
    }
    if channels > MAX_CHANNELS {
        return Err(SpectralEditorError::LimitExceeded {
            limit: "MAX_CHANNELS",
            actual: channels as u64,
            max: MAX_CHANNELS as u64,
        });
    }
    Ok(channels)
}

/// Validate a finite scalar within inclusive `[min, max]`.
pub fn validate_finite_range(
    field: &'static str,
    value: f64,
    min: f64,
    max: f64,
) -> Result<f64, SpectralEditorError> {
    let clean = canonicalize_scalar(field, value)?;
    if clean < min || clean > max {
        return Err(SpectralEditorError::InvalidParameter {
            field,
            reason: format!("{field} ({clean}) must be in [{min}, {max}]"),
        });
    }
    Ok(clean)
}

/// Validate a finite scalar within `[min, max]` where `0.0` is reported as `ZeroDivision`.
pub fn validate_positive_nonzero(
    field: &'static str,
    value: f64,
    min: f64,
    max: f64,
) -> Result<f64, SpectralEditorError> {
    let clean = canonicalize_scalar(field, value)?;
    if clean == 0.0 {
        return Err(SpectralEditorError::ZeroDivision { field });
    }
    if clean < min || clean > max {
        return Err(SpectralEditorError::InvalidParameter {
            field,
            reason: format!("{field} ({clean}) must be in [{min}, {max}]"),
        });
    }
    Ok(clean)
}

/// Checked `usize` multiplication helper (**CWE-190 / CWE-789**).
#[inline]
pub(crate) fn checked_mul_usize(
    a: usize,
    b: usize,
    context: &'static str,
) -> Result<usize, SpectralEditorError> {
    a.checked_mul(b)
        .ok_or(SpectralEditorError::ArithmeticOverflow { context })
}

/// Checked `usize` addition helper (**CWE-190**).
#[inline]
pub(crate) fn checked_add_usize(
    a: usize,
    b: usize,
    context: &'static str,
) -> Result<usize, SpectralEditorError> {
    a.checked_add(b)
        .ok_or(SpectralEditorError::ArithmeticOverflow { context })
}

/// Validate a mono input slice and charge `frames` **upfront** to `budget`.
pub(crate) fn validate_mono_samples_with_budget(
    samples: &[f64],
    field: &'static str,
    budget: &mut WorkBudget,
) -> Result<usize, SpectralEditorError> {
    let frames = samples.len();
    if frames == 0 {
        return Err(SpectralEditorError::ZeroDimension { field });
    }
    if frames > MAX_INPUT_FRAMES {
        return Err(SpectralEditorError::LimitExceeded {
            limit: "MAX_INPUT_FRAMES",
            actual: frames as u64,
            max: MAX_INPUT_FRAMES as u64,
        });
    }
    budget.charge(frames as u64)?;
    for &s in samples {
        let _ = canonicalize_sample(field, s)?;
    }
    Ok(frames)
}

/// Validate a multi-channel slice-of-slices and charge `channels * frames` **upfront** to `budget`.
pub(crate) fn validate_audio_block_with_budget(
    channels: &[&[f64]],
    min_channels: usize,
    max_channels: usize,
    budget: &mut WorkBudget,
) -> Result<usize, SpectralEditorError> {
    let n_ch = channels.len();
    if n_ch == 0 {
        return Err(SpectralEditorError::ZeroDimension { field: "channels" });
    }
    if n_ch < min_channels {
        return Err(SpectralEditorError::InvalidParameter {
            field: "channels",
            reason: format!("expected at least {min_channels} channel(s), got {n_ch}"),
        });
    }
    if n_ch > max_channels {
        return Err(SpectralEditorError::LimitExceeded {
            limit: "MAX_CHANNELS",
            actual: n_ch as u64,
            max: max_channels as u64,
        });
    }
    let frames = channels[0].len();
    if frames == 0 {
        return Err(SpectralEditorError::ZeroDimension { field: "frames" });
    }
    if frames > MAX_INPUT_FRAMES {
        return Err(SpectralEditorError::LimitExceeded {
            limit: "MAX_INPUT_FRAMES",
            actual: frames as u64,
            max: MAX_INPUT_FRAMES as u64,
        });
    }
    for (idx, ch) in channels.iter().enumerate().skip(1) {
        if ch.len() != frames {
            return Err(SpectralEditorError::ShapeMismatch {
                detail: format!(
                    "channel {idx} length {} does not match channel 0 length {frames}",
                    ch.len()
                ),
            });
        }
    }
    let total_samples = (n_ch as u64)
        .checked_mul(frames as u64)
        .ok_or(SpectralEditorError::ArithmeticOverflow {
            context: "audio_block_samples",
        })?;
    budget.charge(total_samples)?;
    for ch in channels {
        for &s in *ch {
            let _ = canonicalize_sample("sample", s)?;
        }
    }
    Ok(frames)
}

/// Validate a mutable multi-channel slice-of-vecs and charge `channels * frames` **upfront**.
pub(crate) fn validate_mutable_audio_block_with_budget(
    channels: &[Vec<f64>],
    min_channels: usize,
    max_channels: usize,
    budget: &mut WorkBudget,
) -> Result<usize, SpectralEditorError> {
    let refs: Vec<&[f64]> = channels.iter().map(Vec::as_slice).collect();
    validate_audio_block_with_budget(&refs, min_channels, max_channels, budget)
}

/// Finalize an output sample: verify finiteness, clamp within `±MAX_SAMPLE_AMPLITUDE`,
/// and flush `-0.0` / subnormals to `+0.0`.
#[inline]
pub(crate) fn finish_output_sample(x: f64) -> Result<f64, SpectralEditorError> {
    if !x.is_finite() {
        return Err(SpectralEditorError::NonFiniteOutput);
    }
    Ok(flush_denormal_unchecked(
        x.clamp(-MAX_SAMPLE_AMPLITUDE, MAX_SAMPLE_AMPLITUDE),
    ))
}

/// Convert decibels to linear amplitude (`10^(db / 20)`).
#[inline]
pub(crate) fn db_to_linear(db: f64) -> f64 {
    10.0_f64.powf(db / 20.0)
}

/// Neumaier compensated summation for accurate floating-point accumulation.
#[inline]
pub(crate) fn neumaier_add(sum: &mut f64, comp: &mut f64, x: f64) {
    let t = *sum + x;
    if sum.abs() >= x.abs() {
        *comp += (*sum - t) + x;
    } else {
        *comp += (x - t) + *sum;
    }
    *sum = t;
}

/// Normalized DFII-T 2nd-order biquad coefficients (`a0 = 1.0`) with proven pole radius.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BiquadCoeffs {
    pub b0: f64,
    pub b1: f64,
    pub b2: f64,
    pub a1: f64,
    pub a2: f64,
    pub max_pole_radius: f64,
}

/// Per-channel DFII-T biquad delay memory.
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
    ) -> Result<f64, SpectralEditorError> {
        let out = c.b0 * x + self.z1;
        let next_z1 = c.b1 * x - c.a1 * out + self.z2;
        let next_z2 = c.b2 * x - c.a2 * out;
        if !out.is_finite() || !next_z1.is_finite() || !next_z2.is_finite() {
            return Err(SpectralEditorError::NonFiniteOutput);
        }
        self.z1 = flush_denormal_unchecked(next_z1);
        self.z2 = flush_denormal_unchecked(next_z2);
        Ok(flush_denormal_unchecked(out))
    }
}

/// Verify the Jury stability triangle (`|a2| < 1`, `1 + a1 + a2 > 0`, `1 - a1 + a2 > 0`)
/// and return exact maximum discrete pole magnitude `max(|p1|, |p2|) < 1.0`.
pub fn verify_biquad_poles(a1: f64, a2: f64) -> Result<f64, SpectralEditorError> {
    if !a1.is_finite() || !a2.is_finite() {
        return Err(SpectralEditorError::UnstableFilter {
            detail: "non-finite denominator coefficients".to_string(),
        });
    }
    if a2.abs() >= 1.0 || (1.0 + a1 + a2) <= 0.0 || (1.0 - a1 + a2) <= 0.0 {
        return Err(SpectralEditorError::UnstableFilter {
            detail: format!("Jury stability triangle violated (a1={a1}, a2={a2})"),
        });
    }
    let disc = a1 * a1 - 4.0 * a2;
    let max_radius = if disc < 0.0 {
        if a2 < 0.0 {
            return Err(SpectralEditorError::UnstableFilter {
                detail: "negative a2 with negative discriminant".to_string(),
            });
        }
        a2.sqrt()
    } else {
        (a1.abs() + disc.sqrt()) * 0.5
    };
    if !max_radius.is_finite() || max_radius >= 1.0 {
        return Err(SpectralEditorError::UnstableFilter {
            detail: format!("pole radius {max_radius} >= 1.0"),
        });
    }
    Ok(max_radius)
}

/// Normalize raw biquad coefficients (`b0, b1, b2, a0, a1, a2`) and prove `|p| < 1.0`.
pub(crate) fn finalize_biquad(
    b0: f64,
    b1: f64,
    b2: f64,
    a0: f64,
    a1: f64,
    a2: f64,
) -> Result<BiquadCoeffs, SpectralEditorError> {
    if !a0.is_finite() || a0 == 0.0 {
        return Err(SpectralEditorError::ZeroDivision { field: "a0" });
    }
    let inv_a0 = 1.0 / a0;
    let b0n = b0 * inv_a0;
    let b1n = b1 * inv_a0;
    let b2n = b2 * inv_a0;
    let a1n = a1 * inv_a0;
    let a2n = a2 * inv_a0;
    if !b0n.is_finite() || !b1n.is_finite() || !b2n.is_finite() {
        return Err(SpectralEditorError::UnstableFilter {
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
