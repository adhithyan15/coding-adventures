//! Audio Region Finders & Truncate Silence (`AUD04 §2`).
//!
//! ## Literate Design Overview
//!
//! Implements deterministic, zero-recursion, `WorkBudget`-checked audio
//! analysis and editing helpers:
//! - [`find_silence`] / [`find_sound`]: Multi-channel & mono level-threshold
//!   region finders (`threshold_db`, `min_duration_ms`). `find_sound` bridges
//!   sub-threshold zero crossings shorter than `min(10 ms, min_frames)` so
//!   continuous sinusoids do not shatter across cycle zero crossings.
//! - [`find_clipping`]: Same-sign peak clipping detector (`threshold in [0.1, 1.0]`,
//!   `min_run >= 1`).
//! - [`phase_correlation`]: Stereo `L`/`R` centered Pearson correlation strictly
//!   bounded to `[-1.0, +1.0]` with `SUBNORMAL_THRESHOLD` (`1.0e-30`) zero-energy
//!   guard (returning `+0.0` on silent, subnormal, or zero-variance signals).
//! - [`find_onsets`]: Spectral-flux / `music-analysis` onset region detector.
//! - [`truncate_silence`]: Truncates or compresses long silent regions while
//!   enforcing `output_frames <= MAX_OUTPUT_FRAMES` with optional raised-cosine
//!   splice taper.

use std::f64::consts::PI;

use music_analysis::{
    compute_spectral_flux_step, detect_onsets_samples, MAX_SAMPLE_RATE_HZ as MA_MAX_SR_HZ,
};
use dsp_stft::{stft, WindowType};

use crate::error::{
    checked_add_usize, checked_mul_usize, db_to_linear, finish_output_sample,
    flush_denormal_unchecked, neumaier_add, validate_audio_block_with_budget,
    validate_finite_range, validate_mono_samples_with_budget, validate_positive_nonzero,
    validate_sample_rate, SpectralEditorError, WorkBudget, MAX_CHANNELS, MAX_CLIP_THRESHOLD,
    MAX_CROSSFADE_MS, MAX_DB_THRESHOLD, MAX_FFT_SIZE, MAX_FINDER_REGIONS, MAX_INPUT_FRAMES,
    MAX_MIN_DURATION_MS, MAX_OUTPUT_FRAMES, MIN_CHANNELS, MIN_CLIP_THRESHOLD, MIN_DB_THRESHOLD,
    MIN_FFT_SIZE, SUBNORMAL_THRESHOLD,
};

/// Detected time region in sample frames (`[start_frame, end_frame)`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AudioRegion {
    /// Region start frame (inclusive).
    pub start_frame: usize,
    /// Region end frame (exclusive).
    pub end_frame: usize,
    /// Maximum absolute amplitude observed across channels in the region.
    pub peak_amplitude: f64,
    /// Region RMS level in dBFS (floored at `-120.0` dBFS for pure silence).
    pub rms_db: f64,
}

impl AudioRegion {
    /// Length of the region in sample frames.
    #[inline]
    pub fn len_frames(&self) -> usize {
        self.end_frame.saturating_sub(self.start_frame)
    }

    /// Duration of the region in milliseconds at `sample_rate_hz`.
    #[inline]
    pub fn duration_ms(&self, sample_rate_hz: f64) -> f64 {
        if sample_rate_hz <= 0.0 || !sample_rate_hz.is_finite() {
            0.0
        } else {
            (self.len_frames() as f64) * 1_000.0 / sample_rate_hz
        }
    }
}

/// Detected contiguous same-sign clipped sample region (`AUD04 §2`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ClipRegion {
    /// Zero-based channel index where clipping occurred.
    pub channel: usize,
    /// First clipped frame index (inclusive).
    pub start_frame: usize,
    /// End frame index (exclusive).
    pub end_frame: usize,
    /// Clipping polarity (`+1` or `-1`).
    pub polarity: i8,
    /// Maximum absolute sample magnitude in the clipped run.
    pub peak_amplitude: f64,
}

/// Configuration for [`find_onsets`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct OnsetConfig {
    /// STFT FFT size (power of two in `[64, 8_192]`, default `1_024`).
    pub fft_size: usize,
    /// STFT hop size in `[fft_size / 8, fft_size]` (default `512`).
    pub hop_size: usize,
    /// Adaptive threshold multiplier (`mean + threshold_factor * std`, in `(0.0, 10.0]`, default `1.5`).
    pub threshold_factor: f64,
    /// Minimum refractory separation between consecutive onsets in ms (`(0.0, 10_000.0]`, default `80.0`).
    pub min_distance_ms: f64,
}

impl Default for OnsetConfig {
    fn default() -> Self {
        Self {
            fft_size: 1_024,
            hop_size: 512,
            threshold_factor: 1.5,
            min_distance_ms: 80.0,
        }
    }
}

/// Configuration for [`truncate_silence`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TruncateSilenceConfig {
    /// Sample rate in Hertz (`[8_000.0, 384_000.0]`, default `48_000.0`).
    pub sample_rate_hz: f64,
    /// Silence detection threshold in dBFS (`[-120.0, +24.0]`, default `-40.0`).
    pub threshold_db: f64,
    /// Minimum silent duration in milliseconds before truncation applies (`(0.0, 600_000.0]`, default `200.0`).
    pub min_silence_ms: f64,
    /// Maximum retained silence duration in milliseconds (`[0.0, 600_000.0]`, default `50.0`).
    pub max_retained_silence_ms: f64,
    /// Optional silence compression ratio (`>= 1.0`, `None` = hard-truncate to `max_retained_silence_ms`).
    pub compression_ratio: Option<f64>,
    /// Optional splice taper duration in milliseconds (`[0.0, 5_000.0]`, default `5.0`).
    pub crossfade_ms: f64,
}

impl Default for TruncateSilenceConfig {
    fn default() -> Self {
        Self {
            sample_rate_hz: 48_000.0,
            threshold_db: -40.0,
            min_silence_ms: 200.0,
            max_retained_silence_ms: 50.0,
            compression_ratio: None,
            crossfade_ms: 5.0,
        }
    }
}

fn duration_ms_to_min_frames(ms: f64, sample_rate_hz: f64) -> usize {
    if ms <= 0.0 {
        1
    } else {
        ((ms * 0.001) * sample_rate_hz).ceil().max(1.0) as usize
    }
}

fn summarize_region(channels: &[&[f64]], start_frame: usize, end_frame: usize) -> AudioRegion {
    let n_ch = channels.len() as f64;
    let len = (end_frame - start_frame) as f64;
    let mut sq_sum = 0.0_f64;
    let mut comp = 0.0_f64;
    let mut peak = 0.0_f64;
    for ch in channels {
        for &x in &ch[start_frame..end_frame] {
            let ax = x.abs();
            if ax > peak {
                peak = ax;
            }
            neumaier_add(&mut sq_sum, &mut comp, x * x);
        }
    }
    let mean_sq = ((sq_sum + comp).max(0.0)) / (n_ch * len).max(1.0);
    let rms = mean_sq.sqrt();
    let rms_db = if rms <= 1.0e-6 {
        -120.0
    } else {
        (20.0 * rms.log10()).clamp(-120.0, 120.0)
    };
    AudioRegion {
        start_frame,
        end_frame,
        peak_amplitude: flush_denormal_unchecked(peak),
        rms_db: flush_denormal_unchecked(rms_db),
    }
}

fn frame_level_across_channels(channels: &[&[f64]], idx: usize) -> f64 {
    let mut sq_sum = 0.0_f64;
    for ch in channels {
        let v = ch[idx];
        sq_sum += v * v;
    }
    (sq_sum / (channels.len() as f64)).sqrt()
}

/// Detect contiguous silent regions (`level <= threshold_db`) lasting at least `min_duration_ms`.
pub fn find_silence(
    channels: &[&[f64]],
    sample_rate_hz: f64,
    threshold_db: f64,
    min_duration_ms: f64,
) -> Result<Vec<AudioRegion>, SpectralEditorError> {
    let mut budget = WorkBudget::default();
    find_silence_with_budget(
        channels,
        sample_rate_hz,
        threshold_db,
        min_duration_ms,
        &mut budget,
    )
}

/// Mono convenience wrapper for [`find_silence`].
pub fn find_silence_mono(
    samples: &[f64],
    sample_rate_hz: f64,
    threshold_db: f64,
    min_duration_ms: f64,
) -> Result<Vec<AudioRegion>, SpectralEditorError> {
    find_silence(&[samples], sample_rate_hz, threshold_db, min_duration_ms)
}

/// [`find_silence`] with an explicit [`WorkBudget`].
pub fn find_silence_with_budget(
    channels: &[&[f64]],
    sample_rate_hz: f64,
    threshold_db: f64,
    min_duration_ms: f64,
    budget: &mut WorkBudget,
) -> Result<Vec<AudioRegion>, SpectralEditorError> {
    let sr = validate_sample_rate(sample_rate_hz)?;
    let thresh_db = validate_finite_range(
        "threshold_db",
        threshold_db,
        MIN_DB_THRESHOLD,
        MAX_DB_THRESHOLD,
    )?;
    let min_ms = validate_finite_range(
        "min_duration_ms",
        min_duration_ms,
        0.0,
        MAX_MIN_DURATION_MS,
    )?;
    let frames = validate_audio_block_with_budget(channels, MIN_CHANNELS, MAX_CHANNELS, budget)?;

    let thresh_lin = db_to_linear(thresh_db);
    let min_frames = duration_ms_to_min_frames(min_ms, sr);
    let mut regions = Vec::new();
    let mut run_start: Option<usize> = None;

    for i in 0..frames {
        budget.charge(1)?;
        let level = frame_level_across_channels(channels, i);
        if level <= thresh_lin {
            if run_start.is_none() {
                run_start = Some(i);
            }
        } else if let Some(s) = run_start.take() {
            if i - s >= min_frames {
                if regions.len() >= MAX_FINDER_REGIONS {
                    return Err(SpectralEditorError::LimitExceeded {
                        limit: "MAX_FINDER_REGIONS",
                        actual: (regions.len() + 1) as u64,
                        max: MAX_FINDER_REGIONS as u64,
                    });
                }
                regions.push(summarize_region(channels, s, i));
            }
        }
    }
    if let Some(s) = run_start {
        if frames - s >= min_frames {
            if regions.len() >= MAX_FINDER_REGIONS {
                return Err(SpectralEditorError::LimitExceeded {
                    limit: "MAX_FINDER_REGIONS",
                    actual: (regions.len() + 1) as u64,
                    max: MAX_FINDER_REGIONS as u64,
                });
            }
            regions.push(summarize_region(channels, s, frames));
        }
    }
    Ok(regions)
}

/// Detect contiguous active sound regions (`level > threshold_db`) lasting at least `min_duration_ms`.
///
/// Short sub-threshold dips (such as AC zero crossings) strictly shorter than
/// `min(10 ms, min_frames)` are bridged so continuous tones remain unified.
pub fn find_sound(
    channels: &[&[f64]],
    sample_rate_hz: f64,
    threshold_db: f64,
    min_duration_ms: f64,
) -> Result<Vec<AudioRegion>, SpectralEditorError> {
    let mut budget = WorkBudget::default();
    find_sound_with_budget(
        channels,
        sample_rate_hz,
        threshold_db,
        min_duration_ms,
        &mut budget,
    )
}

/// Mono convenience wrapper for [`find_sound`].
pub fn find_sound_mono(
    samples: &[f64],
    sample_rate_hz: f64,
    threshold_db: f64,
    min_duration_ms: f64,
) -> Result<Vec<AudioRegion>, SpectralEditorError> {
    find_sound(&[samples], sample_rate_hz, threshold_db, min_duration_ms)
}

/// [`find_sound`] with an explicit [`WorkBudget`].
pub fn find_sound_with_budget(
    channels: &[&[f64]],
    sample_rate_hz: f64,
    threshold_db: f64,
    min_duration_ms: f64,
    budget: &mut WorkBudget,
) -> Result<Vec<AudioRegion>, SpectralEditorError> {
    let sr = validate_sample_rate(sample_rate_hz)?;
    let thresh_db = validate_finite_range(
        "threshold_db",
        threshold_db,
        MIN_DB_THRESHOLD,
        MAX_DB_THRESHOLD,
    )?;
    let min_ms = validate_finite_range(
        "min_duration_ms",
        min_duration_ms,
        0.0,
        MAX_MIN_DURATION_MS,
    )?;
    let frames = validate_audio_block_with_budget(channels, MIN_CHANNELS, MAX_CHANNELS, budget)?;

    let thresh_lin = db_to_linear(thresh_db);
    let min_frames = duration_ms_to_min_frames(min_ms, sr);
    let bridge_cap = ((0.010 * sr).round() as usize).clamp(1, min_frames.max(1));

    let mut raw_runs: Vec<(usize, usize)> = Vec::new();
    let mut run_start: Option<usize> = None;

    for i in 0..frames {
        budget.charge(1)?;
        let level = frame_level_across_channels(channels, i);
        if level > thresh_lin {
            if run_start.is_none() {
                run_start = Some(i);
            }
        } else if let Some(s) = run_start.take() {
            if let Some(prev) = raw_runs.last_mut() {
                if s - prev.1 < bridge_cap {
                    prev.1 = i;
                    continue;
                }
            }
            raw_runs.push((s, i));
        }
    }
    if let Some(s) = run_start {
        if let Some(prev) = raw_runs.last_mut() {
            if s - prev.1 < bridge_cap {
                prev.1 = frames;
            } else {
                raw_runs.push((s, frames));
            }
        } else {
            raw_runs.push((s, frames));
        }
    }

    let mut regions = Vec::new();
    for (s, e) in raw_runs {
        budget.charge(1)?;
        if e - s >= min_frames {
            if regions.len() >= MAX_FINDER_REGIONS {
                return Err(SpectralEditorError::LimitExceeded {
                    limit: "MAX_FINDER_REGIONS",
                    actual: (regions.len() + 1) as u64,
                    max: MAX_FINDER_REGIONS as u64,
                });
            }
            regions.push(summarize_region(channels, s, e));
        }
    }
    Ok(regions)
}

/// Detect contiguous same-sign clipped runs (`|x| >= threshold`, length `>= min_run`).
pub fn find_clipping(
    channels: &[&[f64]],
    threshold: f64,
    min_run: usize,
) -> Result<Vec<ClipRegion>, SpectralEditorError> {
    let mut budget = WorkBudget::default();
    find_clipping_with_budget(channels, threshold, min_run, &mut budget)
}

/// Mono convenience wrapper for [`find_clipping`].
pub fn find_clipping_mono(
    samples: &[f64],
    threshold: f64,
    min_run: usize,
) -> Result<Vec<ClipRegion>, SpectralEditorError> {
    find_clipping(&[samples], threshold, min_run)
}

/// [`find_clipping`] with an explicit [`WorkBudget`].
pub fn find_clipping_with_budget(
    channels: &[&[f64]],
    threshold: f64,
    min_run: usize,
    budget: &mut WorkBudget,
) -> Result<Vec<ClipRegion>, SpectralEditorError> {
    let thresh = validate_finite_range(
        "threshold",
        threshold,
        MIN_CLIP_THRESHOLD,
        MAX_CLIP_THRESHOLD,
    )?;
    if min_run == 0 {
        return Err(SpectralEditorError::ZeroDimension { field: "min_run" });
    }
    if min_run > MAX_INPUT_FRAMES {
        return Err(SpectralEditorError::LimitExceeded {
            limit: "MAX_INPUT_FRAMES",
            actual: min_run as u64,
            max: MAX_INPUT_FRAMES as u64,
        });
    }
    let frames = validate_audio_block_with_budget(channels, MIN_CHANNELS, MAX_CHANNELS, budget)?;

    let mut regions = Vec::new();
    for (ch_idx, ch) in channels.iter().enumerate() {
        let mut i = 0usize;
        while i < frames {
            budget.charge(1)?;
            let x = ch[i];
            if x.abs() >= thresh {
                let pol: i8 = if x >= 0.0 { 1 } else { -1 };
                let start = i;
                let mut peak = x.abs();
                i += 1;
                while i < frames {
                    let y = ch[i];
                    let y_pol: i8 = if y >= 0.0 { 1 } else { -1 };
                    if y.abs() >= thresh && y_pol == pol {
                        budget.charge(1)?;
                        if y.abs() > peak {
                            peak = y.abs();
                        }
                        i += 1;
                    } else {
                        break;
                    }
                }
                if i - start >= min_run {
                    if regions.len() >= MAX_FINDER_REGIONS {
                        return Err(SpectralEditorError::LimitExceeded {
                            limit: "MAX_FINDER_REGIONS",
                            actual: (regions.len() + 1) as u64,
                            max: MAX_FINDER_REGIONS as u64,
                        });
                    }
                    regions.push(ClipRegion {
                        channel: ch_idx,
                        start_frame: start,
                        end_frame: i,
                        polarity: pol,
                        peak_amplitude: flush_denormal_unchecked(peak),
                    });
                }
            } else {
                i += 1;
            }
        }
    }
    Ok(regions)
}

/// Compute centered stereo `L`/`R` Pearson phase correlation in `[-1.0, +1.0]`.
///
/// Uses a `SUBNORMAL_THRESHOLD` (`1.0e-30`) zero-energy guard: if either channel
/// has zero or sub-threshold variance energy, returns `+0.0` instead of `NaN`.
pub fn phase_correlation(left: &[f64], right: &[f64]) -> Result<f64, SpectralEditorError> {
    let mut budget = WorkBudget::default();
    phase_correlation_with_budget(left, right, &mut budget)
}

/// [`phase_correlation`] with an explicit [`WorkBudget`].
pub fn phase_correlation_with_budget(
    left: &[f64],
    right: &[f64],
    budget: &mut WorkBudget,
) -> Result<f64, SpectralEditorError> {
    let frames = validate_audio_block_with_budget(&[left, right], 2, 2, budget)?;
    let n_f = frames as f64;

    let mut sum_l = 0.0_f64;
    let mut comp_l = 0.0_f64;
    let mut sum_r = 0.0_f64;
    let mut comp_r = 0.0_f64;
    for i in 0..frames {
        budget.charge(1)?;
        neumaier_add(&mut sum_l, &mut comp_l, left[i]);
        neumaier_add(&mut sum_r, &mut comp_r, right[i]);
    }
    let mean_l = (sum_l + comp_l) / n_f;
    let mean_r = (sum_r + comp_r) / n_f;

    let mut cov = 0.0_f64;
    let mut comp_cov = 0.0_f64;
    let mut var_l = 0.0_f64;
    let mut comp_vl = 0.0_f64;
    let mut var_r = 0.0_f64;
    let mut comp_vr = 0.0_f64;

    for i in 0..frames {
        budget.charge(1)?;
        let dl = left[i] - mean_l;
        let dr = right[i] - mean_r;
        neumaier_add(&mut cov, &mut comp_cov, dl * dr);
        neumaier_add(&mut var_l, &mut comp_vl, dl * dl);
        neumaier_add(&mut var_r, &mut comp_vr, dr * dr);
    }

    let ss_l = (var_l + comp_vl).max(0.0);
    let ss_r = (var_r + comp_vr).max(0.0);
    if ss_l <= SUBNORMAL_THRESHOLD || ss_r <= SUBNORMAL_THRESHOLD {
        return Ok(0.0);
    }
    let denom = (ss_l * ss_r).sqrt();
    if !denom.is_finite() || denom <= SUBNORMAL_THRESHOLD {
        return Ok(0.0);
    }
    let corr = ((cov + comp_cov) / denom).clamp(-1.0, 1.0);
    if !corr.is_finite() {
        return Err(SpectralEditorError::NonFiniteOutput);
    }
    Ok(flush_denormal_unchecked(corr))
}

/// Detect musical/transient onset regions using spectral flux & `music-analysis`.
pub fn find_onsets(
    samples: &[f64],
    sample_rate_hz: f64,
    config: OnsetConfig,
) -> Result<Vec<AudioRegion>, SpectralEditorError> {
    let mut budget = WorkBudget::default();
    find_onsets_with_budget(samples, sample_rate_hz, config, &mut budget)
}

/// Convenience wrapper for [`find_onsets`] with [`OnsetConfig::default()`].
pub fn find_onsets_simple(
    samples: &[f64],
    sample_rate_hz: f64,
) -> Result<Vec<AudioRegion>, SpectralEditorError> {
    find_onsets(samples, sample_rate_hz, OnsetConfig::default())
}

/// [`find_onsets`] with an explicit [`WorkBudget`].
pub fn find_onsets_with_budget(
    samples: &[f64],
    sample_rate_hz: f64,
    config: OnsetConfig,
    budget: &mut WorkBudget,
) -> Result<Vec<AudioRegion>, SpectralEditorError> {
    let sr = validate_sample_rate(sample_rate_hz)?;
    let n = validate_mono_samples_with_budget(samples, "samples", budget)?;

    if config.fft_size == 0 {
        return Err(SpectralEditorError::ZeroDimension { field: "fft_size" });
    }
    if config.fft_size < MIN_FFT_SIZE {
        return Err(SpectralEditorError::InvalidParameter {
            field: "fft_size",
            reason: format!("{} < MIN_FFT_SIZE ({MIN_FFT_SIZE})", config.fft_size),
        });
    }
    if config.fft_size > MAX_FFT_SIZE {
        return Err(SpectralEditorError::LimitExceeded {
            limit: "MAX_FFT_SIZE",
            actual: config.fft_size as u64,
            max: MAX_FFT_SIZE as u64,
        });
    }
    if !config.fft_size.is_power_of_two() {
        return Err(SpectralEditorError::InvalidParameter {
            field: "fft_size",
            reason: format!("fft_size {} must be a power of two", config.fft_size),
        });
    }
    if config.hop_size == 0 {
        return Err(SpectralEditorError::ZeroDimension { field: "hop_size" });
    }
    let min_hop = (config.fft_size / 8).max(1);
    if config.hop_size < min_hop || config.hop_size > config.fft_size {
        return Err(SpectralEditorError::InvalidParameter {
            field: "hop_size",
            reason: format!(
                "hop_size {} must be in [{min_hop}, {}] for fft_size {}",
                config.hop_size, config.fft_size, config.fft_size
            ),
        });
    }
    let threshold_factor =
        validate_positive_nonzero("threshold_factor", config.threshold_factor, 1.0e-6, 10.0)?;
    let min_distance_ms =
        validate_positive_nonzero("min_distance_ms", config.min_distance_ms, 1.0e-3, 10_000.0)?;

    let bins = config.fft_size / 2 + 1;
    let est_frames = if n >= config.fft_size {
        1 + (n - config.fft_size) / config.hop_size
    } else {
        1
    };
    let fft_work = (est_frames as u64)
        .saturating_mul(config.fft_size as u64)
        .saturating_mul((config.fft_size.ilog2() as u64).max(1));
    budget.charge(fft_work)?;

    let stft_floats_needed = est_frames.saturating_mul(bins).saturating_mul(2);
    let onset_indices = if sr <= MA_MAX_SR_HZ && stft_floats_needed <= dsp_stft::MAX_SAMPLES {
        detect_onsets_samples(
            samples,
            sr,
            config.hop_size,
            config.fft_size,
            threshold_factor,
            min_distance_ms * 0.001,
        )
        .map_err(|e| SpectralEditorError::InvalidParameter {
            field: "samples",
            reason: format!("music-analysis onset detection failed: {e}"),
        })?
    } else {
        detect_onsets_spectral_flux_chunked(
            samples,
            sr,
            config.hop_size,
            config.fft_size,
            threshold_factor,
            min_distance_ms * 0.001,
            budget,
        )?
    };

    let mut regions = Vec::with_capacity(onset_indices.len());
    for (idx, &start) in onset_indices.iter().enumerate() {
        budget.charge(1)?;
        if start >= n {
            continue;
        }
        let next_start = onset_indices.get(idx + 1).copied().unwrap_or(n).min(n);
        let end = next_start.max(start + 1).min(n);
        if start < end {
            if regions.len() >= MAX_FINDER_REGIONS {
                return Err(SpectralEditorError::LimitExceeded {
                    limit: "MAX_FINDER_REGIONS",
                    actual: (regions.len() + 1) as u64,
                    max: MAX_FINDER_REGIONS as u64,
                });
            }
            regions.push(summarize_region(&[samples], start, end));
        }
    }
    Ok(regions)
}

fn detect_onsets_spectral_flux_chunked(
    samples: &[f64],
    sr: f64,
    hop_length: usize,
    n_fft: usize,
    threshold_factor: f64,
    min_dist_sec: f64,
    budget: &mut WorkBudget,
) -> Result<Vec<usize>, SpectralEditorError> {
    let n = samples.len();
    budget.charge(n as u64)?;
    let mut sq_sum = 0.0_f64;
    for &s in samples {
        sq_sum += s * s;
    }
    if (sq_sum / (n as f64)).sqrt() < 1.0e-4 {
        return Ok(Vec::new());
    }
    if n < n_fft {
        return Ok(vec![0]);
    }

    let sig_f32: Vec<f32> = samples.iter().map(|&x| x as f32).collect();
    let bins = n_fft / 2 + 1;
    let frame_floats = bins * 2;
    let num_frames = 1 + (n - n_fft) / hop_length;
    if num_frames <= 1 {
        return Ok(vec![0]);
    }

    let max_chunk_frames = (dsp_stft::MAX_SAMPLES / frame_floats).clamp(1, 256);
    let mut mags: Vec<Vec<f64>> = Vec::with_capacity(num_frames);
    let mut f_idx = 0usize;
    while f_idx < num_frames {
        let take = (num_frames - f_idx).min(max_chunk_frames);
        let s_lo = f_idx * hop_length;
        let s_hi = s_lo + n_fft + (take - 1) * hop_length;
        budget.charge((s_hi - s_lo) as u64)?;
        let chunk = stft(&sig_f32[s_lo..s_hi], n_fft as u32, hop_length as u32, WindowType::Hann)
            .map_err(|e| SpectralEditorError::InvalidParameter {
                field: "samples",
                reason: format!("STFT failure: {e}"),
            })?;
        for m in 0..take {
            budget.charge(bins as u64)?;
            let off = m * frame_floats;
            let mut row = Vec::with_capacity(bins);
            for k in 0..bins {
                let re = chunk[off + 2 * k] as f64;
                let im = chunk[off + 2 * k + 1] as f64;
                row.push((re * re + im * im).sqrt());
            }
            mags.push(row);
        }
        f_idx += take;
    }

    let mut sf = vec![0.0_f64; num_frames];
    let mut max_sf = 0.0_f64;
    for m in 1..num_frames {
        budget.charge(bins as u64)?;
        let val = compute_spectral_flux_step(&mags[m - 1], &mags[m], true);
        sf[m] = val;
        if val > max_sf {
            max_sf = val;
        }
    }
    if max_sf > 0.0 {
        for v in &mut sf {
            *v /= max_sf;
        }
    }

    let min_dist_frames = 1.max((min_dist_sec * sr / (hop_length as f64)).round() as usize);
    let mut detected = Vec::new();
    let window_half = 3usize;
    for m in 1..(num_frames - 1) {
        budget.charge(1)?;
        let val = sf[m];
        if val <= sf[m - 1] || val < sf[m + 1] {
            continue;
        }
        let w_lo = m.saturating_sub(window_half);
        let w_hi = (m + window_half + 1).min(num_frames);
        let w_len = (w_hi - w_lo) as f64;
        let mean = sf[w_lo..w_hi].iter().sum::<f64>() / w_len;
        let var = sf[w_lo..w_hi]
            .iter()
            .map(|&x| (x - mean) * (x - mean))
            .sum::<f64>()
            / w_len;
        let thresh = mean + threshold_factor * var.sqrt();
        let far_enough = detected
            .last()
            .is_none_or(|&last| m - last >= min_dist_frames);
        if val >= thresh && val > 0.15 && far_enough {
            detected.push(m);
        }
    }
    if detected.is_empty() {
        detected.push(0);
    }
    Ok(detected.into_iter().map(|m| m * hop_length).collect())
}

/// Truncate or compress long silent regions across multi-channel audio (`AUD04 §2`).
///
/// Enforces `output_frames <= MAX_OUTPUT_FRAMES` and applies an optional
/// raised-cosine splice taper (`crossfade_ms`) to prevent clicks across cuts.
pub fn truncate_silence(
    channels: &[&[f64]],
    config: TruncateSilenceConfig,
) -> Result<Vec<Vec<f64>>, SpectralEditorError> {
    let mut budget = WorkBudget::default();
    truncate_silence_with_budget(channels, config, &mut budget)
}

/// Mono convenience wrapper for [`truncate_silence`].
pub fn truncate_silence_mono(
    samples: &[f64],
    config: TruncateSilenceConfig,
) -> Result<Vec<f64>, SpectralEditorError> {
    let mut out = truncate_silence(&[samples], config)?;
    Ok(out.pop().unwrap_or_default())
}

/// [`truncate_silence`] with an explicit [`WorkBudget`].
pub fn truncate_silence_with_budget(
    channels: &[&[f64]],
    config: TruncateSilenceConfig,
    budget: &mut WorkBudget,
) -> Result<Vec<Vec<f64>>, SpectralEditorError> {
    let sr = validate_sample_rate(config.sample_rate_hz)?;
    let threshold_db = validate_finite_range(
        "threshold_db",
        config.threshold_db,
        MIN_DB_THRESHOLD,
        MAX_DB_THRESHOLD,
    )?;
    let min_silence_ms = validate_positive_nonzero(
        "min_silence_ms",
        config.min_silence_ms,
        1.0e-3,
        MAX_MIN_DURATION_MS,
    )?;
    let retained_ms = validate_finite_range(
        "max_retained_silence_ms",
        config.max_retained_silence_ms,
        0.0,
        MAX_MIN_DURATION_MS,
    )?;
    let ratio = match config.compression_ratio {
        Some(r) => Some(validate_positive_nonzero("compression_ratio", r, 1.0, 100.0)?),
        None => None,
    };
    let crossfade_ms =
        validate_finite_range("crossfade_ms", config.crossfade_ms, 0.0, MAX_CROSSFADE_MS)?;

    let frames = validate_audio_block_with_budget(channels, MIN_CHANNELS, MAX_CHANNELS, budget)?;
    let n_ch = channels.len();

    let silent_regions =
        find_silence_with_budget(channels, sr, threshold_db, min_silence_ms, budget)?;

    let retained_frames = ((retained_ms * 0.001) * sr).round() as usize;
    let xf_frames = ((crossfade_ms * 0.001) * sr).round() as usize;

    // Build non-overlapping kept slices `(start, end, taper_left, taper_right)`.
    let mut kept_spans: Vec<(usize, usize)> = Vec::new();
    let mut cursor = 0usize;
    let mut out_frames = 0usize;

    for region in silent_regions {
        if region.start_frame > cursor {
            let span_len = region.start_frame - cursor;
            out_frames = checked_add_usize(out_frames, span_len, "truncate_output_frames")?;
            kept_spans.push((cursor, region.start_frame));
        }
        let reg_len = region.len_frames();
        let keep = match ratio {
            Some(r) => ((reg_len as f64) / r).round().max(retained_frames as f64) as usize,
            None => retained_frames,
        }
        .min(reg_len);

        if keep > 0 {
            let head = keep / 2;
            let tail = keep - head;
            if head > 0 {
                out_frames = checked_add_usize(out_frames, head, "truncate_head_frames")?;
                kept_spans.push((region.start_frame, region.start_frame + head));
            }
            if tail > 0 {
                out_frames = checked_add_usize(out_frames, tail, "truncate_tail_frames")?;
                kept_spans.push((region.end_frame - tail, region.end_frame));
            }
        }
        cursor = region.end_frame;
    }

    if cursor < frames {
        let span_len = frames - cursor;
        out_frames = checked_add_usize(out_frames, span_len, "truncate_tail_sound")?;
        kept_spans.push((cursor, frames));
    }

    if out_frames > MAX_OUTPUT_FRAMES {
        return Err(SpectralEditorError::LimitExceeded {
            limit: "MAX_OUTPUT_FRAMES",
            actual: out_frames as u64,
            max: MAX_OUTPUT_FRAMES as u64,
        });
    }

    // Coalesce adjacent contiguous spans `(a, b)` + `(b, c)` -> `(a, c)`.
    let mut merged: Vec<(usize, usize)> = Vec::with_capacity(kept_spans.len());
    for (s, e) in kept_spans {
        if s >= e {
            continue;
        }
        if let Some(last) = merged.last_mut() {
            if last.1 == s {
                last.1 = e;
                continue;
            }
        }
        merged.push((s, e));
    }

    let total_out_samples = checked_mul_usize(n_ch, out_frames, "truncate_total_samples")?;
    budget.charge(total_out_samples as u64)?;

    let mut out = vec![Vec::with_capacity(out_frames); n_ch];
    let num_spans = merged.len();
    for (span_idx, &(s, e)) in merged.iter().enumerate() {
        let span_len = e - s;
        let taper_in = if span_idx > 0 && xf_frames > 0 {
            xf_frames.min(span_len / 2)
        } else {
            0
        };
        let taper_out = if span_idx + 1 < num_spans && xf_frames > 0 {
            xf_frames.min(span_len / 2)
        } else {
            0
        };

        for (c_idx, ch) in channels.iter().enumerate() {
            for offset in 0..span_len {
                let mut sample = ch[s + offset];
                if taper_in > 0 && offset < taper_in {
                    let t = (offset as f64 + 0.5) / (taper_in as f64);
                    let w = 0.5 * (1.0 - (PI * t).cos());
                    sample *= w;
                }
                if taper_out > 0 && offset >= span_len - taper_out {
                    let dist = (span_len - 1 - offset) as f64;
                    let t = (dist + 0.5) / (taper_out as f64);
                    let w = 0.5 * (1.0 - (PI * t).cos());
                    sample *= w;
                }
                out[c_idx].push(finish_output_sample(sample)?);
            }
        }
    }

    Ok(out)
}
