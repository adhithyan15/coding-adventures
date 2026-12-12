//! Error taxonomy, CWE-20/190/369/400/674/681 validation guards, FTZ denormal
//! flushing, overflow-safe interpolation and energy accumulation, deterministic
//! `SplitMix64` PRNG, and transactional ring-delay lines for
//! `synth-physical-granular` (`SYN03`).

use std::f64::consts::TAU;
use std::fmt;

/// Minimum supported sample rate in Hertz (**CWE-369**).
pub const MIN_SAMPLE_RATE_HZ: f64 = 1.0;

/// Maximum supported sample rate in Hertz (**CWE-400**).
pub const MAX_SAMPLE_RATE_HZ: f64 = 384_000.0;

/// Maximum frames processed in a single `process_block` / `render_block` call (**CWE-400**).
pub const MAX_BLOCK_FRAMES: usize = 65_536;

/// Maximum delay-line allocation for string waveguides (**CWE-400**).
pub const MAX_STRING_DELAY_SAMPLES: usize = 384_000;

/// Strict bridge damping magnitude bound `|g| <= 0.999_999 < 1.0` (**CWE-20**).
pub const MAX_BRIDGE_GAIN: f64 = 0.999_999;

/// Nyquist safety ratio (`freq_hz < 0.495 * sample_rate_hz`) (**CWE-20**).
pub const NYQUIST_GUARD_RATIO: f64 = 0.495;

/// Maximum portamento / *meend* frequency glide duration in milliseconds (**CWE-20 / CWE-400**).
pub const MAX_GLIDE_MS: f64 = 10_000.0;

/// Maximum resonant modes in [`crate::ModalResonator`] (**CWE-400**).
pub const MAX_MODES: usize = 64;

/// Minimum modal decay time in seconds (**CWE-20 / CWE-369**).
pub const MIN_DECAY_SECONDS: f64 = 1.0e-4;

/// Maximum modal decay time in seconds (**CWE-20 / CWE-400**).
pub const MAX_DECAY_SECONDS: f64 = 60.0;

/// Maximum modal excitation amplitude magnitude (**CWE-20**).
pub const MAX_MODE_AMPLITUDE: f64 = 16.0;

/// Maximum simultaneous active grains in [`crate::GranularSynth`] (**CWE-400**).
pub const MAX_GRAINS: usize = 128;

/// Maximum mono source buffer length in [`crate::GranularSynth`] (**CWE-400**).
pub const MAX_SOURCE_SAMPLES: usize = 16_777_216;

/// Minimum grain duration in milliseconds (**CWE-20 / CWE-369**).
pub const MIN_GRAIN_DURATION_MS: f64 = 0.1;

/// Maximum grain duration in milliseconds (**CWE-20 / CWE-400**).
pub const MAX_GRAIN_DURATION_MS: f64 = 10_000.0;

/// Maximum grain trigger density in grains per second (**CWE-400**).
pub const MAX_GRAIN_DENSITY_HZ: f64 = 2_000.0;

/// Minimum grain playback pitch ratio (**CWE-20 / CWE-369**).
pub const MIN_PITCH_RATIO: f64 = 0.0625;

/// Maximum grain playback pitch ratio (**CWE-20**).
pub const MAX_PITCH_RATIO: f64 = 16.0;

/// Maximum grain pitch spray in semitones (**CWE-20**).
pub const MAX_PITCH_SPRAY_SEMITONES: f64 = 24.0;

/// Maximum granular output gain (**CWE-20**).
pub const MAX_GRAIN_GAIN: f64 = 4.0;

/// Maximum string pluck excitation amplitude (**CWE-20**).
pub const MAX_PLUCK_AMPLITUDE: f64 = 16.0;

/// Flush-to-Zero (FTZ) threshold: subnormals and magnitudes below `1.0e-30` flush to `+0.0`.
pub const SUBNORMAL_THRESHOLD: f64 = 1.0e-30;

/// Closed error enum returned by all `synth-physical-granular` APIs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SynthError {
    /// A floating-point input (`NaN` or `±Inf`) was non-finite (**CWE-20**).
    NonFiniteInput { field: &'static str },
    /// A scalar parameter fell outside its valid domain (**CWE-20**).
    OutOfRange { field: &'static str, detail: String },
    /// A divisor parameter (`sample_rate_hz`, `freq_hz`, `decay_seconds`, etc.) was zero (**CWE-369**).
    ZeroDivision { field: &'static str },
    /// A dimension (`modes`, `source`, `max_grains`) was zero (**CWE-20 / CWE-369**).
    ZeroDimension { field: &'static str },
    /// A structural cap (`MAX_MODES`, `MAX_GRAINS`, `MAX_SOURCE_SAMPLES`, `MAX_BLOCK_FRAMES`) was exceeded (**CWE-400**).
    LimitExceeded {
        limit: &'static str,
        actual: usize,
        max: usize,
    },
    /// Checked integer arithmetic overflowed (**CWE-190 / CWE-681**).
    CheckedOverflow { field: &'static str },
    /// Slice counts or buffer lengths did not match expectations.
    ShapeMismatch { detail: String },
    /// Internal DSP computation produced a non-finite value.
    NonFiniteOutput,
}

impl fmt::Display for SynthError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NonFiniteInput { field } => {
                write!(f, "non-finite input (NaN/Inf) for '{field}'")
            }
            Self::OutOfRange { field, detail } => {
                write!(f, "parameter '{field}' out of range: {detail}")
            }
            Self::ZeroDivision { field } => {
                write!(f, "division by zero: '{field}' must be non-zero")
            }
            Self::ZeroDimension { field } => {
                write!(f, "dimension '{field}' must be >= 1")
            }
            Self::LimitExceeded { limit, actual, max } => {
                write!(f, "limit '{limit}' exceeded: {actual} > {max}")
            }
            Self::CheckedOverflow { field } => {
                write!(f, "checked integer overflow while sizing '{field}'")
            }
            Self::ShapeMismatch { detail } => {
                write!(f, "buffer or config shape mismatch: {detail}")
            }
            Self::NonFiniteOutput => {
                write!(f, "internal DSP stage produced a non-finite sample")
            }
        }
    }
}

impl std::error::Error for SynthError {}

/// Flushes IEEE-754 subnormals (`|x| < SUBNORMAL_THRESHOLD`) and `-0.0` to `+0.0`,
/// rejecting `NaN` and `±Inf` with [`SynthError::NonFiniteOutput`].
#[inline]
pub fn flush_denormal(x: f64) -> Result<f64, SynthError> {
    if !x.is_finite() {
        return Err(SynthError::NonFiniteOutput);
    }
    if x.abs() < SUBNORMAL_THRESHOLD {
        Ok(0.0)
    } else {
        Ok(x)
    }
}

/// Flushes stored filter/decay coefficients so no IEEE-754 subnormals (`0 < |c| < 1e-30`)
/// or `-0.0` are ever retained (**CWE-20**).
#[inline]
pub(crate) fn flush_coeff(c: f64) -> f64 {
    if c.abs() < SUBNORMAL_THRESHOLD {
        0.0
    } else {
        c
    }
}

/// Validates a finite floating-point scalar (**CWE-20**).
#[inline]
pub fn validate_finite(field: &'static str, value: f64) -> Result<f64, SynthError> {
    if value.is_finite() {
        Ok(value)
    } else {
        Err(SynthError::NonFiniteInput { field })
    }
}

/// Validates a closed finite range `[min, max]` (**CWE-20**).
#[inline]
pub fn validate_range(
    field: &'static str,
    value: f64,
    min: f64,
    max: f64,
) -> Result<f64, SynthError> {
    validate_finite(field, value)?;
    if value < min || value > max {
        return Err(SynthError::OutOfRange {
            field,
            detail: format!("{value} not in [{min}, {max}]"),
        });
    }
    Ok(value)
}

/// Validates `sample_rate_hz` in `[MIN_SAMPLE_RATE_HZ, MAX_SAMPLE_RATE_HZ]` (**CWE-20 / CWE-369 / CWE-400**).
#[inline]
pub fn validate_sample_rate(sample_rate_hz: f64) -> Result<f64, SynthError> {
    validate_finite("sample_rate_hz", sample_rate_hz)?;
    if sample_rate_hz == 0.0 {
        return Err(SynthError::ZeroDivision {
            field: "sample_rate_hz",
        });
    }
    if !(MIN_SAMPLE_RATE_HZ..=MAX_SAMPLE_RATE_HZ).contains(&sample_rate_hz) {
        return Err(SynthError::OutOfRange {
            field: "sample_rate_hz",
            detail: format!(
                "{sample_rate_hz} not in [{MIN_SAMPLE_RATE_HZ}, {MAX_SAMPLE_RATE_HZ}]"
            ),
        });
    }
    Ok(sample_rate_hz)
}

/// Validates a positive non-zero value inside `[min, max]` (**CWE-20 / CWE-369**).
#[inline]
pub fn validate_positive_bounded(
    field: &'static str,
    value: f64,
    min: f64,
    max: f64,
) -> Result<f64, SynthError> {
    validate_finite(field, value)?;
    if value == 0.0 {
        return Err(SynthError::ZeroDivision { field });
    }
    if value < min || value > max {
        return Err(SynthError::OutOfRange {
            field,
            detail: format!("{value} not in [{min}, {max}]"),
        });
    }
    Ok(value)
}

/// Validates a frequency strictly inside `[min_hz, NYQUIST_GUARD_RATIO * sample_rate_hz)` (**CWE-20 / CWE-369**).
#[inline]
pub fn validate_nyquist_freq(
    field: &'static str,
    freq_hz: f64,
    sample_rate_hz: f64,
    min_hz: f64,
) -> Result<f64, SynthError> {
    validate_finite(field, freq_hz)?;
    if freq_hz == 0.0 {
        return Err(SynthError::ZeroDivision { field });
    }
    let max_hz = NYQUIST_GUARD_RATIO * sample_rate_hz;
    if freq_hz < min_hz || freq_hz >= max_hz {
        return Err(SynthError::OutOfRange {
            field,
            detail: format!("{freq_hz} must be in [{min_hz}, {max_hz})"),
        });
    }
    Ok(freq_hz)
}

/// Validates bridge damping gain strictly inside `|g| < 1.0` (`[-MAX_BRIDGE_GAIN, MAX_BRIDGE_GAIN]`) (**CWE-20**).
#[inline]
pub fn validate_bridge_gain(field: &'static str, gain: f64) -> Result<f64, SynthError> {
    validate_range(field, gain, -MAX_BRIDGE_GAIN, MAX_BRIDGE_GAIN)?;
    Ok(flush_coeff(gain))
}

/// Validates every sample in an input slice is finite (**CWE-20**).
pub(crate) fn validate_slice_finite(field: &'static str, slice: &[f64]) -> Result<(), SynthError> {
    for &s in slice {
        if !s.is_finite() {
            return Err(SynthError::NonFiniteInput { field });
        }
    }
    Ok(())
}

/// Validates block frame length `<= MAX_BLOCK_FRAMES` (**CWE-400**).
#[inline]
pub(crate) fn validate_block_frames(frames: usize) -> Result<usize, SynthError> {
    if frames > MAX_BLOCK_FRAMES {
        return Err(SynthError::LimitExceeded {
            limit: "MAX_BLOCK_FRAMES",
            actual: frames,
            max: MAX_BLOCK_FRAMES,
        });
    }
    Ok(frames)
}

/// Converts a non-negative bounded duration in milliseconds to an integer sample count
/// using checked arithmetic (**CWE-190 / CWE-681**).
pub fn ms_to_samples_checked(
    field: &'static str,
    ms: f64,
    sample_rate_hz: f64,
    max_samples: usize,
) -> Result<usize, SynthError> {
    validate_finite(field, ms)?;
    validate_sample_rate(sample_rate_hz)?;
    if ms < 0.0 {
        return Err(SynthError::OutOfRange {
            field,
            detail: format!("{ms} must be >= 0.0"),
        });
    }
    let raw = ((ms * 0.001) * sample_rate_hz).round();
    if !raw.is_finite() || raw > (usize::MAX as f64) {
        return Err(SynthError::CheckedOverflow { field });
    }
    let count = raw as usize;
    if count > max_samples {
        return Err(SynthError::LimitExceeded {
            limit: field,
            actual: count,
            max: max_samples,
        });
    }
    Ok(count)
}

/// Computes 1-pole lowpass pole `a = exp(-2 * pi * cutoff_hz / sample_rate_hz)`
/// clamped to `[0.0, 0.999_999]` with FTZ coefficient flushing.
#[inline]
pub(crate) fn lowpass_pole_from_hz(cutoff_hz: f64, sample_rate_hz: f64) -> f64 {
    let a = (-TAU * cutoff_hz / sample_rate_hz).exp().clamp(0.0, MAX_BRIDGE_GAIN);
    flush_coeff(a)
}

/// Overflow-safe convex linear interpolation `(1.0 - t) * a + t * b` for `t in [0.0, 1.0]` (**CWE-681**).
#[inline]
pub(crate) fn convex_mix(a: f64, b: f64, t: f64) -> Result<f64, SynthError> {
    if !a.is_finite() || !b.is_finite() || !t.is_finite() {
        return Err(SynthError::NonFiniteOutput);
    }
    if t <= 0.0 {
        return flush_denormal(a);
    }
    if t >= 1.0 {
        return flush_denormal(b);
    }
    let max_abs = a.abs().max(b.abs());
    let mixed = if max_abs > 1.0e300 {
        let half = (1.0 - t) * (a * 0.5) + t * (b * 0.5);
        let limit = f64::MAX * 0.5;
        if half >= limit {
            f64::MAX
        } else if half <= -limit {
            -f64::MAX
        } else {
            half * 2.0
        }
    } else {
        (1.0 - t) * a + t * b
    };
    flush_denormal(mixed)
}

/// Overflow-safe 4-point cubic Hermite interpolation over `[ym1, y0, y1, y2]` at `t in [0.0, 1.0)` (**CWE-681**).
#[inline]
pub(crate) fn hermite_interp(
    ym1: f64,
    y0: f64,
    y1: f64,
    y2: f64,
    t: f64,
) -> Result<f64, SynthError> {
    if !ym1.is_finite() || !y0.is_finite() || !y1.is_finite() || !y2.is_finite() || !t.is_finite()
    {
        return Err(SynthError::NonFiniteOutput);
    }
    let one_m_t = 1.0 - t;
    let t2 = t * t;
    let t3 = t2 * t;
    let w_m1 = -0.5 * t * one_m_t * one_m_t;
    let w_0 = 1.0 - 2.5 * t2 + 1.5 * t3;
    let w_1 = 0.5 * t + 2.0 * t2 - 1.5 * t3;
    let w_2 = -0.5 * t2 * one_m_t;

    eval_4tap_scaled(ym1, y0, y1, y2, w_m1, w_0, w_1, w_2)
}

/// Overflow-safe 4-point centered cubic Lagrange interpolation over `[ym1, y0, y1, y2]`
/// at fractional offset `mu in [0.0, 1.0)` between `y0` and `y1` (**CWE-681**).
#[inline]
pub(crate) fn lagrange_cubic_interp(
    ym1: f64,
    y0: f64,
    y1: f64,
    y2: f64,
    mu: f64,
) -> Result<f64, SynthError> {
    if !ym1.is_finite() || !y0.is_finite() || !y1.is_finite() || !y2.is_finite() || !mu.is_finite()
    {
        return Err(SynthError::NonFiniteOutput);
    }
    let m_m1 = mu - 1.0;
    let m_m2 = mu - 2.0;
    let m_p1 = mu + 1.0;
    let w_m1 = (-mu * m_m1 * m_m2) / 6.0;
    let w_0 = (m_p1 * m_m1 * m_m2) * 0.5;
    let w_1 = (-m_p1 * mu * m_m2) * 0.5;
    let w_2 = (m_p1 * mu * m_m1) / 6.0;

    eval_4tap_scaled(ym1, y0, y1, y2, w_m1, w_0, w_1, w_2)
}

#[inline]
#[allow(clippy::too_many_arguments)]
fn eval_4tap_scaled(
    ym1: f64,
    y0: f64,
    y1: f64,
    y2: f64,
    w_m1: f64,
    w_0: f64,
    w_1: f64,
    w_2: f64,
) -> Result<f64, SynthError> {
    let max_abs = ym1.abs().max(y0.abs()).max(y1.abs()).max(y2.abs());
    let val = if max_abs > 1.0e290 {
        let scaled =
            w_m1 * (ym1 * 0.25) + w_0 * (y0 * 0.25) + w_1 * (y1 * 0.25) + w_2 * (y2 * 0.25);
        let limit = f64::MAX * 0.25;
        if scaled >= limit {
            f64::MAX
        } else if scaled <= -limit {
            -f64::MAX
        } else {
            scaled * 4.0
        }
    } else {
        w_m1 * ym1 + w_0 * y0 + w_1 * y1 + w_2 * y2
    };
    flush_denormal(val)
}

/// Overflow-safe scaled accumulator for sum of weighted squares `sum w_i * x_i^2`.
///
/// Prevents intermediate `x * x` overflow on extreme finite samples (`1e155..=f64::MAX`)
/// and saturates cleanly to `f64::MAX` / flushes `< SUBNORMAL_THRESHOLD` to `+0.0`.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct ScaledSqAccum {
    scale: f64,
    scaled_sum: f64,
}

impl ScaledSqAccum {
    #[inline]
    pub(crate) fn add_weighted_sq(&mut self, weight: f64, val: f64) {
        if weight <= 0.0 || !val.is_finite() {
            return;
        }
        let abs = val.abs();
        if abs == 0.0 {
            return;
        }
        if self.scale == 0.0 {
            self.scale = abs;
            self.scaled_sum = weight;
        } else if abs <= self.scale {
            let ratio = abs / self.scale;
            self.scaled_sum += weight * ratio * ratio;
        } else {
            let ratio = self.scale / abs;
            self.scaled_sum = self.scaled_sum * ratio * ratio + weight;
            self.scale = abs;
        }
    }

    #[inline]
    pub(crate) fn finish(self) -> f64 {
        if self.scale == 0.0 || self.scaled_sum <= 0.0 {
            return 0.0;
        }
        // Compute `scale^2 * scaled_sum` without overflowing `scale^2` prematurely when `scaled_sum < 1`.
        let half_prod = self.scale * self.scaled_sum;
        let total = if half_prod.is_finite() {
            let prod = self.scale * half_prod;
            if prod.is_finite() {
                prod
            } else {
                f64::MAX
            }
        } else {
            f64::MAX
        };
        if total < SUBNORMAL_THRESHOLD {
            0.0
        } else {
            total
        }
    }
}

/// Deterministic 64-bit SplitMix64 PRNG (zero external deps, bit-exact across platforms).
#[derive(Debug, Clone)]
pub(crate) struct SplitMix64 {
    state: u64,
}

impl SplitMix64 {
    #[inline]
    pub(crate) fn new(seed: u64) -> Self {
        Self { state: seed }
    }

    #[inline]
    pub(crate) fn next_u64(&mut self) -> u64 {
        self.state = self.state.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.state;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    /// Uniform `f64` in `[0.0, 1.0)`.
    #[inline]
    pub(crate) fn next_unit(&mut self) -> f64 {
        ((self.next_u64() >> 11) as f64) / ((1u64 << 53) as f64)
    }

    /// Uniform `f64` in `[-1.0, 1.0)`.
    #[inline]
    pub(crate) fn next_bipolar(&mut self) -> f64 {
        self.next_unit() * 2.0 - 1.0
    }
}

/// Bounded ring delay line with checked sizing and transactional staging support.
#[derive(Debug, Clone)]
pub(crate) struct RingDelayLine {
    buf: Vec<f64>,
    write_idx: usize,
    max_delay_samples: usize,
}

impl RingDelayLine {
    pub(crate) fn new(max_delay_samples: usize) -> Result<Self, SynthError> {
        if max_delay_samples > MAX_STRING_DELAY_SAMPLES {
            return Err(SynthError::LimitExceeded {
                limit: "MAX_STRING_DELAY_SAMPLES",
                actual: max_delay_samples,
                max: MAX_STRING_DELAY_SAMPLES,
            });
        }
        let alloc_len = max_delay_samples
            .checked_add(8)
            .ok_or(SynthError::CheckedOverflow {
                field: "delay_line_len",
            })?;
        Ok(Self {
            buf: vec![0.0; alloc_len],
            write_idx: 0,
            max_delay_samples,
        })
    }

    #[inline]
    pub(crate) fn max_delay_samples(&self) -> usize {
        self.max_delay_samples
    }

    pub(crate) fn reset(&mut self) {
        self.buf.fill(0.0);
        self.write_idx = 0;
    }

    #[inline]
    pub(crate) fn push(&mut self, sample: f64) {
        let len = self.buf.len();
        self.buf[self.write_idx] = flush_coeff(sample);
        self.write_idx = (self.write_idx + 1) % len;
    }

    #[inline]
    pub(crate) fn read_int(&self, delay_samples: usize) -> f64 {
        if delay_samples == 0 {
            return 0.0;
        }
        let len = self.buf.len();
        let d = delay_samples.min(self.max_delay_samples + 4);
        let idx = (self.write_idx + len - (d % len)) % len;
        self.buf[idx]
    }

    pub(crate) fn accumulate_energy(&self, active_window: usize, accum: &mut ScaledSqAccum) {
        let count = active_window.min(self.max_delay_samples);
        for d in 1..=count {
            accum.add_weighted_sq(1.0, self.read_int(d));
        }
    }

    pub(crate) fn commit(&mut self, staged: Vec<f64>) {
        for s in staged {
            self.push(s);
        }
    }
}

/// Staged write view over [`RingDelayLine`] ensuring transactional rollback on error.
pub(crate) struct StagedDelayView<'a> {
    base: &'a RingDelayLine,
    staged: Vec<f64>,
}

impl<'a> StagedDelayView<'a> {
    pub(crate) fn new(base: &'a RingDelayLine, expected_frames: usize) -> Self {
        Self {
            base,
            staged: Vec::with_capacity(expected_frames),
        }
    }

    #[inline]
    pub(crate) fn read_int(&self, delay_samples: usize) -> f64 {
        if delay_samples == 0 {
            return 0.0;
        }
        let n = self.staged.len();
        if delay_samples <= n {
            self.staged[n - delay_samples]
        } else {
            self.base.read_int(delay_samples - n)
        }
    }

    pub(crate) fn read_lagrange_cubic(&self, delay_samples: f64) -> Result<f64, SynthError> {
        let max_d = self.base.max_delay_samples as f64;
        let d = delay_samples.clamp(1.0, max_d);
        if d < 2.0 {
            let y0 = self.read_int(1);
            let y1 = self.read_int(2);
            return convex_mix(y0, y1, d - 1.0);
        }
        let int_d = d.floor() as usize;
        let mu = d - (int_d as f64);
        if mu == 0.0 {
            return flush_denormal(self.read_int(int_d));
        }
        let ym1 = self.read_int(int_d - 1);
        let y0 = self.read_int(int_d);
        let y1 = self.read_int(int_d + 1);
        let y2 = self.read_int(int_d + 2);
        lagrange_cubic_interp(ym1, y0, y1, y2, mu)
    }

    #[inline]
    pub(crate) fn push(&mut self, sample: f64) -> Result<(), SynthError> {
        let clean = flush_denormal(sample)?;
        self.staged.push(clean);
        Ok(())
    }

    pub(crate) fn into_staged(self) -> Vec<f64> {
        self.staged
    }
}
