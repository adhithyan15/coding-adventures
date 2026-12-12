//! Security bounds, numeric hygiene validators, and fail-closed errors for `daw-timeline` (DAW04).
//!
//! Every public constructor, configuration setter, and scheduler entry point
//! validates all inputs into locals before mutating `self` (transactional
//! fail-closed atomicity) and enforces:
//!
//! - **CWE-20**: Non-finite floats (`NaN`, `±Inf`), subnormal positive inputs
//!   (`< 1.0e-30`), negative-zero `-0.0`, invalid MIDI/MPE ranges, and malformed
//!   time signatures are rejected or canonicalized.
//! - **CWE-190 / CWE-369**: Checked `u64`/`u128` arithmetic on all ticks,
//!   samples, beats, bars, and offsets; zero-divisor guards everywhere.
//! - **CWE-400**: Upfront caps (`MAX_TRACKS = 128`, `MAX_CLIPS = 8192`,
//!   `MAX_EVENTS_PER_CLIP = 65536`, `MAX_BLOCK_FRAMES = 65536`,
//!   `MAX_TEMPO_POINTS = 65536`).

use std::error::Error;
use std::fmt;

/// Maximum number of tracks in a [`crate::Timeline`] (**CWE-400**).
pub const MAX_TRACKS: usize = 128;

/// Maximum number of source clips or clip placements in a [`crate::Timeline`] (**CWE-400**).
pub const MAX_CLIPS: usize = 8_192;

/// Maximum number of note or automation events in a single clip (**CWE-400**).
pub const MAX_EVENTS_PER_CLIP: usize = 65_536;

/// Maximum audio frame count in a single [`crate::Timeline::schedule_block`] call (**CWE-400**).
pub const MAX_BLOCK_FRAMES: usize = 65_536;

/// Maximum number of tempo points in a [`crate::TempoMap`] (**CWE-400**).
pub const MAX_TEMPO_POINTS: usize = 65_536;

/// Minimum supported audio sample rate in Hertz (**CWE-20 / CWE-369**).
pub const MIN_SAMPLE_RATE_HZ: f64 = 8_000.0;

/// Maximum supported audio sample rate in Hertz (**CWE-400**).
pub const MAX_SAMPLE_RATE_HZ: f64 = 384_000.0;

/// Minimum supported integer audio sample rate in Hertz (**CWE-20 / CWE-369**).
pub const MIN_SAMPLE_RATE_U32: u32 = 8_000;

/// Maximum supported integer audio sample rate in Hertz (**CWE-400**).
pub const MAX_SAMPLE_RATE_U32: u32 = 384_000;

/// Minimum supported tempo in BPM (**CWE-20 / CWE-369**).
pub const MIN_TEMPO_BPM: f64 = 20.0;

/// Maximum supported tempo in BPM (**CWE-20**).
pub const MAX_TEMPO_BPM: f64 = 400.0;

/// Minimum supported tempo in hundredths of BPM (`20.00 BPM`) (**CWE-20 / CWE-369**).
pub const MIN_TEMPO_BPM_X100: u32 = 2_000;

/// Maximum supported tempo in hundredths of BPM (`400.00 BPM`) (**CWE-20**).
pub const MAX_TEMPO_BPM_X100: u32 = 40_000;

/// Minimum positive PPQN (ticks per quarter note) timing resolution (**CWE-369**).
pub const MIN_PPQN: u16 = 1;

/// Maximum PPQN timing resolution (**CWE-20**).
pub const MAX_PPQN: u16 = 32_767;

/// Maximum time-signature numerator (**CWE-20**).
pub const MAX_TIME_SIG_NUM: u8 = 64;

/// Maximum MPC-style swing amount (`[0.0, 0.75]`) (**CWE-20**).
pub const MAX_SWING: f64 = 0.75;

/// Maximum MPC-style swing in thousandths (`[0, 750]`) (**CWE-20**).
pub const MAX_SWING_MILLI: u16 = 750;

/// Maximum quantize strength in thousandths (`[0, 1000]`) (**CWE-20**).
pub const MAX_STRENGTH_MILLI: u16 = 1_000;

/// Maximum quantize grid step in ticks (**CWE-400**).
pub const MAX_GRID_TICKS: u64 = 1_000_000_000;

/// Maximum matras in a *Tala* cycle (**CWE-400**).
pub const MAX_TALA_MATRAS: u8 = 128;

/// Maximum vibhags in a custom *Tala* grid (**CWE-400**).
pub const MAX_TALA_VIBHAGS: usize = 32;

/// Maximum track name length in UTF-8 bytes (**CWE-400**).
pub const MAX_TRACK_NAME_LEN: usize = 128;

/// Maximum MPE pitch-bend range in cents (`±9600.0`, i.e., `±96` semitones) (**CWE-20**).
pub const MAX_PITCH_BEND_CENTS: f64 = 9_600.0;

/// Maximum clip linear gain (`[0.0, 4.0]`) (**CWE-20**).
pub const MAX_CLIP_GAIN: f64 = 4.0;

/// Subnormal rejection and Flush-to-Zero (FTZ) threshold (**CWE-20**).
///
/// Positive validators reject finite values below `SUBNORMAL_THRESHOLD`
/// (`< 1.0e-30`), and stored config/event floats canonicalize `-0.0` and
/// magnitudes `< SUBNORMAL_THRESHOLD` to `+0.0`.
pub const SUBNORMAL_THRESHOLD: f64 = 1.0e-30;

/// Fail-closed error taxonomy for `daw-timeline` (DAW04).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TimelineError {
    /// Invalid or out-of-range scalar/structural parameter (**CWE-20 / CWE-369**).
    InvalidParameter {
        field: &'static str,
        reason: String,
    },
    /// Checked integer or timing arithmetic overflowed (**CWE-190**).
    ArithmeticOverflow { context: &'static str },
    /// Structural resource cap (`MAX_TRACKS`, `MAX_CLIPS`, etc.) exceeded (**CWE-400**).
    LimitExceeded {
        limit: &'static str,
        actual: usize,
        max: usize,
    },
    /// Overlapping notes on the same `(channel, note)` or overlapping clips on a
    /// `NonOverlapping` track (**CWE-20**).
    Overlap { context: &'static str },
    /// Requested track, source clip, or clip placement ID does not exist.
    NotFound { entity: &'static str, id: u64 },
    /// Caller-supplied output slice cannot hold all events for the block (**CWE-400**).
    BufferTooSmall { required: usize, capacity: usize },
}

impl fmt::Display for TimelineError {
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
            Self::Overlap { context } => {
                write!(f, "overlap violation in {context}")
            }
            Self::NotFound { entity, id } => {
                write!(f, "{entity} with id {id} not found")
            }
            Self::BufferTooSmall { required, capacity } => {
                write!(
                    f,
                    "output event buffer too small: need at least {required}, capacity {capacity}"
                )
            }
        }
    }
}

impl Error for TimelineError {}

/// Canonicalize a finite float by flushing `-0.0` and subnormal magnitudes
/// (`|x| < SUBNORMAL_THRESHOLD`) to `+0.0`. Rejects `NaN` and `±Inf`.
#[inline]
pub fn canonicalize_float(field: &'static str, x: f64) -> Result<f64, TimelineError> {
    if !x.is_finite() {
        return Err(TimelineError::InvalidParameter {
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

/// Validate a strictly positive finite float, rejecting `NaN`, `±Inf`,
/// non-positive values, and `< 1.0e-30` subnormals (**CWE-20 / CWE-369**).
#[inline]
pub fn validate_positive_finite(field: &'static str, x: f64) -> Result<f64, TimelineError> {
    if !x.is_finite() || x < SUBNORMAL_THRESHOLD {
        return Err(TimelineError::InvalidParameter {
            field,
            reason: format!(
                "must be finite and >= {SUBNORMAL_THRESHOLD:e} (non-subnormal positive), got {x}"
            ),
        });
    }
    Ok(x)
}

/// Validate a finite float inside `[min, max]` and canonicalize `-0.0`/subnormals to `+0.0`.
#[inline]
pub fn validate_finite_range(
    field: &'static str,
    x: f64,
    min: f64,
    max: f64,
) -> Result<f64, TimelineError> {
    let clean = canonicalize_float(field, x)?;
    if clean < min || clean > max {
        return Err(TimelineError::InvalidParameter {
            field,
            reason: format!("{clean} out of range [{min}, {max}]"),
        });
    }
    Ok(clean)
}

/// Validate audio sample rate in `[8000.0, 384000.0]` Hz.
pub fn validate_sample_rate(sample_rate_hz: f64) -> Result<f64, TimelineError> {
    let sr = validate_positive_finite("sample_rate_hz", sample_rate_hz)?;
    if !(MIN_SAMPLE_RATE_HZ..=MAX_SAMPLE_RATE_HZ).contains(&sr) {
        return Err(TimelineError::InvalidParameter {
            field: "sample_rate_hz",
            reason: format!("{sr} Hz out of range [{MIN_SAMPLE_RATE_HZ}, {MAX_SAMPLE_RATE_HZ}]"),
        });
    }
    Ok(sr)
}

/// Validate integer audio sample rate in `[8000, 384000]` Hz.
pub fn validate_sample_rate_u32(sample_rate_hz: u32) -> Result<u32, TimelineError> {
    if !(MIN_SAMPLE_RATE_U32..=MAX_SAMPLE_RATE_U32).contains(&sample_rate_hz) {
        return Err(TimelineError::InvalidParameter {
            field: "sample_rate_hz",
            reason: format!(
                "{sample_rate_hz} Hz out of range [{MIN_SAMPLE_RATE_U32}, {MAX_SAMPLE_RATE_U32}]"
            ),
        });
    }
    Ok(sample_rate_hz)
}

/// Validate tempo in `[20.0, 400.0]` BPM.
pub fn validate_tempo_bpm(tempo_bpm: f64) -> Result<f64, TimelineError> {
    let bpm = validate_positive_finite("tempo_bpm", tempo_bpm)?;
    if !(MIN_TEMPO_BPM..=MAX_TEMPO_BPM).contains(&bpm) {
        return Err(TimelineError::InvalidParameter {
            field: "tempo_bpm",
            reason: format!("{bpm} BPM out of range [{MIN_TEMPO_BPM}, {MAX_TEMPO_BPM}]"),
        });
    }
    Ok(bpm)
}

/// Validate integer tempo in hundredths of BPM (`[2000, 40000]`).
pub fn validate_tempo_bpm_x100(tempo_bpm_x100: u32) -> Result<u32, TimelineError> {
    if !(MIN_TEMPO_BPM_X100..=MAX_TEMPO_BPM_X100).contains(&tempo_bpm_x100) {
        return Err(TimelineError::InvalidParameter {
            field: "tempo_bpm_x100",
            reason: format!(
                "{tempo_bpm_x100} out of range [{MIN_TEMPO_BPM_X100}, {MAX_TEMPO_BPM_X100}]"
            ),
        });
    }
    Ok(tempo_bpm_x100)
}

/// Validate PPQN (`1..=32_767`).
pub fn validate_ppqn(ppqn: u16) -> Result<u16, TimelineError> {
    if !(MIN_PPQN..=MAX_PPQN).contains(&ppqn) {
        return Err(TimelineError::InvalidParameter {
            field: "ppqn",
            reason: format!("PPQN {ppqn} out of range [{MIN_PPQN}, {MAX_PPQN}]"),
        });
    }
    Ok(ppqn)
}

/// Validate block frame count (`1..=MAX_BLOCK_FRAMES`).
pub fn validate_block_frames(block_frames: usize) -> Result<usize, TimelineError> {
    if block_frames == 0 {
        return Err(TimelineError::InvalidParameter {
            field: "block_frames",
            reason: "block_frames must be >= 1".to_string(),
        });
    }
    if block_frames > MAX_BLOCK_FRAMES {
        return Err(TimelineError::LimitExceeded {
            limit: "MAX_BLOCK_FRAMES",
            actual: block_frames,
            max: MAX_BLOCK_FRAMES,
        });
    }
    Ok(block_frames)
}
