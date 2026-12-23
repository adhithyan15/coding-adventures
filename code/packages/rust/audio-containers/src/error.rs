//! Security bounds, numeric hygiene validators, and fail-closed errors for
//! `audio-containers` (**AUD06**).
//!
//! Every parser and encoder in this crate validates untrusted header lengths,
//! sample rates, channel counts, text lengths, and work budgets upfront using
//! checked `u64`/`usize` arithmetic before any allocation (**CWE-190/789**) or
//! slice indexing (**CWE-125**), with bounded loop counters (**CWE-835**),
//! zero recursion (**CWE-674**), and zero regular expressions (**CWE-1333**).

use std::error::Error;
use std::fmt;

/// Maximum total byte length of any container input or encoded output (**CWE-400**: `64 MiB`).
pub const MAX_CONTAINER_BYTES: usize = 64 * 1024 * 1024;

/// Maximum number of chunks, INFO tags, or metadata blocks per container (**CWE-400 / CWE-835**).
pub const MAX_CHUNKS: usize = 4_096;

/// Maximum number of cue points, AIFF markers, or Audacity track labels (**CWE-400**).
pub const MAX_LABELS: usize = 16_384;

/// Minimum supported audio channel count (`1`).
pub const MIN_CHANNELS: usize = 1;

/// Maximum supported audio channel count (**CWE-400**: `16`).
pub const MAX_CHANNELS: usize = 16;

/// Minimum supported sample rate in Hertz (**CWE-20**: `8,000` Hz).
pub const MIN_SAMPLE_RATE_HZ: u32 = 8_000;

/// Maximum supported sample rate in Hertz (**CWE-400**: `384,000` Hz).
pub const MAX_SAMPLE_RATE_HZ: u32 = 384_000;

/// Maximum decoded audio frame count per container (**CWE-400**: `2^24 = 16,777,216`).
pub const MAX_FRAMES: u64 = 16_777_216;

/// Maximum FLAC subset block size in frames (**CWE-400**: `65,535`).
pub const MAX_FLAC_BLOCK_SIZE: usize = 65_535;

/// Maximum FLAC subset LPC predictor order (**CWE-400 / CWE-125**: `32`).
pub const MAX_FLAC_LPC_ORDER: usize = 32;

/// Maximum UTF-8 byte length for a single tag, annotation, or label string (**CWE-400**).
pub const MAX_TEXT_BYTES: usize = 4_096;

/// Maximum cumulative work-budget units per decode/encode call (**CWE-400 / CWE-835**).
pub const MAX_WORK_BUDGET: u64 = 268_435_456;

/// Fail-closed error taxonomy for `audio-containers` (**AUD06**).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ContainerError {
    /// Invalid scalar, zero-length, non-finite, or mismatched-format parameter (**CWE-20**).
    InvalidParameter {
        /// Name of the invalid field or parameter.
        field: &'static str,
        /// Human-readable reason for rejection.
        reason: String,
    },
    /// Container magic or form-type identifier did not match expected FourCC (**CWE-20**).
    InvalidMagic {
        /// Expected FourCC label.
        expected: &'static str,
        /// Actual 4 bytes encountered.
        actual: [u8; 4],
    },
    /// Valid container syntax carrying an unsupported codec, bit depth, or feature.
    UnsupportedFormat {
        /// Description of the unsupported format feature.
        detail: String,
    },
    /// Input buffer ended before a declared header or chunk payload completed (**CWE-125**).
    TruncatedInput {
        /// Parser stage or chunk context.
        context: &'static str,
        /// Bytes required by the header/chunk.
        needed: usize,
        /// Bytes actually available.
        available: usize,
    },
    /// Chunk payload structure violated format invariants (**CWE-20**).
    MalformedChunk {
        /// Identifier of the malformed chunk or block.
        chunk_id: String,
        /// Specific structural failure reason.
        reason: String,
    },
    /// Singleton chunk (`fmt `, `ds64`, `data`, `COMM`, `SSND`, `STREAMINFO`, etc.) appeared twice.
    DuplicateChunk {
        /// FourCC identifier of the duplicated chunk.
        chunk_id: [u8; 4],
    },
    /// Checked offset, size, or sample calculation overflowed or underflowed (**CWE-190/191**).
    ArithmeticOverflow {
        /// Operation context where overflow occurred.
        context: &'static str,
    },
    /// Upfront container, chunk, label, frame, or work budget exceeded (**CWE-400 / CWE-789**).
    LimitExceeded {
        /// Name of the exceeded security limit.
        limit: &'static str,
        /// Actual observed value.
        actual: u64,
        /// Configured ceiling.
        max: u64,
    },
    /// Offset or chunk end fell outside the container byte bounds (**CWE-125**).
    OutOfBounds {
        /// Bounds check context.
        context: &'static str,
    },
    /// FLAC frame header CRC-8 or frame footer CRC-16 or MD5 mismatch (**CWE-20**).
    CrcMismatch {
        /// Kind of integrity check (`"CRC-8"`, `"CRC-16"`, `"MD5"`).
        kind: &'static str,
        /// Expected checksum value.
        expected: u32,
        /// Actual computed checksum value.
        actual: u32,
    },
    /// Invalid UTF-8, embedded NUL, or control characters in metadata/label text (**CWE-20**).
    InvalidText {
        /// Metadata or label field context.
        context: &'static str,
        /// Specific text validation failure.
        reason: String,
    },
    /// Error bridged from `pcm-audio` interoperability helpers.
    PcmExportError(String),
}

impl fmt::Display for ContainerError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidParameter { field, reason } => {
                write!(f, "invalid parameter '{field}': {reason}")
            }
            Self::InvalidMagic { expected, actual } => {
                write!(f, "invalid magic: expected {expected}, got {actual:?}")
            }
            Self::UnsupportedFormat { detail } => {
                write!(f, "unsupported format: {detail}")
            }
            Self::TruncatedInput {
                context,
                needed,
                available,
            } => {
                write!(
                    f,
                    "truncated input in {context}: needed {needed} bytes, available {available}"
                )
            }
            Self::MalformedChunk { chunk_id, reason } => {
                write!(f, "malformed chunk '{chunk_id}': {reason}")
            }
            Self::DuplicateChunk { chunk_id } => {
                write!(f, "duplicate singleton chunk {chunk_id:?}")
            }
            Self::ArithmeticOverflow { context } => {
                write!(f, "arithmetic overflow during {context}")
            }
            Self::LimitExceeded { limit, actual, max } => {
                write!(f, "{limit} exceeded: {actual} > {max}")
            }
            Self::OutOfBounds { context } => {
                write!(f, "out-of-bounds offset in {context}")
            }
            Self::CrcMismatch {
                kind,
                expected,
                actual,
            } => {
                write!(f, "{kind} mismatch: expected 0x{expected:x}, got 0x{actual:x}")
            }
            Self::InvalidText { context, reason } => {
                write!(f, "invalid text in {context}: {reason}")
            }
            Self::PcmExportError(msg) => write!(f, "pcm-audio error: {msg}"),
        }
    }
}

impl Error for ContainerError {}

/// Charge `units` against a per-parse/per-encode `MAX_WORK_BUDGET` counter (**CWE-400 / CWE-835**).
#[inline]
pub(crate) fn charge_work(budget: &mut u64, units: u64) -> Result<(), ContainerError> {
    let next = budget
        .checked_add(units)
        .ok_or(ContainerError::ArithmeticOverflow {
            context: "work budget",
        })?;
    if next > MAX_WORK_BUDGET {
        return Err(ContainerError::LimitExceeded {
            limit: "MAX_WORK_BUDGET",
            actual: next,
            max: MAX_WORK_BUDGET,
        });
    }
    *budget = next;
    Ok(())
}

/// Validate a sample rate in `[MIN_SAMPLE_RATE_HZ, MAX_SAMPLE_RATE_HZ]` (`[8000, 384000]`).
pub fn validate_sample_rate(sample_rate_hz: u32) -> Result<u32, ContainerError> {
    if !(MIN_SAMPLE_RATE_HZ..=MAX_SAMPLE_RATE_HZ).contains(&sample_rate_hz) {
        return Err(ContainerError::InvalidParameter {
            field: "sample_rate_hz",
            reason: format!(
                "{sample_rate_hz} Hz out of range [{MIN_SAMPLE_RATE_HZ}, {MAX_SAMPLE_RATE_HZ}]"
            ),
        });
    }
    Ok(sample_rate_hz)
}

/// Validate channel count in `[MIN_CHANNELS, MAX_CHANNELS]` (`[1, 16]`).
pub fn validate_channel_count(channels: usize) -> Result<usize, ContainerError> {
    if channels < MIN_CHANNELS {
        return Err(ContainerError::InvalidParameter {
            field: "channels",
            reason: "must be at least 1".to_string(),
        });
    }
    if channels > MAX_CHANNELS {
        return Err(ContainerError::LimitExceeded {
            limit: "MAX_CHANNELS",
            actual: channels as u64,
            max: MAX_CHANNELS as u64,
        });
    }
    Ok(channels)
}

/// Validate finite `f32` audio sample (**CWE-20**).
#[inline]
pub fn validate_finite_f32(sample: f32) -> Result<f32, ContainerError> {
    if !sample.is_finite() {
        return Err(ContainerError::InvalidParameter {
            field: "sample",
            reason: format!("f32 sample must be finite, got {sample}"),
        });
    }
    Ok(if sample == 0.0 { 0.0 } else { sample })
}

/// Validate finite `f64` audio sample (**CWE-20**).
#[inline]
pub fn validate_finite_f64(sample: f64) -> Result<f64, ContainerError> {
    if !sample.is_finite() {
        return Err(ContainerError::InvalidParameter {
            field: "sample",
            reason: format!("f64 sample must be finite, got {sample}"),
        });
    }
    Ok(if sample == 0.0 { 0.0 } else { sample })
}

/// Validate a metadata or label text string: bounded by `MAX_TEXT_BYTES`,
/// free of NUL and ASCII control characters (**CWE-20 / CWE-400**).
pub fn validate_clean_text(context: &'static str, text: &str) -> Result<(), ContainerError> {
    if text.len() > MAX_TEXT_BYTES {
        return Err(ContainerError::LimitExceeded {
            limit: "MAX_TEXT_BYTES",
            actual: text.len() as u64,
            max: MAX_TEXT_BYTES as u64,
        });
    }
    if text.chars().any(|c| c == '\0' || c.is_control()) {
        return Err(ContainerError::InvalidText {
            context,
            reason: "contains NUL or ASCII control character".to_string(),
        });
    }
    Ok(())
}

/// Decode a NUL-padded or NUL-terminated UTF-8 text slice bounded by `MAX_TEXT_BYTES`.
pub(crate) fn decode_nul_trimmed_text(
    context: &'static str,
    raw: &[u8],
) -> Result<String, ContainerError> {
    if raw.len() > MAX_TEXT_BYTES {
        return Err(ContainerError::LimitExceeded {
            limit: "MAX_TEXT_BYTES",
            actual: raw.len() as u64,
            max: MAX_TEXT_BYTES as u64,
        });
    }
    let end = raw.iter().position(|&b| b == 0).unwrap_or(raw.len());
    if raw[end..].iter().any(|&b| b != 0) {
        return Err(ContainerError::InvalidText {
            context,
            reason: "non-zero bytes after NUL terminator".to_string(),
        });
    }
    let s = std::str::from_utf8(&raw[..end]).map_err(|e| ContainerError::InvalidText {
        context,
        reason: format!("invalid UTF-8: {e}"),
    })?;
    if s.chars().any(|c| c.is_control()) {
        return Err(ContainerError::InvalidText {
            context,
            reason: "contains ASCII control character".to_string(),
        });
    }
    Ok(s.to_string())
}

/// Checked conversion from `u64` byte count to `usize` before allocation (**CWE-190/789**).
#[inline]
pub(crate) fn checked_alloc_len(bytes: u64, context: &'static str) -> Result<usize, ContainerError> {
    if bytes > MAX_CONTAINER_BYTES as u64 {
        return Err(ContainerError::LimitExceeded {
            limit: "MAX_CONTAINER_BYTES",
            actual: bytes,
            max: MAX_CONTAINER_BYTES as u64,
        });
    }
    usize::try_from(bytes).map_err(|_| ContainerError::ArithmeticOverflow { context })
}
