//! # Ricoh 2A03 Non-Linear Audio Mixer & Substrate Bridge
//!
//! The Ricoh 2A03 does **not** sum its five sound channels linearly. Instead,
//! hardware resistor ladders feed two independent non-linear DAC stages (Pulse
//! and Triangle/Noise/DMC), producing characteristic compression when multiple
//! channels play simultaneously:
//!
//! $$\text{pulse\_out} = \frac{95.88}{\dfrac{8128.0}{p_1 + p_2} + 100.0}$$
//!
//! $$\text{tnd\_out} = \frac{159.79}{\dfrac{1.0}{\frac{\text{tri}}{8227.0} + \frac{\text{noise}}{12241.0} + \frac{\text{dmc}}{22638.0}} + 100.0}$$
//!
//! All division operations are explicitly zero-guarded (CWE-369) and produce
//! strictly finite `f32` values in `[0.0, 1.0]`. A zero-allocation first-order
//! DC-blocking filter centers active waveforms around `0.0` for signed 16-bit
//! PCM output without invoking `std` `libm` functions.

use audio_mixer_realtime::{mix_channels_into, PcmRingBuffer, RealtimeMixerState};
use pcm_audio::{clamp_to_pcm16, PcmAudio, PcmFormat, PCM16_MAX, PCM16_MIN};

use crate::error::NesApuMapperError;

/// Inclusive minimum supported output sample rate in Hz (8 kHz).
pub const MIN_SAMPLE_RATE_HZ: u32 = 8_000;

/// Inclusive maximum supported output sample rate in Hz (192 kHz).
pub const MAX_SAMPLE_RATE_HZ: u32 = 192_000;

/// Validates that `sample_rate_hz` lies within `8_000..=192_000` Hz.
///
/// # Errors
///
/// Returns [`NesApuMapperError::InvalidSampleRate`] if out of range.
pub const fn validate_sample_rate(sample_rate_hz: u32) -> Result<bool, NesApuMapperError> {
    if sample_rate_hz >= MIN_SAMPLE_RATE_HZ && sample_rate_hz <= MAX_SAMPLE_RATE_HZ {
        Ok(true)
    } else {
        Err(NesApuMapperError::InvalidSampleRate {
            rate_hz: sample_rate_hz,
            min_hz: MIN_SAMPLE_RATE_HZ,
            max_hz: MAX_SAMPLE_RATE_HZ,
        })
    }
}

/// Evaluates the authentic Ricoh 2A03 non-linear mixer in `[0.0, 1.0]`.
///
/// Channel inputs are clamped to hardware DAC widths (`pulse1`/`pulse2`/`triangle`/
/// `noise` in `0..=15`, `dmc` in `0..=127`). Every division is zero-guarded
/// (CWE-369), guaranteeing finite output for all inputs (including all-zero).
#[inline]
pub fn mix_2a03_nonlinear(pulse1: u8, pulse2: u8, triangle: u8, noise: u8, dmc: u8) -> f32 {
    let p1 = if pulse1 > 15 { 15 } else { pulse1 };
    let p2 = if pulse2 > 15 { 15 } else { pulse2 };
    let tri = if triangle > 15 { 15 } else { triangle };
    let nse = if noise > 15 { 15 } else { noise };
    let d = if dmc > 127 { 127 } else { dmc };

    let pulse_sum = (p1 as f32) + (p2 as f32);
    let pulse_out = if pulse_sum > 0.0 {
        95.88 / ((8128.0 / pulse_sum) + 100.0)
    } else {
        0.0
    };

    let tnd_sum = (tri as f32) / 8227.0 + (nse as f32) / 12241.0 + (d as f32) / 22638.0;
    let tnd_out = if tnd_sum > 0.0 {
        159.79 / ((1.0 / tnd_sum) + 100.0)
    } else {
        0.0
    };

    let mixed = pulse_out + tnd_out;
    if mixed.is_finite() {
        mixed.clamp(0.0, 1.0)
    } else {
        0.0
    }
}

/// Zero-allocation first-order high-pass DC blocker for centering unipolar 2A03
/// DAC output (`[0.0, 1.0]`) onto bipolar `[-1.0, 1.0]` PCM without shifting silence.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DcBlocker {
    prev_input: f32,
    prev_output: f32,
    coeff: f32,
}

impl Default for DcBlocker {
    fn default() -> Self {
        Self::new()
    }
}

impl DcBlocker {
    /// Creates a new DC blocker initialized at zero (`R = 0.996`).
    pub const fn new() -> Self {
        Self {
            prev_input: 0.0,
            prev_output: 0.0,
            coeff: 0.996,
        }
    }

    /// Resets filter history to zero.
    pub fn reset(&mut self) {
        self.prev_input = 0.0;
        self.prev_output = 0.0;
    }

    /// Filters one finite sample in `[0.0, 1.0]` into bipolar `[-1.0, 1.0]`.
    #[inline]
    pub fn process(&mut self, input: f32) -> f32 {
        let x = if input.is_finite() { input } else { 0.0 };
        let y = x - self.prev_input + self.coeff * self.prev_output;
        let finite_y = if y.is_finite() {
            y.clamp(-1.0, 1.0)
        } else {
            0.0
        };
        self.prev_input = x;
        self.prev_output = finite_y;
        finite_y
    }
}

/// Quantizes a finite `f32` sample in `[-1.0, 1.0]` into signed 16-bit PCM
/// without invoking `std` `libm` rounding functions.
///
/// # Errors
///
/// Returns [`NesApuMapperError::NonFiniteAudioSample`] if `sample` is `NaN` or `±Inf`.
#[inline]
pub fn quantize_f32_to_i16(sample: f32) -> Result<i16, NesApuMapperError> {
    if !sample.is_finite() {
        return Err(NesApuMapperError::NonFiniteAudioSample);
    }
    let bounded = sample.clamp(-1.0, 1.0) as f64;
    let scaled = if bounded >= 0.0 {
        bounded * (PCM16_MAX as f64) + 0.5
    } else {
        bounded * (-(PCM16_MIN as f64)) - 0.5
    };
    Ok(clamp_to_pcm16(scaled as i64))
}

/// Wraps a rendered `i16` mono APU sample slice into a [`pcm_audio::PcmAudio`]
/// container at `sample_rate_hz`.
///
/// # Errors
///
/// Returns [`NesApuMapperError::InvalidSampleRate`] if `sample_rate_hz` is
/// outside `8_000..=192_000` Hz, or [`NesApuMapperError::AudioExportError`] if
/// [`PcmAudio::from_i16`] rejects the buffer.
pub fn export_apu_to_pcm_audio(
    samples: &[i16],
    sample_rate_hz: u32,
) -> Result<PcmAudio, NesApuMapperError> {
    validate_sample_rate(sample_rate_hz)?;
    let format = PcmFormat::mono_16bit(sample_rate_hz as f64)
        .map_err(|_| NesApuMapperError::AudioExportError)?;
    PcmAudio::from_i16(samples.to_vec(), format, 0.0)
        .map_err(|_| NesApuMapperError::AudioExportError)
}

/// Pushes rendered `i16` APU samples into an [`audio_mixer_realtime::PcmRingBuffer`]
/// with **zero heap allocation**.
///
/// # Errors
///
/// Returns [`NesApuMapperError::AudioExportError`] if the ring buffer lacks
/// capacity for `samples`.
pub fn push_apu_samples_to_ring_buffer<const N: usize>(
    samples: &[i16],
    ring: &mut PcmRingBuffer<N>,
) -> Result<usize, NesApuMapperError> {
    ring.push_slice(samples)
        .map_err(|_| NesApuMapperError::AudioExportError)
}

/// Mixes APU voice slices through [`audio_mixer_realtime::mix_channels_into`]
/// into `out_mono` with **zero heap allocation**.
///
/// # Errors
///
/// Returns [`NesApuMapperError::AudioExportError`] if the realtime mixer
/// rejects the state or buffers.
pub fn mix_apu_with_realtime_mixer(
    mixer: &mut RealtimeMixerState,
    sources: &[&[i16]],
    out_mono: &mut [i16],
) -> Result<usize, NesApuMapperError> {
    mix_channels_into(mixer, sources, out_mono).map_err(|_| NesApuMapperError::AudioExportError)
}
