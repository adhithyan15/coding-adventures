//! Validation bounds, error taxonomy, and numeric hygiene helpers (`DAW01`).
//!
//! Every public constructor and setter in `daw-envelope-lfo` routes through these
//! validators so hostile inputs (`NaN`, `±Inf`, negative durations, out-of-range
//! rates, oversized blocks, and denormal floats) fail closed before any work or
//! allocation occurs.

use std::fmt;

/// Maximum number of breakpoints in an [`crate::MsegEnvelope`] (**CWE-400**).
pub const MAX_STAGES: usize = 32;

/// Maximum number of modulation routes in a [`crate::ModulationMatrix`] (**CWE-400**).
pub const MAX_MOD_ROUTES: usize = 128;

/// Maximum number of modulation nodes in a [`crate::ModulationMatrix`] (**CWE-400**).
pub const MAX_MOD_NODES: usize = 128;

/// Maximum number of frames permitted in a single `process_block` slice (**CWE-400**).
pub const MAX_BLOCK_FRAMES: usize = 65_536;

/// Maximum supported sample rate in Hertz (**CWE-400**).
pub const MAX_SAMPLE_RATE_HZ: f64 = 384_000.0;

/// Minimum supported sample rate in Hertz (**CWE-369**).
pub const MIN_SAMPLE_RATE_HZ: f64 = 1.0;

/// Maximum duration in seconds for a single envelope or smoother stage (**CWE-190 / CWE-400**).
pub const MAX_STAGE_SECONDS: f64 = 3_600.0;

/// Minimum supported tempo in BPM (**CWE-369**).
pub const MIN_BPM: f64 = 1.0;

/// Maximum supported tempo in BPM (**CWE-400**).
pub const MAX_BPM: f64 = 999.0;

/// Flush-to-zero (FTZ) magnitude threshold (**CWE-20**).
///
/// Values with `|x| < SUBNORMAL_THRESHOLD` (including IEEE 754 subnormals and `-0.0`)
/// are canonicalized to `+0.0`.
pub const SUBNORMAL_THRESHOLD: f64 = 1.0e-30;

/// Errors returned by `daw-envelope-lfo` operations on invalid inputs or limits.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EnvelopeLfoError {
    /// A floating-point input was `NaN`, `+Inf`, or `-Inf` (**CWE-20**).
    NonFiniteInput { field: &'static str },
    /// A numeric parameter violated its valid domain (**CWE-20**).
    OutOfRange { field: &'static str, detail: String },
    /// A divisor (such as sample rate or BPM) was zero (**CWE-369**).
    ZeroDivision { field: &'static str },
    /// An MSEG breakpoint timestamp decreased relative to the previous point (**CWE-20**).
    NonMonotonicTime { index: usize },
    /// An MSEG sustain or loop configuration was structurally invalid (**CWE-20 / CWE-835**).
    InvalidLoopOrSustain { detail: String },
    /// A bounded resource limit (`MAX_STAGES`, `MAX_MOD_ROUTES`, `MAX_BLOCK_FRAMES`, etc.) was exceeded (**CWE-400**).
    LimitExceeded {
        limit: &'static str,
        actual: usize,
        max: usize,
    },
    /// Adding a modulation route would introduce a feedback cycle (**CWE-674 / CWE-835**).
    CycleDetected { source: u16, target: u16 },
    /// An internal computation produced a non-finite floating-point value (**CWE-20**).
    NonFiniteOutput,
}

impl fmt::Display for EnvelopeLfoError {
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
            Self::NonMonotonicTime { index } => {
                write!(f, "MSEG breakpoint time at index {index} is non-monotonic")
            }
            Self::InvalidLoopOrSustain { detail } => {
                write!(f, "invalid MSEG loop/sustain configuration: {detail}")
            }
            Self::LimitExceeded { limit, actual, max } => {
                write!(f, "limit '{limit}' exceeded: {actual} > {max}")
            }
            Self::CycleDetected { source, target } => {
                write!(
                    f,
                    "modulation route {source} -> {target} introduces a feedback cycle"
                )
            }
            Self::NonFiniteOutput => {
                write!(f, "modulation computation produced non-finite output")
            }
        }
    }
}

impl std::error::Error for EnvelopeLfoError {}

/// Flush IEEE 754 subnormals, `-0.0`, and tiny denormal tails (`|x| < SUBNORMAL_THRESHOLD`)
/// to canonical `+0.0`. Returns `Err(NonFiniteOutput)` if `x` is `NaN` or `±Inf`.
#[inline]
pub fn flush_denormal(x: f64) -> Result<f64, EnvelopeLfoError> {
    if !x.is_finite() {
        return Err(EnvelopeLfoError::NonFiniteOutput);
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

/// Reject `NaN` and `±Inf` inputs (**CWE-20**).
#[inline]
pub fn validate_finite(field: &'static str, value: f64) -> Result<f64, EnvelopeLfoError> {
    if !value.is_finite() {
        return Err(EnvelopeLfoError::NonFiniteInput { field });
    }
    Ok(value)
}

/// Validate that `sample_rate_hz` is finite, non-zero, and within `[MIN_SAMPLE_RATE_HZ, MAX_SAMPLE_RATE_HZ]`.
#[inline]
pub fn validate_sample_rate(sample_rate_hz: f64) -> Result<f64, EnvelopeLfoError> {
    let rate = validate_finite("sample_rate_hz", sample_rate_hz)?;
    if rate == 0.0 {
        return Err(EnvelopeLfoError::ZeroDivision {
            field: "sample_rate_hz",
        });
    }
    if !(MIN_SAMPLE_RATE_HZ..=MAX_SAMPLE_RATE_HZ).contains(&rate) {
        return Err(EnvelopeLfoError::OutOfRange {
            field: "sample_rate_hz",
            detail: format!(
                "must be in [{MIN_SAMPLE_RATE_HZ}, {MAX_SAMPLE_RATE_HZ}], got {rate}"
            ),
        });
    }
    if !(1.0 / rate).is_finite() {
        return Err(EnvelopeLfoError::OutOfRange {
            field: "sample_rate_hz",
            detail: "reciprocal sample rate is non-finite".to_string(),
        });
    }
    Ok(rate)
}

/// Validate a normalized parameter in `[0.0, 1.0]`.
#[inline]
pub fn validate_unit_interval(field: &'static str, value: f64) -> Result<f64, EnvelopeLfoError> {
    let v = validate_finite(field, value)?;
    if !(0.0..=1.0).contains(&v) {
        return Err(EnvelopeLfoError::OutOfRange {
            field,
            detail: format!("must be in [0.0, 1.0], got {v}"),
        });
    }
    Ok(flush_denormal_unchecked(v))
}

/// Validate a non-negative stage duration in `[0.0, MAX_STAGE_SECONDS]`.
#[inline]
pub fn validate_stage_duration(field: &'static str, seconds: f64) -> Result<f64, EnvelopeLfoError> {
    let v = validate_finite(field, seconds)?;
    if v < 0.0 {
        return Err(EnvelopeLfoError::OutOfRange {
            field,
            detail: format!("must be >= 0.0, got {v}"),
        });
    }
    if v > MAX_STAGE_SECONDS {
        return Err(EnvelopeLfoError::OutOfRange {
            field,
            detail: format!("must be <= {MAX_STAGE_SECONDS}, got {v}"),
        });
    }
    Ok(flush_denormal_unchecked(v))
}

/// Convert a validated duration in seconds to a discrete sample count with overflow guards (**CWE-190**).
pub fn duration_to_samples(
    field: &'static str,
    seconds: f64,
    sample_rate_hz: f64,
) -> Result<u64, EnvelopeLfoError> {
    let secs = validate_stage_duration(field, seconds)?;
    let rate = validate_sample_rate(sample_rate_hz)?;
    if secs == 0.0 {
        return Ok(0);
    }
    let raw = secs * rate;
    if !raw.is_finite() || raw < 0.0 {
        return Err(EnvelopeLfoError::OutOfRange {
            field,
            detail: "duration * sample_rate overflowed".to_string(),
        });
    }
    let rounded = raw.round();
    let max_samples = (MAX_STAGE_SECONDS * MAX_SAMPLE_RATE_HZ).round();
    if rounded > max_samples || rounded > (u64::MAX as f64) {
        return Err(EnvelopeLfoError::OutOfRange {
            field,
            detail: "discrete sample count exceeds maximum bound".to_string(),
        });
    }
    let count = rounded as u64;
    // If duration was strictly positive and rounded to 0 (e.g. 0.0001s at 1 Hz),
    // treat as 0 samples safely (no division by zero in stage stepping).
    Ok(count)
}

/// Checked summation of discrete sample counts (**CWE-190**).
pub fn checked_sum_samples(counts: &[u64]) -> Result<u64, EnvelopeLfoError> {
    let mut total = 0u64;
    for &c in counts {
        total = total.checked_add(c).ok_or_else(|| EnvelopeLfoError::OutOfRange {
            field: "sample_count",
            detail: "total sample count overflowed u64".to_string(),
        })?;
    }
    Ok(total)
}

/// Validate that a `process_block` buffer does not exceed [`MAX_BLOCK_FRAMES`] (**CWE-400**).
#[inline]
pub fn validate_block_len(len: usize) -> Result<(), EnvelopeLfoError> {
    if len > MAX_BLOCK_FRAMES {
        return Err(EnvelopeLfoError::LimitExceeded {
            limit: "MAX_BLOCK_FRAMES",
            actual: len,
            max: MAX_BLOCK_FRAMES,
        });
    }
    Ok(())
}
