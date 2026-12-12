//! Error taxonomy, CWE-20/190/369/400/674/681 guards, FTZ denormal flushing,
//! overflow-safe interpolation/mixing, and staged transactional ring-delay lines
//! for `daw-time-fx` (`DAW06`).

use std::f64::consts::TAU;
use std::fmt;

/// Minimum supported sample rate in Hertz (**CWE-369**).
pub const MIN_SAMPLE_RATE_HZ: f64 = 1.0;

/// Maximum supported sample rate in Hertz (**CWE-400**).
pub const MAX_SAMPLE_RATE_HZ: f64 = 384_000.0;

/// Maximum supported audio channels per processor (**CWE-400**).
pub const MAX_CHANNELS: usize = 16;

/// Maximum frames processed in a single `process_block` call (**CWE-400**).
pub const MAX_BLOCK_FRAMES: usize = 65_536;

/// Maximum tape delay duration in seconds (**CWE-400**).
pub const MAX_DELAY_SECONDS: f64 = 10.0;

/// Maximum feedback magnitude (`|g| <= 0.995`) ensuring BIBO stability & decay (**CWE-20**).
pub const MAX_FEEDBACK: f64 = 0.995;

/// Maximum number of chorus voices (**CWE-400**).
pub const MAX_VOICES: usize = 8;

/// Maximum number of cascaded 1st-order all-pass stages in `Phaser` (**CWE-400**).
pub const MAX_STAGES: usize = 16;

/// Fixed number of channels in the unitary FDN reverb tank (**CWE-400**).
pub const FDN_CHANNELS: usize = 8;

/// Nyquist safety ratio (`freq_hz < 0.495 * sample_rate_hz`) (**CWE-20**).
pub const NYQUIST_GUARD_RATIO: f64 = 0.495;

/// Maximum LFO modulation rate in Hertz (**CWE-20**).
pub const MAX_LFO_RATE_HZ: f64 = 20.0;

/// Maximum delay modulation depth in milliseconds (**CWE-400**).
pub const MAX_MOD_DEPTH_MS: f64 = 50.0;

/// Maximum base delay in milliseconds for `Chorus` (**CWE-400**).
pub const MAX_CHORUS_BASE_DELAY_MS: f64 = 50.0;

/// Maximum center delay in milliseconds for `ThroughZeroFlanger` (**CWE-400**).
pub const MAX_FLANGER_DELAY_MS: f64 = 50.0;

/// Minimum FDN RT60 decay time in seconds (**CWE-20 / CWE-369**).
pub const MIN_RT60_SECONDS: f64 = 0.05;

/// Maximum FDN RT60 decay time in seconds (**CWE-20 / CWE-400**).
pub const MAX_RT60_SECONDS: f64 = 30.0;

/// Minimum FDN room size multiplier (**CWE-20**).
pub const MIN_ROOM_SIZE: f64 = 0.1;

/// Maximum FDN room size multiplier (**CWE-400**).
pub const MAX_ROOM_SIZE: f64 = 2.0;

/// Maximum FDN pre-delay in milliseconds (**CWE-400**).
pub const MAX_PRE_DELAY_MS: f64 = 250.0;

/// Maximum tape saturation drive parameter (**CWE-20**).
pub const MAX_DRIVE: f64 = 10.0;

/// Flush-to-Zero (FTZ) threshold: subnormals and magnitudes below `1.0e-30` flush to `+0.0`.
pub const SUBNORMAL_THRESHOLD: f64 = 1.0e-30;

/// Closed error enum returned by all `daw-time-fx` APIs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TimeFxError {
    /// A floating-point input (`NaN` or `±Inf`) was non-finite (**CWE-20**).
    NonFiniteInput { field: &'static str },
    /// A scalar parameter fell outside its valid domain (**CWE-20**).
    OutOfRange { field: &'static str, detail: String },
    /// A divisor parameter (`sample_rate_hz`, `rt60_seconds`, `freq_hz`) was zero (**CWE-369**).
    ZeroDivision { field: &'static str },
    /// A dimension (`channels`, `voices`, `stages`) was zero (**CWE-20 / CWE-369**).
    ZeroDimension { field: &'static str },
    /// A structural cap (`MAX_CHANNELS`, `MAX_VOICES`, `MAX_STAGES`, `MAX_BLOCK_FRAMES`) was exceeded (**CWE-400**).
    LimitExceeded {
        limit: &'static str,
        actual: usize,
        max: usize,
    },
    /// Checked integer arithmetic overflowed (**CWE-190 / CWE-681**).
    CheckedOverflow { field: &'static str },
    /// Audio buffer slice counts or frame lengths did not match expectations.
    ShapeMismatch { detail: String },
    /// Internal DSP computation produced a non-finite value.
    NonFiniteOutput,
}

impl fmt::Display for TimeFxError {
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

impl std::error::Error for TimeFxError {}

/// Flushes IEEE-754 subnormals (`|x| < SUBNORMAL_THRESHOLD`) and `-0.0` to `+0.0`,
/// rejecting `NaN` and `±Inf` with [`TimeFxError::NonFiniteOutput`].
#[inline]
pub fn flush_denormal(x: f64) -> Result<f64, TimeFxError> {
    if !x.is_finite() {
        return Err(TimeFxError::NonFiniteOutput);
    }
    if x.abs() < SUBNORMAL_THRESHOLD {
        Ok(0.0)
    } else {
        Ok(x)
    }
}

/// Validates a finite floating-point scalar (**CWE-20**).
#[inline]
pub fn validate_finite(field: &'static str, value: f64) -> Result<f64, TimeFxError> {
    if value.is_finite() {
        Ok(value)
    } else {
        Err(TimeFxError::NonFiniteInput { field })
    }
}

/// Validates a closed finite range `[min, max]` (**CWE-20**).
#[inline]
pub fn validate_range(
    field: &'static str,
    value: f64,
    min: f64,
    max: f64,
) -> Result<f64, TimeFxError> {
    validate_finite(field, value)?;
    if value < min || value > max {
        return Err(TimeFxError::OutOfRange {
            field,
            detail: format!("{value} not in [{min}, {max}]"),
        });
    }
    Ok(value)
}

/// Validates `sample_rate_hz` in `[MIN_SAMPLE_RATE_HZ, MAX_SAMPLE_RATE_HZ]` (**CWE-20 / CWE-369 / CWE-400**).
#[inline]
pub fn validate_sample_rate(sample_rate_hz: f64) -> Result<f64, TimeFxError> {
    validate_finite("sample_rate_hz", sample_rate_hz)?;
    if sample_rate_hz == 0.0 {
        return Err(TimeFxError::ZeroDivision {
            field: "sample_rate_hz",
        });
    }
    if !(MIN_SAMPLE_RATE_HZ..=MAX_SAMPLE_RATE_HZ).contains(&sample_rate_hz) {
        return Err(TimeFxError::OutOfRange {
            field: "sample_rate_hz",
            detail: format!(
                "{sample_rate_hz} not in [{MIN_SAMPLE_RATE_HZ}, {MAX_SAMPLE_RATE_HZ}]"
            ),
        });
    }
    Ok(sample_rate_hz)
}

/// Validates channel count in `1..=MAX_CHANNELS` (**CWE-20 / CWE-400**).
#[inline]
pub fn validate_channels(channels: usize) -> Result<usize, TimeFxError> {
    if channels == 0 {
        return Err(TimeFxError::ZeroDimension { field: "channels" });
    }
    if channels > MAX_CHANNELS {
        return Err(TimeFxError::LimitExceeded {
            limit: "MAX_CHANNELS",
            actual: channels,
            max: MAX_CHANNELS,
        });
    }
    Ok(channels)
}

/// Validates feedback `g` in `[-MAX_FEEDBACK, MAX_FEEDBACK]` (`|g| <= 0.995`) (**CWE-20**).
#[inline]
pub fn validate_feedback(field: &'static str, feedback: f64) -> Result<f64, TimeFxError> {
    validate_range(field, feedback, -MAX_FEEDBACK, MAX_FEEDBACK)
}

/// Validates a cutoff/filter frequency strictly inside
/// `[max(1e-4, 1e-6 * sample_rate_hz), NYQUIST_GUARD_RATIO * sample_rate_hz)` (**CWE-20 / CWE-369**).
#[inline]
pub fn validate_nyquist_freq(
    field: &'static str,
    freq_hz: f64,
    sample_rate_hz: f64,
) -> Result<f64, TimeFxError> {
    validate_finite(field, freq_hz)?;
    if freq_hz == 0.0 {
        return Err(TimeFxError::ZeroDivision { field });
    }
    let min_hz = (1.0e-6 * sample_rate_hz).max(1.0e-4);
    let max_hz = NYQUIST_GUARD_RATIO * sample_rate_hz;
    if freq_hz < min_hz || freq_hz >= max_hz {
        return Err(TimeFxError::OutOfRange {
            field,
            detail: format!("{freq_hz} must be in [{min_hz}, {max_hz})"),
        });
    }
    Ok(freq_hz)
}

/// Validates a positive non-zero value inside `(0.0, max]` (**CWE-369**).
#[inline]
pub fn validate_positive_bounded(
    field: &'static str,
    value: f64,
    min: f64,
    max: f64,
) -> Result<f64, TimeFxError> {
    validate_finite(field, value)?;
    if value == 0.0 {
        return Err(TimeFxError::ZeroDivision { field });
    }
    if value < min || value > max {
        return Err(TimeFxError::OutOfRange {
            field,
            detail: format!("{value} not in [{min}, {max}]"),
        });
    }
    Ok(value)
}

/// Converts a bounded duration in seconds to an integer sample count using checked
/// floating-point and integer arithmetic (**CWE-190 / CWE-681**).
pub fn seconds_to_samples_checked(
    field: &'static str,
    seconds: f64,
    sample_rate_hz: f64,
) -> Result<usize, TimeFxError> {
    validate_finite(field, seconds)?;
    validate_sample_rate(sample_rate_hz)?;
    if seconds < 0.0 {
        return Err(TimeFxError::OutOfRange {
            field,
            detail: format!("{seconds} must be >= 0.0"),
        });
    }
    let raw = (seconds * sample_rate_hz).ceil();
    if !raw.is_finite() || raw > (usize::MAX as f64) {
        return Err(TimeFxError::CheckedOverflow { field });
    }
    let count = raw as usize;
    let max_allowed = (MAX_DELAY_SECONDS * MAX_SAMPLE_RATE_HZ).ceil() as usize;
    if count > max_allowed {
        return Err(TimeFxError::LimitExceeded {
            limit: "MAX_DELAY_SAMPLES",
            actual: count,
            max: max_allowed,
        });
    }
    Ok(count)
}

/// Validates mutable channel slices and all input samples upfront so `process_block`
/// fails atomically without modifying caller buffers or processor state (**CWE-20 / CWE-400**).
pub(crate) fn validate_block_mutable(
    channels: &[&mut [f64]],
    expected_channels: usize,
) -> Result<usize, TimeFxError> {
    if channels.len() != expected_channels {
        return Err(TimeFxError::ShapeMismatch {
            detail: format!(
                "expected {expected_channels} channels, got {}",
                channels.len()
            ),
        });
    }
    let frames = channels[0].len();
    if frames > MAX_BLOCK_FRAMES {
        return Err(TimeFxError::LimitExceeded {
            limit: "MAX_BLOCK_FRAMES",
            actual: frames,
            max: MAX_BLOCK_FRAMES,
        });
    }
    for (idx, ch) in channels.iter().enumerate() {
        if ch.len() != frames {
            return Err(TimeFxError::ShapeMismatch {
                detail: format!("channel {idx} has {} frames, expected {frames}", ch.len()),
            });
        }
        for &s in ch.iter() {
            if !s.is_finite() {
                return Err(TimeFxError::NonFiniteInput { field: "sample" });
            }
        }
    }
    Ok(frames)
}

/// Overflow-safe convex combination `(1.0 - t) * a + t * b` for `t in [0.0, 1.0]` (**CWE-681**).
///
/// Guarantees finite output for all finite `a, b` (including `-f64::MAX`, `f64::MAX`).
#[inline]
pub(crate) fn convex_mix(a: f64, b: f64, t: f64) -> Result<f64, TimeFxError> {
    if !a.is_finite() || !b.is_finite() || !t.is_finite() {
        return Err(TimeFxError::NonFiniteOutput);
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

/// 4-point cubic Hermite interpolation over `[ym1, y0, y1, y2]` at fractional `t in [0.0, 1.0)`.
///
/// Uses `0.25` pre-scaling when magnitudes exceed `1.0e290` so extreme finite inputs
/// never overflow to `NaN`/`+Inf` (**CWE-681**).
#[inline]
pub(crate) fn hermite_interp(
    ym1: f64,
    y0: f64,
    y1: f64,
    y2: f64,
    t: f64,
) -> Result<f64, TimeFxError> {
    if !ym1.is_finite() || !y0.is_finite() || !y1.is_finite() || !y2.is_finite() || !t.is_finite() {
        return Err(TimeFxError::NonFiniteOutput);
    }
    let one_m_t = 1.0 - t;
    let t2 = t * t;
    let t3 = t2 * t;
    let w_m1 = -0.5 * t * one_m_t * one_m_t;
    let w_0 = 1.0 - 2.5 * t2 + 1.5 * t3;
    let w_1 = 0.5 * t + 2.0 * t2 - 1.5 * t3;
    let w_2 = -0.5 * t2 * one_m_t;

    let max_abs = ym1.abs().max(y0.abs()).max(y1.abs()).max(y2.abs());
    let val = if max_abs > 1.0e290 {
        let scaled = w_m1 * (ym1 * 0.25) + w_0 * (y0 * 0.25) + w_1 * (y1 * 0.25) + w_2 * (y2 * 0.25);
        let max_scaled = f64::MAX * 0.25;
        if scaled >= max_scaled {
            f64::MAX
        } else if scaled <= -max_scaled {
            -f64::MAX
        } else {
            scaled * 4.0
        }
    } else {
        w_m1 * ym1 + w_0 * y0 + w_1 * y1 + w_2 * y2
    };
    flush_denormal(val)
}

/// Computes 1-pole lowpass feedback pole `alpha = exp(-2 * pi * cutoff_hz / sample_rate_hz)`.
#[inline]
pub(crate) fn lowpass_pole(cutoff_hz: f64, sample_rate_hz: f64) -> f64 {
    (-TAU * cutoff_hz / sample_rate_hz).exp()
}

/// Advances LFO phase in `[0, TAU)` without precision drift.
#[inline]
pub(crate) fn advance_phase(phase: f64, rate_hz: f64, sample_rate_hz: f64) -> f64 {
    if rate_hz <= 0.0 {
        return phase;
    }
    let inc = TAU * rate_hz / sample_rate_hz;
    let next = phase + inc;
    if next >= TAU {
        next.rem_euclid(TAU)
    } else {
        next
    }
}

/// Fixed-capacity ring-buffer delay line supporting non-mutating staged block reads.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct RingDelayLine {
    pub(crate) buf: Vec<f64>,
    pub(crate) write_idx: usize,
    pub(crate) max_delay_samples: usize,
}

impl RingDelayLine {
    /// Allocates a zero-initialized ring delay line for up to `max_delay_samples` (**CWE-190 / CWE-400**).
    pub(crate) fn new(max_delay_samples: usize) -> Result<Self, TimeFxError> {
        let cap = max_delay_samples
            .checked_add(8)
            .ok_or(TimeFxError::CheckedOverflow {
                field: "delay_buffer_capacity",
            })?;
        Ok(Self {
            buf: vec![0.0; cap],
            write_idx: 0,
            max_delay_samples,
        })
    }

    /// Resets the delay line state to zero.
    pub(crate) fn reset(&mut self) {
        self.buf.fill(0.0);
        self.write_idx = 0;
    }

    /// Creates a non-mutating staged view for transactional block execution.
    pub(crate) fn staged_view(&self, frames: usize) -> StagedDelayView<'_> {
        StagedDelayView {
            base: self,
            staged: Vec::with_capacity(frames),
        }
    }

    /// Commits staged writes into the underlying ring buffer after full block validation.
    pub(crate) fn commit_staged(&mut self, staged: &[f64]) {
        let cap = self.buf.len();
        if staged.len() >= cap {
            let tail = &staged[staged.len() - cap..];
            self.buf.copy_from_slice(tail);
            self.write_idx = 0;
        } else {
            for &s in staged {
                self.buf[self.write_idx] = s;
                self.write_idx = (self.write_idx + 1) % cap;
            }
        }
    }

    /// Computes total squared energy across the most recent `active_len` delay slots.
    pub(crate) fn active_energy_sq(&self, active_len: usize) -> f64 {
        let cap = self.buf.len();
        let len = active_len.min(cap);
        let mut sum = 0.0;
        for back in 1..=len {
            let idx = (self.write_idx + cap - back) % cap;
            let s = self.buf[idx];
            sum += s * s;
        }
        sum
    }
}

/// Clamps non-finite energy totals to `f64::MAX` and flushes sub-FTZ totals
/// (`< SUBNORMAL_THRESHOLD` or `-0.0`) to `+0.0`.
#[inline]
pub(crate) fn finalize_energy_sq(total: f64) -> f64 {
    if !total.is_finite() {
        f64::MAX
    } else if total < SUBNORMAL_THRESHOLD {
        0.0
    } else {
        total
    }
}

/// Read-only view over a [`RingDelayLine`] plus a staged per-block write vector.
///
/// Guarantees that `RingDelayLine` is never modified until the entire block succeeds.
pub(crate) struct StagedDelayView<'a> {
    base: &'a RingDelayLine,
    pub(crate) staged: Vec<f64>,
}

impl<'a> StagedDelayView<'a> {
    /// Reads the sample written `k` steps ago (`k >= 1`).
    #[inline]
    pub(crate) fn read_int(&self, k: usize) -> f64 {
        let step = self.staged.len();
        if k <= step {
            self.staged[step - k]
        } else {
            let cap = self.base.buf.len();
            let back = k - step;
            let idx = (self.base.write_idx + cap - (back % cap)) % cap;
            self.base.buf[idx]
        }
    }

    /// Reads fractional delay `delay_samples >= 0.0` with cubic Hermite interpolation for
    /// `delay >= 2.0`, linear interpolation for `[1.0, 2.0)`, and optional zero-delay
    /// feedforward interpolation against `current_input` for `[0.0, 1.0)`.
    pub(crate) fn read_fractional(
        &self,
        delay_samples: f64,
        current_input: Option<f64>,
    ) -> Result<f64, TimeFxError> {
        let max_d = self.base.max_delay_samples as f64;
        let d = delay_samples.clamp(0.0, max_d);
        if d < 1.0 {
            let y1 = self.read_int(1);
            return match current_input {
                Some(x0) => convex_mix(x0, y1, d),
                None => flush_denormal(y1),
            };
        }
        if d < 2.0 {
            let y0 = self.read_int(1);
            let y1 = self.read_int(2);
            return convex_mix(y0, y1, d - 1.0);
        }
        let int_d = d.floor() as usize;
        let frac = d - (int_d as f64);
        if frac == 0.0 {
            return flush_denormal(self.read_int(int_d));
        }
        let ym1 = self.read_int(int_d - 1);
        let y0 = self.read_int(int_d);
        let y1 = self.read_int(int_d + 1);
        let y2 = self.read_int(int_d + 2);
        hermite_interp(ym1, y0, y1, y2, frac)
    }

    /// Pushes a newly computed finite sample into the staged write log.
    #[inline]
    pub(crate) fn push(&mut self, sample: f64) -> Result<(), TimeFxError> {
        let clean = flush_denormal(sample)?;
        self.staged.push(clean);
        Ok(())
    }
}
