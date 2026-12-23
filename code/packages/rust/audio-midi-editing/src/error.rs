//! Security bounds, numeric hygiene, and fail-closed error taxonomy for
//! `audio-midi-editing` (`AUD09`).
//!
//! Every public constructor and editing routine validates inputs upfront
//! against:
//! - **CWE-20**: Non-finite floats (`NaN`, `±Inf`), out-of-range MIDI fields,
//!   `-0.0`, and subnormals (`|x| < SUBNORMAL_THRESHOLD`).
//! - **CWE-190 / CWE-369**: Checked `u64` / `i64` / `u128` / `i128` arithmetic
//!   and explicit rejection of zero divisors (`ppqn == 0`, `grid_ticks == 0`,
//!   `tuplet_actual == 0`, `bend_range == 0`).
//! - **CWE-400 / CWE-407 / CWE-789**: Strict caps on events (`MAX_EVENTS`),
//!   groove steps (`MAX_GROOVE_STEPS`), curve points (`MAX_CURVE_POINTS`),
//!   cumulative allocated bytes (`MAX_ALLOC_BYTES`), and per-session loop work
//!   (`MAX_WORK_BUDGET`).

use std::error::Error;
use std::fmt;

/// Maximum MIDI/piano-roll events processed or emitted in a single call
/// (matches `midi_core::MAX_EVENTS`, **CWE-400**).
pub const MAX_EVENTS: usize = midi_core::MAX_EVENTS;

/// Maximum SMF tracks (**CWE-400**).
pub const MAX_TRACKS: usize = midi_core::MAX_TRACKS;

/// Maximum voices in a single generated chord (**CWE-400**).
pub const MAX_CHORD_VOICES: usize = 16;

/// Maximum repeating steps in a [`crate::GrooveTemplate`] (**CWE-400**).
pub const MAX_GROOVE_STEPS: usize = 1_024;

/// Maximum points accepted by RDP thinning or curve interpolation (**CWE-400**).
pub const MAX_CURVE_POINTS: usize = 500_000;

/// Maximum output points emitted by curve interpolation (**CWE-400**).
pub const MAX_INTERP_POINTS: usize = 500_000;

/// Maximum audio samples accepted for audio-to-MIDI transcription
/// (matches `music_analysis::MAX_SAMPLES`, **CWE-400**).
pub const MAX_AUDIO_SAMPLES: usize = music_analysis::MAX_SAMPLES;

/// Minimum positive PPQN (ticks per quarter note, **CWE-369**).
pub const MIN_PPQN: u16 = midi_core::MIN_PPQN;

/// Maximum PPQN (ticks per quarter note).
pub const MAX_PPQN: u16 = midi_core::MAX_PPQN;

/// Minimum supported musical tempo in BPM.
pub const MIN_BPM: f64 = music_analysis::MIN_BPM;

/// Maximum supported musical tempo in BPM.
pub const MAX_BPM: f64 = music_analysis::MAX_BPM;

/// Minimum supported audio sample rate in Hertz for transcription.
pub const MIN_SAMPLE_RATE_HZ: f64 = music_analysis::MIN_SAMPLE_RATE_HZ;

/// Maximum supported audio sample rate in Hertz for transcription.
pub const MAX_SAMPLE_RATE_HZ: f64 = music_analysis::MAX_SAMPLE_RATE_HZ;

/// Maximum absolute tick position allowed in piano-roll editing (`10^12`, **CWE-190**).
pub const MAX_TICK: u64 = 1_000_000_000_000;

/// Maximum grid spacing in ticks (`10^9`).
pub const MAX_GRID_TICKS: u64 = 1_000_000_000;

/// Maximum MPC-style swing ratio (`0.75`).
pub const MAX_SWING_RATIO: f64 = 0.75;

/// Maximum MPC-style swing in thousandths (`750`).
pub const MAX_SWING_MILLI: u16 = 750;

/// Maximum humanize timing jitter in ticks (`4 * MAX_PPQN`).
pub const MAX_HUMANIZE_TIMING_TICKS: u64 = (MAX_PPQN as u64) * 4;

/// Maximum humanize velocity jitter (`0..=127`).
pub const MAX_HUMANIZE_VELOCITY: u8 = 127;

/// Maximum humanize duration jitter in ticks (`4 * MAX_PPQN`).
pub const MAX_HUMANIZE_DURATION_TICKS: u64 = (MAX_PPQN as u64) * 4;

/// Maximum groove step timing offset magnitude in ticks (`4 * MAX_PPQN`).
pub const MAX_GROOVE_OFFSET_TICKS: i64 = (MAX_PPQN as i64) * 4;

/// Maximum MPE pitch-bend range in semitones (`±96`).
pub const MAX_MPE_BEND_RANGE_SEMITONES: u8 = midi_core::MAX_MPE_BEND_RANGE_SEMITONES;

/// Default MPE member pitch-bend range in semitones (`±48`).
pub const DEFAULT_MPE_BEND_RANGE_SEMITONES: u8 = midi_core::DEFAULT_MPE_BEND_RANGE_SEMITONES;

/// Maximum absolute pitch-bend excursion in cents (`96 * 100 = 9600`).
pub const MAX_PITCH_BEND_CENTS: f64 = 9_600.0;

/// Maximum curve magnitude (`|value| <= 1.0e6`) accepted by curve operations (**CWE-20**).
pub const MAX_CURVE_VALUE: f64 = 1.0e6;

/// Maximum cumulative work units per [`crate::WorkBudget`] (**CWE-400 / CWE-407**).
pub const MAX_WORK_BUDGET: u64 = 268_435_456;

/// Maximum cumulative heap allocation bytes per [`crate::WorkBudget`] (64 MiB, **CWE-400 / CWE-789**).
pub const MAX_ALLOC_BYTES: usize = 67_108_864;

/// Flush-to-Zero (FTZ) canonicalization threshold (`1.0e-30`, **CWE-20**).
pub const SUBNORMAL_THRESHOLD: f64 = 1.0e-30;

/// Fail-closed error taxonomy for `audio-midi-editing` (`AUD09`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MidiEditError {
    /// Non-finite floating-point value (`NaN` or `±Inf`) (**CWE-20**).
    NonFiniteInput { field: &'static str },
    /// Parameter domain or invariant violation (**CWE-20**).
    InvalidParameter {
        field: &'static str,
        reason: String,
    },
    /// Attempted division by zero or zero-valued divisor (**CWE-369**).
    ZeroDivision { field: &'static str },
    /// Structural, count, or allocation ceiling exceeded (**CWE-400 / CWE-789**).
    LimitExceeded {
        limit: &'static str,
        actual: u64,
        max: u64,
    },
    /// Checked integer arithmetic overflowed or underflowed (**CWE-190 / CWE-191**).
    ArithmeticOverflow { context: &'static str },
    /// Index, tick, or range outside valid bounds (**CWE-20 / CWE-125**).
    OutOfBounds { context: &'static str },
    /// [`crate::WorkBudget`] exhausted mid-operation; spent work is never rolled back (**CWE-400 / CWE-407**).
    WorkBudgetExhausted { requested: u64, remaining: u64 },
}

impl fmt::Display for MidiEditError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NonFiniteInput { field } => {
                write!(f, "non-finite float input in '{field}'")
            }
            Self::InvalidParameter { field, reason } => {
                write!(f, "invalid parameter '{field}': {reason}")
            }
            Self::ZeroDivision { field } => {
                write!(f, "zero divisor or zero step in '{field}'")
            }
            Self::LimitExceeded { limit, actual, max } => {
                write!(f, "{limit} exceeded: {actual} > {max}")
            }
            Self::ArithmeticOverflow { context } => {
                write!(f, "checked arithmetic overflow in {context}")
            }
            Self::OutOfBounds { context } => {
                write!(f, "value out of bounds in {context}")
            }
            Self::WorkBudgetExhausted {
                requested,
                remaining,
            } => write!(
                f,
                "work budget exhausted: requested {requested}, remaining {remaining}"
            ),
        }
    }
}

impl Error for MidiEditError {}

impl From<midi_core::MidiError> for MidiEditError {
    fn from(err: midi_core::MidiError) -> Self {
        match err {
            midi_core::MidiError::LimitExceeded { limit, actual, max } => Self::LimitExceeded {
                limit,
                actual: actual as u64,
                max: max as u64,
            },
            midi_core::MidiError::ArithmeticOverflow { context } => {
                Self::ArithmeticOverflow { context }
            }
            midi_core::MidiError::InvalidParameter { field, reason } => {
                Self::InvalidParameter { field, reason }
            }
            other => Self::InvalidParameter {
                field: "midi_core",
                reason: other.to_string(),
            },
        }
    }
}

impl From<indian_music_theory::MusicTheoryError> for MidiEditError {
    fn from(err: indian_music_theory::MusicTheoryError) -> Self {
        match err {
            indian_music_theory::MusicTheoryError::Overflow(msg) => Self::InvalidParameter {
                field: "indian_music_theory_overflow",
                reason: msg,
            },
            indian_music_theory::MusicTheoryError::CapacityExceeded(msg) => Self::InvalidParameter {
                field: "indian_music_theory_capacity",
                reason: msg,
            },
            other => Self::InvalidParameter {
                field: "indian_music_theory",
                reason: other.to_string(),
            },
        }
    }
}

impl From<music_analysis::AnalysisError> for MidiEditError {
    fn from(err: music_analysis::AnalysisError) -> Self {
        match err {
            music_analysis::AnalysisError::BudgetExceeded(msg) => Self::InvalidParameter {
                field: "music_analysis_budget",
                reason: msg,
            },
            music_analysis::AnalysisError::InvalidInput(msg) => Self::InvalidParameter {
                field: "music_analysis",
                reason: msg,
            },
        }
    }
}

/// Canonicalize a floating-point value: reject `NaN`/`±Inf` (**CWE-20**) and
/// flush `-0.0` and subnormals (`|x| < SUBNORMAL_THRESHOLD = 1e-30`) to `+0.0`.
#[inline]
pub fn canonicalize_f64(field: &'static str, value: f64) -> Result<f64, MidiEditError> {
    if !value.is_finite() {
        return Err(MidiEditError::NonFiniteInput { field });
    }
    if value.abs() < SUBNORMAL_THRESHOLD {
        Ok(0.0)
    } else {
        Ok(value)
    }
}

/// Validate a finite `f64` in `[min, max]`, applying FTZ canonicalization (`1e-30`).
#[inline]
pub fn validate_finite_range(
    field: &'static str,
    value: f64,
    min: f64,
    max: f64,
) -> Result<f64, MidiEditError> {
    let c = canonicalize_f64(field, value)?;
    if c < min || c > max {
        return Err(MidiEditError::InvalidParameter {
            field,
            reason: format!("value {c} out of range [{min}, {max}]"),
        });
    }
    Ok(c)
}

/// Validate a finite strictly positive `f64` in `(0, max]` (rejecting subnormals/zeros).
#[inline]
pub fn validate_positive_finite(
    field: &'static str,
    value: f64,
    max: f64,
) -> Result<f64, MidiEditError> {
    let c = canonicalize_f64(field, value)?;
    if c <= 0.0 {
        return Err(MidiEditError::ZeroDivision { field });
    }
    if c > max {
        return Err(MidiEditError::InvalidParameter {
            field,
            reason: format!("value {c} exceeds maximum {max}"),
        });
    }
    Ok(c)
}

/// Validate a MIDI channel (`0..=15`).
#[inline]
pub fn validate_channel(channel: u8) -> Result<u8, MidiEditError> {
    if channel > 15 {
        return Err(MidiEditError::InvalidParameter {
            field: "channel",
            reason: format!("channel {channel} out of 0..=15"),
        });
    }
    Ok(channel)
}

/// Validate a 7-bit MIDI data value (`0..=127`).
#[inline]
pub fn validate_data7(field: &'static str, value: u8) -> Result<u8, MidiEditError> {
    if value > 127 {
        return Err(MidiEditError::InvalidParameter {
            field,
            reason: format!("{field} {value} out of 0..=127"),
        });
    }
    Ok(value)
}

/// Validate PPQN (`1..=32_767`).
#[inline]
pub fn validate_ppqn(ppqn: u16) -> Result<u16, MidiEditError> {
    if ppqn == 0 {
        return Err(MidiEditError::ZeroDivision { field: "ppqn" });
    }
    if ppqn > MAX_PPQN {
        return Err(MidiEditError::LimitExceeded {
            limit: "MAX_PPQN",
            actual: u64::from(ppqn),
            max: u64::from(MAX_PPQN),
        });
    }
    Ok(ppqn)
}

/// Validate an absolute tick position (`<= MAX_TICK`).
#[inline]
pub fn validate_tick(_field: &'static str, tick: u64) -> Result<u64, MidiEditError> {
    if tick > MAX_TICK {
        return Err(MidiEditError::LimitExceeded {
            limit: "MAX_TICK",
            actual: tick,
            max: MAX_TICK,
        });
    }
    Ok(tick)
}

/// Validate tempo in BPM (`[MIN_BPM, MAX_BPM]`).
#[inline]
pub fn validate_bpm(bpm: f64) -> Result<f64, MidiEditError> {
    let c = canonicalize_f64("bpm", bpm)?;
    if c <= 0.0 {
        return Err(MidiEditError::ZeroDivision { field: "bpm" });
    }
    if !(MIN_BPM..=MAX_BPM).contains(&c) {
        return Err(MidiEditError::InvalidParameter {
            field: "bpm",
            reason: format!("bpm {c} out of [{MIN_BPM}, {MAX_BPM}]"),
        });
    }
    Ok(c)
}

/// Validate audio sample rate in Hertz (`[MIN_SAMPLE_RATE_HZ, MAX_SAMPLE_RATE_HZ]`).
#[inline]
pub fn validate_sample_rate(sample_rate_hz: f64) -> Result<f64, MidiEditError> {
    let c = canonicalize_f64("sample_rate_hz", sample_rate_hz)?;
    if c <= 0.0 {
        return Err(MidiEditError::ZeroDivision {
            field: "sample_rate_hz",
        });
    }
    if !(MIN_SAMPLE_RATE_HZ..=MAX_SAMPLE_RATE_HZ).contains(&c) {
        return Err(MidiEditError::InvalidParameter {
            field: "sample_rate_hz",
            reason: format!(
                "sample_rate_hz {c} out of [{MIN_SAMPLE_RATE_HZ}, {MAX_SAMPLE_RATE_HZ}]"
            ),
        });
    }
    Ok(c)
}

/// Compute `count * elem_bytes` safely against `usize` overflow (**CWE-190 / CWE-789**).
#[inline]
pub fn checked_alloc_bytes<T>(count: usize) -> Result<usize, MidiEditError> {
    let elem = std::mem::size_of::<T>().max(1);
    count
        .checked_mul(elem)
        .ok_or(MidiEditError::ArithmeticOverflow {
            context: "allocation byte count",
        })
}
