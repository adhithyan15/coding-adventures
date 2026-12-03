//! Validation bounds, error taxonomy, FTZ denormal flushing, and safe numeric
//! narrowing helpers (`DAW02`).
//!
//! Every public constructor, setter, and audio processing entrypoint in
//! `daw-mixer` routes through these validators so hostile inputs (`NaN`, `±Inf`,
//! subnormals, zero sample rates/dimensions, oversized capacities, and
//! integer overflows) fail closed before any allocation or buffer mutation occurs.

use std::fmt;

/// Maximum channels permitted in a single [`crate::AudioBlock`] (**CWE-400**).
pub const MAX_CHANNELS: usize = 16;

/// Maximum frames permitted in a single [`crate::AudioBlock`] or render call (**CWE-400**).
pub const MAX_BLOCK_FRAMES: usize = 65_536;

/// Maximum supported sample rate in Hertz (**CWE-400**).
pub const MAX_SAMPLE_RATE_HZ: f64 = 384_000.0;

/// Minimum supported sample rate in Hertz (**CWE-369**).
pub const MIN_SAMPLE_RATE_HZ: f64 = 1.0;

/// Maximum number of buses in a [`crate::StudioMixer`] (**CWE-400**).
pub const MAX_BUSES: usize = 32;

/// Maximum number of channel strips in a [`crate::StudioMixer`] (**CWE-400**).
pub const MAX_STRIPS: usize = 128;

/// Maximum total aux sends across all strips and buses (**CWE-400**).
pub const MAX_SENDS: usize = 256;

/// Maximum breakpoints in an [`crate::AutomationLane`] (**CWE-400**).
pub const MAX_AUTOMATION_POINTS: usize = 65_536;

/// Maximum automation timestamp in seconds (24 hours, **CWE-190 / CWE-400**).
pub const MAX_AUTOMATION_SECONDS: f64 = 86_400.0;

/// Minimum gain in dBFS accepted by dB setters (**CWE-20**).
pub const MIN_GAIN_DB: f64 = -144.0;

/// Maximum gain in dBFS accepted by dB setters (**CWE-20**).
pub const MAX_GAIN_DB: f64 = 24.0;

/// Minimum linear gain (`0.0` = digital silence, **CWE-20**).
pub const MIN_GAIN_LINEAR: f64 = 0.0;

/// Maximum linear gain (`16.0` ≈ `+24.08 dB`, **CWE-20**).
pub const MAX_GAIN_LINEAR: f64 = 16.0;

/// Maximum lookahead window in seconds for [`crate::SafetyLimiter`] (**CWE-400**).
pub const MAX_LOOKAHEAD_SECONDS: f64 = 0.02;

/// Minimum release time in seconds for [`crate::SafetyLimiter`] (**CWE-369**).
pub const MIN_RELEASE_SECONDS: f64 = 0.001;

/// Maximum release time in seconds for [`crate::SafetyLimiter`] (**CWE-400**).
pub const MAX_RELEASE_SECONDS: f64 = 5.0;

/// Flush-to-zero (FTZ) threshold for `f64` samples (**CWE-20**).
///
/// Any finite value with `|x| < SUBNORMAL_THRESHOLD` (including IEEE 754
/// subnormals and `-0.0`) is canonicalized to `+0.0`.
pub const SUBNORMAL_THRESHOLD: f64 = 1.0e-30;

/// Flush-to-zero (FTZ) threshold for narrowed `f32` samples (**CWE-20 / CWE-681**).
pub const SUBNORMAL_THRESHOLD_F32: f32 = 1.0e-20;

/// Errors returned by `daw-mixer` operations on invalid inputs, limits, or routing cycles.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MixerError {
    /// A floating-point input was `NaN`, `+Inf`, or `-Inf` (**CWE-20**).
    NonFiniteInput { field: &'static str },
    /// A numeric parameter violated its valid domain (**CWE-20**).
    OutOfRange { field: &'static str, detail: String },
    /// A divisor (such as sample rate, zero gain in `linear_to_db`, etc.) was zero (**CWE-369**).
    ZeroDivision { field: &'static str },
    /// A required non-zero dimension (channels or frames) was zero (**CWE-369 / CWE-20**).
    ZeroDimension { field: &'static str },
    /// A bounded resource limit was exceeded (**CWE-400**).
    LimitExceeded {
        limit: &'static str,
        actual: usize,
        max: usize,
    },
    /// Checked integer arithmetic overflowed (**CWE-190**).
    CheckedOverflow { context: &'static str },
    /// Buffer dimensions (channels, frames, sample rate, or slice length) did not match.
    DimensionMismatch { expected: String, actual: String },
    /// An automation breakpoint timestamp decreased relative to the previous point (**CWE-20**).
    NonMonotonicTime { index: usize },
    /// Adding a bus parent or aux send would introduce a routing feedback cycle (**CWE-674 / CWE-835**).
    CycleDetected { source: usize, target: usize },
    /// A bus or strip routing target was invalid (e.g., bus index out of bounds).
    InvalidRouting { detail: String },
    /// An internal computation produced a non-finite floating-point value (**CWE-20**).
    NonFiniteOutput,
}

impl fmt::Display for MixerError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NonFiniteInput { field } => {
                write!(f, "non-finite floating-point input for '{field}'")
            }
            Self::OutOfRange { field, detail } => {
                write!(f, "parameter '{field}' out of range: {detail}")
            }
            Self::ZeroDivision { field } => {
                write!(f, "divisor '{field}' must be non-zero")
            }
            Self::ZeroDimension { field } => {
                write!(f, "dimension '{field}' must be greater than zero")
            }
            Self::LimitExceeded { limit, actual, max } => {
                write!(f, "limit '{limit}' exceeded: {actual} > {max}")
            }
            Self::CheckedOverflow { context } => {
                write!(f, "integer arithmetic overflow in '{context}'")
            }
            Self::DimensionMismatch { expected, actual } => {
                write!(f, "dimension mismatch: expected {expected}, got {actual}")
            }
            Self::NonMonotonicTime { index } => {
                write!(
                    f,
                    "automation breakpoint timestamp at index {index} is non-monotonic"
                )
            }
            Self::CycleDetected { source, target } => {
                write!(
                    f,
                    "bus routing edge {source} -> {target} introduces a feedback cycle"
                )
            }
            Self::InvalidRouting { detail } => {
                write!(f, "invalid mixer routing: {detail}")
            }
            Self::NonFiniteOutput => {
                write!(f, "mixer computation produced non-finite output")
            }
        }
    }
}

impl std::error::Error for MixerError {}

/// Flush IEEE 754 subnormals, `-0.0`, and tiny denormal tails (`|x| < SUBNORMAL_THRESHOLD`)
/// to canonical `+0.0`. Returns `Err(MixerError::NonFiniteOutput)` if `x` is non-finite.
#[inline]
pub fn flush_denormal(x: f64) -> Result<f64, MixerError> {
    if !x.is_finite() {
        return Err(MixerError::NonFiniteOutput);
    }
    Ok(flush_denormal_unchecked(x))
}

/// Canonicalize a finite float by flushing subnormals and `-0.0` to `+0.0`.
#[inline]
pub(crate) fn flush_denormal_unchecked(x: f64) -> f64 {
    if !x.is_finite() || x == 0.0 || x.abs() < SUBNORMAL_THRESHOLD {
        0.0
    } else {
        x
    }
}

/// Canonicalize a finite `f32` by flushing subnormals and `-0.0` to `+0.0`.
#[inline]
pub(crate) fn flush_denormal_f32_unchecked(x: f32) -> f32 {
    if !x.is_finite() || x == 0.0 || x.abs() < SUBNORMAL_THRESHOLD_F32 {
        0.0
    } else {
        x
    }
}

/// Validate that `x` is finite (`!NaN`, `!±Inf`) and flush subnormals / `-0.0` to `+0.0`.
#[inline]
pub fn validate_finite(field: &'static str, x: f64) -> Result<f64, MixerError> {
    if !x.is_finite() {
        return Err(MixerError::NonFiniteInput { field });
    }
    Ok(flush_denormal_unchecked(x))
}

/// Validate a sample rate in `[MIN_SAMPLE_RATE_HZ, MAX_SAMPLE_RATE_HZ]` (**CWE-20 / CWE-369 / CWE-400**).
#[inline]
pub fn validate_sample_rate(rate_hz: f64) -> Result<f64, MixerError> {
    if !rate_hz.is_finite() {
        return Err(MixerError::NonFiniteInput {
            field: "sample_rate_hz",
        });
    }
    if rate_hz == 0.0 {
        return Err(MixerError::ZeroDivision {
            field: "sample_rate_hz",
        });
    }
    if !(MIN_SAMPLE_RATE_HZ..=MAX_SAMPLE_RATE_HZ).contains(&rate_hz) {
        return Err(MixerError::OutOfRange {
            field: "sample_rate_hz",
            detail: format!(
                "{rate_hz} not in [{MIN_SAMPLE_RATE_HZ}, {MAX_SAMPLE_RATE_HZ}]"
            ),
        });
    }
    Ok(rate_hz)
}

/// Validate channel count in `1..=MAX_CHANNELS` (**CWE-20 / CWE-369 / CWE-400**).
#[inline]
pub fn validate_channels(channels: usize) -> Result<usize, MixerError> {
    if channels == 0 {
        return Err(MixerError::ZeroDimension { field: "channels" });
    }
    if channels > MAX_CHANNELS {
        return Err(MixerError::LimitExceeded {
            limit: "MAX_CHANNELS",
            actual: channels,
            max: MAX_CHANNELS,
        });
    }
    Ok(channels)
}

/// Validate frame count in `1..=MAX_BLOCK_FRAMES` (**CWE-20 / CWE-369 / CWE-400**).
#[inline]
pub fn validate_frames(frames: usize) -> Result<usize, MixerError> {
    if frames == 0 {
        return Err(MixerError::ZeroDimension { field: "frames" });
    }
    if frames > MAX_BLOCK_FRAMES {
        return Err(MixerError::LimitExceeded {
            limit: "MAX_BLOCK_FRAMES",
            actual: frames,
            max: MAX_BLOCK_FRAMES,
        });
    }
    Ok(frames)
}

/// Checked `channels * frames` sample count calculation (**CWE-190 / CWE-400**).
#[inline]
pub fn checked_sample_count(channels: usize, frames: usize) -> Result<usize, MixerError> {
    let ch = validate_channels(channels)?;
    let fr = validate_frames(frames)?;
    ch.checked_mul(fr).ok_or(MixerError::CheckedOverflow {
        context: "channels * frames",
    })
}

/// Validate linear gain in `[MIN_GAIN_LINEAR, MAX_GAIN_LINEAR]` (**CWE-20**).
#[inline]
pub fn validate_gain_linear(gain: f64) -> Result<f64, MixerError> {
    let g = validate_finite("gain_linear", gain)?;
    if !(MIN_GAIN_LINEAR..=MAX_GAIN_LINEAR).contains(&g) {
        return Err(MixerError::OutOfRange {
            field: "gain_linear",
            detail: format!("{g} not in [{MIN_GAIN_LINEAR}, {MAX_GAIN_LINEAR}]"),
        });
    }
    Ok(g)
}

/// Validate gain in dBFS within `[MIN_GAIN_DB, MAX_GAIN_DB]` (**CWE-20**).
#[inline]
pub fn validate_gain_db(db: f64) -> Result<f64, MixerError> {
    let d = validate_finite("gain_db", db)?;
    if !(MIN_GAIN_DB..=MAX_GAIN_DB).contains(&d) {
        return Err(MixerError::OutOfRange {
            field: "gain_db",
            detail: format!("{d} not in [{MIN_GAIN_DB}, {MAX_GAIN_DB}]"),
        });
    }
    Ok(d)
}

/// Convert dBFS in `[MIN_GAIN_DB, MAX_GAIN_DB]` to linear amplitude (**CWE-20**).
#[inline]
pub fn db_to_linear(db: f64) -> Result<f64, MixerError> {
    let d = validate_gain_db(db)?;
    let lin = 10.0_f64.powf(d / 20.0);
    if !lin.is_finite() {
        return Err(MixerError::NonFiniteOutput);
    }
    Ok(flush_denormal_unchecked(lin))
}

/// Convert linear amplitude in `(0.0, MAX_GAIN_LINEAR]` to dBFS (**CWE-20 / CWE-369**).
#[inline]
pub fn linear_to_db(gain: f64) -> Result<f64, MixerError> {
    let g = validate_gain_linear(gain)?;
    if g == 0.0 {
        return Err(MixerError::ZeroDivision {
            field: "gain_linear",
        });
    }
    let db = 20.0 * g.log10();
    if !db.is_finite() {
        return Err(MixerError::NonFiniteOutput);
    }
    Ok(flush_denormal_unchecked(db))
}

/// Validate stereo/multichannel pan in `[-1.0, 1.0]` (**CWE-20**).
#[inline]
pub fn validate_pan(pan: f64) -> Result<f64, MixerError> {
    let p = validate_finite("pan", pan)?;
    if !(-1.0..=1.0).contains(&p) {
        return Err(MixerError::OutOfRange {
            field: "pan",
            detail: format!("{p} not in [-1.0, 1.0]"),
        });
    }
    Ok(p)
}

/// Safely narrow an `f64` normalized audio sample to `f32` clamped in `[-1.0, 1.0]` (**CWE-681**).
///
/// Rejects `NaN` / `±Inf` fail-closed and flushes subnormals / `-0.0` to `+0.0`.
#[inline]
pub fn f64_to_f32_audio(sample: f64) -> Result<f32, MixerError> {
    if !sample.is_finite() {
        return Err(MixerError::NonFiniteInput { field: "sample" });
    }
    let clamped = flush_denormal_unchecked(sample).clamp(-1.0, 1.0);
    Ok(flush_denormal_f32_unchecked(clamped as f32))
}

/// Safely narrow any finite `f64` to finite `f32` clamped to `[-(f32::MAX), f32::MAX]` (**CWE-681**).
///
/// Rejects `NaN` / `±Inf` fail-closed, prevents overflow to `f32::INFINITY`, and
/// flushes subnormals / `-0.0` to `+0.0`.
#[inline]
pub fn f64_to_f32_finite(sample: f64) -> Result<f32, MixerError> {
    if !sample.is_finite() {
        return Err(MixerError::NonFiniteInput { field: "sample" });
    }
    let max_f32 = f32::MAX as f64;
    let clamped = flush_denormal_unchecked(sample).clamp(-max_f32, max_f32);
    Ok(flush_denormal_f32_unchecked(clamped as f32))
}

/// Safely narrow a normalized `f64` sample in `[-1.0, 1.0]` to `i16` PCM (**CWE-681**).
///
/// Rejects `NaN` / `±Inf` fail-closed, clamps outside `[-1.0, 1.0]` symmetrically,
/// and rounds within `[i16::MIN, i16::MAX]` before casting.
#[inline]
pub fn f64_to_i16_pcm(sample: f64) -> Result<i16, MixerError> {
    if !sample.is_finite() {
        return Err(MixerError::NonFiniteInput { field: "sample" });
    }
    let clamped = flush_denormal_unchecked(sample).clamp(-1.0, 1.0);
    let scaled = if clamped >= 0.0 {
        (clamped * 32_767.0).round().clamp(0.0, 32_767.0)
    } else {
        (clamped * 32_768.0).round().clamp(-32_768.0, 0.0)
    };
    Ok(scaled as i16)
}
