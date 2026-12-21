//! Security bounds, numeric hygiene validators, and fail-closed errors for `audio-edit-core` (AUD01).
//!
//! Every public constructor, edit operation, render call, and export routine
//! enforces strict upfront resource limits and checked arithmetic:
//!
//! - **CWE-20 (Improper Input Validation)**: Non-finite floats (`NaN`, `±Inf`),
//!   negative-zero `-0.0`, subnormal magnitudes (`|x| < SUBNORMAL_THRESHOLD`),
//!   out-of-range sample rates, and zero-length operations fail closed.
//! - **CWE-190 / CWE-191 (Integer Overflow / Underflow)**: Checked `u64` and
//!   `usize` arithmetic on every frame offset, length, and slice bound.
//! - **CWE-400 (Resource Exhaustion)**: Strict caps on channels (`16`), buffers
//!   (`4096`), pieces (`65536`), total frames (`2^28`), undo depth (`256`),
//!   crossfade length (`1048576`), snap search window (`16384`), and render
//!   frame count (`1048576`).
//! - **CWE-674 (Uncontrolled Recursion)**: Crossfade/fade nesting is capped at
//!   [`MAX_XFADE_DEPTH`] (`32`) and all piece operations run deterministically.

use std::error::Error;
use std::fmt;

/// Minimum supported audio channel count (`1`).
pub const MIN_CHANNELS: usize = 1;

/// Maximum supported audio channel count (**CWE-400**: `16`).
pub const MAX_CHANNELS: usize = 16;

/// Maximum immutable backing audio buffers in a document (**CWE-400**: `4096`).
pub const MAX_BUFFERS: usize = 4_096;

/// Maximum piece nodes in an [`crate::AudioDocument`] piece table (**CWE-400**: `65536`).
pub const MAX_PIECES: usize = 65_536;

/// Maximum total timeline frames in a document (**CWE-400**: `2^28 = 268,435,456`).
pub const MAX_TOTAL_FRAMES: u64 = 268_435_456;

/// Maximum undo history depth before oldest-entry eviction (**CWE-400**: `256`).
pub const MAX_UNDO_DEPTH: usize = 256;

/// Maximum crossfade or fade length in frames (**CWE-400**: `1,048,576`).
pub const MAX_XFADE_FRAMES: u64 = 1_048_576;

/// Maximum half-window radius for zero-crossing search (**CWE-400**: `16,384`).
pub const MAX_SNAP_WINDOW: u64 = 16_384;

/// Maximum frames returned by a single `render_range` or export call (**CWE-400**: `1,048,576`).
pub const MAX_RENDER_FRAMES: usize = 1_048_576;

/// Maximum nesting depth of [`crate::AudioPiece::Crossfade`] nodes (**CWE-674**: `32`).
pub const MAX_XFADE_DEPTH: usize = 32;

/// Maximum total frame evaluations in one render call (**CWE-400 / CWE-407**).
///
/// Every piece evaluation (leaf or crossfade node) is charged the frames it
/// produces. Crossfade branches are re-evaluated per chunk, so a deep
/// crossfade tree would otherwise amplify one `render_range` call into
/// unbounded CPU work; the budget fails closed instead
/// (`MAX_RENDER_FRAMES * 16 = 16,777,216`).
pub const MAX_RENDER_WORK_FRAMES: u64 = (MAX_RENDER_FRAMES as u64) * 16;

/// Maximum absolute sample amplitude accepted by [`crate::AudioSource::new`]
/// (**CWE-20**: `1.0e6`, i.e. +120 dBFS of headroom).
///
/// With `MAX_GAIN = 16.0` and `MAX_XFADE_DEPTH = 32` nested `EqualPower`
/// crossfades (`sqrt(2)^32 = 65,536`), the largest intermediate value is
/// about `1.05e12`, so a valid source can never overflow `f64` while rendering.
pub const MAX_SAMPLE_AMPLITUDE: f64 = 1.0e6;

/// Minimum supported integer audio sample rate in Hertz (**CWE-20**: `8,000` Hz).
pub const MIN_SAMPLE_RATE_HZ: u32 = 8_000;

/// Maximum supported integer audio sample rate in Hertz (**CWE-400**: `384,000` Hz).
pub const MAX_SAMPLE_RATE_HZ: u32 = 384_000;

/// Maximum magnitude allowed for linear piece gain (`[0.0, 16.0]`) (**CWE-20**).
pub const MAX_GAIN: f64 = 16.0;

/// Flush-to-Zero (FTZ) canonicalization threshold (**CWE-20**).
///
/// Finite samples and gains with `|x| < SUBNORMAL_THRESHOLD` (including `-0.0`)
/// are flushed to `+0.0`.
pub const SUBNORMAL_THRESHOLD: f64 = 1.0e-30;

/// Fail-closed error taxonomy for `audio-edit-core` (AUD01).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EditError {
    /// Invalid scalar, zero-length, non-finite, or mismatched-format parameter (**CWE-20**).
    InvalidParameter {
        field: &'static str,
        reason: String,
    },
    /// Checked frame offset, length, or size calculation overflowed or underflowed (**CWE-190/191**).
    ArithmeticOverflow { context: &'static str },
    /// Structural or memory-budget cap exceeded (**CWE-400 / CWE-674**).
    LimitExceeded {
        limit: &'static str,
        actual: u64,
        max: u64,
    },
    /// Requested frame index or range falls outside valid document/buffer bounds (**CWE-20**).
    OutOfBounds { context: &'static str },
    /// Referenced [`crate::BufferId`] does not exist in the document.
    NotFound { entity: &'static str, id: u32 },
    /// `undo()` called when the undo history is empty.
    EmptyUndoStack,
    /// `redo()` called when the redo history is empty.
    EmptyRedoStack,
    /// PCM WAV export failed format, duration, or size validation in `pcm-audio`.
    PcmExportError(String),
}

impl fmt::Display for EditError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidParameter { field, reason } => {
                write!(f, "invalid parameter '{field}': {reason}")
            }
            Self::ArithmeticOverflow { context } => {
                write!(f, "arithmetic overflow during {context}")
            }
            Self::LimitExceeded { limit, actual, max } => {
                write!(f, "{limit} exceeded: {actual} > {max}")
            }
            Self::OutOfBounds { context } => {
                write!(f, "out-of-bounds frame range in {context}")
            }
            Self::NotFound { entity, id } => {
                write!(f, "{entity} with id {id} not found")
            }
            Self::EmptyUndoStack => write!(f, "cannot undo: undo stack is empty"),
            Self::EmptyRedoStack => write!(f, "cannot redo: redo stack is empty"),
            Self::PcmExportError(msg) => write!(f, "PCM WAV export failed: {msg}"),
        }
    }
}

impl Error for EditError {}

/// Canonicalize a finite float by flushing `-0.0` and subnormal magnitudes
/// (`|x| < SUBNORMAL_THRESHOLD`) to `+0.0`. Rejects `NaN` and `±Inf`.
#[inline]
pub fn canonicalize_sample(field: &'static str, x: f64) -> Result<f64, EditError> {
    if !x.is_finite() {
        return Err(EditError::InvalidParameter {
            field,
            reason: format!("must be finite, got {x}"),
        });
    }
    if x == 0.0 || x.abs() < SUBNORMAL_THRESHOLD {
        Ok(0.0)
    } else {
        Ok(x)
    }
}

/// Validate a sample rate in `[MIN_SAMPLE_RATE_HZ, MAX_SAMPLE_RATE_HZ]` (`[8000, 384000]`).
pub fn validate_sample_rate(sample_rate_hz: u32) -> Result<u32, EditError> {
    if !(MIN_SAMPLE_RATE_HZ..=MAX_SAMPLE_RATE_HZ).contains(&sample_rate_hz) {
        return Err(EditError::InvalidParameter {
            field: "sample_rate_hz",
            reason: format!(
                "{sample_rate_hz} Hz out of range [{MIN_SAMPLE_RATE_HZ}, {MAX_SAMPLE_RATE_HZ}]"
            ),
        });
    }
    Ok(sample_rate_hz)
}

/// Validate channel count in `[MIN_CHANNELS, MAX_CHANNELS]` (`[1, 16]`).
pub fn validate_channel_count(channel_count: usize) -> Result<usize, EditError> {
    if channel_count < MIN_CHANNELS {
        return Err(EditError::InvalidParameter {
            field: "channel_count",
            reason: "must be at least 1".to_string(),
        });
    }
    if channel_count > MAX_CHANNELS {
        return Err(EditError::LimitExceeded {
            limit: "MAX_CHANNELS",
            actual: channel_count as u64,
            max: MAX_CHANNELS as u64,
        });
    }
    Ok(channel_count)
}

/// Validate a linear gain factor in `[0.0, MAX_GAIN]` and canonicalize subnormals/`-0.0`.
pub fn validate_gain(gain: f64) -> Result<f64, EditError> {
    let clean = canonicalize_sample("gain", gain)?;
    if !(0.0..=MAX_GAIN).contains(&clean) {
        return Err(EditError::InvalidParameter {
            field: "gain",
            reason: format!("{clean} out of range [0.0, {MAX_GAIN}]"),
        });
    }
    Ok(clean)
}
