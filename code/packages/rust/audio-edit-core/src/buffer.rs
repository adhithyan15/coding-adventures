//! Immutable backing audio buffer pool (`BufferId` and `AudioSource`) for `audio-edit-core`.
//!
//! Backing audio buffers are write-once immutable assets stored in an
//! [`crate::AudioDocument`]. Editing operations (`cut`, `copy`, `paste`,
//! `split`, `trim`, `silence`, `reverse`, `invert`, `apply_fade`,
//! `crossfade_join`) manipulate lightweight piece-table descriptors rather than
//! copying or mutating backing sample arrays.

use crate::error::{
    canonicalize_sample, validate_channel_count, validate_sample_rate, EditError,
    MAX_SAMPLE_AMPLITUDE, MAX_TOTAL_FRAMES,
};

/// Opaque handle identifying an immutable [`AudioSource`] registered in an
/// [`crate::AudioDocument`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct BufferId(pub u32);

impl BufferId {
    /// Construct a `BufferId` from its raw `u32` index.
    #[inline]
    pub const fn new(raw: u32) -> Self {
        Self(raw)
    }

    /// Return the raw `u32` identifier.
    #[inline]
    pub const fn as_u32(self) -> u32 {
        self.0
    }
}

/// Validated, immutable multi-channel `f64` audio buffer.
///
/// Enforces:
/// - `sample_rate_hz` in `[8000, 384000]`
/// - `1 <= channel_count <= MAX_CHANNELS` (`16`)
/// - Uniform channel frame length `1 <= len_frames <= MAX_TOTAL_FRAMES`
/// - Every sample finite (`!is_nan() && !is_infinite()`), bounded by
///   `MAX_SAMPLE_AMPLITUDE` (`1.0e6`), and FTZ-canonicalized
///   (`-0.0` and `|x| < SUBNORMAL_THRESHOLD` flushed to `+0.0`).
#[derive(Debug, Clone, PartialEq)]
pub struct AudioSource {
    sample_rate_hz: u32,
    channels: Vec<Vec<f64>>,
    len_frames: u64,
}

impl AudioSource {
    /// Validate and construct an immutable `AudioSource`.
    pub fn new(sample_rate_hz: u32, channels: Vec<Vec<f64>>) -> Result<Self, EditError> {
        let sr = validate_sample_rate(sample_rate_hz)?;
        let ch_count = validate_channel_count(channels.len())?;

        let frame_count = channels[0].len();
        if frame_count == 0 {
            return Err(EditError::InvalidParameter {
                field: "channels",
                reason: "audio source must contain at least 1 frame".to_string(),
            });
        }
        let len_frames = u64::try_from(frame_count).map_err(|_| EditError::LimitExceeded {
            limit: "MAX_TOTAL_FRAMES",
            actual: u64::MAX,
            max: MAX_TOTAL_FRAMES,
        })?;
        if len_frames > MAX_TOTAL_FRAMES {
            return Err(EditError::LimitExceeded {
                limit: "MAX_TOTAL_FRAMES",
                actual: len_frames,
                max: MAX_TOTAL_FRAMES,
            });
        }

        let mut clean_channels = Vec::with_capacity(ch_count);
        for (ch_idx, ch) in channels.into_iter().enumerate() {
            if ch.len() != frame_count {
                return Err(EditError::InvalidParameter {
                    field: "channels",
                    reason: format!(
                        "channel {ch_idx} length {} does not match channel 0 length {frame_count}",
                        ch.len()
                    ),
                });
            }
            let mut clean_samples = Vec::with_capacity(frame_count);
            for sample in ch {
                let clean = canonicalize_sample("sample", sample)?;
                if clean.abs() > MAX_SAMPLE_AMPLITUDE {
                    return Err(EditError::InvalidParameter {
                        field: "sample",
                        reason: format!(
                            "|{clean}| exceeds MAX_SAMPLE_AMPLITUDE ({MAX_SAMPLE_AMPLITUDE})"
                        ),
                    });
                }
                clean_samples.push(clean);
            }
            clean_channels.push(clean_samples);
        }

        Ok(Self {
            sample_rate_hz: sr,
            channels: clean_channels,
            len_frames,
        })
    }

    /// Return the audio sample rate in Hertz.
    #[inline]
    pub fn sample_rate_hz(&self) -> u32 {
        self.sample_rate_hz
    }

    /// Return the number of channels (`1..=MAX_CHANNELS`).
    #[inline]
    pub fn channel_count(&self) -> usize {
        self.channels.len()
    }

    /// Return the number of frames in each channel.
    #[inline]
    pub fn len_frames(&self) -> u64 {
        self.len_frames
    }

    /// Borrow the canonicalized per-channel sample slices `[channel][frame]`.
    #[inline]
    pub fn channels(&self) -> &[Vec<f64>] {
        &self.channels
    }

    /// Read one sample at `(channel, frame)` with bounds validation.
    #[inline]
    pub fn sample_at(&self, channel: usize, frame: u64) -> Result<f64, EditError> {
        let ch = self.channels.get(channel).ok_or(EditError::OutOfBounds {
            context: "source channel index",
        })?;
        let idx = usize::try_from(frame).map_err(|_| EditError::OutOfBounds {
            context: "source frame index",
        })?;
        ch.get(idx).copied().ok_or(EditError::OutOfBounds {
            context: "source frame index",
        })
    }
}
