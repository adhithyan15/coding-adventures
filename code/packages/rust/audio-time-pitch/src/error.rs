//! Security bounds, checked arithmetic, FTZ canonicalization, work budget,
//! and fail-closed error taxonomy for `audio-time-pitch` (`AUD02`).
//!
//! Hardened against:
//! - **CWE-20 (Improper Input Validation)**: Non-finite floats (`NaN`, `±Inf`),
//!   subnormals, negative zero (`-0.0`), out-of-range ratios/semitones/rates,
//!   and excessive sample amplitudes fail closed.
//! - **CWE-190 / CWE-789 (Integer Overflow / Uncontrolled Allocation)**: Checked
//!   `u64`/`usize` output-frame and interleaved-length arithmetic runs before any
//!   `Vec` allocation.
//! - **CWE-369 (Divide by Zero)**: Zero `sample_rate_hz`, `time_ratio`,
//!   `frame_size`, or `channels` fail closed with `ZeroDivision` / `ZeroDimension`.
//! - **CWE-400 / CWE-407 (Resource Exhaustion / Algorithmic Complexity)**:
//!   Bounded `MAX_INPUT_FRAMES`, `MAX_OUTPUT_FRAMES`, `MAX_FRAME_SIZE`,
//!   `MAX_SEARCH_WINDOW`, `MAX_CHANNELS`, `MAX_BUFFERED_INPUT_FRAMES`, and a
//!   single shared per-call [`WorkBudget`] (`MAX_WORK_BUDGET`) charged at every
//!   loop level.
//! - **CWE-674 (Uncontrolled Recursion)**: Zero recursion across all modules.
//! - **CWE-681 (Incorrect Numeric Conversion)**: Checked `f64`/`u64`/`usize`
//!   bounds on all conversions.

use std::error::Error;
use std::fmt;

/// Minimum supported interleaved channel count (`1`).
pub const MIN_CHANNELS: usize = 1;

/// Maximum supported interleaved channel count (**CWE-400**: `16`).
pub const MAX_CHANNELS: usize = 16;

/// Minimum supported audio sample rate in Hertz (**CWE-20 / CWE-369**: `8_000.0`).
pub const MIN_SAMPLE_RATE_HZ: f64 = 8_000.0;

/// Maximum supported audio sample rate in Hertz (**CWE-400**: `384_000.0`).
pub const MAX_SAMPLE_RATE_HZ: f64 = 384_000.0;

/// Minimum supported time-stretch ratio (`0.25x`, 4x faster).
pub const MIN_TIME_RATIO: f64 = 0.25;

/// Maximum supported time-stretch ratio (`4.0x`, 4x slower).
pub const MAX_TIME_RATIO: f64 = 4.0;

/// Minimum supported pitch shift in semitones (`-24.0`, two octaves down).
pub const MIN_PITCH_SEMITONES: f64 = -24.0;

/// Maximum supported pitch shift in semitones (`+24.0`, two octaves up).
pub const MAX_PITCH_SEMITONES: f64 = 24.0;

/// Minimum power-of-two analysis/synthesis frame size (`64`).
pub const MIN_FRAME_SIZE: usize = 64;

/// Maximum power-of-two analysis/synthesis frame size (**CWE-400**: `8_192`).
pub const MAX_FRAME_SIZE: usize = 8_192;

/// Maximum WSOLA half-search radius in frames (**CWE-400 / CWE-407**: `1_024`).
pub const MAX_SEARCH_WINDOW: usize = 1_024;

/// Maximum input frames accepted in a single `process` / `render_offline` call
/// (**CWE-400 / CWE-789**: `2^20 = 1_048_576`).
pub const MAX_INPUT_FRAMES: usize = 1_048_576;

/// Maximum output or intermediate frames per call
/// (**CWE-190 / CWE-400 / CWE-789**: `2^22 = 4_194_304`).
pub const MAX_OUTPUT_FRAMES: usize = 4_194_304;

/// Maximum per-channel streaming FIFO frames retained across calls (**CWE-400**).
pub const MAX_BUFFERED_INPUT_FRAMES: usize =
    MAX_INPUT_FRAMES + MAX_FRAME_SIZE + MAX_SEARCH_WINDOW;

/// Single shared per-call inner-loop work budget (**CWE-400 / CWE-407**: `2^28`).
///
/// Charged at every loop level (outer frame/hop loops, WSOLA search candidate
/// loops, inner dot-product/energy loops, overlap-add loops, STFT/ISTFT bin
/// and peak-locking loops, and windowed-sinc resampler loops).
pub const MAX_WORK_BUDGET: u64 = 268_435_456;

/// Maximum absolute audio sample amplitude accepted on input and emitted on output
/// (**CWE-20**: `1.0e6`, +120 dBFS headroom, preventing intermediate `Inf`).
pub const MAX_SAMPLE_AMPLITUDE: f64 = 1.0e6;

/// Flush-to-Zero (FTZ) canonicalization threshold (**CWE-20**: `1.0e-30`).
pub const SUBNORMAL_THRESHOLD: f64 = 1.0e-30;

/// Minimum spectral-flux transient detection threshold multiplier (`1.0`).
pub const MIN_TRANSIENT_THRESHOLD: f64 = 1.0;

/// Maximum spectral-flux transient detection threshold multiplier (`20.0`).
pub const MAX_TRANSIENT_THRESHOLD: f64 = 20.0;

/// Fail-closed error taxonomy for `audio-time-pitch` (`AUD02`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TimePitchError {
    /// A floating-point parameter or sample was `NaN` or `±Inf` (**CWE-20**).
    NonFiniteInput { field: &'static str },
    /// A scalar floating-point parameter was IEEE 754 subnormal (**CWE-20**).
    SubnormalInput { field: &'static str },
    /// A parameter or sample fell outside its valid bounded domain (**CWE-20**).
    OutOfRange {
        field: &'static str,
        detail: String,
    },
    /// A divisor parameter (`sample_rate_hz`, `time_ratio`, etc.) was zero (**CWE-369**).
    ZeroDivision { field: &'static str },
    /// A structural dimension (`channels`, `frame_size`) was zero (**CWE-20 / CWE-369**).
    ZeroDimension { field: &'static str },
    /// A structural parameter failed validation (e.g. non-power-of-two `frame_size`).
    InvalidParameter {
        field: &'static str,
        detail: String,
    },
    /// A bounded resource cap or per-call [`MAX_WORK_BUDGET`] was exceeded (**CWE-400 / CWE-407**).
    LimitExceeded {
        limit: &'static str,
        actual: u64,
        max: u64,
    },
    /// Checked integer or bounded floating-point size calculation overflowed (**CWE-190 / CWE-681**).
    CheckedOverflow { field: &'static str },
    /// Interleaved sample slice length was not a multiple of `channels`.
    ShapeMismatch { detail: String },
    /// Internal DSP computation produced a non-finite value.
    NonFiniteOutput,
    /// Underlying `dsp-fft` / `dsp-stft` backend error.
    DspBackendError(String),
    /// Underlying `pcm-audio` WAV export error.
    PcmExportError(String),
}

impl fmt::Display for TimePitchError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NonFiniteInput { field } => {
                write!(f, "non-finite input (NaN/Inf) for '{field}'")
            }
            Self::SubnormalInput { field } => {
                write!(f, "subnormal input rejected for '{field}'")
            }
            Self::OutOfRange { field, detail } => {
                write!(f, "parameter '{field}' out of range: {detail}")
            }
            Self::ZeroDivision { field } => {
                write!(f, "zero divisor rejected for '{field}'")
            }
            Self::ZeroDimension { field } => {
                write!(f, "zero dimension rejected for '{field}'")
            }
            Self::InvalidParameter { field, detail } => {
                write!(f, "invalid parameter '{field}': {detail}")
            }
            Self::LimitExceeded { limit, actual, max } => {
                write!(f, "limit '{limit}' exceeded: {actual} > {max}")
            }
            Self::CheckedOverflow { field } => {
                write!(f, "checked arithmetic overflow computing '{field}'")
            }
            Self::ShapeMismatch { detail } => {
                write!(f, "audio buffer shape mismatch: {detail}")
            }
            Self::NonFiniteOutput => write!(f, "DSP output became non-finite"),
            Self::DspBackendError(msg) => write!(f, "DSP backend error: {msg}"),
            Self::PcmExportError(msg) => write!(f, "PCM WAV export failed: {msg}"),
        }
    }
}

impl Error for TimePitchError {}

/// Single shared per-call work budget charged at every loop level (**CWE-400 / CWE-407**).
#[derive(Debug, Clone, Copy)]
pub struct WorkBudget {
    remaining: u64,
}

impl WorkBudget {
    /// Construct a new work budget with `limit` work units.
    #[inline]
    pub const fn new(limit: u64) -> Self {
        Self { remaining: limit }
    }

    /// Construct the standard per-call work budget ([`MAX_WORK_BUDGET`]).
    #[inline]
    pub const fn default_budget() -> Self {
        Self::new(MAX_WORK_BUDGET)
    }

    /// Remaining work units before exhaustion.
    #[inline]
    pub const fn remaining(&self) -> u64 {
        self.remaining
    }

    /// Charge `cost` work units against the budget, failing closed on exhaustion.
    #[inline]
    pub fn charge(&mut self, cost: u64) -> Result<(), TimePitchError> {
        match self.remaining.checked_sub(cost) {
            Some(rest) => {
                self.remaining = rest;
                Ok(())
            }
            None => Err(TimePitchError::LimitExceeded {
                limit: "MAX_WORK_BUDGET",
                actual: MAX_WORK_BUDGET
                    .saturating_sub(self.remaining)
                    .saturating_add(cost),
                max: MAX_WORK_BUDGET,
            }),
        }
    }
}

/// Reject `NaN`, `±Inf`, and IEEE 754 subnormals on scalar parameters (**CWE-20**).
#[inline]
pub fn validate_finite_non_subnormal(
    field: &'static str,
    value: f64,
) -> Result<f64, TimePitchError> {
    if !value.is_finite() {
        return Err(TimePitchError::NonFiniteInput { field });
    }
    if value.is_subnormal() {
        return Err(TimePitchError::SubnormalInput { field });
    }
    Ok(if value == 0.0 { 0.0 } else { value })
}

/// Validate sample rate in `[MIN_SAMPLE_RATE_HZ, MAX_SAMPLE_RATE_HZ]`.
#[inline]
pub fn validate_sample_rate(sample_rate_hz: f64) -> Result<f64, TimePitchError> {
    let rate = validate_finite_non_subnormal("sample_rate_hz", sample_rate_hz)?;
    if rate == 0.0 {
        return Err(TimePitchError::ZeroDivision {
            field: "sample_rate_hz",
        });
    }
    if !(MIN_SAMPLE_RATE_HZ..=MAX_SAMPLE_RATE_HZ).contains(&rate) {
        return Err(TimePitchError::OutOfRange {
            field: "sample_rate_hz",
            detail: format!("must be in [{MIN_SAMPLE_RATE_HZ}, {MAX_SAMPLE_RATE_HZ}], got {rate}"),
        });
    }
    Ok(rate)
}

/// Validate channel count in `MIN_CHANNELS..=MAX_CHANNELS`.
#[inline]
pub fn validate_channels(channels: usize) -> Result<usize, TimePitchError> {
    if channels == 0 {
        return Err(TimePitchError::ZeroDimension { field: "channels" });
    }
    if channels > MAX_CHANNELS {
        return Err(TimePitchError::LimitExceeded {
            limit: "MAX_CHANNELS",
            actual: channels as u64,
            max: MAX_CHANNELS as u64,
        });
    }
    Ok(channels)
}

/// Validate time-stretch ratio in `[MIN_TIME_RATIO, MAX_TIME_RATIO]` (`[0.25, 4.0]`).
/// Rejects `NaN`, `±Inf`, subnormals, zero, and out-of-range values before use.
#[inline]
pub fn validate_time_ratio(ratio: f64) -> Result<f64, TimePitchError> {
    let r = validate_finite_non_subnormal("time_ratio", ratio)?;
    if r == 0.0 {
        return Err(TimePitchError::ZeroDivision {
            field: "time_ratio",
        });
    }
    if !(MIN_TIME_RATIO..=MAX_TIME_RATIO).contains(&r) {
        return Err(TimePitchError::OutOfRange {
            field: "time_ratio",
            detail: format!("must be in [{MIN_TIME_RATIO}, {MAX_TIME_RATIO}], got {r}"),
        });
    }
    Ok(r)
}

/// Validate pitch shift in `[MIN_PITCH_SEMITONES, MAX_PITCH_SEMITONES]` (`[-24.0, +24.0]`).
#[inline]
pub fn validate_pitch_semitones(semitones: f64) -> Result<f64, TimePitchError> {
    let s = validate_finite_non_subnormal("pitch_semitones", semitones)?;
    if !(MIN_PITCH_SEMITONES..=MAX_PITCH_SEMITONES).contains(&s) {
        return Err(TimePitchError::OutOfRange {
            field: "pitch_semitones",
            detail: format!(
                "must be in [{MIN_PITCH_SEMITONES}, {MAX_PITCH_SEMITONES}], got {s}"
            ),
        });
    }
    Ok(s)
}

/// Validate power-of-two analysis/synthesis frame size in `[MIN_FRAME_SIZE, MAX_FRAME_SIZE]`.
#[inline]
pub fn validate_frame_size(frame_size: usize) -> Result<usize, TimePitchError> {
    if frame_size == 0 {
        return Err(TimePitchError::ZeroDimension {
            field: "frame_size",
        });
    }
    if frame_size > MAX_FRAME_SIZE {
        return Err(TimePitchError::LimitExceeded {
            limit: "MAX_FRAME_SIZE",
            actual: frame_size as u64,
            max: MAX_FRAME_SIZE as u64,
        });
    }
    if frame_size < MIN_FRAME_SIZE {
        return Err(TimePitchError::OutOfRange {
            field: "frame_size",
            detail: format!("must be >= {MIN_FRAME_SIZE}, got {frame_size}"),
        });
    }
    if !frame_size.is_power_of_two() {
        return Err(TimePitchError::InvalidParameter {
            field: "frame_size",
            detail: format!("must be a power of two, got {frame_size}"),
        });
    }
    Ok(frame_size)
}

/// Validate WSOLA similarity search radius in `0..=MAX_SEARCH_WINDOW`.
#[inline]
pub fn validate_search_window(search_window: usize) -> Result<usize, TimePitchError> {
    if search_window > MAX_SEARCH_WINDOW {
        return Err(TimePitchError::LimitExceeded {
            limit: "MAX_SEARCH_WINDOW",
            actual: search_window as u64,
            max: MAX_SEARCH_WINDOW as u64,
        });
    }
    Ok(search_window)
}

/// Validate spectral-flux transient threshold multiplier in `[MIN_TRANSIENT_THRESHOLD, MAX_TRANSIENT_THRESHOLD]`.
#[inline]
pub fn validate_transient_threshold(threshold: f64) -> Result<f64, TimePitchError> {
    let t = validate_finite_non_subnormal("transient_threshold", threshold)?;
    if !(MIN_TRANSIENT_THRESHOLD..=MAX_TRANSIENT_THRESHOLD).contains(&t) {
        return Err(TimePitchError::OutOfRange {
            field: "transient_threshold",
            detail: format!(
                "must be in [{MIN_TRANSIENT_THRESHOLD}, {MAX_TRANSIENT_THRESHOLD}], got {t}"
            ),
        });
    }
    Ok(t)
}

/// Compute checked output frame capacity for `input_frames` and `ratio` before any allocation
/// (**CWE-190 / CWE-789**).
///
/// Validates `ratio` first (finite, non-subnormal, in `[0.25, 4.0]`), then validates
/// `input_frames <= MAX_INPUT_FRAMES`, then uses checked integer/bounded math to ensure
/// the scaled output frame count does not overflow or exceed `MAX_OUTPUT_FRAMES`.
pub fn checked_output_frames(input_frames: usize, ratio: f64) -> Result<usize, TimePitchError> {
    let r = validate_time_ratio(ratio)?;
    checked_scaled_frames(input_frames, r, MAX_TIME_RATIO)
}

/// Checked upper-bound frame count for a validated scale factor `scale <= max_scale`.
pub(crate) fn checked_scaled_frames(
    input_frames: usize,
    scale: f64,
    max_scale: f64,
) -> Result<usize, TimePitchError> {
    checked_projected_frames(input_frames, scale, max_scale, MAX_INPUT_FRAMES, "MAX_INPUT_FRAMES")
}

/// Checked upper-bound frame count for `buffered_before + input_frames <= MAX_BUFFERED_INPUT_FRAMES`.
pub(crate) fn checked_projected_output_frames(
    projected_frames: usize,
    scale: f64,
    max_scale: f64,
) -> Result<usize, TimePitchError> {
    checked_projected_frames(
        projected_frames,
        scale,
        max_scale,
        MAX_BUFFERED_INPUT_FRAMES,
        "MAX_BUFFERED_INPUT_FRAMES",
    )
}

fn checked_projected_frames(
    frames: usize,
    scale: f64,
    max_scale: f64,
    max_frames: usize,
    limit_name: &'static str,
) -> Result<usize, TimePitchError> {
    if !scale.is_finite() || scale.is_subnormal() || scale <= 0.0 || scale > max_scale {
        return Err(TimePitchError::OutOfRange {
            field: "scale",
            detail: format!("invalid scale factor {scale}"),
        });
    }
    if frames > max_frames {
        return Err(TimePitchError::LimitExceeded {
            limit: limit_name,
            actual: frames as u64,
            max: max_frames as u64,
        });
    }
    let in_u64 = u64::try_from(frames).map_err(|_| TimePitchError::CheckedOverflow {
        field: "input_frames",
    })?;
    let max_scale_ceil = max_scale.ceil() as u64;
    let _worst = in_u64
        .checked_mul(max_scale_ceil)
        .ok_or(TimePitchError::CheckedOverflow {
            field: "output_frames",
        })?;
    let scaled_f = (in_u64 as f64) * scale;
    if !scaled_f.is_finite() || scaled_f < 0.0 || scaled_f > (u64::MAX as f64) {
        return Err(TimePitchError::CheckedOverflow {
            field: "output_frames",
        });
    }
    let out_u64 = scaled_f.ceil() as u64;
    if out_u64 > (MAX_OUTPUT_FRAMES as u64) {
        return Err(TimePitchError::LimitExceeded {
            limit: "MAX_OUTPUT_FRAMES",
            actual: out_u64,
            max: MAX_OUTPUT_FRAMES as u64,
        });
    }
    usize::try_from(out_u64).map_err(|_| TimePitchError::CheckedOverflow {
        field: "output_frames",
    })
}

/// Exact integer-domain `checked_output_frames` model (milli-ratio in `[250, 4000]`).
/// Mirrors `checked_output_frames` in `code/specs/audio-time-pitch.warrant` (**CWE-190 / CWE-789**).
pub fn checked_output_frames_u64(
    input_frames: u64,
    ratio_milli: u64,
) -> Result<u64, TimePitchError> {
    if ratio_milli == 0 {
        return Err(TimePitchError::ZeroDivision {
            field: "time_ratio",
        });
    }
    if !(250..=4_000).contains(&ratio_milli) {
        return Err(TimePitchError::OutOfRange {
            field: "time_ratio",
            detail: format!("ratio_milli must be in [250, 4000], got {ratio_milli}"),
        });
    }
    if input_frames > MAX_INPUT_FRAMES as u64 {
        return Err(TimePitchError::LimitExceeded {
            limit: "MAX_INPUT_FRAMES",
            actual: input_frames,
            max: MAX_INPUT_FRAMES as u64,
        });
    }
    let prod = input_frames
        .checked_mul(ratio_milli)
        .ok_or(TimePitchError::CheckedOverflow {
            field: "output_frames",
        })?;
    let ceil_div = prod
        .checked_add(999)
        .ok_or(TimePitchError::CheckedOverflow {
            field: "output_frames",
        })?
        / 1_000;
    if ceil_div > MAX_OUTPUT_FRAMES as u64 {
        return Err(TimePitchError::LimitExceeded {
            limit: "MAX_OUTPUT_FRAMES",
            actual: ceil_div,
            max: MAX_OUTPUT_FRAMES as u64,
        });
    }
    Ok(ceil_div)
}

/// Checked `frames * channels` product (**CWE-190**).
#[inline]
pub fn checked_interleaved_len(frames: usize, channels: usize) -> Result<usize, TimePitchError> {
    frames
        .checked_mul(channels)
        .ok_or(TimePitchError::CheckedOverflow {
            field: "interleaved_samples",
        })
}

/// Flush IEEE 754 subnormals, `-0.0`, and magnitudes `< SUBNORMAL_THRESHOLD` (`1e-30`)
/// to canonical `+0.0`. Rejects `NaN` / `±Inf` with `Err(NonFiniteOutput)`.
#[inline]
pub fn flush_denormal(x: f64) -> Result<f64, TimePitchError> {
    if !x.is_finite() {
        return Err(TimePitchError::NonFiniteOutput);
    }
    Ok(flush_denormal_unchecked(x))
}

/// Canonicalize a finite float by flushing subnormals (`|x| < 1e-30`) and `-0.0` to `+0.0`.
#[inline]
pub(crate) fn flush_denormal_unchecked(x: f64) -> f64 {
    if !x.is_finite() || x == 0.0 || x.abs() < SUBNORMAL_THRESHOLD {
        0.0
    } else {
        x
    }
}

/// Validate and canonicalize an input audio sample:
/// rejects `NaN`, `±Inf`, and `|x| > MAX_SAMPLE_AMPLITUDE`, and flushes FTZ (`|x| < 1e-30`) / `-0.0` to `+0.0`.
#[inline]
pub fn canonicalize_input_sample(x: f64) -> Result<f64, TimePitchError> {
    if !x.is_finite() {
        return Err(TimePitchError::NonFiniteInput { field: "input" });
    }
    if x.abs() > MAX_SAMPLE_AMPLITUDE {
        return Err(TimePitchError::OutOfRange {
            field: "input",
            detail: format!("sample magnitude |{x}| exceeds MAX_SAMPLE_AMPLITUDE ({MAX_SAMPLE_AMPLITUDE})"),
        });
    }
    Ok(flush_denormal_unchecked(x))
}

/// Canonicalize an emitted output audio sample:
/// rejects non-finite outputs, clamps to `[-MAX_SAMPLE_AMPLITUDE, MAX_SAMPLE_AMPLITUDE]`,
/// and flushes FTZ (`|x| < 1e-30`) and `-0.0` to `+0.0`.
#[inline]
pub fn canonicalize_output_sample(x: f64) -> Result<f64, TimePitchError> {
    if !x.is_finite() {
        return Err(TimePitchError::NonFiniteOutput);
    }
    let bounded = x.clamp(-MAX_SAMPLE_AMPLITUDE, MAX_SAMPLE_AMPLITUDE);
    Ok(flush_denormal_unchecked(bounded))
}

/// Validate interleaved `input` length against `channels` and `MAX_INPUT_FRAMES`,
/// then de-interleave and canonicalize into `[channel][frame]` buffers while charging `budget`.
pub(crate) fn deinterleave_and_validate(
    input: &[f64],
    channels: usize,
    budget: &mut WorkBudget,
) -> Result<Vec<Vec<f64>>, TimePitchError> {
    if channels == 0 {
        return Err(TimePitchError::ZeroDimension { field: "channels" });
    }
    if !input.len().is_multiple_of(channels) {
        return Err(TimePitchError::ShapeMismatch {
            detail: format!(
                "input length {} is not divisible by channels ({channels})",
                input.len()
            ),
        });
    }
    let input_frames = input.len() / channels;
    if input_frames > MAX_INPUT_FRAMES {
        return Err(TimePitchError::LimitExceeded {
            limit: "MAX_INPUT_FRAMES",
            actual: input_frames as u64,
            max: MAX_INPUT_FRAMES as u64,
        });
    }
    let mut planar = vec![Vec::with_capacity(input_frames); channels];
    for frame in input.chunks_exact(channels) {
        budget.charge(1)?;
        for (ch, &sample) in frame.iter().enumerate() {
            budget.charge(1)?;
            planar[ch].push(canonicalize_input_sample(sample)?);
        }
    }
    Ok(planar)
}

/// Interleave `[channel][frame]` buffers back into a flat interleaved `Vec<f64>`,
/// enforcing finite, FTZ, and `[-MAX_SAMPLE_AMPLITUDE, MAX_SAMPLE_AMPLITUDE]` bounds
/// while charging `budget`.
pub(crate) fn interleave_canonical_output(
    planar: &[Vec<f64>],
    frames: usize,
    channels: usize,
    budget: &mut WorkBudget,
) -> Result<Vec<f64>, TimePitchError> {
    if frames > MAX_OUTPUT_FRAMES {
        return Err(TimePitchError::LimitExceeded {
            limit: "MAX_OUTPUT_FRAMES",
            actual: frames as u64,
            max: MAX_OUTPUT_FRAMES as u64,
        });
    }
    let total_samples = checked_interleaved_len(frames, channels)?;
    let mut out = Vec::with_capacity(total_samples);
    for f in 0..frames {
        budget.charge(1)?;
        for ch_buf in planar.iter().take(channels) {
            budget.charge(1)?;
            out.push(canonicalize_output_sample(ch_buf[f])?);
        }
    }
    Ok(out)
}