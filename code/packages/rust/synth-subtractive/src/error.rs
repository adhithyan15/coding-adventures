//! Error taxonomy, CWE-20/190/369/400/674/681 validation guards, FTZ denormal
//! flushing, overflow-safe nonlinearities, and deterministic `SplitMix64` PRNG for
//! `synth-subtractive` (`SYN01`).
//!
//! # Security Architecture
//!
//! Every public constructor, parameter setter, MIDI event handler, and block
//! rendering entry point enforces fail-closed bounds before allocating or
//! mutating observable state:
//!
//! - **CWE-20 (Improper Input Validation)**: All `f64` inputs are verified with
//!   `.is_finite()`; out-of-range cutoffs, resonances, PWM duty cycles, pitch
//!   bends, MIDI channels, and MIDI notes return [`SynthError`].
//! - **CWE-190 / CWE-681 (Overflow & Extreme Finite Math)**: Integer sizing uses
//!   checked arithmetic; extreme finite samples (`±f64::MAX`) are handled with
//!   overflow-safe [`safe_tanh`] and [`convex_mix`] without spurious `NaN`/`±Inf`.
//! - **CWE-369 (Divide by Zero)**: Sample rate `<= 0.0`, oscillator frequency
//!   `<= 0.0`, filter drive `<= 0.0`, and zero counts are rejected before
//!   division.
//! - **CWE-400 (Resource Exhaustion)**: Allocation is capped by
//!   [`MAX_VOICES`], [`MAX_UNISON`], [`MAX_BLOCK_FRAMES`], and
//!   [`MAX_SAMPLE_RATE_HZ`].
//! - **CWE-674 (Unbounded Recursion)**: Strictly iterative control flow.

use std::fmt;

/// Minimum supported sample rate in Hertz (**CWE-369**).
pub const MIN_SAMPLE_RATE_HZ: f64 = 1.0;

/// Maximum supported sample rate in Hertz (**CWE-400**).
pub const MAX_SAMPLE_RATE_HZ: f64 = 384_000.0;

/// Maximum frames processed in a single `process_block` / `render_block` call (**CWE-400**).
pub const MAX_BLOCK_FRAMES: usize = 65_536;

/// Maximum unison oscillator voices in [`crate::PolyBlepOscillator`] (**CWE-400**).
pub const MAX_UNISON: usize = 8;

/// Maximum polyphonic voices in [`crate::VoiceAllocator`] and [`crate::SubtractiveSynth`] (**CWE-400**).
pub const MAX_VOICES: usize = 64;

/// Minimum oscillator frequency in Hertz preventing subnormal phase increments (**CWE-20 / CWE-369**).
pub const MIN_OSC_FREQ_HZ: f64 = 0.01;

/// Upper oscillator frequency guard relative to sample rate (`freq_hz <= 0.495 * sr`) (**CWE-20**).
pub const OSC_NYQUIST_RATIO: f64 = 0.495;

/// Minimum square-wave PWM duty cycle (**CWE-20**).
pub const MIN_DUTY_CYCLE: f64 = 0.05;

/// Maximum square-wave PWM duty cycle (**CWE-20**).
pub const MAX_DUTY_CYCLE: f64 = 0.95;

/// Maximum unison detune spread in cents (**CWE-20**).
pub const MAX_DETUNE_CENTS: f64 = 1200.0;

/// Minimum filter cutoff frequency in Hertz (**CWE-20 / CWE-369**).
pub const MIN_CUTOFF_HZ: f64 = 20.0;

/// Upper filter cutoff ratio relative to sample rate (`cutoff_hz <= 0.45 * sr`) (**CWE-20**).
pub const FILTER_NYQUIST_RATIO: f64 = 0.45;

/// Maximum resonance for [`crate::ZdfSvfFilter`] (`k = 2 * (1 - r) >= 0.01`) (**CWE-20**).
pub const MAX_SVF_RESONANCE: f64 = 0.995;

/// Maximum resonance for [`crate::LadderFilter`] (`k = 4 * r <= 3.96 < 4.0`) (**CWE-20**).
pub const MAX_LADDER_RESONANCE: f64 = 0.99;

/// Minimum filter saturation drive (**CWE-20 / CWE-369**).
pub const MIN_FILTER_DRIVE: f64 = 0.1;

/// Maximum filter saturation drive (**CWE-20**).
pub const MAX_FILTER_DRIVE: f64 = 10.0;

/// Maximum per-stage ADSR duration in seconds (**CWE-400**).
pub const MAX_ADSR_SECONDS: f64 = 60.0;

/// Maximum LFO rate in Hertz (**CWE-20**).
pub const MAX_LFO_RATE_HZ: f64 = 100.0;

/// Maximum MPE pitch-bend magnitude in semitones (`±96`) (**CWE-20**).
pub const MAX_PITCH_BEND_SEMITONES: f64 = 96.0;

/// Maximum oscillator-2 detune offset in semitones (`±24`) (**CWE-20**).
pub const MAX_OSC_DETUNE_SEMITONES: f64 = 24.0;

/// Maximum modulation depth in octaves (`±8`) (**CWE-20**).
pub const MAX_ENV_DEPTH_OCTAVES: f64 = 8.0;

/// Maximum master output gain (**CWE-20**).
pub const MAX_MASTER_GAIN: f64 = 2.0;

/// Maximum MIDI channel index (`0..=15`) (**CWE-20**).
pub const MAX_MIDI_CHANNEL: u8 = 15;

/// Maximum MIDI note number (`0..=127`) (**CWE-20**).
pub const MAX_MIDI_NOTE: u8 = 127;

/// Flush-to-Zero (FTZ) threshold: subnormals and magnitudes below `1.0e-30` flush to `+0.0`.
pub const SUBNORMAL_THRESHOLD: f64 = 1.0e-30;

/// Closed error enum returned by all `synth-subtractive` APIs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SynthError {
    /// A floating-point input (`NaN` or `±Inf`) was non-finite (**CWE-20**).
    NonFiniteInput { field: &'static str },
    /// A scalar parameter fell outside its valid domain (**CWE-20**).
    OutOfRange { field: &'static str, detail: String },
    /// A divisor parameter (`sample_rate_hz`, `freq_hz`, `drive`, etc.) was zero (**CWE-369**).
    ZeroDivision { field: &'static str },
    /// A dimension (`unison`, `max_voices`) was zero (**CWE-20 / CWE-369**).
    ZeroDimension { field: &'static str },
    /// A structural cap (`MAX_VOICES`, `MAX_UNISON`, `MAX_BLOCK_FRAMES`) was exceeded (**CWE-400**).
    LimitExceeded {
        limit: &'static str,
        actual: usize,
        max: usize,
    },
    /// Checked integer arithmetic overflowed (**CWE-190 / CWE-681**).
    CheckedOverflow { field: &'static str },
    /// Slice lengths or stereo buffer shapes did not match expectations.
    ShapeMismatch { detail: String },
    /// Internal DSP computation produced a non-finite sample.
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

/// Flushes stored coefficients and state scalars so no IEEE-754 subnormals
/// (`0 < |c| < SUBNORMAL_THRESHOLD`) or `-0.0` are retained (**CWE-20**).
#[inline]
pub(crate) fn flush_coeff(c: f64) -> f64 {
    if !c.is_finite() || c.abs() < SUBNORMAL_THRESHOLD {
        0.0
    } else {
        c
    }
}

/// Overflow-safe `tanh(x * gain)` for arbitrary finite `x` and bounded positive `gain`.
///
/// For `|x| > 40.0 / gain`, `tanh(x * gain)` is within IEEE-754 rounding of
/// `x.signum()`, avoiding `x * gain` overflow to `±Inf` on `±f64::MAX`.
#[inline]
pub(crate) fn safe_tanh_scaled(x: f64, gain: f64) -> Result<f64, SynthError> {
    if !x.is_finite() {
        return Err(SynthError::NonFiniteInput { field: "sample" });
    }
    if !gain.is_finite() || gain < 0.0 {
        return Err(SynthError::OutOfRange {
            field: "drive",
            detail: format!("invalid gain {gain}"),
        });
    }
    if gain == 0.0 || x == 0.0 {
        return Ok(0.0);
    }
    let threshold = 40.0 / gain;
    let out = if x.abs() >= threshold {
        x.signum()
    } else {
        (x * gain).tanh()
    };
    flush_denormal(out)
}

/// Overflow-safe `tanh(x)` returning a value strictly in `[-1.0, 1.0]` for any finite `x`.
#[inline]
pub(crate) fn safe_tanh(x: f64) -> f64 {
    if !x.is_finite() {
        return 0.0;
    }
    if x.abs() >= 40.0 {
        x.signum()
    } else {
        let t = x.tanh();
        if t.abs() < SUBNORMAL_THRESHOLD {
            0.0
        } else {
            t
        }
    }
}

/// Sanitizes non-negative energy accumulators: `+Inf -> f64::MAX` and `< SUBNORMAL_THRESHOLD -> +0.0`.
#[inline]
pub(crate) fn finalize_energy_sq(sum: f64) -> f64 {
    if sum.is_nan() {
        0.0
    } else if !sum.is_finite() {
        f64::MAX
    } else if sum < SUBNORMAL_THRESHOLD {
        0.0
    } else {
        sum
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

/// Validates a finite floating-point scalar within closed bounds `[min, max]` (**CWE-20**).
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

/// Validates sample rate in `[MIN_SAMPLE_RATE_HZ, MAX_SAMPLE_RATE_HZ]` (**CWE-369 / CWE-400**).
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
            detail: format!("{sample_rate_hz} not in [{MIN_SAMPLE_RATE_HZ}, {MAX_SAMPLE_RATE_HZ}]"),
        });
    }
    Ok(sample_rate_hz)
}

/// Validates block frame count `<= MAX_BLOCK_FRAMES` (**CWE-400**).
#[inline]
pub fn validate_block_frames(frames: usize) -> Result<usize, SynthError> {
    if frames > MAX_BLOCK_FRAMES {
        return Err(SynthError::LimitExceeded {
            limit: "MAX_BLOCK_FRAMES",
            actual: frames,
            max: MAX_BLOCK_FRAMES,
        });
    }
    Ok(frames)
}

/// Validates unison voice count in `1..=MAX_UNISON` (**CWE-369 / CWE-400**).
#[inline]
pub fn validate_unison(unison: usize) -> Result<usize, SynthError> {
    if unison == 0 {
        return Err(SynthError::ZeroDimension { field: "unison" });
    }
    if unison > MAX_UNISON {
        return Err(SynthError::LimitExceeded {
            limit: "MAX_UNISON",
            actual: unison,
            max: MAX_UNISON,
        });
    }
    Ok(unison)
}

/// Validates polyphonic voice count in `1..=MAX_VOICES` (**CWE-369 / CWE-400**).
#[inline]
pub fn validate_voices(voices: usize) -> Result<usize, SynthError> {
    if voices == 0 {
        return Err(SynthError::ZeroDimension {
            field: "max_voices",
        });
    }
    if voices > MAX_VOICES {
        return Err(SynthError::LimitExceeded {
            limit: "MAX_VOICES",
            actual: voices,
            max: MAX_VOICES,
        });
    }
    Ok(voices)
}

/// Validates oscillator frequency in `[MIN_OSC_FREQ_HZ, OSC_NYQUIST_RATIO * sr]` (**CWE-20 / CWE-369**).
#[inline]
pub fn validate_osc_frequency(freq_hz: f64, sample_rate_hz: f64) -> Result<f64, SynthError> {
    validate_sample_rate(sample_rate_hz)?;
    validate_finite("freq_hz", freq_hz)?;
    if freq_hz == 0.0 {
        return Err(SynthError::ZeroDivision { field: "freq_hz" });
    }
    let max_hz = OSC_NYQUIST_RATIO * sample_rate_hz;
    if freq_hz < MIN_OSC_FREQ_HZ || freq_hz > max_hz {
        return Err(SynthError::OutOfRange {
            field: "freq_hz",
            detail: format!("{freq_hz} not in [{MIN_OSC_FREQ_HZ}, {max_hz}]"),
        });
    }
    Ok(freq_hz)
}

/// Validates filter cutoff in `[MIN_CUTOFF_HZ, FILTER_NYQUIST_RATIO * sr]` (**CWE-20 / CWE-369**).
#[inline]
pub fn validate_filter_cutoff(cutoff_hz: f64, sample_rate_hz: f64) -> Result<f64, SynthError> {
    validate_sample_rate(sample_rate_hz)?;
    validate_finite("cutoff_hz", cutoff_hz)?;
    if cutoff_hz == 0.0 {
        return Err(SynthError::ZeroDivision { field: "cutoff_hz" });
    }
    let max_hz = FILTER_NYQUIST_RATIO * sample_rate_hz;
    if max_hz < MIN_CUTOFF_HZ || cutoff_hz < MIN_CUTOFF_HZ || cutoff_hz > max_hz {
        return Err(SynthError::OutOfRange {
            field: "cutoff_hz",
            detail: format!("{cutoff_hz} not in [{MIN_CUTOFF_HZ}, {max_hz}]"),
        });
    }
    Ok(cutoff_hz)
}

/// Validates a unit interval `[0.0, 1.0]` parameter (**CWE-20**).
#[inline]
pub fn validate_unit(field: &'static str, value: f64) -> Result<f64, SynthError> {
    validate_range(field, value, 0.0, 1.0)
}

/// Validates MIDI channel index `0..=15` (**CWE-20**).
#[inline]
pub fn validate_midi_channel(channel: u8) -> Result<u8, SynthError> {
    if channel > MAX_MIDI_CHANNEL {
        return Err(SynthError::OutOfRange {
            field: "channel",
            detail: format!("{channel} not in 0..={MAX_MIDI_CHANNEL}"),
        });
    }
    Ok(channel)
}

/// Validates MIDI note number `0..=127` (**CWE-20**).
#[inline]
pub fn validate_midi_note(note: u8) -> Result<u8, SynthError> {
    if note > MAX_MIDI_NOTE {
        return Err(SynthError::OutOfRange {
            field: "note",
            detail: format!("{note} not in 0..={MAX_MIDI_NOTE}"),
        });
    }
    Ok(note)
}

/// Converts a MIDI note and semitone offset to Hertz, clamped safely within
/// `[MIN_OSC_FREQ_HZ, OSC_NYQUIST_RATIO * sample_rate_hz]`.
#[inline]
pub(crate) fn midi_note_to_hz(note: u8, semitone_offset: f64, sample_rate_hz: f64) -> f64 {
    let semi = (note as f64 - 69.0) + semitone_offset;
    let raw_hz = 440.0 * 2.0_f64.powf(semi / 12.0);
    let max_hz = OSC_NYQUIST_RATIO * sample_rate_hz;
    if !raw_hz.is_finite() {
        max_hz
    } else {
        raw_hz.clamp(MIN_OSC_FREQ_HZ, max_hz)
    }
}

/// Deterministic `SplitMix64` PRNG with zero external dependencies.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SplitMix64 {
    state: u64,
}

impl SplitMix64 {
    /// Creates a new generator from a 64-bit seed.
    #[must_use]
    pub const fn new(seed: u64) -> Self {
        Self { state: seed }
    }

    /// Returns the next pseudo-random 64-bit integer.
    #[inline]
    pub fn next_u64(&mut self) -> u64 {
        self.state = self.state.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.state;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    /// Returns a uniform sample in `[0.0, 1.0)`.
    #[inline]
    pub fn next_unit_f64(&mut self) -> f64 {
        const SCALE: f64 = 1.0 / ((1u64 << 53) as f64);
        let bits = self.next_u64() >> 11;
        flush_coeff((bits as f64) * SCALE)
    }

    /// Returns a uniform bipolar sample in `[-1.0, 1.0)`.
    #[inline]
    pub fn next_bipolar_f64(&mut self) -> f64 {
        flush_coeff(2.0 * self.next_unit_f64() - 1.0)
    }
}
