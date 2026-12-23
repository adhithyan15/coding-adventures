//! Multi-resolution waveform mipmap peak pyramid (`AUD07`).
//!
//! [`WaveformPyramid`] maintains up to [`MAX_LEVELS`] (`20`) mipmap levels with
//! strides `2^k` (`k in 0..20`) for up to [`MAX_CHANNELS`] (`16`) audio channels
//! and [`MAX_SOURCE_FRAMES`] (`2^28`) frames per channel.
//!
//! - **Incremental construction (`push_chunk`)**: appends new chunks and stages
//!   only the newly appended slices plus at most one overwritten tail block per
//!   level across levels `1..MAX_LEVELS` (`O(chunk_frames)`, zero full-pyramid
//!   `.clone()`).
//! - **Incremental dirty-range recompute (`update_dirty_range`)**: overwrites
//!   `[start_frame, end_frame)` and propagates only the dirty ancestor blocks
//!   upward (`O(dirty_len + MAX_LEVELS)`).
//! - **`O(1)` zoom/pan queries (`query_peaks`)**: picks the coarsest mip level
//!   whose `stride <= bucket_frames.max(1)` and performs a bounded iterative
//!   segment-tree walk over `[b_start, b_end)` (`<= 2 * MAX_LEVELS` nodes for
//!   spans `<= 2^19`), guaranteeing exact sample `min`/`max` extrema and
//!   non-negative FTZ-canonicalized `rms`.

use crate::budget::WorkBudget;
use crate::error::{
    canonicalize_sample_f32, canonicalize_sample_f64_to_f32, checked_alloc_count, flush_ftz_f32,
    validate_channel_count, validate_sample_rate, PeaksError, MAX_CHUNK_FRAMES, MAX_LEVELS,
    MAX_QUERY_BINS,
};
use crate::warrant_ops::{
    compute_bucket_span_u64, select_mip_level_u64, validate_chunk_bounds_u64,
    validate_frame_range_u64,
};
use pcm_audio::{pcm16_to_f32, PcmAudio};

/// Summary statistics for a contiguous span of audio samples.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WaveformPeak {
    /// Exact minimum sample amplitude across the covered span.
    pub min: f32,
    /// Exact maximum sample amplitude across the covered span.
    pub max: f32,
    /// Root-mean-square amplitude (`>= 0.0`, FTZ-canonicalized).
    pub rms: f32,
}

/// Output of [`WaveformPyramid::query_peaks`].
#[derive(Debug, Clone, PartialEq)]
pub struct PeakQueryResult {
    /// Queried channel index (`0..channels`).
    pub channel: usize,
    /// Start frame of the queried range (inclusive).
    pub start_frame: u64,
    /// End frame of the queried range (exclusive).
    pub end_frame: u64,
    /// Coarsest selected mipmap level (`0..MAX_LEVELS`) with `stride <= bucket_frames.max(1)`.
    pub mip_level: usize,
    /// Stride (`2^mip_level`) of `mip_level`.
    pub stride: u64,
    /// Exact per-bucket peaks covering `[start_frame, end_frame)`.
    pub peaks: Vec<WaveformPeak>,
}

/// Headless multi-channel mipmap waveform peak pyramid.
#[derive(Debug, Clone, PartialEq)]
pub struct WaveformPyramid {
    channels: usize,
    sample_rate_hz: u32,
    total_frames: u64,
    /// `[channel][level][block_idx]` where `level in 0..MAX_LEVELS`.
    levels: Vec<Vec<Vec<WaveformPeak>>>,
}

impl WaveformPyramid {
    /// Construct an empty [`WaveformPyramid`] with `channels` (`1..=MAX_CHANNELS`)
    /// and `sample_rate_hz` (`8000..=384000`).
    pub fn new(channels: usize, sample_rate_hz: u32) -> Result<Self, PeaksError> {
        let channels = validate_channel_count(channels)?;
        let sample_rate_hz = validate_sample_rate(sample_rate_hz)?;
        let levels = vec![vec![Vec::new(); MAX_LEVELS]; channels];
        Ok(Self {
            channels,
            sample_rate_hz,
            total_frames: 0,
            levels,
        })
    }

    /// Construct a [`WaveformPyramid`] directly from `[channel][frame]` `f32` slices.
    pub fn from_samples(sample_rate_hz: u32, channels: &[&[f32]]) -> Result<Self, PeaksError> {
        let mut budget = WorkBudget::default_max();
        Self::from_samples_with_budget(sample_rate_hz, channels, &mut budget)
    }

    /// Construct a [`WaveformPyramid`] from `[channel][frame]` `f32` slices charging `budget`.
    pub fn from_samples_with_budget(
        sample_rate_hz: u32,
        channels: &[&[f32]],
        budget: &mut WorkBudget,
    ) -> Result<Self, PeaksError> {
        let mut pyr = Self::new(channels.len(), sample_rate_hz)?;
        pyr.push_chunk_with_budget(channels, budget)?;
        Ok(pyr)
    }

    /// Construct a [`WaveformPyramid`] directly from `[channel][frame]` `f64` slices.
    pub fn from_samples_f64(sample_rate_hz: u32, channels: &[&[f64]]) -> Result<Self, PeaksError> {
        let mut budget = WorkBudget::default_max();
        Self::from_samples_f64_with_budget(sample_rate_hz, channels, &mut budget)
    }

    /// Construct a [`WaveformPyramid`] from `[channel][frame]` `f64` slices charging `budget`.
    pub fn from_samples_f64_with_budget(
        sample_rate_hz: u32,
        channels: &[&[f64]],
        budget: &mut WorkBudget,
    ) -> Result<Self, PeaksError> {
        let mut pyr = Self::new(channels.len(), sample_rate_hz)?;
        pyr.push_chunk_f64_with_budget(channels, budget)?;
        Ok(pyr)
    }

    /// Construct a [`WaveformPyramid`] from an interleaved [`pcm_audio::PcmAudio`] container.
    pub fn from_pcm_audio(pcm: &PcmAudio) -> Result<Self, PeaksError> {
        let mut budget = WorkBudget::default_max();
        Self::from_pcm_audio_with_budget(pcm, &mut budget)
    }

    /// Construct a [`WaveformPyramid`] from an interleaved [`pcm_audio::PcmAudio`]
    /// container, sharing one [`WorkBudget`] across all ingested chunks.
    pub fn from_pcm_audio_with_budget(
        pcm: &PcmAudio,
        budget: &mut WorkBudget,
    ) -> Result<Self, PeaksError> {
        let ch_count = pcm.format().channel_count() as usize;
        let sr_f64 = pcm.format().sample_rate_hz();
        if !sr_f64.is_finite() || sr_f64 <= 0.0 || sr_f64 > (u32::MAX as f64) {
            return Err(PeaksError::PcmFailure(format!(
                "invalid PCM sample rate {sr_f64}"
            )));
        }
        let sr = sr_f64.round() as u32;
        let mut pyr = Self::new(ch_count, sr)?;
        let samples = pcm.samples();
        if samples.is_empty() {
            return Ok(pyr);
        }
        if !samples.len().is_multiple_of(ch_count) {
            return Err(PeaksError::PcmFailure(
                "PCM sample buffer length is not divisible by channel count".to_string(),
            ));
        }
        let total = samples.len() / ch_count;

        let mut offset = 0usize;
        while offset < total {
            let chunk_frames = (total - offset).min(MAX_CHUNK_FRAMES);
            // Upfront work and cumulative memory check before allocating deinterleave buffers.
            let next_total =
                validate_chunk_bounds_u64(pyr.total_frames, chunk_frames as u64)?.frames;
            check_cumulative_pyramid_alloc(pyr.channels, next_total)?;
            let work = compute_dirty_work(pyr.channels, pyr.total_frames, next_total);
            budget.check_available(work)?;

            let mut per_ch = vec![Vec::with_capacity(chunk_frames); ch_count];
            for f in 0..chunk_frames {
                let base = (offset + f) * ch_count;
                for c in 0..ch_count {
                    per_ch[c].push(pcm16_to_f32(samples[base + c]));
                }
            }
            let refs: Vec<&[f32]> = per_ch.iter().map(|v| v.as_slice()).collect();
            pyr.push_chunk_with_budget(&refs, budget)?;
            offset += chunk_frames;
        }
        Ok(pyr)
    }

    /// Number of audio channels in this pyramid.
    pub fn channels(&self) -> usize {
        self.channels
    }

    /// Sample rate in Hertz.
    pub fn sample_rate_hz(&self) -> u32 {
        self.sample_rate_hz
    }

    /// Total frames currently stored per channel.
    pub fn total_frames(&self) -> u64 {
        self.total_frames
    }

    /// Number of mipmap levels (`MAX_LEVELS = 20`).
    pub fn num_levels(&self) -> usize {
        MAX_LEVELS
    }

    /// Direct read-only view of all blocks at `level` (`0..MAX_LEVELS`) for `channel`.
    pub fn level_peaks(&self, channel: usize, level: usize) -> Result<&[WaveformPeak], PeaksError> {
        if channel >= self.channels {
            return Err(PeaksError::OutOfBounds {
                context: "channel index exceeds pyramid channels",
            });
        }
        if level >= MAX_LEVELS {
            return Err(PeaksError::OutOfBounds {
                context: "mip level index >= MAX_LEVELS",
            });
        }
        Ok(&self.levels[channel][level])
    }

    /// Append a chunk of `[channel][frame]` `f32` samples with default [`WorkBudget`].
    pub fn push_chunk(&mut self, channels: &[&[f32]]) -> Result<(), PeaksError> {
        let mut budget = WorkBudget::default_max();
        self.push_chunk_with_budget(channels, &mut budget)
    }

    /// Append a chunk of `[channel][frame]` `f64` samples with default [`WorkBudget`].
    pub fn push_chunk_f64(&mut self, channels: &[&[f64]]) -> Result<(), PeaksError> {
        let mut budget = WorkBudget::default_max();
        self.push_chunk_f64_with_budget(channels, &mut budget)
    }

    /// Append a chunk of `[channel][frame]` `f32` samples charging `budget`
    /// directly upfront and inside every inner loop. Data state rolls back
    /// atomically on error; spent work remains charged to `budget`.
    pub fn push_chunk_with_budget(
        &mut self,
        channels: &[&[f32]],
        budget: &mut WorkBudget,
    ) -> Result<(), PeaksError> {
        let (chunk_frames, next_total) =
            self.validate_chunk_layout(channels.len(), channels.iter().map(|s| s.len()))?;
        let work = compute_dirty_work(self.channels, self.total_frames, next_total);
        budget.check_available(work)?;

        let mut clean = Vec::with_capacity(self.channels);
        for ch_slice in channels {
            let mut buf = Vec::with_capacity(chunk_frames);
            for &s in *ch_slice {
                budget.charge(1)?;
                buf.push(canonicalize_sample_f32("sample", s)?);
            }
            clean.push(buf);
        }
        self.apply_push_clean(clean, chunk_frames, next_total, budget)
    }

    /// Append a chunk of `[channel][frame]` `f64` samples charging `budget`
    /// directly upfront and inside every inner loop. Data state rolls back
    /// atomically on error; spent work remains charged to `budget`.
    pub fn push_chunk_f64_with_budget(
        &mut self,
        channels: &[&[f64]],
        budget: &mut WorkBudget,
    ) -> Result<(), PeaksError> {
        let (chunk_frames, next_total) =
            self.validate_chunk_layout(channels.len(), channels.iter().map(|s| s.len()))?;
        let work = compute_dirty_work(self.channels, self.total_frames, next_total);
        budget.check_available(work)?;

        let mut clean = Vec::with_capacity(self.channels);
        for ch_slice in channels {
            let mut buf = Vec::with_capacity(chunk_frames);
            for &s in *ch_slice {
                budget.charge(1)?;
                buf.push(canonicalize_sample_f64_to_f32("sample", s)?);
            }
            clean.push(buf);
        }
        self.apply_push_clean(clean, chunk_frames, next_total, budget)
    }

    /// Incrementally update `[start_frame, start_frame + len)` across all channels
    /// and propagate only the dirty ancestor blocks upward.
    pub fn update_dirty_range(
        &mut self,
        start_frame: u64,
        channels: &[&[f32]],
    ) -> Result<(), PeaksError> {
        let mut budget = WorkBudget::default_max();
        self.update_dirty_range_with_budget(start_frame, channels, &mut budget)
    }

    /// Incrementally update `[start_frame, start_frame + len)` with `f64` samples.
    pub fn update_dirty_range_f64(
        &mut self,
        start_frame: u64,
        channels: &[&[f64]],
    ) -> Result<(), PeaksError> {
        let mut budget = WorkBudget::default_max();
        self.update_dirty_range_f64_with_budget(start_frame, channels, &mut budget)
    }

    /// Incrementally update `[start_frame, start_frame + len)` charging `budget`
    /// directly upfront and per inner loop. Data state rolls back atomically on
    /// error; spent work remains charged to `budget`.
    pub fn update_dirty_range_with_budget(
        &mut self,
        start_frame: u64,
        channels: &[&[f32]],
        budget: &mut WorkBudget,
    ) -> Result<(), PeaksError> {
        let (dirty_frames, end_frame) =
            self.validate_dirty_layout(start_frame, channels.len(), channels.iter().map(|s| s.len()))?;
        let work = compute_dirty_work(self.channels, start_frame, end_frame);
        budget.check_available(work)?;

        let mut clean = Vec::with_capacity(self.channels);
        for ch_slice in channels {
            let mut buf = Vec::with_capacity(dirty_frames);
            for &s in *ch_slice {
                budget.charge(1)?;
                buf.push(canonicalize_sample_f32("sample", s)?);
            }
            clean.push(buf);
        }
        self.apply_dirty_clean(start_frame, end_frame, dirty_frames, clean, budget)
    }

    /// Incrementally update `[start_frame, start_frame + len)` with `f64` samples
    /// charging `budget` directly upfront and per inner loop.
    pub fn update_dirty_range_f64_with_budget(
        &mut self,
        start_frame: u64,
        channels: &[&[f64]],
        budget: &mut WorkBudget,
    ) -> Result<(), PeaksError> {
        let (dirty_frames, end_frame) =
            self.validate_dirty_layout(start_frame, channels.len(), channels.iter().map(|s| s.len()))?;
        let work = compute_dirty_work(self.channels, start_frame, end_frame);
        budget.check_available(work)?;

        let mut clean = Vec::with_capacity(self.channels);
        for ch_slice in channels {
            let mut buf = Vec::with_capacity(dirty_frames);
            for &s in *ch_slice {
                budget.charge(1)?;
                buf.push(canonicalize_sample_f64_to_f32("sample", s)?);
            }
            clean.push(buf);
        }
        self.apply_dirty_clean(start_frame, end_frame, dirty_frames, clean, budget)
    }

    /// Query `num_buckets` waveform peak buckets across `[start_frame, end_frame)`
    /// on `channel` using the coarsest mip level with `stride <= bucket_frames.max(1)`.
    pub fn query_peaks(
        &self,
        channel: usize,
        start_frame: u64,
        end_frame: u64,
        num_buckets: usize,
    ) -> Result<PeakQueryResult, PeaksError> {
        let mut budget = WorkBudget::default_max();
        self.query_peaks_with_budget(channel, start_frame, end_frame, num_buckets, &mut budget)
    }

    /// Query `num_buckets` waveform peak buckets charging `budget` directly
    /// upfront and per bucket/node step.
    pub fn query_peaks_with_budget(
        &self,
        channel: usize,
        start_frame: u64,
        end_frame: u64,
        num_buckets: usize,
        budget: &mut WorkBudget,
    ) -> Result<PeakQueryResult, PeaksError> {
        if channel >= self.channels {
            return Err(PeaksError::OutOfBounds {
                context: "channel index exceeds pyramid channels",
            });
        }
        if num_buckets == 0 {
            return Err(PeaksError::ZeroDivision {
                context: "query_peaks (num_buckets == 0)",
            });
        }
        if num_buckets > MAX_QUERY_BINS {
            return Err(PeaksError::LimitExceeded {
                limit: "MAX_QUERY_BINS",
                actual: num_buckets as u64,
                max: MAX_QUERY_BINS as u64,
            });
        }
        let (s, e) = validate_frame_range_u64(start_frame, end_frame, self.total_frames)?;
        let span = e - s;
        let bucket_frames = (span / (num_buckets as u64)).max(1);
        let mip = select_mip_level_u64(bucket_frames, MAX_LEVELS as u64)?;

        let alloc_n = checked_alloc_count(
            num_buckets as u64,
            std::mem::size_of::<WaveformPeak>(),
            "PeakQueryResult peaks",
        )?;
        // Each bucket executes at least 1 loop iteration in reduce_range_iterative.
        budget.check_available(num_buckets as u64)?;

        let ch_levels = &self.levels[channel];
        let mut peaks = Vec::with_capacity(alloc_n);

        for b in 0..(num_buckets as u64) {
            let (b_start, b_end) = compute_bucket_span_u64(s, e, num_buckets as u64, b)?;
            let peak =
                reduce_range_iterative(ch_levels, self.total_frames, b_start, b_end, budget)?;
            peaks.push(peak);
        }

        Ok(PeakQueryResult {
            channel,
            start_frame: s,
            end_frame: e,
            mip_level: mip.level as usize,
            stride: mip.stride,
            peaks,
        })
    }

    fn validate_chunk_layout<I: Iterator<Item = usize>>(
        &self,
        provided_channels: usize,
        mut lens: I,
    ) -> Result<(usize, u64), PeaksError> {
        if provided_channels != self.channels {
            return Err(PeaksError::InvalidParameter {
                field: "channels",
                reason: format!(
                    "expected {} channels, got {provided_channels}",
                    self.channels
                ),
            });
        }
        let chunk_frames = lens.next().ok_or(PeaksError::InvalidParameter {
            field: "channels",
            reason: "channels cannot be empty".to_string(),
        })?;
        for len in lens {
            if len != chunk_frames {
                return Err(PeaksError::InvalidParameter {
                    field: "channels",
                    reason: "all channels in chunk must have identical frame length".to_string(),
                });
            }
        }
        let next_total = validate_chunk_bounds_u64(self.total_frames, chunk_frames as u64)?.frames;
        check_cumulative_pyramid_alloc(self.channels, next_total)?;
        Ok((chunk_frames, next_total))
    }

    fn validate_dirty_layout<I: Iterator<Item = usize>>(
        &self,
        start_frame: u64,
        provided_channels: usize,
        mut lens: I,
    ) -> Result<(usize, u64), PeaksError> {
        if provided_channels != self.channels {
            return Err(PeaksError::InvalidParameter {
                field: "channels",
                reason: format!(
                    "expected {} channels, got {provided_channels}",
                    self.channels
                ),
            });
        }
        let dirty_frames = lens.next().ok_or(PeaksError::InvalidParameter {
            field: "channels",
            reason: "channels cannot be empty".to_string(),
        })?;
        for len in lens {
            if len != dirty_frames {
                return Err(PeaksError::InvalidParameter {
                    field: "channels",
                    reason: "all channels in dirty update must have identical frame length"
                        .to_string(),
                });
            }
        }
        if dirty_frames == 0 {
            return Err(PeaksError::InvalidParameter {
                field: "dirty_frames",
                reason: "dirty range length must be >= 1".to_string(),
            });
        }
        if dirty_frames > MAX_CHUNK_FRAMES {
            return Err(PeaksError::LimitExceeded {
                limit: "MAX_CHUNK_FRAMES",
                actual: dirty_frames as u64,
                max: MAX_CHUNK_FRAMES as u64,
            });
        }
        let end_frame = start_frame
            .checked_add(dirty_frames as u64)
            .ok_or(PeaksError::ArithmeticOverflow {
                context: "dirty range end",
            })?;
        let _ = validate_frame_range_u64(start_frame, end_frame, self.total_frames)?;
        Ok((dirty_frames, end_frame))
    }

    fn apply_push_clean(
        &mut self,
        clean: Vec<Vec<f32>>,
        chunk_frames: usize,
        next_total: u64,
        budget: &mut WorkBudget,
    ) -> Result<(), PeaksError> {
        let old_total = self.total_frames;

        // Build only newly appended level-0 slices and incremental ancestor tail
        // patches per channel (`<= 1` overwritten tail block per level), zero full clone.
        let mut l0_tails = Vec::with_capacity(self.channels);
        let mut patches_by_ch: Vec<Vec<(usize, usize, Vec<WaveformPeak>)>> =
            Vec::with_capacity(self.channels);

        for (ch, ch_samples) in clean.iter().enumerate() {
            let mut l0_new = Vec::with_capacity(chunk_frames);
            for &s in ch_samples {
                let rms = flush_ftz_f32(s.abs())?;
                l0_new.push(WaveformPeak {
                    min: s,
                    max: s,
                    rms,
                });
            }
            let patch = compute_dirty_patches(
                &self.levels[ch],
                old_total,
                next_total,
                next_total,
                old_total as usize,
                &l0_new,
                budget,
            )?;
            l0_tails.push(l0_new);
            patches_by_ch.push(patch);
        }

        // Atomic commit: apply staged tail patches without touching untouched prefix blocks.
        for (ch, (l0_new, patches)) in l0_tails.into_iter().zip(patches_by_ch).enumerate() {
            self.levels[ch][0].extend(l0_new);
            for (lvl, lo_idx, vals) in patches {
                let target = &mut self.levels[ch][lvl];
                let existing_len = target.len();
                let overlap = existing_len.saturating_sub(lo_idx).min(vals.len());
                if overlap > 0 {
                    target[lo_idx..lo_idx + overlap].copy_from_slice(&vals[..overlap]);
                }
                if overlap < vals.len() {
                    target.extend_from_slice(&vals[overlap..]);
                }
            }
        }
        self.total_frames = next_total;
        Ok(())
    }

    fn apply_dirty_clean(
        &mut self,
        start_frame: u64,
        end_frame: u64,
        dirty_frames: usize,
        clean: Vec<Vec<f32>>,
        budget: &mut WorkBudget,
    ) -> Result<(), PeaksError> {
        let start_idx =
            usize::try_from(start_frame).map_err(|_| PeaksError::ArithmeticOverflow {
                context: "dirty start_frame index",
            })?;

        let mut staged_l0 = Vec::with_capacity(self.channels);
        let mut patches_by_ch: Vec<Vec<(usize, usize, Vec<WaveformPeak>)>> =
            Vec::with_capacity(self.channels);

        for (ch, ch_samples) in clean.iter().enumerate() {
            let mut slice_peaks = Vec::with_capacity(dirty_frames);
            for &s in ch_samples {
                let rms = flush_ftz_f32(s.abs())?;
                slice_peaks.push(WaveformPeak {
                    min: s,
                    max: s,
                    rms,
                });
            }
            let patch = compute_dirty_patches(
                &self.levels[ch],
                start_frame,
                end_frame,
                self.total_frames,
                start_idx,
                &slice_peaks,
                budget,
            )?;
            staged_l0.push(slice_peaks);
            patches_by_ch.push(patch);
        }

        for (ch, (slice_peaks, patches)) in staged_l0.into_iter().zip(patches_by_ch).enumerate() {
            self.levels[ch][0][start_idx..start_idx + dirty_frames].copy_from_slice(&slice_peaks);
            for (lvl, lo_idx, vals) in patches {
                let target = &mut self.levels[ch][lvl];
                target[lo_idx..lo_idx + vals.len()].copy_from_slice(&vals);
            }
        }
        Ok(())
    }
}

fn check_cumulative_pyramid_alloc(channels: usize, total_frames: u64) -> Result<(), PeaksError> {
    let mut sum_blocks = 0_u64;
    for lvl in 0..MAX_LEVELS {
        let stride = 1_u64 << lvl;
        let blocks = total_frames.div_ceil(stride);
        sum_blocks = sum_blocks
            .checked_add(blocks)
            .ok_or(PeaksError::ArithmeticOverflow {
                context: "WaveformPyramid cumulative block count",
            })?;
    }
    let total_peaks = sum_blocks
        .checked_mul(channels as u64)
        .ok_or(PeaksError::ArithmeticOverflow {
            context: "WaveformPyramid cumulative peak count",
        })?;
    let _ = checked_alloc_count(
        total_peaks,
        std::mem::size_of::<WaveformPeak>(),
        "WaveformPyramid cumulative levels",
    )?;
    Ok(())
}

fn compute_dirty_work(channels: usize, dirty_start: u64, dirty_end: u64) -> u64 {
    let mut per_ch = dirty_end.saturating_sub(dirty_start);
    let mut lo = dirty_start;
    let mut hi = dirty_end;
    for _ in 1..MAX_LEVELS {
        let lo_k = lo >> 1;
        let hi_k = (hi + 1) >> 1;
        per_ch = per_ch.saturating_add(hi_k.saturating_sub(lo_k));
        lo = lo_k;
        hi = hi_k;
    }
    per_ch.saturating_mul(channels as u64)
}

fn combine_pair(
    left: WaveformPeak,
    left_count: u64,
    right: Option<(WaveformPeak, u64)>,
) -> Result<WaveformPeak, PeaksError> {
    match right {
        None => Ok(left),
        Some((r, right_count)) => {
            let min = left.min.min(r.min);
            let max = left.max.max(r.max);
            let total = left_count + right_count;
            let l64 = left.rms as f64;
            let r64 = r.rms as f64;
            let sum_sq = l64 * l64 * (left_count as f64) + r64 * r64 * (right_count as f64);
            let rms_raw = (sum_sq / (total as f64)).sqrt() as f32;
            let rms = flush_ftz_f32(rms_raw)?;
            Ok(WaveformPeak { min, max, rms })
        }
    }
}

fn block_frame_count(block_idx: u64, level: usize, total_frames: u64) -> u64 {
    let stride = 1_u64 << level;
    let start = block_idx << level;
    if start >= total_frames {
        0
    } else {
        (total_frames - start).min(stride)
    }
}

fn compute_dirty_patches(
    ch_levels: &[Vec<WaveformPeak>],
    dirty_start: u64,
    dirty_end: u64,
    total_frames: u64,
    l0_base: usize,
    l0_slice: &[WaveformPeak],
    budget: &mut WorkBudget,
) -> Result<Vec<(usize, usize, Vec<WaveformPeak>)>, PeaksError> {
    let mut patches: Vec<(usize, usize, Vec<WaveformPeak>)> = Vec::with_capacity(MAX_LEVELS - 1);
    let mut lo = dirty_start;
    let mut hi = dirty_end;

    for lvl in 1..MAX_LEVELS {
        let lo_k = lo >> 1;
        let hi_k = (hi + 1) >> 1;
        let count_k = (hi_k - lo_k) as usize;
        let mut updated = Vec::with_capacity(count_k);

        let prev_total_blocks = total_frames.div_ceil(1_u64 << (lvl - 1)) as usize;
        let (prev_base, prev_slice): (usize, &[WaveformPeak]) = if lvl == 1 {
            (l0_base, l0_slice)
        } else {
            let p = &patches[lvl - 2];
            (p.1, &p.2)
        };

        let read_prev = |idx: usize| -> WaveformPeak {
            if idx >= prev_base && idx < prev_base + prev_slice.len() {
                prev_slice[idx - prev_base]
            } else {
                ch_levels[lvl - 1][idx]
            }
        };

        for b in lo_k..hi_k {
            budget.charge(1)?;
            let b_us = b as usize;
            let c0_idx = b_us * 2;
            let c0 = read_prev(c0_idx);
            let cnt0 = block_frame_count(c0_idx as u64, lvl - 1, total_frames);
            let c1 = if c0_idx + 1 < prev_total_blocks {
                let cnt1 = block_frame_count((c0_idx + 1) as u64, lvl - 1, total_frames);
                Some((read_prev(c0_idx + 1), cnt1))
            } else {
                None
            };
            updated.push(combine_pair(c0, cnt0, c1)?);
        }

        patches.push((lvl, lo_k as usize, updated));
        lo = lo_k;
        hi = hi_k;
    }
    Ok(patches)
}

fn reduce_range_iterative(
    ch_levels: &[Vec<WaveformPeak>],
    total_frames: u64,
    b_start: u64,
    b_end: u64,
    budget: &mut WorkBudget,
) -> Result<WaveformPeak, PeaksError> {
    let mut l = b_start;
    let mut r = b_end;
    let mut lvl = 0usize;
    let mut acc_min = f32::INFINITY;
    let mut acc_max = f32::NEG_INFINITY;
    let mut acc_sum_sq = 0.0_f64;
    let mut acc_count = 0_u64;

    while l < r {
        budget.charge(1)?;
        if lvl + 1 == MAX_LEVELS {
            for idx in l..r {
                budget.charge(1)?;
                let p = ch_levels[lvl][idx as usize];
                let cnt = block_frame_count(idx, lvl, total_frames);
                acc_min = acc_min.min(p.min);
                acc_max = acc_max.max(p.max);
                let r64 = p.rms as f64;
                acc_sum_sq += r64 * r64 * (cnt as f64);
                acc_count += cnt;
            }
            break;
        }
        if (l & 1) == 1 {
            let p = ch_levels[lvl][l as usize];
            let cnt = block_frame_count(l, lvl, total_frames);
            acc_min = acc_min.min(p.min);
            acc_max = acc_max.max(p.max);
            let r64 = p.rms as f64;
            acc_sum_sq += r64 * r64 * (cnt as f64);
            acc_count += cnt;
            l += 1;
        }
        if (r & 1) == 1 && l < r {
            r -= 1;
            let p = ch_levels[lvl][r as usize];
            let cnt = block_frame_count(r, lvl, total_frames);
            acc_min = acc_min.min(p.min);
            acc_max = acc_max.max(p.max);
            let r64 = p.rms as f64;
            acc_sum_sq += r64 * r64 * (cnt as f64);
            acc_count += cnt;
        }
        l >>= 1;
        r >>= 1;
        lvl += 1;
    }

    if acc_count == 0 {
        return Err(PeaksError::ZeroDivision {
            context: "reduce_range_iterative (empty bucket)",
        });
    }
    let rms = flush_ftz_f32((acc_sum_sq / (acc_count as f64)).sqrt() as f32)?;
    Ok(WaveformPeak {
        min: acc_min,
        max: acc_max,
        rms,
    })
}
