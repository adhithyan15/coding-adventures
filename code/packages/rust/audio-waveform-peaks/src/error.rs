//! Security bounds, numeric hygiene validators, and fail-closed errors for
//! `audio-waveform-peaks` (`AUD07`).
//!
//! Every public constructor, chunk append, dirty-range update, and LOD query
//! enforces upfront resource limits, checked integer arithmetic, and FTZ
//! sample canonicalization:
//!
//! - **CWE-20 (Improper Input Validation)**: Rejects `NaN`, `±Inf`, and samples
//!   exceeding [`MAX_SAMPLE_AMPLITUDE`], and flushes `-0.0` and subnormal
//!   magnitudes (`|x| < SUBNORMAL_THRESHOLD`) to `+0.0`.
//! - **CWE-190 / CWE-191 / CWE-789 (Overflow / Uncontrolled Allocation)**:
//!   Checked `u64` and `usize` arithmetic before every index calculation and
//!   heap allocation, plus an explicit [`MAX_ALLOC_BYTES`] cap.
//! - **CWE-369 (Divide By Zero)**: Explicit [`PeaksError::ZeroDivision`] on
//!   zero divisors (`num_buckets == 0`, `stride == 0`, `hop_length == 0`,
//!   `n_fft == 0`, `tile_frames == 0`, `tile_bins == 0`, `max_width == 0`,
//!   `max_height == 0`).
//! - **CWE-400 / CWE-407 (Resource Exhaustion)**: Strict caps on levels
//!   (`20`), channels (`16`), source frames (`2^28`), chunk frames (`2^20`),
//!   tiles (`65_536`), query bins (`16_384`), and work budget (`2^28`).
//! - **CWE-674 (Uncontrolled Recursion)**: Zero recursion anywhere in the
//!   crate; mipmap construction, dirty propagation, and queries are iterative.

use std::error::Error;
use std::fmt;

/// Minimum supported audio channel count (`1`).
pub const MIN_CHANNELS: usize = 1;

/// Maximum supported audio channel count (**CWE-400**: `16`).
pub const MAX_CHANNELS: usize = 16;

/// Maximum number of mipmap levels (`20`, strides `2^k` for `k in 0..20`).
pub const MAX_LEVELS: usize = 20;

/// Maximum source audio frames per channel (**CWE-400**: `2^28 = 268,435,456`).
pub const MAX_SOURCE_FRAMES: u64 = 268_435_456;

/// Maximum frames accepted in a single chunk or dirty-range update (**CWE-400**: `2^20 = 1,048,576`).
pub const MAX_CHUNK_FRAMES: usize = 1_048_576;

/// Maximum total 2D spectrogram LOD tiles across all levels (**CWE-400**: `65,536`).
pub const MAX_TILES: usize = 65_536;

/// Maximum query buckets, FFT size, or spectrogram render grid width/height (**CWE-400**: `16,384`).
pub const MAX_QUERY_BINS: usize = 16_384;

/// Maximum absolute sample amplitude accepted on input (**CWE-20**: `1.0e6`).
pub const MAX_SAMPLE_AMPLITUDE: f64 = 1.0e6;

/// Maximum absolute `f32` sample amplitude accepted on input (**CWE-20**: `1.0e6`).
pub const MAX_SAMPLE_AMPLITUDE_F32: f32 = 1.0e6;

/// Maximum work budget units per operation or shared [`crate::WorkBudget`] (**CWE-400 / CWE-407**: `2^28`).
pub const MAX_WORK_BUDGET: u64 = 268_435_456;

/// Flush-to-Zero (FTZ) canonicalization threshold in `f64` (**CWE-20**: `1.0e-30`).
pub const SUBNORMAL_THRESHOLD: f64 = 1.0e-30;

/// Flush-to-Zero (FTZ) canonicalization threshold in `f32` (**CWE-20**: `1.0e-30`).
pub const SUBNORMAL_THRESHOLD_F32: f32 = 1.0e-30;

/// Minimum supported sample rate in Hertz (**CWE-20**: `8,000` Hz).
pub const MIN_SAMPLE_RATE_HZ: u32 = 8_000;

/// Maximum supported sample rate in Hertz (**CWE-400**: `384,000` Hz).
pub const MAX_SAMPLE_RATE_HZ: u32 = 384_000;

/// Maximum single checked allocation request in bytes (**CWE-789**: 512 MiB).
pub const MAX_ALLOC_BYTES: usize = 512 * 1024 * 1024;

/// Fail-closed error taxonomy for `audio-waveform-peaks` (`AUD07`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PeaksError {
    /// Invalid scalar, non-finite, out-of-range amplitude, or empty range (**CWE-20**).
    InvalidParameter {
        field: &'static str,
        reason: String,
    },
    /// Zero divisor encountered (`num_buckets == 0`, `stride == 0`, `hop_length == 0`, etc.) (**CWE-369**).
    ZeroDivision { context: &'static str },
    /// Checked `u64`/`usize` arithmetic overflowed or underflowed (**CWE-190 / CWE-191**).
    ArithmeticOverflow { context: &'static str },
    /// Structural, memory, or throughput cap exceeded (**CWE-400 / CWE-789**).
    LimitExceeded {
        limit: &'static str,
        actual: u64,
        max: u64,
    },
    /// Index, channel, frame range, or frequency bin falls outside valid bounds (**CWE-20**).
    OutOfBounds { context: &'static str },
    /// Operation exhausted its upfront or per-loop [`crate::WorkBudget`] (**CWE-400 / CWE-407**).
    WorkBudgetExhausted { requested: u64, remaining: u64 },
    /// Underlying `dsp-stft` computation failed.
    StftFailure(String),
    /// Underlying `pcm-audio` inspection or conversion failed.
    PcmFailure(String),
}

impl fmt::Display for PeaksError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidParameter { field, reason } => {
                write!(f, "invalid parameter '{field}': {reason}")
            }
            Self::ZeroDivision { context } => {
                write!(f, "zero divisor in {context}")
            }
            Self::ArithmeticOverflow { context } => {
                write!(f, "arithmetic overflow during {context}")
            }
            Self::LimitExceeded { limit, actual, max } => {
                write!(f, "{limit} exceeded: {actual} > {max}")
            }
            Self::OutOfBounds { context } => {
                write!(f, "out-of-bounds access in {context}")
            }
            Self::WorkBudgetExhausted {
                requested,
                remaining,
            } => {
                write!(
                    f,
                    "work budget exhausted: requested {requested} units with {remaining} remaining"
                )
            }
            Self::StftFailure(msg) => write!(f, "STFT computation failed: {msg}"),
            Self::PcmFailure(msg) => write!(f, "PCM audio conversion failed: {msg}"),
        }
    }
}

impl Error for PeaksError {}

/// Flush `-0.0` and subnormal magnitudes (`|x| < SUBNORMAL_THRESHOLD_F32`)
/// on an already-validated finite `f32` value to `+0.0_f32`.
#[inline]
pub fn flush_ftz_f32(x: f32) -> Result<f32, PeaksError> {
    if !x.is_finite() {
        return Err(PeaksError::InvalidParameter {
            field: "sample",
            reason: format!("must be finite, got {x}"),
        });
    }
    if x == 0.0 || x.abs() < SUBNORMAL_THRESHOLD_F32 {
        Ok(0.0_f32)
    } else {
        Ok(x)
    }
}

/// Validate and canonicalize an `f32` audio sample:
/// rejects `NaN`, `±Inf`, and `|x| > MAX_SAMPLE_AMPLITUDE_F32`, and flushes
/// `-0.0` and `|x| < 1.0e-30` to `+0.0_f32`.
#[inline]
pub fn canonicalize_sample_f32(field: &'static str, x: f32) -> Result<f32, PeaksError> {
    if !x.is_finite() {
        return Err(PeaksError::InvalidParameter {
            field,
            reason: format!("must be finite, got {x}"),
        });
    }
    if x.abs() > MAX_SAMPLE_AMPLITUDE_F32 {
        return Err(PeaksError::InvalidParameter {
            field,
            reason: format!(
                "amplitude |{x}| exceeds MAX_SAMPLE_AMPLITUDE ({MAX_SAMPLE_AMPLITUDE_F32})"
            ),
        });
    }
    if x == 0.0 || x.abs() < SUBNORMAL_THRESHOLD_F32 {
        Ok(0.0_f32)
    } else {
        Ok(x)
    }
}

/// Validate an `f64` audio sample against [`MAX_SAMPLE_AMPLITUDE`] and
/// [`SUBNORMAL_THRESHOLD`], returning a finite FTZ-canonicalized `f32`.
#[inline]
pub fn canonicalize_sample_f64_to_f32(field: &'static str, x: f64) -> Result<f32, PeaksError> {
    if !x.is_finite() {
        return Err(PeaksError::InvalidParameter {
            field,
            reason: format!("must be finite, got {x}"),
        });
    }
    if x.abs() > MAX_SAMPLE_AMPLITUDE {
        return Err(PeaksError::InvalidParameter {
            field,
            reason: format!(
                "amplitude |{x}| exceeds MAX_SAMPLE_AMPLITUDE ({MAX_SAMPLE_AMPLITUDE})"
            ),
        });
    }
    if x == 0.0 || x.abs() < SUBNORMAL_THRESHOLD {
        return Ok(0.0_f32);
    }
    let y = x as f32;
    if !y.is_finite() {
        return Err(PeaksError::InvalidParameter {
            field,
            reason: "sample overflowed f32 conversion".to_string(),
        });
    }
    if y == 0.0 || y.abs() < SUBNORMAL_THRESHOLD_F32 {
        Ok(0.0_f32)
    } else {
        Ok(y)
    }
}

/// Validate a channel count in `[MIN_CHANNELS, MAX_CHANNELS]` (`1..=16`).
pub fn validate_channel_count(channels: usize) -> Result<usize, PeaksError> {
    if channels < MIN_CHANNELS {
        return Err(PeaksError::InvalidParameter {
            field: "channels",
            reason: "channel count must be >= 1".to_string(),
        });
    }
    if channels > MAX_CHANNELS {
        return Err(PeaksError::LimitExceeded {
            limit: "MAX_CHANNELS",
            actual: channels as u64,
            max: MAX_CHANNELS as u64,
        });
    }
    Ok(channels)
}

/// Validate a sample rate in `[MIN_SAMPLE_RATE_HZ, MAX_SAMPLE_RATE_HZ]` (`8000..=384000`).
pub fn validate_sample_rate(sample_rate_hz: u32) -> Result<u32, PeaksError> {
    if !(MIN_SAMPLE_RATE_HZ..=MAX_SAMPLE_RATE_HZ).contains(&sample_rate_hz) {
        return Err(PeaksError::InvalidParameter {
            field: "sample_rate_hz",
            reason: format!(
                "{sample_rate_hz} Hz out of range [{MIN_SAMPLE_RATE_HZ}, {MAX_SAMPLE_RATE_HZ}]"
            ),
        });
    }
    Ok(sample_rate_hz)
}

/// Checked allocation byte-budget verification before allocating `count` elements
/// of `elem_size` bytes (**CWE-190 / CWE-789**).
pub fn checked_alloc_count(
    count: u64,
    elem_size: usize,
    context: &'static str,
) -> Result<usize, PeaksError> {
    let count_usize = usize::try_from(count).map_err(|_| PeaksError::ArithmeticOverflow {
        context,
    })?;
    let bytes = count_usize
        .checked_mul(elem_size)
        .ok_or(PeaksError::ArithmeticOverflow { context })?;
    if bytes > MAX_ALLOC_BYTES {
        return Err(PeaksError::LimitExceeded {
            limit: "MAX_ALLOC_BYTES",
            actual: bytes as u64,
            max: MAX_ALLOC_BYTES as u64,
        });
    }
    Ok(count_usize)
}
