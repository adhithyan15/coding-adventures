//! Multichannel planar `AudioBlock` with checked sizing and atomic conversion (`DAW02`).
//!
//! Layout is **channel-major** (`samples[ch * frames + frame]`):
//!
//! ```text
//!   ch 0: [ f_0, f_1, ..., f_{N-1} ]
//!   ch 1: [ f_0, f_1, ..., f_{N-1} ]
//!   ...
//!   ch C-1: [ f_0, f_1, ..., f_{N-1} ]
//! ```
//!
//! Channel-major storage keeps every channel's frame slice contiguous in memory
//! (`AudioBlock::channel(ch)` returns `&[f64]`) while bounding total sample count
//! via `checked_mul` (**CWE-190 / CWE-400**).

use crate::error::{
    checked_sample_count, f64_to_f32_audio, f64_to_f32_finite, f64_to_i16_pcm,
    flush_denormal_unchecked, validate_finite, validate_sample_rate, MixerError,
};

/// Bounded multichannel `f64` audio block (`1..=MAX_CHANNELS`, `1..=MAX_BLOCK_FRAMES`).
#[derive(Debug, Clone, PartialEq)]
pub struct AudioBlock {
    channels: usize,
    frames: usize,
    sample_rate_hz: f64,
    samples: Vec<f64>,
}

impl AudioBlock {
    /// Allocate a zero-initialized [`AudioBlock`] after validating bounds (**CWE-190 / CWE-369 / CWE-400**).
    pub fn new(channels: usize, frames: usize, sample_rate_hz: f64) -> Result<Self, MixerError> {
        let total = checked_sample_count(channels, frames)?;
        let sr = validate_sample_rate(sample_rate_hz)?;
        Ok(Self {
            channels,
            frames,
            sample_rate_hz: sr,
            samples: vec![0.0; total],
        })
    }

    /// Construct an [`AudioBlock`] from planar channel slices.
    ///
    /// Every channel slice must have identical non-zero frame length `<= MAX_BLOCK_FRAMES`,
    /// and every sample must be finite (**CWE-20**). Subnormals and `-0.0` are flushed to `+0.0`.
    pub fn from_channels(sample_rate_hz: f64, channel_data: &[&[f64]]) -> Result<Self, MixerError> {
        let channels = channel_data.len();
        let frames = channel_data.first().map(|s| s.len()).unwrap_or(0);
        let total = checked_sample_count(channels, frames)?;
        let sr = validate_sample_rate(sample_rate_hz)?;

        for (ch_idx, ch) in channel_data.iter().enumerate() {
            if ch.len() != frames {
                return Err(MixerError::DimensionMismatch {
                    expected: format!("{frames} frames in channel {ch_idx}"),
                    actual: format!("{} frames", ch.len()),
                });
            }
            for &s in *ch {
                let _ = validate_finite("sample", s)?;
            }
        }

        let mut samples = Vec::with_capacity(total);
        for ch in channel_data {
            for &s in *ch {
                samples.push(flush_denormal_unchecked(s));
            }
        }

        Ok(Self {
            channels,
            frames,
            sample_rate_hz: sr,
            samples,
        })
    }

    /// Construct an [`AudioBlock`] from interleaved `f64` samples (`frame * channels + ch`).
    pub fn from_interleaved_f64(
        channels: usize,
        frames: usize,
        sample_rate_hz: f64,
        interleaved: &[f64],
    ) -> Result<Self, MixerError> {
        let total = checked_sample_count(channels, frames)?;
        let sr = validate_sample_rate(sample_rate_hz)?;
        if interleaved.len() != total {
            return Err(MixerError::DimensionMismatch {
                expected: format!("{total} interleaved samples"),
                actual: format!("{} samples", interleaved.len()),
            });
        }
        for &s in interleaved {
            let _ = validate_finite("sample", s)?;
        }

        let mut samples = vec![0.0; total];
        for f in 0..frames {
            let base = f * channels;
            for ch in 0..channels {
                samples[ch * frames + f] = flush_denormal_unchecked(interleaved[base + ch]);
            }
        }

        Ok(Self {
            channels,
            frames,
            sample_rate_hz: sr,
            samples,
        })
    }

    /// Construct an [`AudioBlock`] from interleaved `f32` samples (`frame * channels + ch`).
    pub fn from_interleaved_f32(
        channels: usize,
        frames: usize,
        sample_rate_hz: f64,
        interleaved: &[f32],
    ) -> Result<Self, MixerError> {
        let total = checked_sample_count(channels, frames)?;
        let sr = validate_sample_rate(sample_rate_hz)?;
        if interleaved.len() != total {
            return Err(MixerError::DimensionMismatch {
                expected: format!("{total} interleaved samples"),
                actual: format!("{} samples", interleaved.len()),
            });
        }
        for &s in interleaved {
            let _ = validate_finite("sample", f64::from(s))?;
        }

        let mut samples = vec![0.0; total];
        for f in 0..frames {
            let base = f * channels;
            for ch in 0..channels {
                samples[ch * frames + f] =
                    flush_denormal_unchecked(f64::from(interleaved[base + ch]));
            }
        }

        Ok(Self {
            channels,
            frames,
            sample_rate_hz: sr,
            samples,
        })
    }

    /// Number of channels (`1..=MAX_CHANNELS`).
    #[inline]
    pub fn channels(&self) -> usize {
        self.channels
    }

    /// Number of frames per channel (`1..=MAX_BLOCK_FRAMES`).
    #[inline]
    pub fn frames(&self) -> usize {
        self.frames
    }

    /// Sample rate in Hertz.
    #[inline]
    pub fn sample_rate_hz(&self) -> f64 {
        self.sample_rate_hz
    }

    /// Total sample count (`channels * frames`).
    #[inline]
    pub fn sample_count(&self) -> usize {
        self.samples.len()
    }

    /// Read-only view of all planar channel-major samples.
    #[inline]
    pub fn samples(&self) -> &[f64] {
        &self.samples
    }

    /// Zero all samples in the block to `+0.0`.
    #[inline]
    pub fn clear(&mut self) {
        self.samples.fill(0.0);
    }

    /// Flush all subnormals and `-0.0` in-place to `+0.0`, failing if any sample is non-finite.
    pub fn sanitize(&mut self) -> Result<(), MixerError> {
        for &s in &self.samples {
            if !s.is_finite() {
                return Err(MixerError::NonFiniteOutput);
            }
        }
        for s in &mut self.samples {
            *s = flush_denormal_unchecked(*s);
        }
        Ok(())
    }

    /// Return an immutable slice for channel `ch`.
    pub fn channel(&self, ch: usize) -> Result<&[f64], MixerError> {
        if ch >= self.channels {
            return Err(MixerError::OutOfRange {
                field: "channel",
                detail: format!("channel {ch} >= {}", self.channels),
            });
        }
        let start = ch * self.frames;
        Ok(&self.samples[start..start + self.frames])
    }

    /// Return a mutable slice for channel `ch`.
    pub fn channel_mut(&mut self, ch: usize) -> Result<&mut [f64], MixerError> {
        if ch >= self.channels {
            return Err(MixerError::OutOfRange {
                field: "channel",
                detail: format!("channel {ch} >= {}", self.channels),
            });
        }
        let start = ch * self.frames;
        Ok(&mut self.samples[start..start + self.frames])
    }

    /// Verify matching geometry `(channels, frames, sample_rate_hz)` with `other`.
    pub fn check_compatible(&self, other: &Self) -> Result<(), MixerError> {
        if self.channels != other.channels || self.frames != other.frames {
            return Err(MixerError::DimensionMismatch {
                expected: format!("{}ch x {}fr", self.channels, self.frames),
                actual: format!("{}ch x {}fr", other.channels, other.frames),
            });
        }
        if (self.sample_rate_hz - other.sample_rate_hz).abs() > f64::EPSILON {
            return Err(MixerError::DimensionMismatch {
                expected: format!("{} Hz", self.sample_rate_hz),
                actual: format!("{} Hz", other.sample_rate_hz),
            });
        }
        Ok(())
    }

    /// Atomically copy `src` into `self` (validates geometry and all samples first).
    pub fn copy_from(&mut self, src: &Self) -> Result<(), MixerError> {
        self.check_compatible(src)?;
        for &s in &src.samples {
            let _ = validate_finite("sample", s)?;
        }
        for (dst, &s) in self.samples.iter_mut().zip(src.samples.iter()) {
            *dst = flush_denormal_unchecked(s);
        }
        Ok(())
    }

    /// Atomically accumulate `src * gain` into `self`.
    ///
    /// Validates geometry, `gain`, every sample in `src`, and every resulting sum
    /// before mutating `self` so errors never leave partial sums in `self`.
    pub fn accumulate_from(&mut self, src: &Self, gain: f64) -> Result<(), MixerError> {
        self.check_compatible(src)?;
        let g = validate_finite("gain", gain)?;
        for (&dst_s, &src_s) in self.samples.iter().zip(src.samples.iter()) {
            if !dst_s.is_finite() || !src_s.is_finite() {
                return Err(MixerError::NonFiniteInput { field: "sample" });
            }
            let sum = dst_s + src_s * g;
            if !sum.is_finite() {
                return Err(MixerError::NonFiniteOutput);
            }
        }
        for (dst_s, &src_s) in self.samples.iter_mut().zip(src.samples.iter()) {
            *dst_s = flush_denormal_unchecked(*dst_s + src_s * g);
        }
        Ok(())
    }

    /// Export samples atomically to interleaved `f64` (`frame * channels + ch`).
    pub fn to_interleaved_f64(&self, out: &mut [f64]) -> Result<(), MixerError> {
        if out.len() != self.samples.len() {
            return Err(MixerError::DimensionMismatch {
                expected: format!("{} samples", self.samples.len()),
                actual: format!("{} samples", out.len()),
            });
        }
        for &s in &self.samples {
            if !s.is_finite() {
                return Err(MixerError::NonFiniteOutput);
            }
        }
        for f in 0..self.frames {
            let base = f * self.channels;
            for ch in 0..self.channels {
                out[base + ch] = flush_denormal_unchecked(self.samples[ch * self.frames + f]);
            }
        }
        Ok(())
    }

    /// Export samples atomically to interleaved `f32` clamped to `[-1.0, 1.0]` (**CWE-681**).
    pub fn to_interleaved_f32(&self, out: &mut [f32]) -> Result<(), MixerError> {
        if out.len() != self.samples.len() {
            return Err(MixerError::DimensionMismatch {
                expected: format!("{} samples", self.samples.len()),
                actual: format!("{} samples", out.len()),
            });
        }
        for &s in &self.samples {
            let _ = f64_to_f32_audio(s)?;
        }
        for f in 0..self.frames {
            let base = f * self.channels;
            for ch in 0..self.channels {
                out[base + ch] = f64_to_f32_audio(self.samples[ch * self.frames + f])?;
            }
        }
        Ok(())
    }

    /// Export samples atomically to interleaved `f32` clamped to finite `f32` bounds (**CWE-681**).
    pub fn to_interleaved_f32_finite(&self, out: &mut [f32]) -> Result<(), MixerError> {
        if out.len() != self.samples.len() {
            return Err(MixerError::DimensionMismatch {
                expected: format!("{} samples", self.samples.len()),
                actual: format!("{} samples", out.len()),
            });
        }
        for &s in &self.samples {
            let _ = f64_to_f32_finite(s)?;
        }
        for f in 0..self.frames {
            let base = f * self.channels;
            for ch in 0..self.channels {
                out[base + ch] = f64_to_f32_finite(self.samples[ch * self.frames + f])?;
            }
        }
        Ok(())
    }

    /// Export samples atomically to interleaved `i16` PCM clamped to `[-1.0, 1.0]` (**CWE-681**).
    pub fn to_interleaved_i16(&self, out: &mut [i16]) -> Result<(), MixerError> {
        if out.len() != self.samples.len() {
            return Err(MixerError::DimensionMismatch {
                expected: format!("{} samples", self.samples.len()),
                actual: format!("{} samples", out.len()),
            });
        }
        for &s in &self.samples {
            let _ = f64_to_i16_pcm(s)?;
        }
        for f in 0..self.frames {
            let base = f * self.channels;
            for ch in 0..self.channels {
                out[base + ch] = f64_to_i16_pcm(self.samples[ch * self.frames + f])?;
            }
        }
        Ok(())
    }
}
