//! Error types, resource bounds, IEEE-754 safety helpers, and Warrant primitives.
//!
//! Every numerical boundary in `synth-fm-wavetable` is enforced at configuration
//! and entry-point boundaries so the audio rendering loop remains strictly
//! finite, deterministic, allocation-free, and immune to `NaN`, `±Inf`,
//! hardware subnormals, and unbounded resource allocation.

use std::fmt;

/// Minimum supported sample rate in Hz (SYN02 §2).
pub const MIN_SAMPLE_RATE_HZ: f64 = 8_000.0;
/// Maximum supported sample rate in Hz (SYN02 §2).
pub const MAX_SAMPLE_RATE_HZ: f64 = 384_000.0;
/// Maximum polyphonic voices (CWE-400).
pub const MAX_VOICES: usize = 64;
/// Fixed number of FM operators per voice (`OP1..OP6`).
pub const NUM_OPERATORS: usize = 6;
/// Number of classic DX7 routing algorithms (`1..=32`).
pub const MAX_DX7_ALGORITHMS: u8 = 32;
/// Maximum FM modulation index / custom matrix entry in radians.
pub const MAX_MOD_INDEX: f64 = 16.0;
/// Maximum operator self-feedback coefficient magnitude (`|fb| <= 1.0`).
pub const MAX_FEEDBACK: f64 = 1.0;
/// Maximum FM operator frequency ratio.
pub const MAX_OP_RATIO: f64 = 64.0;
/// Maximum FM operator fixed frequency in Hz.
pub const MAX_OP_FIXED_HZ: f64 = 190_000.0;
/// Maximum operator detune magnitude in cents.
pub const MAX_DETUNE_CENTS: f64 = 1_200.0;
/// Maximum number of frames in a wavetable bank (CWE-400).
pub const MAX_FRAMES: usize = 64;
/// Minimum power-of-two wavetable frame length.
pub const MIN_FRAME_LEN: usize = 64;
/// Default power-of-two wavetable frame length.
pub const DEFAULT_FRAME_LEN: usize = 2048;
/// Maximum power-of-two wavetable frame length (CWE-400).
pub const MAX_FRAME_LEN: usize = 4096;
/// Maximum allowed magnitude for finite wavetable input samples (`|s| <= 16.0`).
pub const MAX_WAVETABLE_SAMPLE: f64 = 16.0;
/// Maximum audio block frames per `render_block` call (CWE-400).
pub const MAX_BLOCK_SAMPLES: usize = 4096;
/// Maximum unison voices in the wavetable engine (CWE-400).
pub const MAX_UNISON: usize = 8;
/// Maximum unison detune spread in cents.
pub const MAX_UNISON_DETUNE_CENTS: f64 = 100.0;
/// Maximum wavefolder drive.
pub const MAX_WAVEFOLD_DRIVE: f64 = 16.0;
/// Maximum pitch bend magnitude in semitones.
pub const MAX_PITCH_BEND_SEMITONES: f64 = 96.0;
/// Maximum envelope stage duration in seconds.
pub const MAX_ENV_SECONDS: f64 = 120.0;
/// Maximum LFO frequency in Hz.
pub const MAX_LFO_HZ: f64 = 200.0;
/// Maximum master output gain.
pub const MAX_MASTER_GAIN: f64 = 2.0;
/// Flush-to-zero threshold eliminating IEEE-754 subnormals (`1.0e-30`).
pub const SUBNORMAL_THRESHOLD: f64 = 1.0e-30;

/// Closed error enum for `synth-fm-wavetable` (SYN02 & Warrant contract).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SynthError {
    /// Sample rate is non-finite or outside `[8000.0, 384000.0]`.
    InvalidSampleRate,
    /// DX7 algorithm ID is outside `1..=32` or routing topology is invalid.
    InvalidAlgorithm,
    /// A configuration or modulation parameter is non-finite or out of bounds.
    InvalidParameter(&'static str),
    /// Wavetable dimensions or sample contents violate bank invariants.
    InvalidWavetable(&'static str),
    /// Block size is zero, mismatched across L/R channels, or exceeds `MAX_BLOCK_SAMPLES`.
    InvalidBlockSize,
    /// Voice count is zero or exceeds `MAX_VOICES`.
    InvalidVoiceCount,
    /// Caller supplied a `NaN` or `±Inf` numeric input.
    NonFiniteInput(&'static str),
    /// Internal DSP kernel produced a non-finite output sample (triggers rollback).
    NonFiniteOutput,
    /// Discrete index (MIDI channel, note, voice slot, or operator index) is out of bounds.
    OutOfRange(&'static str),
}

impl fmt::Display for SynthError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidSampleRate => write!(
                f,
                "sample rate must be finite within [{MIN_SAMPLE_RATE_HZ}, {MAX_SAMPLE_RATE_HZ}] Hz"
            ),
            Self::InvalidAlgorithm => {
                write!(f, "DX7 algorithm ID must be in 1..={MAX_DX7_ALGORITHMS}")
            }
            Self::InvalidParameter(name) => write!(f, "invalid parameter: {name}"),
            Self::InvalidWavetable(reason) => write!(f, "invalid wavetable: {reason}"),
            Self::InvalidBlockSize => write!(
                f,
                "block length must be 1..={MAX_BLOCK_SAMPLES} and match across stereo channels"
            ),
            Self::InvalidVoiceCount => {
                write!(f, "voice count must be in 1..={MAX_VOICES}")
            }
            Self::NonFiniteInput(name) => write!(f, "non-finite input: {name}"),
            Self::NonFiniteOutput => write!(f, "non-finite DSP output detected"),
            Self::OutOfRange(name) => write!(f, "index out of range: {name}"),
        }
    }
}

impl std::error::Error for SynthError {}

/// Flush non-finite values, `-0.0`, and subnormals (`|x| < 1e-30`) to `+0.0`.
#[inline]
pub fn flush_denormal(x: f64) -> f64 {
    if !x.is_finite() || x.abs() < SUBNORMAL_THRESHOLD {
        0.0
    } else {
        x
    }
}

/// Flush a non-negative DSP coefficient (`<= 0`, non-finite, or `< 1e-30`) to `+0.0`.
#[inline]
pub fn flush_coeff(x: f64) -> f64 {
    if !x.is_finite() || x <= 0.0 || x < SUBNORMAL_THRESHOLD {
        0.0
    } else {
        x
    }
}

/// Validate that `sample_rate_hz` is finite and within `[8000.0, 384000.0]`.
#[inline]
pub fn validate_sample_rate(sample_rate_hz: f64) -> Result<f64, SynthError> {
    if !sample_rate_hz.is_finite()
        || !(MIN_SAMPLE_RATE_HZ..=MAX_SAMPLE_RATE_HZ).contains(&sample_rate_hz)
    {
        return Err(SynthError::InvalidSampleRate);
    }
    Ok(sample_rate_hz)
}

/// Validate that `value` is finite (`!NaN`, `!±Inf`).
#[inline]
pub fn validate_finite(name: &'static str, value: f64) -> Result<f64, SynthError> {
    if !value.is_finite() {
        return Err(SynthError::NonFiniteInput(name));
    }
    Ok(value)
}

/// Validate that `value` is finite and inside `[min, max]`.
#[inline]
pub fn validate_range(
    name: &'static str,
    value: f64,
    min: f64,
    max: f64,
) -> Result<f64, SynthError> {
    if !value.is_finite() {
        return Err(SynthError::NonFiniteInput(name));
    }
    if value < min || value > max {
        return Err(SynthError::InvalidParameter(name));
    }
    Ok(value)
}

/// Validate a unit parameter in `[0.0, 1.0]`.
#[inline]
pub fn validate_unit(name: &'static str, value: f64) -> Result<f64, SynthError> {
    validate_range(name, value, 0.0, 1.0)
}

/// Validate a bipolar parameter in `[-1.0, 1.0]`.
#[inline]
pub fn validate_bipolar(name: &'static str, value: f64) -> Result<f64, SynthError> {
    validate_range(name, value, -1.0, 1.0)
}

/// Validate stereo block buffers before rendering (`1..=MAX_BLOCK_SAMPLES` and equal length).
#[inline]
pub fn validate_block_buffers(left: &[f64], right: &[f64]) -> Result<usize, SynthError> {
    if left.is_empty() || left.len() > MAX_BLOCK_SAMPLES || left.len() != right.len() {
        return Err(SynthError::InvalidBlockSize);
    }
    Ok(left.len())
}

/// Convert MIDI note `0..=127` plus bounded pitch bend in semitones to frequency in Hz.
#[inline]
pub fn midi_note_to_hz(note: u8, bend_semitones: f64) -> f64 {
    let clamped_bend = if bend_semitones.is_finite() {
        bend_semitones.clamp(-MAX_PITCH_BEND_SEMITONES, MAX_PITCH_BEND_SEMITONES)
    } else {
        0.0
    };
    let semitone_offset = (f64::from(note.min(127)) - 69.0) + clamped_bend;
    440.0 * 2.0_f64.powf(semitone_offset / 12.0)
}

/// Overflow-safe convex linear blend `(1.0 - t) * a + t * b` for `t in [0.0, 1.0]`.
#[inline]
pub fn convex_mix(a: f64, b: f64, t: f64) -> f64 {
    let tc = t.clamp(0.0, 1.0);
    flush_denormal((1.0 - tc) * a + tc * b)
}

/// Overflow-safe hyperbolic tangent saturator with subnormal flushing.
#[inline]
pub fn safe_tanh(x: f64) -> f64 {
    if !x.is_finite() {
        return if x.is_nan() {
            0.0
        } else if x.is_sign_positive() {
            1.0
        } else {
            -1.0
        };
    }
    if x > 20.0 {
        1.0
    } else if x < -20.0 {
        -1.0
    } else {
        flush_denormal(x.tanh())
    }
}

/// Deterministic 64-bit SplitMix64 PRNG for repeatable synthesis noise and testing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SplitMix64 {
    state: u64,
}

impl SplitMix64 {
    /// Construct a new deterministic PRNG from a 64-bit seed.
    #[must_use]
    pub const fn new(seed: u64) -> Self {
        Self { state: seed }
    }

    /// Generate the next uniform `u64`.
    #[inline]
    pub fn next_u64(&mut self) -> u64 {
        self.state = self.state.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.state;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    /// Generate a deterministic uniform `f64` in `[0.0, 1.0)`.
    #[inline]
    pub fn next_unit_f64(&mut self) -> f64 {
        let bits = self.next_u64() >> 11;
        (bits as f64) * (1.0 / ((1_u64 << 53) as f64))
    }

    /// Generate a deterministic uniform `f64` in `[-1.0, 1.0)`.
    #[inline]
    pub fn next_bipolar_f64(&mut self) -> f64 {
        2.0 * self.next_unit_f64() - 1.0
    }
}

// ---------------------------------------------------------------------------
// Warrant contract integer operations (SYN02 / synth-fm-wavetable.warrant)
// ---------------------------------------------------------------------------

/// Warrant contract operation `validate_sample_rate(rate_hz: Nat)`.
pub fn warrant_validate_sample_rate(rate_hz: u64) -> Result<bool, SynthError> {
    if (8_000..=384_000).contains(&rate_hz) {
        Ok(true)
    } else {
        Err(SynthError::InvalidSampleRate)
    }
}

/// Warrant contract operation `validate_algorithm(alg: Nat)`.
pub fn warrant_validate_algorithm(alg: u64) -> Result<bool, SynthError> {
    if (1..=u64::from(MAX_DX7_ALGORITHMS)).contains(&alg) {
        Ok(true)
    } else {
        Err(SynthError::InvalidAlgorithm)
    }
}

/// Warrant contract operation `validate_voice_count(voices: Nat)`.
pub fn warrant_validate_voice_count(voices: u64) -> Result<bool, SynthError> {
    if (1..=MAX_VOICES as u64).contains(&voices) {
        Ok(true)
    } else {
        Err(SynthError::InvalidVoiceCount)
    }
}

/// Warrant contract operation `validate_block_len(frames: Nat)`.
pub fn warrant_validate_block_len(frames: u64) -> Result<bool, SynthError> {
    if (1..=MAX_BLOCK_SAMPLES as u64).contains(&frames) {
        Ok(true)
    } else {
        Err(SynthError::InvalidBlockSize)
    }
}

/// Warrant contract operation `validate_wavetable_dims(num_frames: Nat, frame_len: Nat)`.
pub fn warrant_validate_wavetable_dims(num_frames: u64, frame_len: u64) -> Result<bool, SynthError> {
    if (1..=MAX_FRAMES as u64).contains(&num_frames)
        && (MIN_FRAME_LEN as u64..=MAX_FRAME_LEN as u64).contains(&frame_len)
    {
        Ok(true)
    } else {
        Err(SynthError::InvalidWavetable("wavetable dimensions out of bounds"))
    }
}

/// Warrant contract operation `validate_midi_event(ch: Nat, note: Nat, vel_bps: Nat)`.
pub fn warrant_validate_midi_event(ch: u64, note: u64, vel_bps: u64) -> Result<bool, SynthError> {
    if ch > 15 {
        return Err(SynthError::OutOfRange("midi_channel"));
    }
    if note > 127 {
        return Err(SynthError::OutOfRange("midi_note"));
    }
    if vel_bps > 10_000 {
        return Err(SynthError::InvalidParameter("velocity"));
    }
    Ok(true)
}

/// Warrant contract operation `clamp_feedback(fb_bps: Int) -> Int`.
#[must_use]
pub const fn warrant_clamp_feedback_bps(fb_bps: i64) -> i64 {
    if fb_bps > 10_000 {
        10_000
    } else if fb_bps < -10_000 {
        -10_000
    } else {
        fb_bps
    }
}

/// Warrant contract operation `clamp_mod_index(idx_bps: Nat) -> Nat`.
#[must_use]
pub const fn warrant_clamp_mod_index_bps(idx_bps: u64) -> u64 {
    if idx_bps > 160_000 {
        160_000
    } else {
        idx_bps
    }
}

/// Warrant contract operation `flush_denormal_scaled(scaled_e30: Nat) -> Nat`.
#[must_use]
pub const fn warrant_flush_denormal_scaled(scaled_e30: u64) -> u64 {
    if scaled_e30 < 1 {
        0
    } else {
        scaled_e30
    }
}
