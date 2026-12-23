//! Error taxonomy, Zero-CVE bounds (CWE-20/190/369/400/674/681), FTZ denormal
//! canonicalization, Jury filter stability verification, and explicit
//! [`WorkBudget`] accounting for `audio-mastering-fx` (`AUD05`).

use std::fmt;

/// Minimum supported channel count (**CWE-20 / CWE-369**).
pub const MIN_CHANNELS: usize = 1;

/// Maximum supported channel count across all processors (**CWE-400**).
pub const MAX_CHANNELS: usize = 16;

/// Minimum supported sample rate in Hertz (**CWE-20 / CWE-369**).
pub const MIN_SAMPLE_RATE_HZ: f64 = 8_000.0;

/// Maximum supported sample rate in Hertz (**CWE-400**).
pub const MAX_SAMPLE_RATE_HZ: f64 = 384_000.0;

/// Maximum frames accepted per `process_block` call (**CWE-400**).
pub const MAX_INPUT_FRAMES: usize = 1_048_576;

/// Maximum absolute input or impulse-response sample amplitude (**CWE-20**).
pub const MAX_SAMPLE_AMPLITUDE: f64 = 1.0e6;

/// Maximum CPU work units permitted per call (**CWE-400**).
///
/// Charged upfront on `channels * frames` AND on every inner loop / band /
/// partition evaluation so pathological channel × frame × band/partition
/// combinations fail closed before CPU exhaustion.
pub const MAX_WORK_BUDGET: u64 = 268_435_456;

/// Flush-to-Zero (FTZ) threshold: subnormals and magnitudes below `1.0e-30`
/// canonicalize to `+0.0` (**CWE-20**).
pub const SUBNORMAL_THRESHOLD: f64 = 1.0e-30;

/// Nyquist safety ratio (`freq_hz <= 0.45 * sample_rate_hz`) (**CWE-20**).
pub const NYQUIST_GUARD_RATIO: f64 = 0.45;

/// Silent floor in dBFS (`-144.0`).
pub const MIN_GAIN_DB: f64 = -144.0;

/// Closed error taxonomy for `audio-mastering-fx` (`AUD05`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MasteringError {
    /// A floating-point scalar or audio sample was `NaN`, `+Inf`, or `-Inf` (**CWE-20**).
    NonFiniteInput { field: &'static str },
    /// A scalar parameter or sample amplitude exceeded its valid domain (**CWE-20**).
    OutOfRange { field: &'static str, detail: String },
    /// A required positive divisor (`sample_rate_hz`, `attack_ms`, `release_ms`,
    /// `ratio`, `q`) was zero (**CWE-369**).
    ZeroDivision { field: &'static str },
    /// A required non-zero dimension (`channels`, `ir_len`) was zero (**CWE-20 / CWE-369**).
    ZeroDimension { field: &'static str },
    /// A structural cap (`MAX_CHANNELS`, `MAX_INPUT_FRAMES`, `MAX_IR_SAMPLES`,
    /// `MAX_PARTITIONS`) was exceeded (**CWE-400**).
    LimitExceeded {
        limit: &'static str,
        actual: usize,
        max: usize,
    },
    /// Checked `u64`/`usize` integer arithmetic overflowed (**CWE-190**).
    CheckedOverflow { field: &'static str },
    /// Total upfront or inner-loop CPU work exceeded [`MAX_WORK_BUDGET`] (**CWE-400**).
    WorkBudgetExceeded {
        requested: u64,
        remaining: u64,
        limit: u64,
    },
    /// Filter denominator failed Jury stability triangle or `|p| < 1.0` check (**CWE-20**).
    UnstableFilter { detail: String },
    /// Channel count, channel lengths, or sidechain slice shapes did not match.
    ShapeMismatch { detail: String },
    /// An internal DSP stage produced a non-finite floating-point value (**CWE-20**).
    NonFiniteOutput,
    /// An upstream crate (`daw-eq-dynamics`, `daw-mixer`, `dsp-fft`) returned an error.
    UpstreamError { source: String },
}

impl fmt::Display for MasteringError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NonFiniteInput { field } => {
                write!(f, "non-finite input (NaN/Inf) for '{field}'")
            }
            Self::OutOfRange { field, detail } => {
                write!(f, "parameter '{field}' out of range: {detail}")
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
            Self::CheckedOverflow { field } => {
                write!(f, "checked integer overflow computing '{field}'")
            }
            Self::WorkBudgetExceeded {
                requested,
                remaining,
                limit,
            } => {
                write!(
                    f,
                    "work budget exceeded: requested {requested} with {remaining} remaining (limit {limit})"
                )
            }
            Self::UnstableFilter { detail } => {
                write!(f, "filter failed pole stability check: {detail}")
            }
            Self::ShapeMismatch { detail } => {
                write!(f, "audio buffer shape mismatch: {detail}")
            }
            Self::NonFiniteOutput => write!(f, "DSP output became non-finite"),
            Self::UpstreamError { source } => write!(f, "upstream DSP error: {source}"),
        }
    }
}

impl std::error::Error for MasteringError {}

/// Explicit deterministic CPU work budget (**CWE-400**).
///
/// Charged upfront for `channels * frames` and incrementally inside every
/// inner loop, EQ band, and convolution partition.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WorkBudget {
    remaining: u64,
    limit: u64,
}

impl WorkBudget {
    /// Create a new [`WorkBudget`] capped at `limit` (clamped to [`MAX_WORK_BUDGET`]).
    pub fn new(limit: u64) -> Self {
        let capped = limit.min(MAX_WORK_BUDGET);
        Self {
            remaining: capped,
            limit: capped,
        }
    }

    /// Create a [`WorkBudget`] initialized to [`MAX_WORK_BUDGET`].
    pub fn default_max() -> Self {
        Self::new(MAX_WORK_BUDGET)
    }

    /// Remaining unspent work units.
    #[inline]
    pub fn remaining(&self) -> u64 {
        self.remaining
    }

    /// Configured work budget ceiling.
    #[inline]
    pub fn limit(&self) -> u64 {
        self.limit
    }

    /// Total work units consumed so far.
    #[inline]
    pub fn used(&self) -> u64 {
        self.limit.saturating_sub(self.remaining)
    }

    /// Charge `units` against the remaining budget, failing closed if exhausted.
    #[inline]
    pub fn charge(&mut self, units: u64) -> Result<(), MasteringError> {
        match self.remaining.checked_sub(units) {
            Some(next) => {
                self.remaining = next;
                Ok(())
            }
            None => Err(MasteringError::WorkBudgetExceeded {
                requested: units,
                remaining: self.remaining,
                limit: self.limit,
            }),
        }
    }
}

impl Default for WorkBudget {
    fn default() -> Self {
        Self::default_max()
    }
}

/// Canonicalize a finite float by flushing subnormals (`|x| < 1e-30`) and `-0.0` to `+0.0`.
#[inline]
pub(crate) fn flush_denormal_unchecked(x: f64) -> f64 {
    if !x.is_finite() || x == 0.0 || x.abs() < SUBNORMAL_THRESHOLD {
        0.0
    } else {
        x
    }
}

/// Canonicalize an output scalar, rejecting `NaN`/`±Inf` with `NonFiniteOutput`,
/// magnitudes `> MAX_SAMPLE_AMPLITUDE` with `OutOfRange`, and flushing
/// subnormals / `-0.0` to `+0.0` (**CWE-20**).
#[inline]
pub fn canonicalize_sample(x: f64) -> Result<f64, MasteringError> {
    if !x.is_finite() {
        return Err(MasteringError::NonFiniteOutput);
    }
    if x.abs() > MAX_SAMPLE_AMPLITUDE {
        return Err(MasteringError::OutOfRange {
            field: "output_sample",
            detail: format!(
                "output sample magnitude |{x}| exceeds MAX_SAMPLE_AMPLITUDE ({MAX_SAMPLE_AMPLITUDE})"
            ),
        });
    }
    Ok(flush_denormal_unchecked(x))
}

/// Reject `NaN` and `±Inf` inputs (**CWE-20**).
#[inline]
pub fn validate_finite(field: &'static str, value: f64) -> Result<f64, MasteringError> {
    if !value.is_finite() {
        return Err(MasteringError::NonFiniteInput { field });
    }
    Ok(value)
}

/// Validate a finite input sample (`|x| <= MAX_SAMPLE_AMPLITUDE`) and flush subnormals / `-0.0`.
#[inline]
pub fn validate_sample(value: f64) -> Result<f64, MasteringError> {
    let v = validate_finite("sample", value)?;
    if v.abs() > MAX_SAMPLE_AMPLITUDE {
        return Err(MasteringError::OutOfRange {
            field: "sample",
            detail: format!("sample magnitude |{v}| exceeds MAX_SAMPLE_AMPLITUDE ({MAX_SAMPLE_AMPLITUDE})"),
        });
    }
    Ok(flush_denormal_unchecked(v))
}

/// Validate a finite scalar within `[lo, hi]`.
#[inline]
pub fn validate_range(
    field: &'static str,
    value: f64,
    lo: f64,
    hi: f64,
) -> Result<f64, MasteringError> {
    let v = validate_finite(field, value)?;
    if !(lo..=hi).contains(&v) {
        return Err(MasteringError::OutOfRange {
            field,
            detail: format!("must be in [{lo}, {hi}], got {v}"),
        });
    }
    Ok(flush_denormal_unchecked(v))
}

/// Validate a strictly positive divisor parameter (flushing `|v| < SUBNORMAL_THRESHOLD`
/// to `0.0` -> `ZeroDivision`; outside `[lo, hi]` -> `OutOfRange`).
#[inline]
pub fn validate_positive_nonzero(
    field: &'static str,
    value: f64,
    lo: f64,
    hi: f64,
) -> Result<f64, MasteringError> {
    let v = flush_denormal_unchecked(validate_finite(field, value)?);
    if v == 0.0 {
        return Err(MasteringError::ZeroDivision { field });
    }
    if !(lo..=hi).contains(&v) {
        return Err(MasteringError::OutOfRange {
            field,
            detail: format!("must be in [{lo}, {hi}], got {v}"),
        });
    }
    Ok(v)
}

/// Validate sample rate in `[MIN_SAMPLE_RATE_HZ, MAX_SAMPLE_RATE_HZ]` (`0.0` -> `ZeroDivision`).
#[inline]
pub fn validate_sample_rate(sample_rate_hz: f64) -> Result<f64, MasteringError> {
    let sr = validate_positive_nonzero(
        "sample_rate_hz",
        sample_rate_hz,
        MIN_SAMPLE_RATE_HZ,
        MAX_SAMPLE_RATE_HZ,
    )?;
    if !(1.0 / sr).is_finite() {
        return Err(MasteringError::OutOfRange {
            field: "sample_rate_hz",
            detail: "reciprocal sample rate is non-finite".to_string(),
        });
    }
    Ok(sr)
}

/// Validate channel count in `MIN_CHANNELS..=MAX_CHANNELS`.
#[inline]
pub fn validate_channels(channels: usize) -> Result<usize, MasteringError> {
    if channels == 0 {
        return Err(MasteringError::ZeroDimension { field: "channels" });
    }
    if channels > MAX_CHANNELS {
        return Err(MasteringError::LimitExceeded {
            limit: "MAX_CHANNELS",
            actual: channels,
            max: MAX_CHANNELS,
        });
    }
    Ok(channels)
}

/// Validate upfront `channels * frames` work and return an initialized [`WorkBudget`]
/// already charged with `channels * frames` upfront (**CWE-190 / CWE-400**).
///
/// If `estimated_inner_units` is also non-zero, verifies `upfront + estimated_inner_units`
/// fits within `MAX_WORK_BUDGET` before any processing begins.
pub fn begin_block_budget(
    channels: usize,
    frames: usize,
    estimated_inner_units: u64,
) -> Result<WorkBudget, MasteringError> {
    let ch_u64 = u64::try_from(channels).map_err(|_| MasteringError::CheckedOverflow {
        field: "channels",
    })?;
    let fr_u64 = u64::try_from(frames).map_err(|_| MasteringError::CheckedOverflow {
        field: "frames",
    })?;
    let upfront = ch_u64
        .checked_mul(fr_u64)
        .ok_or(MasteringError::CheckedOverflow {
            field: "channels * frames",
        })?;
    let total_est = upfront
        .checked_add(estimated_inner_units)
        .ok_or(MasteringError::CheckedOverflow {
            field: "work_budget",
        })?;
    if total_est > MAX_WORK_BUDGET {
        return Err(MasteringError::WorkBudgetExceeded {
            requested: total_est,
            remaining: MAX_WORK_BUDGET,
            limit: MAX_WORK_BUDGET,
        });
    }
    let mut budget = WorkBudget::default_max();
    budget.charge(upfront)?;
    Ok(budget)
}

/// Validate mutable multi-channel slice shapes in O(C) time without scanning samples
/// (`channels == expected_channels`, equal frame counts `<= MAX_INPUT_FRAMES`).
pub(crate) fn validate_mutable_block_shape(
    expected_channels: usize,
    channels: &[&mut [f64]],
) -> Result<usize, MasteringError> {
    if channels.len() != expected_channels {
        return Err(MasteringError::ShapeMismatch {
            detail: format!(
                "expected {expected_channels} channels, got {}",
                channels.len()
            ),
        });
    }
    let frames = channels.first().map_or(0, |ch| ch.len());
    if frames > MAX_INPUT_FRAMES {
        return Err(MasteringError::LimitExceeded {
            limit: "MAX_INPUT_FRAMES",
            actual: frames,
            max: MAX_INPUT_FRAMES,
        });
    }
    for (idx, ch) in channels.iter().enumerate() {
        if ch.len() != frames {
            return Err(MasteringError::ShapeMismatch {
                detail: format!(
                    "channel {idx} length {} does not match channel 0 length {frames}",
                    ch.len()
                ),
            });
        }
    }
    Ok(frames)
}

/// Validate finiteness and `|x| <= MAX_SAMPLE_AMPLITUDE` across all samples of a
/// mutable block (call only after budget reservation succeeds).
pub(crate) fn validate_mutable_block_samples(
    channels: &[&mut [f64]],
) -> Result<(), MasteringError> {
    for ch in channels {
        for &sample in ch.iter() {
            let _ = validate_sample(sample)?;
        }
    }
    Ok(())
}

/// Validate read-only multi-channel slice shapes in O(C) time without scanning samples.
pub(crate) fn validate_readonly_block_shape(
    expected_channels: Option<usize>,
    expected_frames: Option<usize>,
    channels: &[&[f64]],
) -> Result<(usize, usize), MasteringError> {
    let ch_count = validate_channels(channels.len())?;
    if let Some(exp_ch) = expected_channels {
        if ch_count != exp_ch {
            return Err(MasteringError::ShapeMismatch {
                detail: format!("expected {exp_ch} channels, got {ch_count}"),
            });
        }
    }
    let frames = channels.first().map_or(0, |ch| ch.len());
    if frames > MAX_INPUT_FRAMES {
        return Err(MasteringError::LimitExceeded {
            limit: "MAX_INPUT_FRAMES",
            actual: frames,
            max: MAX_INPUT_FRAMES,
        });
    }
    if let Some(exp_frames) = expected_frames {
        if frames != exp_frames {
            return Err(MasteringError::ShapeMismatch {
                detail: format!("expected {exp_frames} frames, got {frames}"),
            });
        }
    }
    for (idx, ch) in channels.iter().enumerate() {
        if ch.len() != frames {
            return Err(MasteringError::ShapeMismatch {
                detail: format!(
                    "channel {idx} length {} does not match channel 0 length {frames}",
                    ch.len()
                ),
            });
        }
    }
    Ok((ch_count, frames))
}

/// Validate finiteness and `|x| <= MAX_SAMPLE_AMPLITUDE` across all samples of a
/// read-only block (call only after budget reservation succeeds).
pub(crate) fn validate_readonly_block_samples(channels: &[&[f64]]) -> Result<(), MasteringError> {
    for ch in channels {
        for &sample in ch.iter() {
            let _ = validate_sample(sample)?;
        }
    }
    Ok(())
}

/// Verify Jury stability triangle (`|a2| < 1`, `1 + a1 + a2 > 0`, `1 - a1 + a2 > 0`)
/// and exact maximum discrete pole magnitude `max(|p1|, |p2|) < 1.0`.
pub(crate) fn verify_biquad_poles(a1: f64, a2: f64) -> Result<f64, MasteringError> {
    if !a1.is_finite() || !a2.is_finite() {
        return Err(MasteringError::UnstableFilter {
            detail: "non-finite denominator coefficients".to_string(),
        });
    }
    if a2.abs() >= 1.0 || (1.0 + a1 + a2) <= 0.0 || (1.0 - a1 + a2) <= 0.0 {
        return Err(MasteringError::UnstableFilter {
            detail: format!("Jury stability triangle violated (a1={a1}, a2={a2})"),
        });
    }
    let disc = a1 * a1 - 4.0 * a2;
    let max_radius = if disc < 0.0 {
        if a2 < 0.0 {
            return Err(MasteringError::UnstableFilter {
                detail: "negative a2 with negative discriminant".to_string(),
            });
        }
        a2.sqrt()
    } else {
        (a1.abs() + disc.sqrt()) * 0.5
    };
    if !max_radius.is_finite() || max_radius >= 1.0 {
        return Err(MasteringError::UnstableFilter {
            detail: format!("pole radius {max_radius} >= 1.0"),
        });
    }
    Ok(max_radius)
}

/// Convert finite decibels to linear amplitude `10^(db / 20)`.
#[inline]
pub fn db_to_linear(db: f64) -> Result<f64, MasteringError> {
    let d = validate_finite("db", db)?;
    let lin = 10.0_f64.powf(d / 20.0);
    if !lin.is_finite() {
        return Err(MasteringError::OutOfRange {
            field: "db",
            detail: format!("linear conversion overflowed for {d} dB"),
        });
    }
    Ok(flush_denormal_unchecked(lin))
}

/// Convert linear amplitude to dBFS floored at [`MIN_GAIN_DB`] (`-144.0`).
#[inline]
pub fn linear_to_db_floored(amp: f64) -> Result<f64, MasteringError> {
    if !amp.is_finite() {
        return Err(MasteringError::NonFiniteOutput);
    }
    if amp <= 0.0 {
        return Ok(MIN_GAIN_DB);
    }
    let db = 20.0 * amp.log10();
    if !db.is_finite() {
        return Err(MasteringError::NonFiniteOutput);
    }
    Ok(flush_denormal_unchecked(db.max(MIN_GAIN_DB)))
}

/// Compute single-pole exponential smoothing coefficient `exp(-1 / (ms * 0.001 * fs))`.
#[inline]
pub(crate) fn time_constant_coeff(ms: f64, sample_rate_hz: f64) -> f64 {
    let samples = (ms * 0.001) * sample_rate_hz;
    if samples <= 0.0 || !samples.is_finite() {
        0.0
    } else {
        (-1.0 / samples).exp().clamp(0.0, 1.0)
    }
}

/// Convert validated milliseconds in `[0.0, max_ms]` to discrete sample frames (**CWE-190**).
pub fn ms_to_samples(
    field: &'static str,
    ms: f64,
    max_ms: f64,
    sample_rate_hz: f64,
) -> Result<usize, MasteringError> {
    let validated_ms = validate_range(field, ms, 0.0, max_ms)?;
    let rate = validate_sample_rate(sample_rate_hz)?;
    if validated_ms == 0.0 {
        return Ok(0);
    }
    let raw = (validated_ms * 0.001) * rate;
    if !raw.is_finite() || raw < 0.0 {
        return Err(MasteringError::CheckedOverflow { field });
    }
    let rounded = raw.round();
    if rounded > (usize::MAX as f64) {
        return Err(MasteringError::CheckedOverflow { field });
    }
    Ok(rounded as usize)
}
