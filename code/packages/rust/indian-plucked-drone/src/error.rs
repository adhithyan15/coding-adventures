//! Validation bounds, error taxonomy, deterministic SplitMix64 PRNG, and FTZ
//! numeric hygiene helpers for `indian-plucked-drone` (`IND02`).
//!
//! Every public constructor, setter, and audio-rendering entry point routes through
//! these fail-closed validators so hostile inputs (`NaN`, `±Inf`, zero divisors,
//! oversized string/mode/block counts, or non-passive bridge coefficients) are
//! rejected before any allocation or DSP state mutation occurs.

use std::fmt;

/// Minimum supported audio sample rate in Hertz (**CWE-369**).
pub const MIN_SAMPLE_RATE_HZ: f64 = 8_000.0;

/// Maximum supported audio sample rate in Hertz (**CWE-400**).
pub const MAX_SAMPLE_RATE_HZ: f64 = 384_000.0;

/// Minimum supported string fundamental frequency in Hertz (**CWE-400**).
pub const MIN_STRING_FREQ_HZ: f64 = 20.0;

/// Maximum supported string fundamental frequency in Hertz (**CWE-20**).
pub const MAX_STRING_FREQ_HZ: f64 = 12_000.0;

/// Maximum number of sympathetic *taraf* strings per bank (**CWE-400**).
pub const MAX_TARAF_STRINGS: usize = 16;

/// Maximum total strings in any single instrument (**CWE-400**).
pub const MAX_STRINGS: usize = 32;

/// Maximum samples permitted in a single `render_block` call (**CWE-400**).
pub const MAX_BLOCK_SAMPLES: usize = 4_096;

/// Maximum modal resonances in a `ModalBodyResonator` (**CWE-400**).
pub const MAX_MODES: usize = 32;

/// Hard upper bound on any waveguide circular delay buffer (**CWE-400**).
pub const MAX_DELAY_SAMPLES: usize = 20_000;

/// Maximum upward *meend* string-pull pitch bend in cents (**CWE-20**).
pub const MAX_MEEND_CENTS: f64 = 700.0;

/// Maximum duration in seconds for pluck intervals or glide ramps (**CWE-400**).
pub const MAX_CONTROL_SECONDS: f64 = 60.0;

/// Flush-to-Zero (FTZ) threshold canonicalizing denormals and `-0.0` to `+0.0` (**CWE-20**).
pub const SUBNORMAL_THRESHOLD: f64 = 1.0e-30;

/// Errors returned by `indian-plucked-drone` on invalid inputs, limits, or numeric failures.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum IndianInstrumentError {
    /// A floating-point input was `NaN`, `+Inf`, or `-Inf` (**CWE-20**).
    NonFiniteInput { field: &'static str },
    /// A numeric parameter violated its valid physical or security domain (**CWE-20**).
    OutOfRange { field: &'static str, detail: String },
    /// A divisor (such as sample rate, frequency, or interval) was zero (**CWE-369**).
    ZeroDivision { field: &'static str },
    /// A bounded resource limit (`MAX_TARAF_STRINGS`, `MAX_STRINGS`, `MAX_BLOCK_SAMPLES`, `MAX_MODES`) was exceeded (**CWE-400**).
    LimitExceeded {
        limit: &'static str,
        actual: usize,
        max: usize,
    },
    /// A required slice or configuration list was empty (**CWE-20**).
    EmptyInput { field: &'static str },
    /// A slice length did not match the expected output block length (**CWE-20**).
    LengthMismatch {
        field: &'static str,
        expected: usize,
        actual: usize,
    },
    /// An internal DSP step produced a non-finite floating-point value (**CWE-20**).
    NonFiniteOutput,
}

impl fmt::Display for IndianInstrumentError {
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
            Self::LimitExceeded { limit, actual, max } => {
                write!(f, "limit '{limit}' exceeded: {actual} > {max}")
            }
            Self::EmptyInput { field } => {
                write!(f, "input '{field}' must not be empty")
            }
            Self::LengthMismatch {
                field,
                expected,
                actual,
            } => {
                write!(
                    f,
                    "length mismatch for '{field}': expected {expected}, got {actual}"
                )
            }
            Self::NonFiniteOutput => {
                write!(f, "synthesis computation produced non-finite output")
            }
        }
    }
}

impl std::error::Error for IndianInstrumentError {}

/// Deterministic 64-bit SplitMix64 PRNG (zero external dependencies).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SplitMix64 {
    state: u64,
}

impl SplitMix64 {
    /// Construct a new deterministic generator from `seed`.
    #[inline]
    pub const fn new(seed: u64) -> Self {
        Self { state: seed }
    }

    /// Generate the next pseudo-random `u64`.
    #[inline]
    pub fn next_u64(&mut self) -> u64 {
        self.state = self.state.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.state;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    /// Generate a uniform `f64` in `[0.0, 1.0)`.
    #[inline]
    pub fn next_unit(&mut self) -> f64 {
        ((self.next_u64() >> 11) as f64) / ((1u64 << 53) as f64)
    }

    /// Generate a uniform bipolar `f64` in `[-1.0, 1.0)`.
    #[inline]
    pub fn next_bipolar(&mut self) -> f64 {
        self.next_unit() * 2.0 - 1.0
    }
}

/// Flush IEEE 754 subnormals, `-0.0`, and tiny denormal tails (`|x| < SUBNORMAL_THRESHOLD`)
/// to canonical `+0.0`. Returns `Err(NonFiniteOutput)` if `x` is `NaN` or `±Inf`.
#[inline]
pub fn flush_denormal(x: f64) -> Result<f64, IndianInstrumentError> {
    if !x.is_finite() {
        return Err(IndianInstrumentError::NonFiniteOutput);
    }
    Ok(flush_denormal_unchecked(x))
}

/// Canonicalize a floating-point value by flushing non-finite values, `-0.0`,
/// and subnormals below [`SUBNORMAL_THRESHOLD`] to `+0.0`.
#[inline]
pub(crate) fn flush_denormal_unchecked(x: f64) -> f64 {
    if !x.is_finite() || x == 0.0 || x.abs() < SUBNORMAL_THRESHOLD {
        0.0
    } else {
        x
    }
}

/// Reject `NaN` and `±Inf` inputs (**CWE-20**).
#[inline]
pub fn validate_finite(field: &'static str, value: f64) -> Result<f64, IndianInstrumentError> {
    if !value.is_finite() {
        return Err(IndianInstrumentError::NonFiniteInput { field });
    }
    Ok(value)
}

/// Validate `sample_rate_hz` in `[MIN_SAMPLE_RATE_HZ, MAX_SAMPLE_RATE_HZ]` (`[8000, 384000]`).
#[inline]
pub fn validate_sample_rate(sample_rate_hz: f64) -> Result<f64, IndianInstrumentError> {
    let rate = validate_finite("sample_rate_hz", sample_rate_hz)?;
    if rate == 0.0 {
        return Err(IndianInstrumentError::ZeroDivision {
            field: "sample_rate_hz",
        });
    }
    if !(MIN_SAMPLE_RATE_HZ..=MAX_SAMPLE_RATE_HZ).contains(&rate) {
        return Err(IndianInstrumentError::OutOfRange {
            field: "sample_rate_hz",
            detail: format!(
                "must be in [{MIN_SAMPLE_RATE_HZ}, {MAX_SAMPLE_RATE_HZ}], got {rate}"
            ),
        });
    }
    Ok(rate)
}

/// Validate a string fundamental frequency in `[MIN_STRING_FREQ_HZ, min(MAX_STRING_FREQ_HZ, 0.45 * sample_rate_hz)]`.
#[inline]
pub fn validate_frequency(
    field: &'static str,
    freq_hz: f64,
    sample_rate_hz: f64,
) -> Result<f64, IndianInstrumentError> {
    let f = validate_finite(field, freq_hz)?;
    if f == 0.0 {
        return Err(IndianInstrumentError::ZeroDivision { field });
    }
    let nyquist_cap = (sample_rate_hz * 0.45).min(MAX_STRING_FREQ_HZ);
    if !(MIN_STRING_FREQ_HZ..=nyquist_cap).contains(&f) {
        return Err(IndianInstrumentError::OutOfRange {
            field,
            detail: format!("must be in [{MIN_STRING_FREQ_HZ}, {nyquist_cap}], got {f}"),
        });
    }
    Ok(f)
}

/// Validate a normalized value in `[0.0, 1.0]`.
#[inline]
pub fn validate_unit_interval(field: &'static str, value: f64) -> Result<f64, IndianInstrumentError> {
    let v = validate_finite(field, value)?;
    if !(0.0..=1.0).contains(&v) {
        return Err(IndianInstrumentError::OutOfRange {
            field,
            detail: format!("must be in [0.0, 1.0], got {v}"),
        });
    }
    Ok(flush_denormal_unchecked(v))
}

/// Validate a value in `[min, max]`.
#[inline]
pub fn validate_range(
    field: &'static str,
    value: f64,
    min: f64,
    max: f64,
) -> Result<f64, IndianInstrumentError> {
    let v = validate_finite(field, value)?;
    if !(min..=max).contains(&v) {
        return Err(IndianInstrumentError::OutOfRange {
            field,
            detail: format!("must be in [{min}, {max}], got {v}"),
        });
    }
    Ok(flush_denormal_unchecked(v))
}

/// Validate a strictly positive value in `[SUBNORMAL_THRESHOLD, max]`, rejecting zero and subnormals.
#[inline]
pub fn validate_positive_bounded(
    field: &'static str,
    value: f64,
    max: f64,
) -> Result<f64, IndianInstrumentError> {
    let v = validate_finite(field, value)?;
    if v == 0.0 {
        return Err(IndianInstrumentError::ZeroDivision { field });
    }
    if v < SUBNORMAL_THRESHOLD || v > max {
        return Err(IndianInstrumentError::OutOfRange {
            field,
            detail: format!("must be in [{SUBNORMAL_THRESHOLD:e}, {max}], got {v:e}"),
        });
    }
    Ok(v)
}

/// Validate passive bridge admittance `|k| < 1.0`.
#[inline]
pub fn validate_bridge_admittance(k: f64) -> Result<f64, IndianInstrumentError> {
    let v = validate_finite("bridge_admittance", k)?;
    if v.abs() >= 1.0 {
        return Err(IndianInstrumentError::OutOfRange {
            field: "bridge_admittance",
            detail: format!("passive coupling requires |k| < 1.0, got {v}"),
        });
    }
    Ok(flush_denormal_unchecked(v))
}

/// Validate upward *meend* pitch bend in `[0.0, MAX_MEEND_CENTS]`.
#[inline]
pub fn validate_meend_cents(cents: f64) -> Result<f64, IndianInstrumentError> {
    validate_range("meend_cents", cents, 0.0, MAX_MEEND_CENTS)
}

/// Validate `render_block` buffer length `<= MAX_BLOCK_SAMPLES` (**CWE-400**).
#[inline]
pub fn validate_block_len(len: usize) -> Result<(), IndianInstrumentError> {
    if len > MAX_BLOCK_SAMPLES {
        return Err(IndianInstrumentError::LimitExceeded {
            limit: "MAX_BLOCK_SAMPLES",
            actual: len,
            max: MAX_BLOCK_SAMPLES,
        });
    }
    Ok(())
}

/// Validate a sympathetic string count `<= MAX_TARAF_STRINGS` (**CWE-400**).
#[inline]
pub fn validate_taraf_count(count: usize) -> Result<(), IndianInstrumentError> {
    if count > MAX_TARAF_STRINGS {
        return Err(IndianInstrumentError::LimitExceeded {
            limit: "MAX_TARAF_STRINGS",
            actual: count,
            max: MAX_TARAF_STRINGS,
        });
    }
    Ok(())
}

/// Validate a non-empty string count in `1..=MAX_STRINGS` (**CWE-400**).
#[inline]
pub fn validate_string_count(field: &'static str, count: usize) -> Result<(), IndianInstrumentError> {
    if count == 0 {
        return Err(IndianInstrumentError::EmptyInput { field });
    }
    if count > MAX_STRINGS {
        return Err(IndianInstrumentError::LimitExceeded {
            limit: "MAX_STRINGS",
            actual: count,
            max: MAX_STRINGS,
        });
    }
    Ok(())
}

/// Validate modal body count `<= MAX_MODES` (**CWE-400**).
#[inline]
pub fn validate_mode_count(count: usize) -> Result<(), IndianInstrumentError> {
    if count > MAX_MODES {
        return Err(IndianInstrumentError::LimitExceeded {
            limit: "MAX_MODES",
            actual: count,
            max: MAX_MODES,
        });
    }
    Ok(())
}
