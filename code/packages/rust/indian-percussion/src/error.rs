//! Validation bounds, error taxonomy, and real-time audio numeric hygiene (`IND04`).
//!
//! Every constructor, setter, parser, and synthesis entry point routes through
//! these helpers so hostile inputs (`NaN`, `±Inf`, subnormals, `-0.0`, oversized
//! blocks or *Bol* scripts, unstable poles `|p| >= 1`, and over-budget mode
//! counts) fail closed before mutating state or allocating buffers.

use std::fmt;

/// Minimum supported sample rate in Hertz (**CWE-369 / CWE-20**).
pub const MIN_SAMPLE_RATE_HZ: f64 = 8_000.0;

/// Maximum supported sample rate in Hertz (**CWE-400**).
pub const MAX_SAMPLE_RATE_HZ: f64 = 384_000.0;

/// Minimum playable or derived modal frequency in Hertz.
pub const MIN_FREQ_HZ: f64 = 20.0;

/// Absolute upper fundamental/modal frequency cap in Hertz.
pub const MAX_FREQ_HZ: f64 = 20_000.0;

/// Maximum number of coupled modal resonators in a modal bank (**CWE-400**).
pub const MAX_MODES: usize = 32;

/// Maximum number of samples processed per `render_block` call (**CWE-400**).
pub const MAX_BLOCK_SAMPLES: usize = 4_096;

/// Maximum input byte length accepted by the *Bol* parser (**CWE-400**).
pub const MAX_BOL_BYTES: usize = 16_384;

/// Maximum parsed *Bol* tokens in a single sequence (**CWE-400**).
pub const MAX_BOL_TOKENS: usize = 2_048;

/// Maximum subdivision count inside a beat or `[...]` tuplet group (**CWE-400 / CWE-369**).
pub const MAX_SUBDIV: usize = 16;

/// Maximum iterative bracket nesting depth in the *Bol* parser (**CWE-674 / CWE-400**).
pub const MAX_GROUP_DEPTH: usize = 4;

/// Minimum *Tala* tempo in beats per minute (**CWE-369**).
pub const MIN_TEMPO_BPM: f64 = 20.0;

/// Maximum *Tala* tempo in beats per minute (**CWE-400**).
pub const MAX_TEMPO_BPM: f64 = 400.0;

/// Maximum modal decay time constant in seconds.
pub const MAX_DECAY_SECONDS: f64 = 30.0;

/// Maximum continuous heel-pressure / *gumki* pitch bend in cents (+/- 2 octaves).
pub const MAX_BEND_CENTS: f64 = 2_400.0;

/// Flush-to-zero (FTZ) magnitude threshold (**CWE-20**).
///
/// Positive validators reject values strictly below `SUBNORMAL_THRESHOLD`
/// (except `0.0` where handled by `ZeroDivision`), and stored fields / resonator
/// states canonicalize `|x| < SUBNORMAL_THRESHOLD` and `-0.0` to `+0.0`.
pub const SUBNORMAL_THRESHOLD: f64 = 1.0e-30;

/// Strict passive modal pole-radius ceiling (`|p| <= MAX_POLE_RADIUS < 1.0`).
pub const MAX_POLE_RADIUS: f64 = 0.9999;

/// Strict passive Helmholtz / head coupling ceiling (`|k| <= MAX_COUPLING < 1.0`).
pub const MAX_COUPLING: f64 = 0.98;

/// Errors returned by `indian-percussion` on invalid inputs, syntax errors, or resource caps.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PercussionError {
    /// A floating-point input was `NaN`, `+Inf`, or `-Inf` (**CWE-20**).
    NonFiniteInput { field: &'static str },
    /// A strictly positive parameter was subnormal (`0 < x < SUBNORMAL_THRESHOLD`) (**CWE-20**).
    SubnormalInput { field: &'static str },
    /// A divisor (such as `sample_rate_hz`, `tempo_bpm`, or subdivision) was zero (**CWE-369**).
    ZeroDivision { field: &'static str },
    /// A numeric parameter fell outside its permitted domain (**CWE-20**).
    OutOfRange { field: &'static str, detail: String },
    /// A bounded resource cap (`MAX_MODES`, `MAX_BLOCK_SAMPLES`, `MAX_BOL_BYTES`, etc.) was exceeded (**CWE-400**).
    LimitExceeded {
        limit: &'static str,
        actual: usize,
        max: usize,
    },
    /// Deterministic *Bol* notation parser syntax error (**CWE-20**).
    SyntaxError { position: usize, detail: String },
    /// Structural configuration invariant failed (**CWE-20**).
    InvalidConfiguration { detail: String },
    /// An internal DSP stage produced `NaN` or `±Inf` prior to saturation (**CWE-20**).
    NonFiniteOutput,
}

impl fmt::Display for PercussionError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NonFiniteInput { field } => {
                write!(f, "non-finite floating-point input for '{field}'")
            }
            Self::SubnormalInput { field } => {
                write!(
                    f,
                    "subnormal positive input for '{field}' below {SUBNORMAL_THRESHOLD:e}"
                )
            }
            Self::ZeroDivision { field } => {
                write!(f, "divisor '{field}' must be non-zero")
            }
            Self::OutOfRange { field, detail } => {
                write!(f, "parameter '{field}' out of range: {detail}")
            }
            Self::LimitExceeded { limit, actual, max } => {
                write!(f, "limit '{limit}' exceeded: {actual} > {max}")
            }
            Self::SyntaxError { position, detail } => {
                write!(f, "bol syntax error at byte {position}: {detail}")
            }
            Self::InvalidConfiguration { detail } => {
                write!(f, "invalid configuration: {detail}")
            }
            Self::NonFiniteOutput => {
                write!(f, "percussion DSP stage produced non-finite output")
            }
        }
    }
}

impl std::error::Error for PercussionError {}

/// Canonicalize a finite float by flushing `-0.0` and `|x| < SUBNORMAL_THRESHOLD` to `+0.0`.
#[inline]
pub(crate) fn flush_denormal_unchecked(x: f64) -> f64 {
    if !x.is_finite() || x == 0.0 || x.abs() < SUBNORMAL_THRESHOLD {
        0.0
    } else {
        x
    }
}

/// Flush IEEE 754 subnormals and `-0.0` to `+0.0`, failing closed on `NaN` or `±Inf`.
#[inline]
pub fn flush_denormal(x: f64) -> Result<f64, PercussionError> {
    if !x.is_finite() {
        return Err(PercussionError::NonFiniteOutput);
    }
    Ok(flush_denormal_unchecked(x))
}

/// Reject `NaN` and `±Inf` inputs (**CWE-20**).
#[inline]
pub fn validate_finite(field: &'static str, value: f64) -> Result<f64, PercussionError> {
    if !value.is_finite() {
        return Err(PercussionError::NonFiniteInput { field });
    }
    Ok(value)
}

/// Validate a strictly positive float in `[min, max]`, rejecting `0.0` (`ZeroDivision`),
/// negative values (`OutOfRange`), and positive subnormals `< SUBNORMAL_THRESHOLD` (`SubnormalInput`).
#[inline]
pub fn validate_positive_range_finite(
    field: &'static str,
    value: f64,
    min: f64,
    max: f64,
) -> Result<f64, PercussionError> {
    let v = validate_finite(field, value)?;
    if v == 0.0 {
        return Err(PercussionError::ZeroDivision { field });
    }
    if v < 0.0 {
        return Err(PercussionError::OutOfRange {
            field,
            detail: format!("must be positive in [{min}, {max}], got {v}"),
        });
    }
    if v < SUBNORMAL_THRESHOLD {
        return Err(PercussionError::SubnormalInput { field });
    }
    if v < min || v > max {
        return Err(PercussionError::OutOfRange {
            field,
            detail: format!("must be in [{min}, {max}], got {v}"),
        });
    }
    Ok(flush_denormal_unchecked(v))
}

/// Validate a finite float in `[min, max]`, canonicalizing `-0.0` and subnormals to `+0.0`.
#[inline]
pub fn validate_range_finite(
    field: &'static str,
    value: f64,
    min: f64,
    max: f64,
) -> Result<f64, PercussionError> {
    let v = validate_finite(field, value)?;
    if v < min || v > max {
        return Err(PercussionError::OutOfRange {
            field,
            detail: format!("must be in [{min}, {max}], got {v}"),
        });
    }
    let canon = flush_denormal_unchecked(v);
    if canon < min || canon > max {
        return Err(PercussionError::SubnormalInput { field });
    }
    Ok(canon)
}

/// Validate a normalized `[0.0, 1.0]` parameter with FTZ canonicalization.
#[inline]
pub fn validate_unit(field: &'static str, value: f64) -> Result<f64, PercussionError> {
    validate_range_finite(field, value, 0.0, 1.0)
}

/// Validate `sample_rate_hz` in `[MIN_SAMPLE_RATE_HZ, MAX_SAMPLE_RATE_HZ]`.
#[inline]
pub fn validate_sample_rate(sample_rate_hz: f64) -> Result<f64, PercussionError> {
    validate_positive_range_finite(
        "sample_rate_hz",
        sample_rate_hz,
        MIN_SAMPLE_RATE_HZ,
        MAX_SAMPLE_RATE_HZ,
    )
}

/// Validate `tempo_bpm` in `[MIN_TEMPO_BPM, MAX_TEMPO_BPM]`.
#[inline]
pub fn validate_tempo_bpm(tempo_bpm: f64) -> Result<f64, PercussionError> {
    validate_positive_range_finite("tempo_bpm", tempo_bpm, MIN_TEMPO_BPM, MAX_TEMPO_BPM)
}

/// Compute the upper derived modal frequency ceiling `(sample_rate_hz * 0.45).min(MAX_FREQ_HZ)`.
#[inline]
pub fn max_derived_freq_hz(sample_rate_hz: f64) -> f64 {
    (sample_rate_hz * 0.45).min(MAX_FREQ_HZ)
}

/// Validate an explicit input frequency in `[MIN_FREQ_HZ, (sr * 0.45).min(MAX_FREQ_HZ)]`.
#[inline]
pub fn validate_frequency_hz(
    field: &'static str,
    freq_hz: f64,
    sample_rate_hz: f64,
) -> Result<f64, PercussionError> {
    let sr = validate_sample_rate(sample_rate_hz)?;
    let upper = max_derived_freq_hz(sr);
    validate_positive_range_finite(field, freq_hz, MIN_FREQ_HZ, upper)
}

/// Clamp any derived modal/pitch-bent frequency into `[MIN_FREQ_HZ, (sr * 0.45).min(MAX_FREQ_HZ)]`.
#[inline]
pub fn clamp_derived_freq_hz(freq_hz: f64, sample_rate_hz: f64) -> Result<f64, PercussionError> {
    let sr = validate_sample_rate(sample_rate_hz)?;
    let f = validate_finite("freq_hz", freq_hz)?;
    let upper = max_derived_freq_hz(sr).max(MIN_FREQ_HZ);
    Ok(f.clamp(MIN_FREQ_HZ, upper))
}

/// Validate a block buffer length against `MAX_BLOCK_SAMPLES` (**CWE-400**).
#[inline]
pub fn validate_block_len(len: usize) -> Result<(), PercussionError> {
    if len > MAX_BLOCK_SAMPLES {
        return Err(PercussionError::LimitExceeded {
            limit: "MAX_BLOCK_SAMPLES",
            actual: len,
            max: MAX_BLOCK_SAMPLES,
        });
    }
    Ok(())
}

/// Validate a modal resonator count in `1..=MAX_MODES`.
#[inline]
pub fn validate_mode_count(count: usize) -> Result<usize, PercussionError> {
    if count == 0 {
        return Err(PercussionError::OutOfRange {
            field: "mode_count",
            detail: "must be >= 1".to_string(),
        });
    }
    if count > MAX_MODES {
        return Err(PercussionError::LimitExceeded {
            limit: "MAX_MODES",
            actual: count,
            max: MAX_MODES,
        });
    }
    Ok(count)
}

/// Validate a passive modal pole radius `|p| <= MAX_POLE_RADIUS < 1.0`.
#[inline]
pub fn validate_pole_radius(field: &'static str, pole: f64) -> Result<f64, PercussionError> {
    let p = validate_finite(field, pole)?;
    if p.abs() >= 1.0 || p.abs() > MAX_POLE_RADIUS {
        return Err(PercussionError::OutOfRange {
            field,
            detail: format!("pole magnitude must be <= {MAX_POLE_RADIUS} (< 1.0), got {p}"),
        });
    }
    Ok(flush_denormal_unchecked(p))
}

/// Validate a passive Helmholtz/head coupling coefficient `|k| <= MAX_COUPLING < 1.0`.
#[inline]
pub fn validate_coupling(field: &'static str, k: f64) -> Result<f64, PercussionError> {
    let v = validate_finite(field, k)?;
    if v.abs() >= 1.0 || v.abs() > MAX_COUPLING {
        return Err(PercussionError::OutOfRange {
            field,
            detail: format!("coupling magnitude must be <= {MAX_COUPLING} (< 1.0), got {v}"),
        });
    }
    Ok(flush_denormal_unchecked(v))
}

/// Convert cents offset into a frequency multiplier `2^(cents / 1200)`, failing closed on non-finite input.
#[inline]
pub fn cents_to_ratio(cents: f64) -> Result<f64, PercussionError> {
    let c = validate_range_finite("cents", cents, -12_000.0, 12_000.0)?;
    let ratio = 2.0_f64.powf(c / 1_200.0);
    if !ratio.is_finite() {
        return Err(PercussionError::NonFiniteOutput);
    }
    Ok(ratio)
}

/// Check finiteness BEFORE applying `tanh` soft saturation so `NaN`/`±Inf` is never
/// silently masked to `±1.0` or `0.0`.
#[inline]
pub fn safe_soft_clip(x: f64) -> Result<f64, PercussionError> {
    if !x.is_finite() {
        return Err(PercussionError::NonFiniteOutput);
    }
    let y = x.tanh();
    if !y.is_finite() {
        return Err(PercussionError::NonFiniteOutput);
    }
    Ok(flush_denormal_unchecked(y))
}
