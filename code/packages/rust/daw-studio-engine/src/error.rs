//! Error taxonomy, hard CWE bounds, FTZ float hygiene, and warrant-aligned
//! validation helpers for `daw-studio-engine` (`DAW07`).
//!
//! ## Literate Security Overview
//!
//! Every public constructor, parser, and DSP block entrypoint enforces fail-closed
//! bounds before allocating buffers or mutating session state:
//!
//! | Constant | Value | Mitigated CWE |
//! |---|---|---|
//! | `MAX_TRACKS` | `64` | CWE-400 (resource exhaustion) |
//! | `MAX_CLIPS` | `4096` | CWE-400 (resource exhaustion) |
//! | `MAX_NOTES_PER_CLIP` | `4096` | CWE-400 (resource exhaustion) |
//! | `MAX_BLOCK_FRAMES` | `65_536` | CWE-400 (allocation bomb) |
//! | `SUB_BLOCK_FRAMES` | `4_096` | Respects IND02/03/04/SYN02 `MAX_BLOCK_SAMPLES` |
//! | `MAX_BOUNCE_SECONDS` | `600` | CWE-400 (CPU/memory budget) |
//! | `MAX_PROJECT_BYTES` | `4 MiB` | CWE-400 (JSON payload bomb) |
//! | `MAX_JSON_DEPTH` | `32` | CWE-674 (stack exhaustion) |
//! | `MAX_JSON_TOKENS` | `262_144` | CWE-400 / CWE-835 (parser DoS) |
//! | `MAX_ID_LEN` | `128` | CWE-20 / CWE-400 |
//! | `SUBNORMAL_THRESHOLD` | `1.0e-30` | CWE-20 (denormal FTZ canonicalization) |

use std::error::Error;
use std::fmt;

/// Maximum number of tracks allowed in a [`crate::StudioProject`] or [`crate::StudioSession`].
pub const MAX_TRACKS: usize = 64;

/// Maximum total number of clips across all tracks in a project.
pub const MAX_CLIPS: usize = 4_096;

/// Maximum number of notes inside a single [`crate::StudioClip`].
pub const MAX_NOTES_PER_CLIP: usize = 4_096;

/// Maximum stereo frames accepted by a single [`crate::StudioSession::render_block`] call.
pub const MAX_BLOCK_FRAMES: usize = 65_536;

/// Internal DSP chunk ceiling respecting `IND02`/`IND03`/`IND04`/`SYN02` (`MAX_BLOCK_SAMPLES = 4096`).
pub const SUB_BLOCK_FRAMES: usize = 4_096;

/// Maximum offline WAV bounce duration in seconds (`10` minutes).
pub const MAX_BOUNCE_SECONDS: u64 = 600;

/// Maximum UTF-8 byte length of a serialized JSON project document (`4 MiB`).
pub const MAX_PROJECT_BYTES: usize = 4 * 1024 * 1024;

/// Maximum JSON container nesting depth enforced by the iterative explicit stack.
pub const MAX_JSON_DEPTH: usize = 32;

/// Maximum JSON lexical/structural tokens processed in a single document.
pub const MAX_JSON_TOKENS: usize = 262_144;

/// Maximum UTF-8 byte length for identifiers and display names.
pub const MAX_ID_LEN: usize = 128;

/// Maximum UTF-8 byte length for optional Indian percussion *bol* notation strings.
pub const MAX_BOLS_LEN: usize = 1_024;

/// Minimum supported studio session sample rate in Hertz.
pub const MIN_SAMPLE_RATE_HZ: f64 = 8_000.0;

/// Maximum supported studio session sample rate in Hertz.
pub const MAX_SAMPLE_RATE_HZ: f64 = 384_000.0;

/// Maximum WAV bounce sample rate enforced by `pcm-audio`.
pub const MAX_WAV_SAMPLE_RATE_HZ: f64 = pcm_audio::MAX_SAMPLE_RATE_HZ;

/// Maximum interleaved PCM samples enforced by `pcm-audio`.
pub const MAX_WAV_TOTAL_SAMPLES: usize = pcm_audio::MAX_SAMPLES;

/// Minimum supported project tempo in BPM.
pub const MIN_TEMPO_BPM: f64 = daw_timeline::MIN_TEMPO_BPM;

/// Maximum supported project tempo in BPM.
pub const MAX_TEMPO_BPM: f64 = daw_timeline::MAX_TEMPO_BPM;

/// Minimum supported pulses per quarter note (PPQN).
pub const MIN_PPQN: u16 = daw_timeline::MIN_PPQN;

/// Maximum supported pulses per quarter note (PPQN).
pub const MAX_PPQN: u16 = daw_timeline::MAX_PPQN;

/// Flush-to-Zero (FTZ) canonicalization threshold for floating-point audio samples.
pub const SUBNORMAL_THRESHOLD: f64 = 1.0e-30;

/// Errors returned fail-closed by `daw-studio-engine`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StudioError {
    /// A parameter failed range, domain, or identifier hygiene validation.
    InvalidParameter(String),
    /// A bounded resource cap (`MAX_TRACKS`, `MAX_CLIPS`, `MAX_BLOCK_FRAMES`, etc.) was exceeded.
    LimitExceeded(String),
    /// Malformed, truncated, duplicate-key, or trailing-garbage JSON input.
    JsonSyntax(String),
    /// JSON nesting depth was zero or exceeded `MAX_JSON_DEPTH` (`32`).
    JsonDepth(String),
    /// Forbidden prototype-pollution key (`__proto__`, `constructor`, `prototype`) detected.
    JsonPrototypeKey(String),
    /// A floating-point input or intermediate sample was `NaN` or `±Infinity`.
    NonFinite(String),
    /// Checked integer arithmetic overflowed or wrapped.
    ArithmeticOverflow(String),
    /// An underlying synthesis or Indian classical instrument crate rejected an operation.
    InstrumentFailure(String),
    /// The EQ/dynamics/FX/mixer signal chain rejected a configuration or block.
    MixerFailure(String),
    /// `pcm-audio` rejected WAV encoding or format limits.
    PcmFailure(String),
}

impl fmt::Display for StudioError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidParameter(msg) => write!(f, "invalid parameter: {msg}"),
            Self::LimitExceeded(msg) => write!(f, "limit exceeded: {msg}"),
            Self::JsonSyntax(msg) => write!(f, "JSON syntax error: {msg}"),
            Self::JsonDepth(msg) => write!(f, "JSON depth error: {msg}"),
            Self::JsonPrototypeKey(msg) => write!(f, "forbidden prototype key: {msg}"),
            Self::NonFinite(msg) => write!(f, "non-finite floating-point value: {msg}"),
            Self::ArithmeticOverflow(msg) => write!(f, "arithmetic overflow: {msg}"),
            Self::InstrumentFailure(msg) => write!(f, "instrument failure: {msg}"),
            Self::MixerFailure(msg) => write!(f, "mixer/DSP failure: {msg}"),
            Self::PcmFailure(msg) => write!(f, "PCM/WAV failure: {msg}"),
        }
    }
}

impl Error for StudioError {}

/// Validate finiteness and flush `-0.0` and subnormals (`|x| < SUBNORMAL_THRESHOLD`) to `+0.0`.
#[inline]
pub fn flush_denormal(x: f64) -> Result<f64, StudioError> {
    if !x.is_finite() {
        return Err(StudioError::NonFinite(format!(
            "expected finite float, got {x}"
        )));
    }
    Ok(flush_denormal_unchecked(x))
}

/// Flush `-0.0` and subnormals (`|x| < SUBNORMAL_THRESHOLD`) to `+0.0` on a known-finite `f64`.
#[inline]
pub fn flush_denormal_unchecked(x: f64) -> f64 {
    if x == 0.0 || x.abs() < SUBNORMAL_THRESHOLD {
        0.0
    } else {
        x
    }
}

/// Validate that `value` is finite, within `[min, max]`, and FTZ-canonicalized.
#[inline]
pub fn validate_finite_range(
    field: &str,
    value: f64,
    min: f64,
    max: f64,
) -> Result<f64, StudioError> {
    if !value.is_finite() {
        return Err(StudioError::NonFinite(format!(
            "{field} must be finite, got {value}"
        )));
    }
    if value < min || value > max {
        return Err(StudioError::InvalidParameter(format!(
            "{field} must be in [{min}, {max}], got {value}"
        )));
    }
    Ok(flush_denormal_unchecked(value))
}

// ============================================================================
// Warrant-Aligned Pure Validation Helpers (code/specs/daw-studio-engine.warrant)
// ============================================================================

/// Validate an integer sample rate against `[8000, 384000]` Hz.
///
/// Mirrors `validate_sample_rate(sr: U64)` in `daw-studio-engine.warrant`.
pub fn validate_sample_rate_u64(sr: u64) -> Result<u64, StudioError> {
    if !(8_000..=384_000).contains(&sr) {
        return Err(StudioError::InvalidParameter(format!(
            "sample_rate_hz {sr} outside [8000, 384000]"
        )));
    }
    Ok(sr)
}

/// Validate a track count against `<= MAX_TRACKS` (`64`).
///
/// Mirrors `validate_track_count(tracks: U64)` in `daw-studio-engine.warrant`.
pub fn validate_track_count_u64(tracks: u64) -> Result<u64, StudioError> {
    if tracks > MAX_TRACKS as u64 {
        return Err(StudioError::LimitExceeded(format!(
            "track count {tracks} exceeds MAX_TRACKS ({MAX_TRACKS})"
        )));
    }
    Ok(tracks)
}

/// Validate a total clip count against `<= MAX_CLIPS` (`4096`).
///
/// Mirrors `validate_clip_count(clips: U64)` in `daw-studio-engine.warrant`.
pub fn validate_clip_count_u64(clips: u64) -> Result<u64, StudioError> {
    if clips > MAX_CLIPS as u64 {
        return Err(StudioError::LimitExceeded(format!(
            "clip count {clips} exceeds MAX_CLIPS ({MAX_CLIPS})"
        )));
    }
    Ok(clips)
}

/// Validate a stereo render block frame count against `[1, MAX_BLOCK_FRAMES]` (`1..=65536`).
///
/// Mirrors `validate_block_frames(frames: U64)` in `daw-studio-engine.warrant`.
pub fn validate_block_frames_u64(frames: u64) -> Result<u64, StudioError> {
    if frames == 0 || frames > MAX_BLOCK_FRAMES as u64 {
        return Err(StudioError::LimitExceeded(format!(
            "block frames {frames} outside [1, {MAX_BLOCK_FRAMES}]"
        )));
    }
    Ok(frames)
}

/// Validate stereo bounce sample budget `sr * secs * 2` with checked arithmetic.
///
/// Mirrors `validate_bounce_budget(sr: U64, secs: U64)` in `daw-studio-engine.warrant`.
pub fn validate_bounce_budget_u64(sr: u64, secs: u64) -> Result<u64, StudioError> {
    let valid_sr = validate_sample_rate_u64(sr)?;
    if secs == 0 || secs > MAX_BOUNCE_SECONDS {
        return Err(StudioError::InvalidParameter(format!(
            "bounce duration {secs}s outside [1, {MAX_BOUNCE_SECONDS}]"
        )));
    }
    let frames = valid_sr.checked_mul(secs).ok_or_else(|| {
        StudioError::ArithmeticOverflow("bounce frame count overflow".to_string())
    })?;
    frames.checked_mul(2).ok_or_else(|| {
        StudioError::ArithmeticOverflow("bounce stereo sample count overflow".to_string())
    })
}

/// Validate serialized JSON byte length against `[2, MAX_PROJECT_BYTES]` (`2..=4194304`).
///
/// Mirrors `validate_project_bytes(byte_len: U64)` in `daw-studio-engine.warrant`.
pub fn validate_project_bytes_u64(byte_len: u64) -> Result<u64, StudioError> {
    if byte_len < 2 || byte_len > MAX_PROJECT_BYTES as u64 {
        return Err(StudioError::LimitExceeded(format!(
            "project byte length {byte_len} outside [2, {MAX_PROJECT_BYTES}]"
        )));
    }
    Ok(byte_len)
}

/// Validate iterative JSON nesting depth against `[1, MAX_JSON_DEPTH]` (`1..=32`).
///
/// Mirrors `validate_json_depth(depth: U64)` in `daw-studio-engine.warrant`.
pub fn validate_json_depth_u64(depth: u64) -> Result<u64, StudioError> {
    if depth == 0 || depth > MAX_JSON_DEPTH as u64 {
        return Err(StudioError::JsonDepth(format!(
            "JSON depth {depth} outside [1, {MAX_JSON_DEPTH}]"
        )));
    }
    Ok(depth)
}

/// Validate a MIDI note number (`0..=127`).
///
/// Mirrors `validate_midi_note(note: Nat)` in `daw-studio-engine.warrant`.
pub fn validate_midi_note_u8(note: u8) -> Result<bool, StudioError> {
    if note > 127 {
        return Err(StudioError::InvalidParameter(format!(
            "MIDI note {note} out of 0..=127"
        )));
    }
    Ok(true)
}

/// Validate a strict ASCII identifier byte (`[0-9A-Za-z_-]`).
///
/// Mirrors `validate_ident_byte(b: Nat)` in `daw-studio-engine.warrant`.
pub fn validate_ident_byte_u8(b: u8) -> Result<bool, StudioError> {
    let ok = b.is_ascii_alphanumeric() || b == b'-' || b == b'_';
    if !ok {
        return Err(StudioError::InvalidParameter(format!(
            "unsafe identifier byte 0x{b:02X}"
        )));
    }
    Ok(true)
}
