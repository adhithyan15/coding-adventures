//! Validation bounds, error taxonomy, and real-time audio numeric hygiene (`IND03`).
//!
//! Every constructor, setter, and audio processing entry point routes through
//! these helpers so hostile inputs (`NaN`, `±Inf`, subnormals, `-0.0`, oversized
//! blocks, unstable poles `|p| >= 1`, and over-budget voice/string counts) fail
//! closed before mutating state or allocating buffers.

use std::fmt;

/// Minimum supported sample rate in Hertz (**CWE-369 / CWE-20**).
pub const MIN_SAMPLE_RATE_HZ: f64 = 8_000.0;

/// Maximum supported sample rate in Hertz (**CWE-400**).
pub const MAX_SAMPLE_RATE_HZ: f64 = 384_000.0;

/// Minimum playable or derived fundamental frequency in Hertz.
pub const MIN_FREQ_HZ: f64 = 20.0;

/// Absolute upper fundamental/modal frequency cap in Hertz.
pub const MAX_FREQ_HZ: f64 = 20_000.0;

/// Maximum number of sympathetic *taraf* strings on a Sarangi (**CWE-400**).
pub const MAX_TARAF_STRINGS: usize = 36;

/// Maximum number of simultaneous polyphonic voices on a Harmonium (**CWE-400**).
pub const MAX_VOICES: usize = 32;

/// Maximum number of samples processed per `render_block` call (**CWE-400**).
pub const MAX_BLOCK_SAMPLES: usize = 4_096;

/// Maximum number of bandpass resonators in a `FormantBank` (**CWE-400**).
pub const MAX_FORMANTS: usize = 16;

/// Fixed count of main bowed gut strings on a Sarangi (`Baaj`, `Madhyam`, `Kharaj`).
pub const MAX_MAIN_STRINGS: usize = 3;

/// Fixed count of drone coupler stops on a Harmonium.
pub const MAX_DRONE_STOPS: usize = 4;

/// Hard upper bound on any pre-allocated waveguide delay line (**CWE-400**).
pub const MAX_DELAY_SAMPLES: usize = 24_576;

/// Flush-to-zero (FTZ) magnitude threshold (**CWE-20**).
///
/// Positive validators reject values strictly below `SUBNORMAL_THRESHOLD` (except
/// exact `0.0` where zero is invalid or handled by `ZeroDivision`), and stored
/// fields / filter states canonicalize `|x| < SUBNORMAL_THRESHOLD` and `-0.0`
/// to `+0.0`.
pub const SUBNORMAL_THRESHOLD: f64 = 1.0e-30;

/// Strict passive pole-radius upper bound (`|p| < 1`).
pub const MAX_POLE_RADIUS: f64 = 0.9999;

/// Strict passive bridge admittance coupling upper bound (`|k| < 1`).
pub const MAX_BRIDGE_COUPLING: f64 = 0.98;

/// Maximum continuous *meend* pitch excursion in cents (+/- 2 octaves).
pub const MAX_MEEND_CENTS: f64 = 2_400.0;

/// Maximum *gamaka* / *murki* pitch ornament depth in cents.
pub const MAX_ORNAMENT_CENTS: f64 = 600.0;

/// Maximum *meend* portamento glide duration in seconds.
pub const MAX_GLIDE_SECONDS: f64 = 10.0;

/// Maximum reed-beat detune in cents for Harmonium dual/triple reed banks.
pub const MAX_DETUNE_CENTS: f64 = 50.0;

/// Errors returned by `indian-wind-bowed-reed` on invalid inputs or limits.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InstrumentError {
    /// A floating-point input was `NaN`, `+Inf`, or `-Inf` (**CWE-20**).
    NonFiniteInput { field: &'static str },
    /// A strictly positive parameter was subnormal (`0 < x < SUBNORMAL_THRESHOLD`) (**CWE-20**).
    SubnormalInput { field: &'static str },
    /// A divisor (such as `sample_rate_hz` or duration divisor) was zero (**CWE-369**).
    ZeroDivision { field: &'static str },
    /// A numeric parameter fell outside its permitted domain (**CWE-20**).
    OutOfRange { field: &'static str, detail: String },
    /// A bounded resource cap (`MAX_TARAF_STRINGS`, `MAX_VOICES`, `MAX_BLOCK_SAMPLES`, `MAX_FORMANTS`, etc.) was exceeded (**CWE-400**).
    LimitExceeded {
        limit: &'static str,
        actual: usize,
        max: usize,
    },
    /// An indexed slot (e.g. main string or drone stop) was out of bounds (**CWE-20**).
    InvalidVoiceIndex { index: usize, max: usize },
    /// Structural configuration invariant failed (**CWE-20**).
    InvalidConfiguration { detail: String },
    /// An internal DSP stage produced `NaN` or `±Inf` prior to saturation (**CWE-20**).
    NonFiniteOutput,
}

impl fmt::Display for InstrumentError {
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
            Self::InvalidVoiceIndex { index, max } => {
                write!(f, "voice/slot index {index} out of bounds (max {max})")
            }
            Self::InvalidConfiguration { detail } => {
                write!(f, "invalid instrument configuration: {detail}")
            }
            Self::NonFiniteOutput => {
                write!(f, "internal DSP stage produced non-finite output")
            }
        }
    }
}

impl std::error::Error for InstrumentError {}

/// Canonicalize a finite float by flushing `-0.0` and `|x| < SUBNORMAL_THRESHOLD` to `+0.0`.
#[inline]
pub(crate) fn flush_denormal_unchecked(x: f64) -> f64 {
    if !x.is_finite() || x == 0.0 || x.abs() < SUBNORMAL_THRESHOLD {
        0.0
    } else {
        x
    }
}

/// Flush `-0.0` and subnormals (`|x| < SUBNORMAL_THRESHOLD`) to `+0.0`, failing
/// closed with [`InstrumentError::NonFiniteOutput`] if `x` is `NaN` or `±Inf`.
#[inline]
pub fn flush_denormal(x: f64) -> Result<f64, InstrumentError> {
    if !x.is_finite() {
        return Err(InstrumentError::NonFiniteOutput);
    }
    Ok(flush_denormal_unchecked(x))
}

/// Reject `NaN` and `±Inf` inputs (**CWE-20**).
#[inline]
pub fn validate_finite(field: &'static str, value: f64) -> Result<f64, InstrumentError> {
    if !value.is_finite() {
        return Err(InstrumentError::NonFiniteInput { field });
    }
    Ok(value)
}

/// Reject non-finite, `<= 0.0`, and `< SUBNORMAL_THRESHOLD` values in positive validators.
#[inline]
pub fn validate_positive_finite(field: &'static str, value: f64) -> Result<f64, InstrumentError> {
    let v = validate_finite(field, value)?;
    if v < 0.0 {
        return Err(InstrumentError::OutOfRange {
            field,
            detail: format!("must be positive, got {v}"),
        });
    }
    if v == 0.0 {
        return Err(InstrumentError::OutOfRange {
            field,
            detail: "must be strictly positive (got 0.0)".to_string(),
        });
    }
    if v < SUBNORMAL_THRESHOLD {
        return Err(InstrumentError::SubnormalInput { field });
    }
    Ok(v)
}

/// Validate a strictly positive float within `[min, max]` (where `min >= SUBNORMAL_THRESHOLD`).
#[inline]
pub fn validate_positive_range_finite(
    field: &'static str,
    value: f64,
    min: f64,
    max: f64,
) -> Result<f64, InstrumentError> {
    let v = validate_positive_finite(field, value)?;
    if v < min || v > max {
        return Err(InstrumentError::OutOfRange {
            field,
            detail: format!("must be in [{min}, {max}], got {v}"),
        });
    }
    Ok(v)
}

/// Validate a finite float within `[min, max]`, canonicalizing `-0.0` and subnormals to `+0.0`.
#[inline]
pub fn validate_range_finite(
    field: &'static str,
    value: f64,
    min: f64,
    max: f64,
) -> Result<f64, InstrumentError> {
    let v = validate_finite(field, value)?;
    if v < min || v > max {
        return Err(InstrumentError::OutOfRange {
            field,
            detail: format!("must be in [{min}, {max}], got {v}"),
        });
    }
    let canon = flush_denormal_unchecked(v);
    if canon < min || canon > max {
        return Err(InstrumentError::SubnormalInput { field });
    }
    Ok(canon)
}

/// Validate `sample_rate_hz` in `[MIN_SAMPLE_RATE_HZ, MAX_SAMPLE_RATE_HZ]`, rejecting `0.0`
/// with `ZeroDivision` and subnormals with `SubnormalInput`.
#[inline]
pub fn validate_sample_rate(sample_rate_hz: f64) -> Result<f64, InstrumentError> {
    let rate = validate_finite("sample_rate_hz", sample_rate_hz)?;
    if rate == 0.0 {
        return Err(InstrumentError::ZeroDivision {
            field: "sample_rate_hz",
        });
    }
    if rate > 0.0 && rate < SUBNORMAL_THRESHOLD {
        return Err(InstrumentError::SubnormalInput {
            field: "sample_rate_hz",
        });
    }
    if !(MIN_SAMPLE_RATE_HZ..=MAX_SAMPLE_RATE_HZ).contains(&rate) {
        return Err(InstrumentError::OutOfRange {
            field: "sample_rate_hz",
            detail: format!(
                "must be in [{MIN_SAMPLE_RATE_HZ}, {MAX_SAMPLE_RATE_HZ}], got {rate}"
            ),
        });
    }
    Ok(flush_denormal_unchecked(rate))
}

/// Compute the upper frequency ceiling `(sample_rate_hz * 0.45).min(MAX_FREQ_HZ)`.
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
) -> Result<f64, InstrumentError> {
    let sr = validate_sample_rate(sample_rate_hz)?;
    let upper = max_derived_freq_hz(sr);
    validate_positive_range_finite(field, freq_hz, MIN_FREQ_HZ, upper)
}

/// Clamp a derived instantaneous frequency (after *meend*, *gamaka*, *murki*, or detune)
/// into `[MIN_FREQ_HZ, (sample_rate_hz * 0.45).min(MAX_FREQ_HZ)]`.
#[inline]
pub fn clamp_derived_freq_hz(
    freq_hz: f64,
    sample_rate_hz: f64,
) -> Result<f64, InstrumentError> {
    let sr = validate_sample_rate(sample_rate_hz)?;
    let f = validate_finite("freq_hz", freq_hz)?;
    let upper = max_derived_freq_hz(sr).max(MIN_FREQ_HZ);
    Ok(f.clamp(MIN_FREQ_HZ, upper))
}

/// Validate a block output buffer length against `MAX_BLOCK_SAMPLES` (**CWE-400**).
#[inline]
pub fn validate_block_len(len: usize) -> Result<(), InstrumentError> {
    if len > MAX_BLOCK_SAMPLES {
        return Err(InstrumentError::LimitExceeded {
            limit: "MAX_BLOCK_SAMPLES",
            actual: len,
            max: MAX_BLOCK_SAMPLES,
        });
    }
    Ok(())
}

/// Validate a passive filter pole magnitude `|p| <= MAX_POLE_RADIUS < 1.0`.
#[inline]
pub fn validate_pole_radius(field: &'static str, pole: f64) -> Result<f64, InstrumentError> {
    let p = validate_finite(field, pole)?;
    if p.abs() >= 1.0 || p.abs() > MAX_POLE_RADIUS {
        return Err(InstrumentError::OutOfRange {
            field,
            detail: format!("pole magnitude must be <= {MAX_POLE_RADIUS} (< 1.0), got {p}"),
        });
    }
    Ok(flush_denormal_unchecked(p))
}

/// Validate a passive bridge admittance coupling `|k| <= MAX_BRIDGE_COUPLING < 1.0`.
#[inline]
pub fn validate_bridge_coupling(field: &'static str, k: f64) -> Result<f64, InstrumentError> {
    let v = validate_finite(field, k)?;
    if v.abs() >= 1.0 || v.abs() > MAX_BRIDGE_COUPLING {
        return Err(InstrumentError::OutOfRange {
            field,
            detail: format!(
                "bridge coupling magnitude must be <= {MAX_BRIDGE_COUPLING} (< 1.0), got {v}"
            ),
        });
    }
    Ok(flush_denormal_unchecked(v))
}

/// Convert cents offset into a frequency multiplier `2^(cents / 1200)`, failing closed on non-finite input.
#[inline]
pub fn cents_to_ratio(cents: f64) -> Result<f64, InstrumentError> {
    let c = validate_range_finite("cents", cents, -12_000.0, 12_000.0)?;
    let ratio = 2.0_f64.powf(c / 1_200.0);
    if !ratio.is_finite() {
        return Err(InstrumentError::NonFiniteOutput);
    }
    Ok(ratio)
}

/// Check finiteness BEFORE applying `tanh` soft saturation so `NaN`/`±Inf` is never
/// silently masked to `±1.0` or `0.0`.
#[inline]
pub fn safe_soft_clip(x: f64) -> Result<f64, InstrumentError> {
    if !x.is_finite() {
        return Err(InstrumentError::NonFiniteOutput);
    }
    let y = x.tanh();
    if !y.is_finite() {
        return Err(InstrumentError::NonFiniteOutput);
    }
    Ok(flush_denormal_unchecked(y))
}
