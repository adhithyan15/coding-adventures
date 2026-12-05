//! Error taxonomy, CWE-20/190/369/400/674/681 guards, FTZ denormal flushing,
//! and shared true-peak / block-validation helpers for `daw-eq-dynamics` (`DAW05`).

use std::fmt;

/// Minimum supported sample rate in Hertz for EQ and dynamics (**CWE-369**).
pub const MIN_SAMPLE_RATE_HZ: f64 = 1.0;

/// Minimum supported sample rate in Hertz for ITU-R BS.1770 K-weighting bilinear
/// pre-warping (`1681.97 Hz` shelf must stay strictly below Nyquist) (**CWE-20 / CWE-369**).
pub const MIN_LOUDNESS_SAMPLE_RATE_HZ: f64 = 8_000.0;

/// Maximum supported sample rate in Hertz (**CWE-400**).
pub const MAX_SAMPLE_RATE_HZ: f64 = 384_000.0;

/// Maximum supported channels per processor (**CWE-400**).
pub const MAX_CHANNELS: usize = 16;

/// Maximum frames processed in a single `process_block` call (**CWE-400**).
pub const MAX_BLOCK_FRAMES: usize = 65_536;

/// Maximum bands supported by [`crate::ParametricEq`] (**CWE-400**).
pub const MAX_EQ_BANDS: usize = 8;

/// Nyquist safety ratio (`freq_hz < 0.495 * sample_rate_hz`) (**CWE-20**).
pub const NYQUIST_GUARD_RATIO: f64 = 0.495;

/// Minimum positive Q / resonance factor (**CWE-369**).
pub const MIN_Q: f64 = 1.0e-4;

/// Maximum Q / resonance factor (**CWE-20 / CWE-400**).
pub const MAX_Q: f64 = 1_000.0;

/// Minimum EQ peaking/shelf gain in decibels (**CWE-20**).
pub const MIN_EQ_GAIN_DB: f64 = -36.0;

/// Maximum EQ peaking/shelf gain in decibels (**CWE-20**).
pub const MAX_EQ_GAIN_DB: f64 = 36.0;

/// Minimum compressor / gate ratio (`1.0:1` = unity) (**CWE-369**).
pub const MIN_RATIO: f64 = 1.0;

/// Maximum compressor / gate ratio (`100.0:1`) (**CWE-20**).
pub const MAX_RATIO: f64 = 100.0;

/// Minimum soft-knee width in decibels (**CWE-20**).
pub const MIN_KNEE_DB: f64 = 0.0;

/// Maximum soft-knee width in decibels (**CWE-20**).
pub const MAX_KNEE_DB: f64 = 48.0;

/// Maximum lookahead time in milliseconds for compressor and brickwall limiter (**CWE-400**).
pub const MAX_LOOKAHEAD_MS: f64 = 50.0;

/// Minimum dynamics threshold in dBFS (**CWE-20**).
pub const MIN_THRESHOLD_DB: f64 = -120.0;

/// Maximum compressor threshold in dBFS (**CWE-20**).
pub const MAX_THRESHOLD_DB: f64 = 24.0;

/// Minimum limiter brickwall ceiling in dBFS (**CWE-20**).
pub const MIN_CEILING_DB: f64 = -60.0;

/// Maximum limiter brickwall ceiling in dBFS (**CWE-20**).
pub const MAX_CEILING_DB: f64 = 0.0;

/// Minimum noise-gate attenuation floor in dB (**CWE-20**).
pub const MIN_GATE_FLOOR_DB: f64 = -120.0;

/// Maximum noise-gate attenuation floor in dB (**CWE-20**).
pub const MAX_GATE_FLOOR_DB: f64 = 0.0;

/// Minimum noise-gate hysteresis in dB (**CWE-20**).
pub const MIN_HYSTERESIS_DB: f64 = 0.0;

/// Maximum noise-gate hysteresis in dB (**CWE-20**).
pub const MAX_HYSTERESIS_DB: f64 = 24.0;

/// Maximum attack time in milliseconds (**CWE-400**).
pub const MAX_ATTACK_MS: f64 = 5_000.0;

/// Maximum hold time in milliseconds (**CWE-400**).
pub const MAX_HOLD_MS: f64 = 10_000.0;

/// Maximum release time in milliseconds (**CWE-400**).
pub const MAX_RELEASE_MS: f64 = 10_000.0;

/// Minimum compressor makeup gain in dB (**CWE-20**).
pub const MIN_MAKEUP_DB: f64 = -36.0;

/// Maximum compressor makeup gain in dB (**CWE-20**).
pub const MAX_MAKEUP_DB: f64 = 36.0;

/// Minimum RMS integration window in milliseconds (**CWE-20 / CWE-369**).
pub const MIN_RMS_WINDOW_MS: f64 = 0.1;

/// Maximum RMS integration window in milliseconds (**CWE-400**).
pub const MAX_RMS_WINDOW_MS: f64 = 500.0;

/// Floor for dBFS / LUFS silent readings (`-144.0`).
pub const MIN_GAIN_DB: f64 = -144.0;

/// Flush-to-Zero (FTZ) threshold: subnormals and magnitudes below `1.0e-30` flush to `+0.0`.
pub const SUBNORMAL_THRESHOLD: f64 = 1.0e-30;

/// Fractional 4x polyphase FIR interpolation taps (phases `0.25`, `0.50`, `0.75`)
/// per ITU-R BS.1770-4; phase `0.00` is the exact sample `[0.0, 1.0, 0.0, 0.0]`.
pub(crate) const TRUE_PEAK_PHASES: [[f64; 4]; 3] = [
    [-0.0703125, 0.8671875, 0.2265625, -0.0234375],
    [-0.0625, 0.5625, 0.5625, -0.0625],
    [-0.0234375, 0.2265625, 0.8671875, -0.0703125],
];

/// Closed error enum returned by all `daw-eq-dynamics` APIs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EqDynamicsError {
    /// A floating-point input (`NaN` or `±Inf`) was non-finite (**CWE-20**).
    NonFiniteInput { field: &'static str },
    /// A scalar parameter fell outside its valid domain (**CWE-20**).
    OutOfRange { field: &'static str, detail: String },
    /// A divisor parameter (`sample_rate_hz`, `q`, `ratio`, etc.) was zero (**CWE-369**).
    ZeroDivision { field: &'static str },
    /// A dimension (`channels`, etc.) was zero (**CWE-20 / CWE-369**).
    ZeroDimension { field: &'static str },
    /// A structural cap (`MAX_CHANNELS`, `MAX_EQ_BANDS`, `MAX_BLOCK_FRAMES`) was exceeded (**CWE-400**).
    LimitExceeded {
        limit: &'static str,
        actual: usize,
        max: usize,
    },
    /// Checked integer arithmetic overflowed (**CWE-190**).
    CheckedOverflow { field: &'static str },
    /// Filter pole-radius or Jury stability check failed (`|p| >= 1`) (**CWE-20**).
    UnstableFilter { detail: String },
    /// Audio or sidechain slice shapes did not match expected channels or frame length.
    ShapeMismatch { detail: String },
    /// Internal DSP computation produced a non-finite value.
    NonFiniteOutput,
}

impl fmt::Display for EqDynamicsError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NonFiniteInput { field } => {
                write!(f, "non-finite input (NaN/Inf) for '{field}'")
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
            Self::LimitExceeded { limit, actual, max } => {
                write!(f, "limit '{limit}' exceeded: {actual} > {max}")
            }
            Self::CheckedOverflow { field } => {
                write!(f, "checked integer overflow computing '{field}'")
            }
            Self::UnstableFilter { detail } => {
                write!(f, "filter failed pole stability check: {detail}")
            }
            Self::ShapeMismatch { detail } => {
                write!(f, "audio buffer shape mismatch: {detail}")
            }
            Self::NonFiniteOutput => write!(f, "DSP output became non-finite"),
        }
    }
}

impl std::error::Error for EqDynamicsError {}

/// Flush IEEE 754 subnormals, `-0.0`, and magnitudes `< SUBNORMAL_THRESHOLD` (`1e-30`)
/// to canonical `+0.0`. Rejects `NaN` / `±Inf` with `Err(NonFiniteOutput)`.
#[inline]
pub fn flush_denormal(x: f64) -> Result<f64, EqDynamicsError> {
    if !x.is_finite() {
        return Err(EqDynamicsError::NonFiniteOutput);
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

/// Reject `NaN` and `±Inf` inputs (**CWE-20**).
#[inline]
pub fn validate_finite(field: &'static str, value: f64) -> Result<f64, EqDynamicsError> {
    if !value.is_finite() {
        return Err(EqDynamicsError::NonFiniteInput { field });
    }
    Ok(value)
}

/// Validate a finite scalar within `[lo, hi]`.
#[inline]
pub fn validate_range(
    field: &'static str,
    value: f64,
    lo: f64,
    hi: f64,
) -> Result<f64, EqDynamicsError> {
    let v = validate_finite(field, value)?;
    if !(lo..=hi).contains(&v) {
        return Err(EqDynamicsError::OutOfRange {
            field,
            detail: format!("must be in [{lo}, {hi}], got {v}"),
        });
    }
    Ok(flush_denormal_unchecked(v))
}

/// Validate a positive divisor parameter (`0.0` -> `ZeroDivision`, outside `[lo, hi]` -> `OutOfRange`).
#[inline]
pub fn validate_positive_nonzero(
    field: &'static str,
    value: f64,
    lo: f64,
    hi: f64,
) -> Result<f64, EqDynamicsError> {
    let v = validate_finite(field, value)?;
    if v == 0.0 {
        return Err(EqDynamicsError::ZeroDivision { field });
    }
    if !(lo..=hi).contains(&v) {
        return Err(EqDynamicsError::OutOfRange {
            field,
            detail: format!("must be in [{lo}, {hi}], got {v}"),
        });
    }
    Ok(v)
}

/// Validate general DSP sample rate in `[MIN_SAMPLE_RATE_HZ, MAX_SAMPLE_RATE_HZ]`.
#[inline]
pub fn validate_sample_rate(sample_rate_hz: f64) -> Result<f64, EqDynamicsError> {
    let rate = validate_positive_nonzero(
        "sample_rate_hz",
        sample_rate_hz,
        MIN_SAMPLE_RATE_HZ,
        MAX_SAMPLE_RATE_HZ,
    )?;
    if !(1.0 / rate).is_finite() {
        return Err(EqDynamicsError::OutOfRange {
            field: "sample_rate_hz",
            detail: "reciprocal sample rate is non-finite".to_string(),
        });
    }
    Ok(rate)
}

/// Validate loudness meter sample rate in `[MIN_LOUDNESS_SAMPLE_RATE_HZ, MAX_SAMPLE_RATE_HZ]`.
#[inline]
pub fn validate_loudness_sample_rate(sample_rate_hz: f64) -> Result<f64, EqDynamicsError> {
    validate_positive_nonzero(
        "sample_rate_hz",
        sample_rate_hz,
        MIN_LOUDNESS_SAMPLE_RATE_HZ,
        MAX_SAMPLE_RATE_HZ,
    )
}

/// Validate channel count in `1..=MAX_CHANNELS`.
#[inline]
pub fn validate_channels(channels: usize) -> Result<usize, EqDynamicsError> {
    if channels == 0 {
        return Err(EqDynamicsError::ZeroDimension { field: "channels" });
    }
    if channels > MAX_CHANNELS {
        return Err(EqDynamicsError::LimitExceeded {
            limit: "MAX_CHANNELS",
            actual: channels,
            max: MAX_CHANNELS,
        });
    }
    Ok(channels)
}

/// Convert validated milliseconds in `[0.0, max_ms]` to discrete sample frames (**CWE-190**).
pub fn ms_to_samples(
    field: &'static str,
    ms: f64,
    max_ms: f64,
    sample_rate_hz: f64,
) -> Result<usize, EqDynamicsError> {
    let validated_ms = validate_range(field, ms, 0.0, max_ms)?;
    let rate = validate_sample_rate(sample_rate_hz)?;
    if validated_ms == 0.0 {
        return Ok(0);
    }
    let raw = (validated_ms * 0.001) * rate;
    if !raw.is_finite() || raw < 0.0 {
        return Err(EqDynamicsError::CheckedOverflow { field });
    }
    let rounded = raw.round();
    if rounded > (usize::MAX as f64) {
        return Err(EqDynamicsError::CheckedOverflow { field });
    }
    Ok(rounded as usize)
}

/// Compute single-pole exponential smoothing coefficient `exp(-1 / (ms * 0.001 * fs))`.
#[inline]
pub(crate) fn time_constant_coeff(ms: f64, sample_rate_hz: f64) -> f64 {
    if ms <= 0.0 {
        return 0.0;
    }
    let samples = (ms * 0.001) * sample_rate_hz;
    if samples <= 0.0 || !samples.is_finite() {
        0.0
    } else {
        (-1.0 / samples).exp().clamp(0.0, 1.0)
    }
}

/// Convert finite decibels to linear amplitude `10^(db / 20)`.
#[inline]
pub fn db_to_linear(db: f64) -> Result<f64, EqDynamicsError> {
    let d = validate_finite("db", db)?;
    let lin = 10.0_f64.powf(d / 20.0);
    if !lin.is_finite() {
        return Err(EqDynamicsError::OutOfRange {
            field: "db",
            detail: format!("linear conversion overflowed for {d} dB"),
        });
    }
    Ok(flush_denormal_unchecked(lin))
}

/// Convert linear amplitude to dBFS floored at `floor_db`.
#[inline]
pub fn linear_to_db_floored(amp: f64, floor_db: f64) -> Result<f64, EqDynamicsError> {
    if !amp.is_finite() {
        return Err(EqDynamicsError::NonFiniteOutput);
    }
    if amp <= 0.0 {
        return Ok(floor_db);
    }
    let db = 20.0 * amp.log10();
    if !db.is_finite() {
        return Err(EqDynamicsError::NonFiniteOutput);
    }
    Ok(flush_denormal_unchecked(db.max(floor_db)))
}

/// Validate mutable multi-channel slices: matching channel count, matching frame count
/// `<= MAX_BLOCK_FRAMES`, and every input sample finite (atomic pre-check).
pub(crate) fn validate_mutable_audio_block(
    expected_channels: usize,
    channels: &mut [&mut [f64]],
) -> Result<usize, EqDynamicsError> {
    if channels.len() != expected_channels {
        return Err(EqDynamicsError::ShapeMismatch {
            detail: format!(
                "expected {expected_channels} channels, got {}",
                channels.len()
            ),
        });
    }
    let frames = channels.first().map_or(0, |ch| ch.len());
    if frames > MAX_BLOCK_FRAMES {
        return Err(EqDynamicsError::LimitExceeded {
            limit: "MAX_BLOCK_FRAMES",
            actual: frames,
            max: MAX_BLOCK_FRAMES,
        });
    }
    for (idx, ch) in channels.iter().enumerate() {
        if ch.len() != frames {
            return Err(EqDynamicsError::ShapeMismatch {
                detail: format!(
                    "channel {idx} length {} does not match channel 0 length {frames}",
                    ch.len()
                ),
            });
        }
        for &sample in ch.iter() {
            let _ = validate_finite("sample", sample)?;
        }
    }
    Ok(frames)
}

/// Validate read-only multi-channel slices: matching channel count, matching frame count
/// `<= MAX_BLOCK_FRAMES`, and every input sample finite.
pub(crate) fn validate_readonly_audio_block(
    expected_channels: usize,
    channels: &[&[f64]],
) -> Result<usize, EqDynamicsError> {
    if channels.len() != expected_channels {
        return Err(EqDynamicsError::ShapeMismatch {
            detail: format!(
                "expected {expected_channels} channels, got {}",
                channels.len()
            ),
        });
    }
    let frames = channels.first().map_or(0, |ch| ch.len());
    if frames > MAX_BLOCK_FRAMES {
        return Err(EqDynamicsError::LimitExceeded {
            limit: "MAX_BLOCK_FRAMES",
            actual: frames,
            max: MAX_BLOCK_FRAMES,
        });
    }
    for (idx, ch) in channels.iter().enumerate() {
        if ch.len() != frames {
            return Err(EqDynamicsError::ShapeMismatch {
                detail: format!(
                    "channel {idx} length {} does not match channel 0 length {frames}",
                    ch.len()
                ),
            });
        }
        for &sample in ch.iter() {
            let _ = validate_finite("sample", sample)?;
        }
    }
    Ok(frames)
}

/// Validate optional external sidechain slices: accepts mono (`1` channel) or
/// channel-matched (`main_channels`), exact `expected_frames`, and finite samples.
pub(crate) fn validate_sidechain_block(
    main_channels: usize,
    expected_frames: usize,
    sidechain: &[&[f64]],
) -> Result<(), EqDynamicsError> {
    if sidechain.is_empty() || (sidechain.len() != 1 && sidechain.len() != main_channels) {
        return Err(EqDynamicsError::ShapeMismatch {
            detail: format!(
                "sidechain channel count {} must be 1 or match {main_channels}",
                sidechain.len()
            ),
        });
    }
    for (idx, ch) in sidechain.iter().enumerate() {
        if ch.len() != expected_frames {
            return Err(EqDynamicsError::ShapeMismatch {
                detail: format!(
                    "sidechain channel {idx} length {} does not match expected {expected_frames}",
                    ch.len()
                ),
            });
        }
        for &sample in ch.iter() {
            let _ = validate_finite("sidechain_sample", sample)?;
        }
    }
    Ok(())
}

/// Overflow-safe scaled squared-sample accumulator representing `scale^2 * scaled_sum_sq`.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub(crate) struct ScaledSqAccum {
    pub scale: f64,
    pub scaled_sum_sq: f64,
}

impl ScaledSqAccum {
    #[inline]
    pub fn reset(&mut self) {
        self.scale = 0.0;
        self.scaled_sum_sq = 0.0;
    }

    #[inline]
    pub fn add_sample(&mut self, x: f64) {
        let a = x.abs();
        if a == 0.0 {
            return;
        }
        if self.scale == 0.0 {
            self.scale = a;
            self.scaled_sum_sq = 1.0;
        } else if a > self.scale {
            let ratio = self.scale / a;
            self.scaled_sum_sq = self.scaled_sum_sq * (ratio * ratio) + 1.0;
            self.scale = a;
        } else {
            let ratio = a / self.scale;
            self.scaled_sum_sq += ratio * ratio;
        }
    }

    #[inline]
    pub fn mean_rms(&self, count: u64) -> Result<f64, EqDynamicsError> {
        if count == 0 || self.scale <= 0.0 || self.scaled_sum_sq <= 0.0 {
            return Ok(0.0);
        }
        let val = self.scale * (self.scaled_sum_sq / (count as f64)).sqrt();
        if !val.is_finite() {
            return Err(EqDynamicsError::NonFiniteOutput);
        }
        Ok(flush_denormal_unchecked(val))
    }

    #[inline]
    pub fn mean_power(&self, count: usize) -> ScaledPower {
        if count == 0 || self.scale <= 0.0 || self.scaled_sum_sq <= 0.0 {
            return ScaledPower::default();
        }
        ScaledPower {
            scale: self.scale,
            scaled_val: self.scaled_sum_sq / (count as f64),
        }
    }
}

/// Overflow-safe scaled power value representing `scale^2 * scaled_val`.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub(crate) struct ScaledPower {
    pub scale: f64,
    pub scaled_val: f64,
}

impl ScaledPower {
    #[inline]
    pub fn add_weighted(&mut self, other: ScaledPower, weight: f64) {
        if weight <= 0.0 || other.scale <= 0.0 || other.scaled_val <= 0.0 {
            return;
        }
        if self.scale == 0.0 {
            self.scale = other.scale;
            self.scaled_val = weight * other.scaled_val;
        } else if other.scale > self.scale {
            let r = self.scale / other.scale;
            self.scaled_val = self.scaled_val * (r * r) + weight * other.scaled_val;
            self.scale = other.scale;
        } else {
            let r = other.scale / self.scale;
            self.scaled_val += weight * other.scaled_val * (r * r);
        }
    }

    #[inline]
    pub fn div_count(self, count: u64) -> ScaledPower {
        if count == 0 || self.scale <= 0.0 || self.scaled_val <= 0.0 {
            return ScaledPower::default();
        }
        ScaledPower {
            scale: self.scale,
            scaled_val: self.scaled_val / (count as f64),
        }
    }

    #[inline]
    pub fn ema_step(&mut self, coeff: f64, sample: ScaledPower) -> Result<f64, EqDynamicsError> {
        let new_scale = self.scale.max(sample.scale);
        if new_scale <= 0.0 {
            *self = ScaledPower::default();
            return Ok(0.0);
        }
        let r_prev = self.scale / new_scale;
        let r_in = sample.scale / new_scale;
        let next_scaled =
            coeff * self.scaled_val * (r_prev * r_prev) + (1.0 - coeff) * sample.scaled_val * (r_in * r_in);
        if !next_scaled.is_finite() {
            return Err(EqDynamicsError::NonFiniteOutput);
        }
        let level = new_scale * next_scaled.max(0.0).sqrt();
        if !level.is_finite() {
            return Err(EqDynamicsError::NonFiniteOutput);
        }
        if level == 0.0 || level < SUBNORMAL_THRESHOLD {
            *self = ScaledPower::default();
            Ok(0.0)
        } else {
            self.scale = level;
            self.scaled_val = 1.0;
            Ok(level)
        }
    }

    #[inline]
    pub fn to_lufs(self) -> Result<Option<f64>, EqDynamicsError> {
        if self.scale <= 0.0 || self.scaled_val <= 0.0 {
            return Ok(None);
        }
        let log10_power = 2.0 * self.scale.log10() + self.scaled_val.log10();
        let lufs = -0.691 + 10.0 * log10_power;
        if !lufs.is_finite() {
            return Err(EqDynamicsError::NonFiniteOutput);
        }
        Ok(Some(lufs))
    }
}

/// Evaluate the maximum magnitude of the 3 fractional 4x polyphase FIR phases
/// over a 4-sample window `[x0, x1, x2, x3]`, with overflow scaling for huge inputs.
#[inline]
pub(crate) fn eval_polyphase_window(w: [f64; 4]) -> Result<f64, EqDynamicsError> {
    let scale = w[0]
        .abs()
        .max(w[1].abs())
        .max(w[2].abs())
        .max(w[3].abs());
    if scale == 0.0 {
        return Ok(0.0);
    }
    let denom = if scale > 1.0e150 { scale } else { 1.0 };
    let x0 = w[0] / denom;
    let x1 = w[1] / denom;
    let x2 = w[2] / denom;
    let x3 = w[3] / denom;
    let mut peak = 0.0_f64;
    for coeffs in &TRUE_PEAK_PHASES {
        let interp = (coeffs[0] * x0 + coeffs[1] * x1 + coeffs[2] * x2 + coeffs[3] * x3) * denom;
        if !interp.is_finite() {
            return Err(EqDynamicsError::NonFiniteOutput);
        }
        let ia = interp.abs();
        if ia > peak {
            peak = ia;
        }
    }
    Ok(peak)
}

/// Evaluate the 4x polyphase FIR magnitude, saturating to `f64::MAX` when
/// finite extreme inputs (`~f64::MAX`) overshoot past `f64::MAX`.
#[inline]
pub(crate) fn eval_polyphase_window_saturating(w: [f64; 4]) -> f64 {
    let scale = w[0]
        .abs()
        .max(w[1].abs())
        .max(w[2].abs())
        .max(w[3].abs());
    if scale == 0.0 {
        return 0.0;
    }
    let denom = if scale > 1.0e150 { scale } else { 1.0 };
    let x0 = w[0] / denom;
    let x1 = w[1] / denom;
    let x2 = w[2] / denom;
    let x3 = w[3] / denom;
    let mut peak = 0.0_f64;
    for coeffs in &TRUE_PEAK_PHASES {
        let interp = (coeffs[0] * x0 + coeffs[1] * x1 + coeffs[2] * x2 + coeffs[3] * x3) * denom;
        let ia = if interp.is_finite() {
            interp.abs()
        } else {
            f64::MAX
        };
        if ia > peak {
            peak = ia;
        }
    }
    peak
}

/// Measure the exact 4x polyphase true-peak across a multi-channel slice block.
pub fn measure_true_peak(channels: &[&[f64]]) -> Result<f64, EqDynamicsError> {
    if channels.is_empty() {
        return Err(EqDynamicsError::ZeroDimension { field: "channels" });
    }
    let frames = validate_readonly_audio_block(channels.len(), channels)?;
    let mut peak = 0.0_f64;
    for &ch in channels {
        for &s in ch {
            let a = s.abs();
            if a > peak {
                peak = a;
            }
        }
        if frames >= 2 {
            for i in 0..frames {
                let s0 = if i == 0 { 0.0 } else { ch[i - 1] };
                let s1 = ch[i];
                let s2 = if i + 1 < frames { ch[i + 1] } else { 0.0 };
                let s3 = if i + 2 < frames { ch[i + 2] } else { 0.0 };
                let tp = eval_polyphase_window([s0, s1, s2, s3])?;
                if tp > peak {
                    peak = tp;
                }
            }
        }
    }
    Ok(flush_denormal_unchecked(peak))
}
