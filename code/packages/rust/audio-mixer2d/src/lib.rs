//! # Pure-Integer / Fixed-Point 2D Game Audio Mixer & Chiptune Synth (`audio-mixer2d`, `ITEM-46`)
//!
//! Tier 0 (`"capabilities": []`), `#![forbid(unsafe_code)]`, `#![deny(missing_docs)]`,
//! 100% pure integer / fixed-point (zero `f32`, zero `f64`, zero `libm`),
//! zero-heap-allocation hot-path 2D game audio mixer and deterministic chiptune synthesizer.
//!
//! ## Architectural Overview
//!
//! ```text
//!   AudioMixer::new(sample_rate_hz, max_voices)
//!     ├── voices: [VoiceSlot; MAX_VOICES (16)]   (inline fixed array, 0 B heap)
//!     ├── master_gain_q8: u16                    (0..=1024, 256 = unity 1.0x)
//!     └── total_samples_rendered: u64
//!
//!   Hot Paths (0 B heap allocation):
//!     ├── trigger_voice(&VoiceSpec) -> Result<VoiceHandle, MixerError>
//!     │     ├── validates VoiceSpec atomically (CWE-20)
//!     │     └── allocates Idle slot or steals lowest-priority voice
//!     ├── release_voice(VoiceHandle) -> Result<(), MixerError>
//!     ├── stop_all()
//!     ├── render_block(&mut [i16]) / render_stereo_block(&mut [i16])
//!     │     ├── 32-bit phase accumulator + 4 pure-integer waveforms
//!     │     ├── Q15 ADSR envelope (attack, decay, sustain, release)
//!     │     ├── stereo pan (-128..=127) + master gain + piecewise soft-clip
//!     │     └── bounded to MAX_BLOCK_SAMPLES (2_048) frames per call (CWE-400)
//!     └── mixer_digest() -> [u8; 32] (FIPS 180-4 SHA-256 via Sha256Hasher)
//!
//!   Canonical Binary Codec (`GAM1`, 0 B heap allocation):
//!     ├── encode_patch(&AudioPatch, &mut [u8]) -> Result<usize, MixerError>
//!     └── decode_patch(&[u8], &mut AudioPatch) -> Result<(), MixerError>
//!           └── validates magic, version, SHA-256, bounds before mutating `dest`
//! ```
//!
//! ## Waveform & Envelope Arithmetic
//!
//! All synthesis uses exact integer arithmetic:
//! * **32-bit Phase Accumulator:** `phase = phase.wrapping_add(phase_inc)`. The upper
//!   bits select the waveform phase without division or floating-point rounding.
//! * **`Square { duty_q8 }`:** `(phase >> 24) < duty_q8` yields `+32_767`, else `-32_767`.
//! * **`Triangle`:** Maps `phase >> 16` (`0..=65_535`) linearly across `-32_767..=+32_767`.
//! * **`Sawtooth`:** Maps `phase >> 16` (`0..=65_535`) linearly to `-32_767..=+32_767`.
//! * **`LfsrNoise`:** 15-bit Fibonacci LFSR (`x^15 + x^14 + 1`) stepped on 32-bit
//!   phase wrap for deterministic pitched retro noise.
//! * **`Q15` ADSR Envelope:** `attack_ticks`, `decay_ticks`, `sustain_q15` (`0..=32_767`),
//!   and `release_ticks` advance deterministically per rendered frame.
//!
//! ## Security & Determinism Guarantees
//!
//! * **Zero Ambient Authority (`CAP001`):** `"capabilities": []` in
//!   `required_capabilities.json`; zero filesystem, network, clock, process,
//!   environment, or threading access.
//! * **Zero Unsafe & Zero Floats (`CAP002`):** `#![forbid(unsafe_code)]`,
//!   `#![deny(missing_docs)]`, zero `f32`/`f64`/`libm`.
//! * **Zero-Allocation Hot Path (`VER07`):** `AudioMixer` stores all voice slots
//!   inline; every constructor, trigger, render, codec, and digest path performs
//!   **0 B** of heap allocation.

#![forbid(unsafe_code)]
#![deny(missing_docs)]

use core::fmt;

use coding_adventures_sha256::{sha256, Sha256Hasher};

/// Generated capability verification witness module (`VER08a`).
pub mod capabilities;

pub use capabilities::PureCapabilities;

// ---------------------------------------------------------------------------
// Public Constants
// ---------------------------------------------------------------------------

/// Maximum number of concurrent voices supported by [`AudioMixer`] (`16`, `CWE-400`).
pub const MAX_VOICES: usize = 16;

/// Standard low-rate game audio sample rate (`22_050` Hz).
pub const SAMPLE_RATE_22050: u32 = 22_050;

/// Standard CD-quality game audio sample rate (`44_100` Hz).
pub const SAMPLE_RATE_44100: u32 = 44_100;

/// Maximum permitted sample rate in Hz (`96_000`, `CWE-20` / `CWE-400`).
pub const MAX_SAMPLE_RATE_HZ: u32 = 96_000;

/// Maximum PCM frames rendered in a single [`AudioMixer::render_block`] or
/// [`AudioMixer::render_stereo_block`] call (`2_048`, `CWE-400`).
pub const MAX_BLOCK_SAMPLES: usize = 2_048;

/// Unity `Q15` envelope level (`32_767`).
pub const Q15_ONE: u16 = 32_767;

/// Unity `Q8` master gain (`256 = 1.0x`).
pub const UNITY_MASTER_GAIN_Q8: u16 = 256;

/// Maximum permitted `Q8` master gain (`1_024 = 4.0x`, `CWE-190`).
pub const MAX_MASTER_GAIN_Q8: u16 = 1_024;

/// Maximum Nyquist-safe 32-bit phase increment (`0x7FFF_FFFF = 2_147_483_647`).
pub const MAX_PHASE_INC: u32 = 0x7FFF_FFFF;

/// Canonical `GAM1` binary patch magic header.
pub const GAM1_MAGIC: [u8; 4] = *b"GAM1";

/// Canonical `GAM1` binary patch format version (`1`).
pub const GAM1_VERSION: u8 = 1;

/// Maximum serialized `GAM1` patch size in bytes (`1_024`, `CWE-400`).
pub const MAX_PATCH_BYTES: usize = 1_024;

/// Fixed byte size of the `GAM1` header (`magic(4) + version(1) + sr(4) + max_v(1) + gain(2) + count(1)`).
const GAM1_HEADER_BYTES: usize = 13;

/// Fixed byte size of one serialized `VoiceSpec` entry inside `GAM1`.
const GAM1_VOICE_BYTES: usize = 17;

/// Trailing SHA-256 checksum length in bytes.
const SHA256_BYTES: usize = 32;

/// Initial non-zero 15-bit LFSR state.
const LFSR_INIT: u16 = 0x7FFF;

/// Domain separation prefix hashed into [`AudioMixer::mixer_digest`].
const MIXER_DIGEST_DOMAIN: &[u8] = b"AM2D-STATE-V1\0";

/// Soft-clip linear knee threshold (`24_576` out of `32_767`).
const SOFT_CLIP_KNEE: i64 = 24_576;

// ---------------------------------------------------------------------------
// Error Type
// ---------------------------------------------------------------------------

/// Errors returned by `audio-mixer2d` validators, constructors, mixer operations, and codec.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MixerError {
    /// Sample rate is outside `1..=MAX_SAMPLE_RATE_HZ` (`96_000`).
    InvalidSampleRate,
    /// Voice limit is outside `1..=MAX_VOICES` (`16`).
    InvalidVoiceLimit,
    /// Block sample count is `0`, odd for stereo, or exceeds `MAX_BLOCK_SAMPLES` (`2_048`).
    InvalidBlockSize,
    /// Square wave duty cycle `duty_q8` is `0` (must be in `1..=255`).
    InvalidDutyCycle,
    /// ADSR `sustain_q15` exceeds `Q15_ONE` (`32_767`).
    InvalidSustain,
    /// Stereo pan is outside `-128..=127`.
    InvalidPan,
    /// Master gain exceeds `MAX_MASTER_GAIN_Q8` (`1_024`).
    InvalidMasterGain,
    /// 32-bit phase increment exceeds Nyquist bound `MAX_PHASE_INC` (`2_147_483_647`).
    InvalidPhaseInc,
    /// Voice handle is out of range or refers to a stale/recycled voice generation.
    InvalidVoiceHandle,
    /// All active voices have strictly higher priority than the requested voice.
    NoVoiceAvailable,
    /// Output buffer is too small for `GAM1` encoding.
    BufferTooSmall,
    /// Input `GAM1` patch is malformed, truncated, oversized, or has an invalid version/tag.
    MalformedPatch,
    /// Input `GAM1` patch failed trailing FIPS 180-4 SHA-256 verification.
    ChecksumMismatch,
}

impl fmt::Display for MixerError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let msg = match self {
            Self::InvalidSampleRate => "sample rate must be in 1..=96000 Hz",
            Self::InvalidVoiceLimit => "voice limit must be in 1..=16",
            Self::InvalidBlockSize => "block sample count must be in 1..=2048 (even for stereo)",
            Self::InvalidDutyCycle => "square wave duty_q8 must be in 1..=255",
            Self::InvalidSustain => "ADSR sustain_q15 must be in 0..=32767",
            Self::InvalidPan => "stereo pan must be in -128..=127",
            Self::InvalidMasterGain => "master gain Q8 must be in 0..=1024",
            Self::InvalidPhaseInc => "phase_inc must be <= 2147483647",
            Self::InvalidVoiceHandle => "voice handle is invalid or stale",
            Self::NoVoiceAvailable => "no voice slot available for lower-priority request",
            Self::BufferTooSmall => "destination buffer too small for GAM1 patch",
            Self::MalformedPatch => "malformed GAM1 patch bytes",
            Self::ChecksumMismatch => "GAM1 patch SHA-256 checksum mismatch",
        };
        f.write_str(msg)
    }
}

// ---------------------------------------------------------------------------
// Warrant-Matched Pure Scalar Validators
// ---------------------------------------------------------------------------

/// Validates `sample_rate_hz` against `1..=MAX_SAMPLE_RATE_HZ` (`96_000`).
pub const fn validate_sample_rate(sample_rate_hz: u32) -> Result<bool, MixerError> {
    if sample_rate_hz >= 1 && sample_rate_hz <= MAX_SAMPLE_RATE_HZ {
        Ok(true)
    } else {
        Err(MixerError::InvalidSampleRate)
    }
}

/// Validates `max_voices` against `1..=MAX_VOICES` (`16`).
pub const fn validate_voice_limit(max_voices: u8) -> Result<bool, MixerError> {
    if max_voices >= 1 && (max_voices as usize) <= MAX_VOICES {
        Ok(true)
    } else {
        Err(MixerError::InvalidVoiceLimit)
    }
}

/// Validates a mono block frame count against `1..=MAX_BLOCK_SAMPLES` (`2_048`).
pub const fn validate_block_samples(samples: u16) -> Result<bool, MixerError> {
    if samples >= 1 && (samples as usize) <= MAX_BLOCK_SAMPLES {
        Ok(true)
    } else {
        Err(MixerError::InvalidBlockSize)
    }
}

/// Validates square-wave duty cycle `duty_q8` against `1..=255`.
pub const fn validate_duty_cycle(duty_q8: u8) -> Result<bool, MixerError> {
    if duty_q8 >= 1 {
        Ok(true)
    } else {
        Err(MixerError::InvalidDutyCycle)
    }
}

/// Validates ADSR sustain level `sustain_q15` against `0..=Q15_ONE` (`32_767`).
pub const fn validate_sustain_q15(sustain_q15: u16) -> Result<bool, MixerError> {
    if sustain_q15 <= Q15_ONE {
        Ok(true)
    } else {
        Err(MixerError::InvalidSustain)
    }
}

/// Validates stereo pan against `-128..=127`.
pub const fn validate_pan(pan: i16) -> Result<bool, MixerError> {
    if pan >= -128 && pan <= 127 {
        Ok(true)
    } else {
        Err(MixerError::InvalidPan)
    }
}

/// Validates master gain `gain_q8` against `0..=MAX_MASTER_GAIN_Q8` (`1_024`).
pub const fn validate_master_gain_q8(gain_q8: u16) -> Result<bool, MixerError> {
    if gain_q8 <= MAX_MASTER_GAIN_Q8 {
        Ok(true)
    } else {
        Err(MixerError::InvalidMasterGain)
    }
}

/// Validates 32-bit phase increment against `0..=MAX_PHASE_INC` (`2_147_483_647`).
pub const fn validate_phase_inc(phase_inc: u32) -> Result<bool, MixerError> {
    if phase_inc <= MAX_PHASE_INC {
        Ok(true)
    } else {
        Err(MixerError::InvalidPhaseInc)
    }
}

/// Converts a frequency in Hz and validated sample rate into a 32-bit phase increment.
///
/// Uses `u64` fixed-point division `(freq_hz << 32) / sample_rate_hz` with zero
/// floating-point arithmetic and Nyquist validation (`<= MAX_PHASE_INC`).
pub const fn freq_to_phase_inc(freq_hz: u32, sample_rate_hz: u32) -> Result<u32, MixerError> {
    if validate_sample_rate(sample_rate_hz).is_err() {
        return Err(MixerError::InvalidSampleRate);
    }
    let inc = ((freq_hz as u64) << 32) / (sample_rate_hz as u64);
    if inc > (MAX_PHASE_INC as u64) {
        return Err(MixerError::InvalidPhaseInc);
    }
    Ok(inc as u32)
}

// ---------------------------------------------------------------------------
// Core Synthesis & Voice Types
// ---------------------------------------------------------------------------

/// Pure-integer waveform generator selection.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Waveform {
    /// Pulse/square wave with `Q8` duty cycle (`1..=255`, `128` = 50% square).
    Square {
        /// Duty threshold in `1..=255`.
        duty_q8: u8,
    },
    /// Symmetric linear triangle wave.
    Triangle,
    /// Rising linear sawtooth wave.
    Sawtooth,
    /// Deterministic 15-bit Fibonacci LFSR noise stepped on 32-bit phase wrap.
    LfsrNoise,
}

impl Default for Waveform {
    fn default() -> Self {
        Self::Square { duty_q8: 128 }
    }
}

impl Waveform {
    /// Validates waveform parameters.
    pub const fn validate(&self) -> Result<(), MixerError> {
        match *self {
            Self::Square { duty_q8 } => {
                if validate_duty_cycle(duty_q8).is_err() {
                    return Err(MixerError::InvalidDutyCycle);
                }
                Ok(())
            }
            Self::Triangle | Self::Sawtooth | Self::LfsrNoise => Ok(()),
        }
    }

    const fn tag(self) -> u8 {
        match self {
            Self::Square { .. } => 0,
            Self::Triangle => 1,
            Self::Sawtooth => 2,
            Self::LfsrNoise => 3,
        }
    }

    const fn duty_byte(self) -> u8 {
        match self {
            Self::Square { duty_q8 } => duty_q8,
            Self::Triangle | Self::Sawtooth | Self::LfsrNoise => 128,
        }
    }
}

/// Pure-integer ADSR envelope specification (durations in rendered frames/ticks).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AdsrEnvelope {
    /// Attack ramp duration in ticks (`0` = instant peak `32_767`).
    pub attack_ticks: u16,
    /// Decay ramp duration in ticks (`0` = instant drop to `sustain_q15`).
    pub decay_ticks: u16,
    /// Sustain amplitude in `Q15` (`0..=32_767`).
    pub sustain_q15: u16,
    /// Release ramp duration in ticks (`0` = instant silence).
    pub release_ticks: u16,
}

impl Default for AdsrEnvelope {
    fn default() -> Self {
        Self {
            attack_ticks: 32,
            decay_ticks: 128,
            sustain_q15: 16_384,
            release_ticks: 256,
        }
    }
}

impl AdsrEnvelope {
    /// Validates that `sustain_q15 <= Q15_ONE` (`32_767`).
    pub const fn validate(&self) -> Result<(), MixerError> {
        if validate_sustain_q15(self.sustain_q15).is_err() {
            return Err(MixerError::InvalidSustain);
        }
        Ok(())
    }
}

/// Voice trigger specification.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VoiceSpec {
    /// Waveform generator type.
    pub waveform: Waveform,
    /// 32-bit phase accumulator increment per sample (`<= MAX_PHASE_INC`).
    pub phase_inc: u32,
    /// ADSR amplitude envelope.
    pub envelope: AdsrEnvelope,
    /// Voice gain in `Q8` (`0..=255`, `255` = full voice level).
    pub volume_q8: u8,
    /// Stereo pan (`-128` = full left, `0` = center, `127` = full right).
    pub pan: i8,
    /// Voice stealing priority (`0` = lowest, `255` = highest).
    pub priority: u8,
}

impl Default for VoiceSpec {
    fn default() -> Self {
        Self {
            waveform: Waveform::default(),
            phase_inc: 0,
            envelope: AdsrEnvelope::default(),
            volume_q8: 255,
            pan: 0,
            priority: 128,
        }
    }
}

impl VoiceSpec {
    /// Validates all fields of the voice specification.
    pub const fn validate(&self) -> Result<(), MixerError> {
        if self.waveform.validate().is_err() {
            return Err(MixerError::InvalidDutyCycle);
        }
        if validate_phase_inc(self.phase_inc).is_err() {
            return Err(MixerError::InvalidPhaseInc);
        }
        if self.envelope.validate().is_err() {
            return Err(MixerError::InvalidSustain);
        }
        Ok(())
    }
}

/// Generational handle to an active voice in [`AudioMixer`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VoiceHandle {
    slot: u8,
    generation: u32,
}

impl VoiceHandle {
    /// Returns the zero-based voice slot index.
    pub const fn slot_index(self) -> usize {
        self.slot as usize
    }

    /// Returns the monotonic generation counter for this handle.
    pub const fn generation(self) -> u32 {
        self.generation
    }
}

/// Envelope stage of a mixer voice.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum EnvStage {
    Idle,
    Attack,
    Decay,
    Sustain,
    Release,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct VoiceSlot {
    spec: VoiceSpec,
    stage: EnvStage,
    generation: u32,
    phase: u32,
    lfsr: u16,
    env_level_q15: u16,
    stage_pos: u16,
    release_start_q15: u16,
    age_samples: u64,
}

impl Default for VoiceSlot {
    fn default() -> Self {
        Self {
            spec: VoiceSpec::default(),
            stage: EnvStage::Idle,
            generation: 0,
            phase: 0,
            lfsr: LFSR_INIT,
            env_level_q15: 0,
            stage_pos: 0,
            release_start_q15: 0,
            age_samples: 0,
        }
    }
}

impl VoiceSlot {
    fn is_active(&self) -> bool {
        self.stage != EnvStage::Idle
    }

    fn start(&mut self, spec: VoiceSpec, generation: u32) {
        self.spec = spec;
        self.generation = generation;
        self.phase = 0;
        self.lfsr = LFSR_INIT;
        self.stage_pos = 0;
        self.release_start_q15 = 0;
        self.age_samples = 0;

        if spec.envelope.attack_ticks > 0 {
            self.stage = EnvStage::Attack;
            self.env_level_q15 = 0;
        } else if spec.envelope.decay_ticks > 0 {
            self.stage = EnvStage::Decay;
            self.env_level_q15 = Q15_ONE;
        } else {
            self.stage = EnvStage::Sustain;
            self.env_level_q15 = spec.envelope.sustain_q15;
        }
    }

    fn trigger_release(&mut self) {
        if self.stage == EnvStage::Idle || self.stage == EnvStage::Release {
            return;
        }
        if self.spec.envelope.release_ticks == 0 {
            self.stage = EnvStage::Idle;
            self.env_level_q15 = 0;
            self.stage_pos = 0;
        } else {
            self.release_start_q15 = self.env_level_q15;
            self.stage = EnvStage::Release;
            self.stage_pos = 0;
        }
    }

    fn stop(&mut self) {
        self.stage = EnvStage::Idle;
        self.env_level_q15 = 0;
        self.stage_pos = 0;
        self.release_start_q15 = 0;
        self.age_samples = 0;
    }

    fn step_sample(&mut self) -> i32 {
        if self.stage == EnvStage::Idle {
            return 0;
        }

        let raw = match self.spec.waveform {
            Waveform::Square { duty_q8 } => {
                let top = (self.phase >> 24) as u8;
                if top < duty_q8 {
                    32_767_i32
                } else {
                    -32_767_i32
                }
            }
            Waveform::Triangle => {
                let p = (self.phase >> 16) as i32;
                if p < 32_768 {
                    -32_767 + p * 2
                } else {
                    32_767 - (p - 32_768) * 2
                }
            }
            Waveform::Sawtooth => {
                let p = (self.phase >> 16) as i32;
                (p - 32_768).clamp(-32_767, 32_767)
            }
            Waveform::LfsrNoise => ((i32::from(self.lfsr)) << 1) - 32_767,
        };

        let env_q15 = i32::from(self.env_level_q15);
        let vol_q8 = i32::from(self.spec.volume_q8);

        let (next_phase, wrapped) = self.phase.overflowing_add(self.spec.phase_inc);
        self.phase = next_phase;
        if matches!(self.spec.waveform, Waveform::LfsrNoise) && wrapped {
            let bit = (self.lfsr ^ (self.lfsr >> 1)) & 1;
            self.lfsr = ((self.lfsr >> 1) | (bit << 14)) & 0x7FFF;
            if self.lfsr == 0 {
                self.lfsr = LFSR_INIT;
            }
        }

        self.age_samples = self.age_samples.saturating_add(1);
        self.advance_envelope();

        // raw in [-32767, 32767], env_q15 in [0, 32767], vol_q8 in [0, 255].
        // Product fits comfortably in i64; >> 23 scales to [-32639, 32639].
        let scaled = (i64::from(raw) * i64::from(env_q15) * i64::from(vol_q8)) >> 23;
        scaled as i32
    }

    fn advance_envelope(&mut self) {
        let env = self.spec.envelope;
        match self.stage {
            EnvStage::Idle => {}
            EnvStage::Attack => {
                self.stage_pos = self.stage_pos.saturating_add(1);
                if self.stage_pos >= env.attack_ticks {
                    if env.decay_ticks > 0 {
                        self.stage = EnvStage::Decay;
                        self.stage_pos = 0;
                        self.env_level_q15 = Q15_ONE;
                    } else {
                        self.stage = EnvStage::Sustain;
                        self.stage_pos = 0;
                        self.env_level_q15 = env.sustain_q15;
                    }
                } else {
                    let num = u32::from(self.stage_pos) * u32::from(Q15_ONE);
                    self.env_level_q15 = (num / u32::from(env.attack_ticks)) as u16;
                }
            }
            EnvStage::Decay => {
                self.stage_pos = self.stage_pos.saturating_add(1);
                if self.stage_pos >= env.decay_ticks {
                    self.stage = EnvStage::Sustain;
                    self.stage_pos = 0;
                    self.env_level_q15 = env.sustain_q15;
                } else {
                    let span = u32::from(Q15_ONE.saturating_sub(env.sustain_q15));
                    let drop = (span * u32::from(self.stage_pos)) / u32::from(env.decay_ticks);
                    self.env_level_q15 = Q15_ONE.saturating_sub(drop as u16);
                }
            }
            EnvStage::Sustain => {
                self.env_level_q15 = env.sustain_q15;
            }
            EnvStage::Release => {
                self.stage_pos = self.stage_pos.saturating_add(1);
                if self.stage_pos >= env.release_ticks {
                    self.stage = EnvStage::Idle;
                    self.stage_pos = 0;
                    self.env_level_q15 = 0;
                } else {
                    let drop = (u32::from(self.release_start_q15) * u32::from(self.stage_pos))
                        / u32::from(env.release_ticks);
                    self.env_level_q15 = self.release_start_q15.saturating_sub(drop as u16);
                }
            }
        }
    }
}

/// Pure-integer piecewise-linear soft-clipper from `i64` accumulator to `i16`.
///
/// Signals within `[-24_576, +24_576]` pass through bit-exact; peaks above
/// `24_576` are compressed at a `4:1` integer slope and saturated to `i16::MIN..=i16::MAX`.
pub const fn soft_clip_i16(acc: i64) -> i16 {
    let clipped = if acc > SOFT_CLIP_KNEE {
        SOFT_CLIP_KNEE + ((acc - SOFT_CLIP_KNEE) >> 2)
    } else if acc < -SOFT_CLIP_KNEE {
        -SOFT_CLIP_KNEE + ((acc + SOFT_CLIP_KNEE) >> 2)
    } else {
        acc
    };
    if clipped > 32_767 {
        32_767
    } else if clipped < -32_768 {
        -32_768
    } else {
        clipped as i16
    }
}

// ---------------------------------------------------------------------------
// Fixed-Capacity Deterministic AudioMixer
// ---------------------------------------------------------------------------

/// Fixed-capacity deterministic 2D game audio mixer (`MAX_VOICES = 16`, `0 B` heap allocation).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AudioMixer {
    sample_rate_hz: u32,
    max_voices: u8,
    master_gain_q8: u16,
    next_generation: u32,
    total_samples_rendered: u64,
    stolen_voices: u64,
    voices: [VoiceSlot; MAX_VOICES],
}

impl AudioMixer {
    /// Creates a new [`AudioMixer`] with validated `sample_rate_hz` (`1..=96_000`)
    /// and `max_voices` (`1..=16`). Performs zero heap allocation.
    pub fn new(sample_rate_hz: u32, max_voices: u8) -> Result<Self, MixerError> {
        validate_sample_rate(sample_rate_hz)?;
        validate_voice_limit(max_voices)?;
        Ok(Self {
            sample_rate_hz,
            max_voices,
            master_gain_q8: UNITY_MASTER_GAIN_Q8,
            next_generation: 1,
            total_samples_rendered: 0,
            stolen_voices: 0,
            voices: [VoiceSlot::default(); MAX_VOICES],
        })
    }

    /// Returns the configured sample rate in Hz.
    pub const fn sample_rate_hz(&self) -> u32 {
        self.sample_rate_hz
    }

    /// Returns the configured maximum active voice count (`1..=16`).
    pub const fn max_voices(&self) -> u8 {
        self.max_voices
    }

    /// Returns the current `Q8` master gain (`256 = 1.0x`).
    pub const fn master_gain_q8(&self) -> u16 {
        self.master_gain_q8
    }

    /// Sets the `Q8` master gain (`0..=MAX_MASTER_GAIN_Q8`).
    pub fn set_master_gain_q8(&mut self, gain_q8: u16) -> Result<(), MixerError> {
        validate_master_gain_q8(gain_q8)?;
        self.master_gain_q8 = gain_q8;
        Ok(())
    }

    /// Returns the total number of PCM frames rendered so far.
    pub const fn total_samples_rendered(&self) -> u64 {
        self.total_samples_rendered
    }

    /// Returns the total number of voice steals performed.
    pub const fn stolen_voices(&self) -> u64 {
        self.stolen_voices
    }

    /// Returns the number of currently active (non-idle) voices.
    pub fn active_voice_count(&self) -> usize {
        let limit = usize::from(self.max_voices).min(MAX_VOICES);
        let mut count = 0usize;
        for slot in &self.voices[..limit] {
            if slot.is_active() {
                count += 1;
            }
        }
        count
    }

    /// Triggers a new voice using `spec`, allocating an idle slot or stealing the
    /// lowest-priority active voice (preferring voices already in `Release`, then oldest).
    pub fn trigger_voice(&mut self, spec: &VoiceSpec) -> Result<VoiceHandle, MixerError> {
        spec.validate()?;
        let limit = usize::from(self.max_voices).min(MAX_VOICES);

        let mut chosen_idx: Option<usize> = None;
        for (idx, slot) in self.voices[..limit].iter().enumerate() {
            if !slot.is_active() {
                chosen_idx = Some(idx);
                break;
            }
        }

        let is_steal = chosen_idx.is_none();
        if is_steal {
            let mut best_idx: Option<usize> = None;
            let mut best_key: (u8, u8, u64) = (u8::MAX, 1, 0);
            for (idx, slot) in self.voices[..limit].iter().enumerate() {
                if slot.spec.priority <= spec.priority {
                    let not_releasing = u8::from(slot.stage != EnvStage::Release);
                    // Lower priority, then releasing before non-releasing, then oldest (largest age).
                    let key = (
                        slot.spec.priority,
                        not_releasing,
                        u64::MAX - slot.age_samples,
                    );
                    if best_idx.is_none() || key < best_key {
                        best_idx = Some(idx);
                        best_key = key;
                    }
                }
            }
            chosen_idx = best_idx;
        }

        let Some(slot_idx) = chosen_idx else {
            return Err(MixerError::NoVoiceAvailable);
        };

        if is_steal {
            self.stolen_voices = self.stolen_voices.saturating_add(1);
        }

        let gen_id = self.next_generation;
        self.next_generation = self.next_generation.wrapping_add(1).max(1);
        self.voices[slot_idx].start(*spec, gen_id);

        Ok(VoiceHandle {
            slot: slot_idx as u8,
            generation: gen_id,
        })
    }

    /// Transitions the voice identified by `handle` into its `Release` stage.
    pub fn release_voice(&mut self, handle: VoiceHandle) -> Result<(), MixerError> {
        let idx = usize::from(handle.slot);
        let limit = usize::from(self.max_voices).min(MAX_VOICES);
        if idx >= limit {
            return Err(MixerError::InvalidVoiceHandle);
        }
        let slot = &mut self.voices[idx];
        if slot.generation != handle.generation || !slot.is_active() {
            return Err(MixerError::InvalidVoiceHandle);
        }
        slot.trigger_release();
        Ok(())
    }

    /// Immediately silences all voices (`Idle`) without altering sample rate or master gain.
    pub fn stop_all(&mut self) {
        for slot in &mut self.voices {
            slot.stop();
        }
    }

    /// Renders a mono `i16` PCM block (`1..=MAX_BLOCK_SAMPLES` samples) with `0 B` heap allocation.
    pub fn render_block(&mut self, out: &mut [i16]) -> Result<usize, MixerError> {
        if out.is_empty() || out.len() > MAX_BLOCK_SAMPLES {
            return Err(MixerError::InvalidBlockSize);
        }
        let limit = usize::from(self.max_voices).min(MAX_VOICES);
        let gain = i64::from(self.master_gain_q8);

        for sample_out in out.iter_mut() {
            let mut acc: i64 = 0;
            for slot in &mut self.voices[..limit] {
                if slot.is_active() {
                    acc += i64::from(slot.step_sample());
                }
            }
            let gained = (acc * gain) >> 8;
            *sample_out = soft_clip_i16(gained);
            self.total_samples_rendered = self.total_samples_rendered.saturating_add(1);
        }

        Ok(out.len())
    }

    /// Renders an interleaved stereo `[L, R, L, R, ...]` `i16` PCM block
    /// (`1..=MAX_BLOCK_SAMPLES` frames, i.e., `out_interleaved.len()` even and `<= 4_096`)
    /// with `0 B` heap allocation.
    pub fn render_stereo_block(
        &mut self,
        out_interleaved: &mut [i16],
    ) -> Result<usize, MixerError> {
        if out_interleaved.is_empty() || (out_interleaved.len() & 1) != 0 {
            return Err(MixerError::InvalidBlockSize);
        }
        let frames = out_interleaved.len() / 2;
        if frames > MAX_BLOCK_SAMPLES {
            return Err(MixerError::InvalidBlockSize);
        }

        let limit = usize::from(self.max_voices).min(MAX_VOICES);
        let master_gain = i64::from(self.master_gain_q8);

        for frame in 0..frames {
            let mut acc_l: i64 = 0;
            let mut acc_r: i64 = 0;
            for slot in &mut self.voices[..limit] {
                if slot.is_active() {
                    let pan = i64::from(slot.spec.pan);
                    let left_q8 = (128 - pan).clamp(0, 255);
                    let right_q8 = (128 + pan).clamp(0, 255);
                    let mono = i64::from(slot.step_sample());
                    acc_l += (mono * left_q8) >> 7;
                    acc_r += (mono * right_q8) >> 7;
                }
            }
            let gained_l = (acc_l * master_gain) >> 8;
            let gained_r = (acc_r * master_gain) >> 8;
            out_interleaved[frame * 2] = soft_clip_i16(gained_l);
            out_interleaved[frame * 2 + 1] = soft_clip_i16(gained_r);
            self.total_samples_rendered = self.total_samples_rendered.saturating_add(1);
        }

        Ok(frames)
    }

    /// Computes a deterministic FIPS 180-4 SHA-256 digest of the mixer configuration
    /// and all active voice states (`0 B` heap allocation).
    pub fn mixer_digest(&self) -> [u8; 32] {
        let mut h = Sha256Hasher::new();
        h.update(MIXER_DIGEST_DOMAIN);
        h.update(&self.sample_rate_hz.to_le_bytes());
        h.update(&[self.max_voices]);
        h.update(&self.master_gain_q8.to_le_bytes());
        h.update(&self.next_generation.to_le_bytes());
        h.update(&self.total_samples_rendered.to_le_bytes());
        h.update(&self.stolen_voices.to_le_bytes());

        let limit = usize::from(self.max_voices).min(MAX_VOICES);
        for slot in &self.voices[..limit] {
            let stage_tag = match slot.stage {
                EnvStage::Idle => 0u8,
                EnvStage::Attack => 1u8,
                EnvStage::Decay => 2u8,
                EnvStage::Sustain => 3u8,
                EnvStage::Release => 4u8,
            };
            h.update(&[stage_tag]);
            if slot.is_active() {
                h.update(&[
                    slot.spec.waveform.tag(),
                    slot.spec.waveform.duty_byte(),
                    slot.spec.volume_q8,
                    slot.spec.pan as u8,
                    slot.spec.priority,
                ]);
                h.update(&slot.spec.phase_inc.to_le_bytes());
                h.update(&slot.spec.envelope.attack_ticks.to_le_bytes());
                h.update(&slot.spec.envelope.decay_ticks.to_le_bytes());
                h.update(&slot.spec.envelope.sustain_q15.to_le_bytes());
                h.update(&slot.spec.envelope.release_ticks.to_le_bytes());
                h.update(&slot.generation.to_le_bytes());
                h.update(&slot.phase.to_le_bytes());
                h.update(&slot.lfsr.to_le_bytes());
                h.update(&slot.env_level_q15.to_le_bytes());
                h.update(&slot.stage_pos.to_le_bytes());
                h.update(&slot.release_start_q15.to_le_bytes());
                h.update(&slot.age_samples.to_le_bytes());
            }
        }
        h.digest()
    }
}

// ---------------------------------------------------------------------------
// Canonical Little-Endian `GAM1` Patch Codec
// ---------------------------------------------------------------------------

/// Serializable mixer patch / preset containing configuration and up to `MAX_VOICES` voice specs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AudioPatch {
    /// Sample rate in Hz (`1..=MAX_SAMPLE_RATE_HZ`).
    pub sample_rate_hz: u32,
    /// Active voice limit (`1..=MAX_VOICES`).
    pub max_voices: u8,
    /// Master gain in `Q8` (`0..=MAX_MASTER_GAIN_Q8`).
    pub master_gain_q8: u16,
    /// Number of valid entries in `voices` (`0..=max_voices`).
    pub voice_count: u8,
    /// Fixed-capacity array of voice specifications.
    pub voices: [VoiceSpec; MAX_VOICES],
}

impl Default for AudioPatch {
    fn default() -> Self {
        Self {
            sample_rate_hz: SAMPLE_RATE_44100,
            max_voices: MAX_VOICES as u8,
            master_gain_q8: UNITY_MASTER_GAIN_Q8,
            voice_count: 0,
            voices: [VoiceSpec::default(); MAX_VOICES],
        }
    }
}

impl AudioPatch {
    /// Validates all header and voice fields in the patch.
    pub fn validate(&self) -> Result<(), MixerError> {
        validate_sample_rate(self.sample_rate_hz)?;
        validate_voice_limit(self.max_voices)?;
        validate_master_gain_q8(self.master_gain_q8)?;
        if self.voice_count > self.max_voices || usize::from(self.voice_count) > MAX_VOICES {
            return Err(MixerError::InvalidVoiceLimit);
        }
        let count = usize::from(self.voice_count);
        for voice in &self.voices[..count] {
            voice.validate()?;
        }
        Ok(())
    }

    /// Returns the exact encoded `GAM1` byte length for this patch.
    pub const fn encoded_len(&self) -> usize {
        GAM1_HEADER_BYTES + (self.voice_count as usize) * GAM1_VOICE_BYTES + SHA256_BYTES
    }
}

/// Encodes `patch` into canonical little-endian `GAM1` bytes with a trailing SHA-256 checksum.
///
/// Returns the number of bytes written to `out` (`0 B` heap allocation).
pub fn encode_patch(patch: &AudioPatch, out: &mut [u8]) -> Result<usize, MixerError> {
    patch.validate()?;
    let total_len = patch.encoded_len();
    if total_len > MAX_PATCH_BYTES {
        return Err(MixerError::MalformedPatch);
    }
    if out.len() < total_len {
        return Err(MixerError::BufferTooSmall);
    }

    out[0..4].copy_from_slice(&GAM1_MAGIC);
    out[4] = GAM1_VERSION;
    out[5..9].copy_from_slice(&patch.sample_rate_hz.to_le_bytes());
    out[9] = patch.max_voices;
    out[10..12].copy_from_slice(&patch.master_gain_q8.to_le_bytes());
    out[12] = patch.voice_count;

    let mut offset = GAM1_HEADER_BYTES;
    let count = usize::from(patch.voice_count);
    for voice in &patch.voices[..count] {
        out[offset] = voice.waveform.tag();
        out[offset + 1] = voice.waveform.duty_byte();
        out[offset + 2..offset + 6].copy_from_slice(&voice.phase_inc.to_le_bytes());
        out[offset + 6..offset + 8].copy_from_slice(&voice.envelope.attack_ticks.to_le_bytes());
        out[offset + 8..offset + 10].copy_from_slice(&voice.envelope.decay_ticks.to_le_bytes());
        out[offset + 10..offset + 12].copy_from_slice(&voice.envelope.sustain_q15.to_le_bytes());
        out[offset + 12..offset + 14].copy_from_slice(&voice.envelope.release_ticks.to_le_bytes());
        out[offset + 14] = voice.volume_q8;
        out[offset + 15] = voice.pan as u8;
        out[offset + 16] = voice.priority;
        offset += GAM1_VOICE_BYTES;
    }

    let digest = sha256(&out[..offset]);
    out[offset..offset + SHA256_BYTES].copy_from_slice(&digest);
    Ok(total_len)
}

/// Decodes canonical little-endian `GAM1` bytes into `dest`.
///
/// Validates magic, version, bounds, trailing SHA-256 checksum, and all voice fields
/// before mutating `dest` (atomic destination preservation on decode error, `0 B` heap allocation).
pub fn decode_patch(bytes: &[u8], dest: &mut AudioPatch) -> Result<(), MixerError> {
    if bytes.len() < GAM1_HEADER_BYTES + SHA256_BYTES || bytes.len() > MAX_PATCH_BYTES {
        return Err(MixerError::MalformedPatch);
    }
    if bytes[0..4] != GAM1_MAGIC || bytes[4] != GAM1_VERSION {
        return Err(MixerError::MalformedPatch);
    }

    let payload_len = bytes.len() - SHA256_BYTES;
    let expected_digest = sha256(&bytes[..payload_len]);
    if bytes[payload_len..] != expected_digest {
        return Err(MixerError::ChecksumMismatch);
    }

    let sample_rate_hz = u32::from_le_bytes([bytes[5], bytes[6], bytes[7], bytes[8]]);
    let max_voices = bytes[9];
    let master_gain_q8 = u16::from_le_bytes([bytes[10], bytes[11]]);
    let voice_count = bytes[12];

    validate_sample_rate(sample_rate_hz)?;
    validate_voice_limit(max_voices)?;
    validate_master_gain_q8(master_gain_q8)?;
    if voice_count > max_voices || usize::from(voice_count) > MAX_VOICES {
        return Err(MixerError::InvalidVoiceLimit);
    }

    let expected_len =
        GAM1_HEADER_BYTES + usize::from(voice_count) * GAM1_VOICE_BYTES + SHA256_BYTES;
    if bytes.len() != expected_len {
        return Err(MixerError::MalformedPatch);
    }

    let mut parsed = AudioPatch {
        sample_rate_hz,
        max_voices,
        master_gain_q8,
        voice_count,
        voices: [VoiceSpec::default(); MAX_VOICES],
    };

    let mut offset = GAM1_HEADER_BYTES;
    for slot in &mut parsed.voices[..usize::from(voice_count)] {
        let tag = bytes[offset];
        let duty_q8 = bytes[offset + 1];
        let waveform = match tag {
            0 => {
                validate_duty_cycle(duty_q8)?;
                Waveform::Square { duty_q8 }
            }
            1 => Waveform::Triangle,
            2 => Waveform::Sawtooth,
            3 => Waveform::LfsrNoise,
            _ => return Err(MixerError::MalformedPatch),
        };
        let phase_inc = u32::from_le_bytes([
            bytes[offset + 2],
            bytes[offset + 3],
            bytes[offset + 4],
            bytes[offset + 5],
        ]);
        let attack_ticks = u16::from_le_bytes([bytes[offset + 6], bytes[offset + 7]]);
        let decay_ticks = u16::from_le_bytes([bytes[offset + 8], bytes[offset + 9]]);
        let sustain_q15 = u16::from_le_bytes([bytes[offset + 10], bytes[offset + 11]]);
        let release_ticks = u16::from_le_bytes([bytes[offset + 12], bytes[offset + 13]]);
        let volume_q8 = bytes[offset + 14];
        let pan = bytes[offset + 15] as i8;
        let priority = bytes[offset + 16];

        let spec = VoiceSpec {
            waveform,
            phase_inc,
            envelope: AdsrEnvelope {
                attack_ticks,
                decay_ticks,
                sustain_q15,
                release_ticks,
            },
            volume_q8,
            pan,
            priority,
        };
        spec.validate()?;
        *slot = spec;
        offset += GAM1_VOICE_BYTES;
    }

    *dest = parsed;
    Ok(())
}
