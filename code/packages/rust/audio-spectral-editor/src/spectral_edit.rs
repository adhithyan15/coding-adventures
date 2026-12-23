//! 2D Spectral Frequency Selection & Spot-Healing Brush (`AUD04 §1`).
//!
//! ## Literate Design Overview
//!
//! This module implements Adobe Audition-style 2D time-frequency editing in the
//! Short-Time Fourier Transform (STFT) domain using bounded chunks through
//! `dsp_stft::stft` and `dsp_fft::irfft_scalar`:
//!
//! 1. **Safe Padded STFT & `COLA_NORM_FLOOR`**:
//!    The input signal of length `N` is zero-padded by `pad = fft_size - hop_size`
//!    on the left and `pad + extra_tail` on the right so every input sample
//!    receives full overlap-add window coverage (`sum(w^2) >= 0.5 >> COLA_NORM_FLOOR`).
//!    During ISTFT reconstruction, samples are divided by `ola_norm[i]` only when
//!    `ola_norm[i] > COLA_NORM_FLOOR = 1.0e-3`, preventing `f32` IFFT roundoff
//!    noise from being amplified on silent outer boundaries.
//! 2. **2D Spectral Frequency Selection (`SpectralRegion`, `SpectralMask`)**:
//!    Each mask selects a 2D rectangle `[start_frame, end_frame)` (sample frames)
//!    x `[low_hz, high_hz]` with raised-cosine edge feathering (`feather_bins <= 64`,
//!    `feather_frames <= 32`) and applies a localized gain `gain_db in [-96.0, +24.0]`.
//!    Up to `MAX_MASKS = 256` masks may be applied in one pass; overlapping masks
//!    accumulate feathered dB deltas clamped to `[MIN_GAIN_DB, MAX_GAIN_DB]`.
//! 3. **2D Spectral Spot-Healing Brush (`SpectralSpotHeal`)**:
//!    Heals localized coughs, squeaks, and clicks inside a 2D spectrogram region
//!    by iterative boundary-distance ("onion-peel") inverse-distance-weighted
//!    inpainting from clean surrounding time-frequency cells within
//!    `neighborhood_radius <= 16` bins/frames, preserving phase where signal
//!    exists and reconstructing smooth neighbor phasors in silent holes.

use std::f32::consts::PI as PI_F32;
use std::f64::consts::PI;

use dsp_fft::irfft_scalar;
use dsp_stft::{stft, WindowType};

use crate::error::{
    checked_add_usize, checked_mul_usize, db_to_linear, finish_output_sample,
    flush_denormal_unchecked, validate_audio_block_with_budget, validate_finite_range,
    validate_mono_samples_with_budget, validate_mutable_audio_block_with_budget,
    validate_sample_rate, SpectralEditorError, WorkBudget, COLA_NORM_FLOOR, MAX_CHANNELS,
    MAX_FEATHER_BINS, MAX_FEATHER_FRAMES, MAX_FFT_SIZE, MAX_GAIN_DB, MAX_MASKS,
    MAX_SPOT_RADIUS, MIN_CHANNELS, MIN_FFT_SIZE, MIN_GAIN_DB,
};

/// STFT configuration for 2D spectral editing (`AUD04 §1`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SpectralConfig {
    /// Sample rate in Hertz (`[8_000.0, 384_000.0]`, default `48_000.0`).
    pub sample_rate_hz: f64,
    /// Power-of-two STFT FFT size in `[64, 8_192]` (default `2_048`).
    pub fft_size: usize,
    /// STFT hop size in `[fft_size / 8, fft_size / 2]` (default `512`).
    pub hop_size: usize,
    /// Analysis/synthesis window type (default `WindowType::Hann`).
    pub window: WindowType,
}

impl Default for SpectralConfig {
    fn default() -> Self {
        Self {
            sample_rate_hz: 48_000.0,
            fft_size: 2_048,
            hop_size: 512,
            window: WindowType::Hann,
        }
    }
}

impl SpectralConfig {
    /// Validate configuration parameters against `AUD04` bounds.
    pub fn validate(&self) -> Result<Self, SpectralEditorError> {
        let sr = validate_sample_rate(self.sample_rate_hz)?;
        if self.fft_size == 0 {
            return Err(SpectralEditorError::ZeroDimension { field: "fft_size" });
        }
        if self.fft_size < MIN_FFT_SIZE {
            return Err(SpectralEditorError::InvalidParameter {
                field: "fft_size",
                reason: format!("{} < MIN_FFT_SIZE ({MIN_FFT_SIZE})", self.fft_size),
            });
        }
        if self.fft_size > MAX_FFT_SIZE {
            return Err(SpectralEditorError::LimitExceeded {
                limit: "MAX_FFT_SIZE",
                actual: self.fft_size as u64,
                max: MAX_FFT_SIZE as u64,
            });
        }
        if !self.fft_size.is_power_of_two() {
            return Err(SpectralEditorError::InvalidParameter {
                field: "fft_size",
                reason: format!("fft_size {} must be a power of two", self.fft_size),
            });
        }
        if self.hop_size == 0 {
            return Err(SpectralEditorError::ZeroDimension { field: "hop_size" });
        }
        let min_hop = (self.fft_size / 8).max(1);
        let max_hop = self.fft_size / 2;
        if self.hop_size < min_hop || self.hop_size > max_hop {
            return Err(SpectralEditorError::InvalidParameter {
                field: "hop_size",
                reason: format!(
                    "hop_size {} must be in [{min_hop}, {max_hop}] for fft_size {}",
                    self.hop_size, self.fft_size
                ),
            });
        }
        Ok(Self {
            sample_rate_hz: sr,
            fft_size: self.fft_size,
            hop_size: self.hop_size,
            window: self.window,
        })
    }
}

/// 2D time-frequency selection rectangle with raised-cosine edge feathering.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SpectralRegion {
    /// Start sample frame (inclusive).
    pub start_frame: usize,
    /// End sample frame (exclusive, must satisfy `start_frame < end_frame`).
    pub end_frame: usize,
    /// Lower frequency bound in Hertz (`0.0 <= low_hz <= high_hz`).
    pub low_hz: f64,
    /// Upper frequency bound in Hertz (`high_hz <= sample_rate_hz * 0.5`).
    pub high_hz: f64,
    /// One-sided frequency feather radius in STFT bins (`0..=64`).
    pub feather_bins: usize,
    /// One-sided time feather radius in STFT frames (`0..=32`).
    pub feather_frames: usize,
}

impl SpectralRegion {
    /// Construct and validate a [`SpectralRegion`] against `sample_rate_hz`.
    pub fn new(
        start_frame: usize,
        end_frame: usize,
        low_hz: f64,
        high_hz: f64,
        feather_bins: usize,
        feather_frames: usize,
        sample_rate_hz: f64,
    ) -> Result<Self, SpectralEditorError> {
        let sr = validate_sample_rate(sample_rate_hz)?;
        if start_frame >= end_frame {
            return Err(SpectralEditorError::InvalidParameter {
                field: "end_frame",
                reason: format!("start_frame ({start_frame}) must be < end_frame ({end_frame})"),
            });
        }
        let nyquist = sr * 0.5;
        let low = validate_finite_range("low_hz", low_hz, 0.0, nyquist)?;
        let high = validate_finite_range("high_hz", high_hz, low, nyquist)?;
        if feather_bins > MAX_FEATHER_BINS {
            return Err(SpectralEditorError::LimitExceeded {
                limit: "MAX_FEATHER_BINS",
                actual: feather_bins as u64,
                max: MAX_FEATHER_BINS as u64,
            });
        }
        if feather_frames > MAX_FEATHER_FRAMES {
            return Err(SpectralEditorError::LimitExceeded {
                limit: "MAX_FEATHER_FRAMES",
                actual: feather_frames as u64,
                max: MAX_FEATHER_FRAMES as u64,
            });
        }
        Ok(Self {
            start_frame,
            end_frame,
            low_hz: low,
            high_hz: high,
            feather_bins,
            feather_frames,
        })
    }

    fn validate_against_signal(
        &self,
        total_frames: usize,
        sample_rate_hz: f64,
    ) -> Result<Self, SpectralEditorError> {
        let clean = Self::new(
            self.start_frame,
            self.end_frame,
            self.low_hz,
            self.high_hz,
            self.feather_bins,
            self.feather_frames,
            sample_rate_hz,
        )?;
        if clean.end_frame > total_frames {
            return Err(SpectralEditorError::InvalidParameter {
                field: "end_frame",
                reason: format!(
                    "region end_frame ({}) exceeds signal length ({total_frames})",
                    clean.end_frame
                ),
            });
        }
        Ok(clean)
    }
}

/// 2D spectral gain mask over a [`SpectralRegion`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SpectralMask {
    /// Selected 2D time-frequency region and feathering radii.
    pub region: SpectralRegion,
    /// Target gain inside the core region in decibels (`[-96.0, +24.0]`).
    pub gain_db: f64,
}

impl SpectralMask {
    /// Construct and validate a [`SpectralMask`].
    pub fn new(region: SpectralRegion, gain_db: f64) -> Result<Self, SpectralEditorError> {
        let gain = validate_finite_range("gain_db", gain_db, MIN_GAIN_DB, MAX_GAIN_DB)?;
        Ok(Self {
            region,
            gain_db: gain,
        })
    }
}

/// 2D spectral spot-healing brush configuration (`AUD04 §1`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SpectralSpotHeal {
    /// Target 2D defect region `[start_frame, end_frame)` x `[low_hz, high_hz]` and feather.
    pub region: SpectralRegion,
    /// Neighborhood search radius in bins/frames (`1..=16`).
    pub neighborhood_radius: usize,
    /// Healing blend strength in `[0.0, 1.0]` (default `1.0`).
    pub strength: f64,
}

impl SpectralSpotHeal {
    /// Construct and validate a [`SpectralSpotHeal`] descriptor.
    pub fn new(
        region: SpectralRegion,
        neighborhood_radius: usize,
        strength: f64,
    ) -> Result<Self, SpectralEditorError> {
        if neighborhood_radius == 0 {
            return Err(SpectralEditorError::ZeroDimension {
                field: "neighborhood_radius",
            });
        }
        if neighborhood_radius > MAX_SPOT_RADIUS {
            return Err(SpectralEditorError::LimitExceeded {
                limit: "MAX_SPOT_RADIUS",
                actual: neighborhood_radius as u64,
                max: MAX_SPOT_RADIUS as u64,
            });
        }
        let clean_strength = validate_finite_range("strength", strength, 0.0, 1.0)?;
        Ok(Self {
            region,
            neighborhood_radius,
            strength: clean_strength,
        })
    }
}

fn build_window_f64(window: WindowType, n_fft: usize) -> Vec<f64> {
    if n_fft <= 1 {
        return vec![1.0_f64; n_fft];
    }
    let m = (n_fft - 1) as f32;
    (0..n_fft)
        .map(|n| {
            let nn = n as f32;
            let w = match window {
                WindowType::Rectangular => 1.0_f32,
                WindowType::Hamming => 0.54_f32 - 0.46_f32 * (2.0_f32 * PI_F32 * nn / m).cos(),
                WindowType::Hann => 0.5_f32 * (1.0_f32 - (2.0_f32 * PI_F32 * nn / m).cos()),
                WindowType::Blackman => {
                    0.42_f32 - 0.5_f32 * (2.0_f32 * PI_F32 * nn / m).cos()
                        + 0.08_f32 * (4.0_f32 * PI_F32 * nn / m).cos()
                }
            };
            w as f64
        })
        .collect()
}

struct StftWorkspace {
    n: usize,
    nf: usize,
    hop: usize,
    bins: usize,
    pad: usize,
    padded_len: usize,
    num_frames: usize,
    spec: Vec<f32>,
    window_f64: Vec<f64>,
}

fn forward_stft_chunked(
    samples: &[f64],
    config: SpectralConfig,
    budget: &mut WorkBudget,
) -> Result<StftWorkspace, SpectralEditorError> {
    let n = samples.len();
    let nf = config.fft_size;
    let hop = config.hop_size;
    let bins = nf / 2 + 1;
    let pad = nf - hop;
    let min_padded = checked_add_usize(
        n,
        checked_mul_usize(2, pad, "spectral_pad")?,
        "spectral_padded_min",
    )?;
    let remainder = (min_padded.saturating_sub(nf)) % hop;
    let extra_tail = if remainder == 0 { 0 } else { hop - remainder };
    let padded_len = checked_add_usize(min_padded, extra_tail, "spectral_padded_len")?;
    let num_frames = 1 + (padded_len - nf) / hop;

    let frame_floats = checked_mul_usize(bins, 2, "frame_floats")?;
    let total_cells = (num_frames as u64)
        .checked_mul(bins as u64)
        .ok_or(SpectralEditorError::ArithmeticOverflow {
            context: "spectrogram_cells",
        })?;
    budget.charge(padded_len as u64)?;
    budget.charge(total_cells)?;

    let total_spec_floats =
        checked_mul_usize(num_frames, frame_floats, "spectrogram_total_floats")?;

    let mut padded = vec![0.0_f32; padded_len];
    for (i, &s) in samples.iter().enumerate() {
        padded[pad + i] = flush_denormal_unchecked(s) as f32;
    }

    let mut spec = Vec::with_capacity(total_spec_floats);
    // Keep each chunk strictly inside dsp_stft::MAX_SAMPLES.
    let max_chunk_frames = (dsp_stft::MAX_SAMPLES / frame_floats).clamp(1, 256);
    let mut frame_idx = 0usize;
    while frame_idx < num_frames {
        let take_frames = (num_frames - frame_idx).min(max_chunk_frames);
        let start_sample = frame_idx * hop;
        let end_sample = start_sample + nf + (take_frames - 1) * hop;
        budget.charge((end_sample - start_sample) as u64)?;
        let chunk_spec = stft(
            &padded[start_sample..end_sample],
            nf as u32,
            hop as u32,
            config.window,
        )
        .map_err(|e| SpectralEditorError::InvalidParameter {
            field: "samples",
            reason: format!("STFT analysis failed: {e}"),
        })?;
        spec.extend_from_slice(&chunk_spec);
        frame_idx += take_frames;
    }

    Ok(StftWorkspace {
        n,
        nf,
        hop,
        bins,
        pad,
        padded_len,
        num_frames,
        spec,
        window_f64: build_window_f64(config.window, nf),
    })
}

fn inverse_stft_ola(
    ws: &StftWorkspace,
    budget: &mut WorkBudget,
) -> Result<Vec<f64>, SpectralEditorError> {
    let frame_floats = ws.bins * 2;
    let mut ola_buf = vec![0.0_f64; ws.padded_len];
    let mut ola_norm = vec![0.0_f64; ws.padded_len];

    for m in 0..ws.num_frames {
        budget.charge(ws.nf as u64)?;
        let start = m * ws.hop;
        let frame_slice = &ws.spec[m * frame_floats..(m + 1) * frame_floats];
        let time_frame =
            irfft_scalar(frame_slice, ws.nf as u32).map_err(|_| SpectralEditorError::NonFiniteOutput)?;
        for j in 0..ws.nf {
            let w = ws.window_f64[j];
            ola_buf[start + j] += (time_frame[j] as f64) * w;
            ola_norm[start + j] += w * w;
        }
    }

    let mut out = Vec::with_capacity(ws.n);
    for i in 0..ws.padded_len {
        budget.charge(1)?;
        let val = if ola_norm[i] > COLA_NORM_FLOOR {
            ola_buf[i] / ola_norm[i]
        } else {
            ola_buf[i]
        };
        if i >= ws.pad && i < ws.pad + ws.n {
            out.push(finish_output_sample(val)?);
        } else if !val.is_finite() {
            return Err(SpectralEditorError::NonFiniteOutput);
        }
    }
    Ok(out)
}

#[derive(Debug, Clone, Copy)]
struct MappedRegion {
    m_lo: usize,
    m_hi: usize,
    k_lo: usize,
    k_hi: usize,
    ext_m_lo: usize,
    ext_m_hi: usize,
    ext_k_lo: usize,
    ext_k_hi: usize,
    feather_frames: usize,
    feather_bins: usize,
}

fn map_region_to_grid(region: &SpectralRegion, ws: &StftWorkspace, sr: f64) -> MappedRegion {
    let half_hop = (ws.hop / 2) as isize;
    let hop_i = ws.hop as isize;
    let shift = (ws.nf / 2) as isize - (ws.pad as isize);
    let start_s = region.start_frame as isize;
    let end_s = region.end_frame as isize;

    // Solve m * hop + shift + half_hop > start_s  ==>  m * hop >= start_s - shift - half_hop + 1
    let num_lo = start_s - shift - half_hop + 1;
    let mut m_lo = if num_lo <= 0 {
        0
    } else {
        (num_lo as usize).div_ceil(ws.hop)
    }
    .min(ws.num_frames);

    // Solve m * hop + shift - half_hop < end_s  ==>  m * hop <= end_s - 1 - shift + half_hop
    let num_hi = end_s - 1 - shift + half_hop;
    let mut m_hi = if num_hi < 0 {
        0
    } else {
        ((num_hi as usize) / ws.hop + 1).min(ws.num_frames)
    };

    if m_lo >= m_hi {
        let mid_s = 0.5 * ((region.start_frame + region.end_frame) as f64);
        let nearest_m = ((mid_s - (shift as f64)) / (hop_i as f64))
            .round()
            .clamp(0.0, (ws.num_frames.saturating_sub(1)) as f64) as usize;
        m_lo = nearest_m;
        m_hi = (nearest_m + 1).min(ws.num_frames);
    }

    let hz_per_bin = sr / (ws.nf as f64);
    let mut k_lo = (((region.low_hz - 1.0e-9) / hz_per_bin)
        .ceil()
        .max(0.0) as usize)
        .min(ws.bins);
    let mut k_hi = ((((region.high_hz + 1.0e-9) / hz_per_bin).floor() + 1.0)
        .max(0.0) as usize)
        .min(ws.bins);

    // Exact FP boundary refinement in O(1).
    while k_lo > 0 && ((k_lo - 1) as f64) * hz_per_bin >= region.low_hz - 1.0e-9 {
        k_lo -= 1;
    }
    while k_lo < ws.bins && (k_lo as f64) * hz_per_bin < region.low_hz - 1.0e-9 {
        k_lo += 1;
    }
    while k_hi < ws.bins && (k_hi as f64) * hz_per_bin <= region.high_hz + 1.0e-9 {
        k_hi += 1;
    }
    while k_hi > 0 && ((k_hi - 1) as f64) * hz_per_bin > region.high_hz + 1.0e-9 {
        k_hi -= 1;
    }

    if k_lo >= k_hi {
        let mid_hz = 0.5 * (region.low_hz + region.high_hz);
        let nearest_k = (mid_hz / hz_per_bin)
            .round()
            .clamp(0.0, (ws.bins.saturating_sub(1)) as f64) as usize;
        k_lo = nearest_k;
        k_hi = (nearest_k + 1).min(ws.bins);
    }

    MappedRegion {
        m_lo,
        m_hi,
        k_lo,
        k_hi,
        ext_m_lo: m_lo.saturating_sub(region.feather_frames),
        ext_m_hi: (m_hi + region.feather_frames).min(ws.num_frames),
        ext_k_lo: k_lo.saturating_sub(region.feather_bins),
        ext_k_hi: (k_hi + region.feather_bins).min(ws.bins),
        feather_frames: region.feather_frames,
        feather_bins: region.feather_bins,
    }
}

#[inline]
fn raised_cosine_weight(idx: usize, lo: usize, hi: usize, feather: usize) -> f64 {
    let dist = if idx < lo {
        lo - idx
    } else if idx >= hi {
        idx - hi + 1
    } else {
        0
    };
    if dist == 0 {
        1.0
    } else if dist > feather {
        0.0
    } else {
        0.5 * (1.0 + (PI * (dist as f64) / ((feather + 1) as f64)).cos())
    }
}

/// Apply 2D [`SpectralMask`] edits to a mono signal using a default `WorkBudget`.
pub fn apply_spectral_masks(
    samples: &[f64],
    config: SpectralConfig,
    masks: &[SpectralMask],
) -> Result<Vec<f64>, SpectralEditorError> {
    let mut budget = WorkBudget::default();
    apply_spectral_masks_with_budget(samples, config, masks, &mut budget)
}

/// Apply 2D [`SpectralMask`] edits to a mono signal with an explicit [`WorkBudget`].
pub fn apply_spectral_masks_with_budget(
    samples: &[f64],
    config: SpectralConfig,
    masks: &[SpectralMask],
    budget: &mut WorkBudget,
) -> Result<Vec<f64>, SpectralEditorError> {
    let cfg = config.validate()?;
    let n = validate_mono_samples_with_budget(samples, "samples", budget)?;
    if masks.len() > MAX_MASKS {
        return Err(SpectralEditorError::LimitExceeded {
            limit: "MAX_MASKS",
            actual: masks.len() as u64,
            max: MAX_MASKS as u64,
        });
    }
    let mut validated_masks = Vec::with_capacity(masks.len());
    for mask in masks {
        let region = mask.region.validate_against_signal(n, cfg.sample_rate_hz)?;
        validated_masks.push(SpectralMask::new(region, mask.gain_db)?);
    }

    let mut ws = forward_stft_chunked(samples, cfg, budget)?;
    apply_masks_to_workspace(&mut ws, cfg.sample_rate_hz, &validated_masks, budget)?;
    inverse_stft_ola(&ws, budget)
}

/// Apply 2D [`SpectralMask`] edits across a multi-channel block (`1..=16` channels).
pub fn apply_spectral_masks_block(
    channels: &[&[f64]],
    config: SpectralConfig,
    masks: &[SpectralMask],
) -> Result<Vec<Vec<f64>>, SpectralEditorError> {
    let mut budget = WorkBudget::default();
    apply_spectral_masks_block_with_budget(channels, config, masks, &mut budget)
}

/// Multi-channel [`apply_spectral_masks_block`] with an explicit [`WorkBudget`].
pub fn apply_spectral_masks_block_with_budget(
    channels: &[&[f64]],
    config: SpectralConfig,
    masks: &[SpectralMask],
    budget: &mut WorkBudget,
) -> Result<Vec<Vec<f64>>, SpectralEditorError> {
    let cfg = config.validate()?;
    let n = validate_audio_block_with_budget(channels, MIN_CHANNELS, MAX_CHANNELS, budget)?;
    if masks.len() > MAX_MASKS {
        return Err(SpectralEditorError::LimitExceeded {
            limit: "MAX_MASKS",
            actual: masks.len() as u64,
            max: MAX_MASKS as u64,
        });
    }
    let mut validated_masks = Vec::with_capacity(masks.len());
    for mask in masks {
        let region = mask.region.validate_against_signal(n, cfg.sample_rate_hz)?;
        validated_masks.push(SpectralMask::new(region, mask.gain_db)?);
    }

    let mut out = Vec::with_capacity(channels.len());
    for ch in channels {
        let mut ws = forward_stft_chunked(ch, cfg, budget)?;
        apply_masks_to_workspace(&mut ws, cfg.sample_rate_hz, &validated_masks, budget)?;
        out.push(inverse_stft_ola(&ws, budget)?);
    }
    Ok(out)
}

/// In-place multi-channel [`SpectralMask`] application (atomic on error).
pub fn apply_spectral_masks_block_inplace(
    channels: &mut [Vec<f64>],
    config: SpectralConfig,
    masks: &[SpectralMask],
) -> Result<(), SpectralEditorError> {
    let mut budget = WorkBudget::default();
    let cfg = config.validate()?;
    let n = validate_mutable_audio_block_with_budget(channels, MIN_CHANNELS, MAX_CHANNELS, &mut budget)?;
    if masks.len() > MAX_MASKS {
        return Err(SpectralEditorError::LimitExceeded {
            limit: "MAX_MASKS",
            actual: masks.len() as u64,
            max: MAX_MASKS as u64,
        });
    }
    let mut validated_masks = Vec::with_capacity(masks.len());
    for mask in masks {
        let region = mask.region.validate_against_signal(n, cfg.sample_rate_hz)?;
        validated_masks.push(SpectralMask::new(region, mask.gain_db)?);
    }
    let mut staged = Vec::with_capacity(channels.len());
    for ch in channels.iter() {
        let mut ws = forward_stft_chunked(ch, cfg, &mut budget)?;
        apply_masks_to_workspace(&mut ws, cfg.sample_rate_hz, &validated_masks, &mut budget)?;
        staged.push(inverse_stft_ola(&ws, &mut budget)?);
    }
    for (dst, src) in channels.iter_mut().zip(staged) {
        *dst = src;
    }
    Ok(())
}

fn apply_masks_to_workspace(
    ws: &mut StftWorkspace,
    sample_rate_hz: f64,
    masks: &[SpectralMask],
    budget: &mut WorkBudget,
) -> Result<(), SpectralEditorError> {
    if masks.is_empty() {
        return Ok(());
    }
    let total_cells = ws.num_frames * ws.bins;
    budget.charge(total_cells as u64)?;
    let mut gain_db_grid = vec![0.0_f64; total_cells];
    let mut touched = vec![false; total_cells];
    let mut dirty_m_lo = ws.num_frames;
    let mut dirty_m_hi = 0usize;
    let mut dirty_k_lo = ws.bins;
    let mut dirty_k_hi = 0usize;

    for mask in masks {
        budget.charge(1)?;
        if mask.gain_db == 0.0 {
            continue;
        }
        let mapped = map_region_to_grid(&mask.region, ws, sample_rate_hz);
        let rows = mapped.ext_m_hi - mapped.ext_m_lo;
        let cols = mapped.ext_k_hi - mapped.ext_k_lo;
        budget.charge((rows as u64).saturating_mul(cols as u64))?;
        dirty_m_lo = dirty_m_lo.min(mapped.ext_m_lo);
        dirty_m_hi = dirty_m_hi.max(mapped.ext_m_hi);
        dirty_k_lo = dirty_k_lo.min(mapped.ext_k_lo);
        dirty_k_hi = dirty_k_hi.max(mapped.ext_k_hi);

        for m in mapped.ext_m_lo..mapped.ext_m_hi {
            let wt = raised_cosine_weight(m, mapped.m_lo, mapped.m_hi, mapped.feather_frames);
            if wt <= 0.0 {
                continue;
            }
            let row_off = m * ws.bins;
            for k in mapped.ext_k_lo..mapped.ext_k_hi {
                let wf = raised_cosine_weight(k, mapped.k_lo, mapped.k_hi, mapped.feather_bins);
                let alpha = wt * wf;
                if alpha > 0.0 {
                    let cell = row_off + k;
                    gain_db_grid[cell] = (gain_db_grid[cell] + alpha * mask.gain_db)
                        .clamp(MIN_GAIN_DB, MAX_GAIN_DB);
                    touched[cell] = true;
                }
            }
        }
    }

    if dirty_m_lo < dirty_m_hi && dirty_k_lo < dirty_k_hi {
        let frame_floats = ws.bins * 2;
        for m in dirty_m_lo..dirty_m_hi {
            let row_off = m * ws.bins;
            let spec_row = m * frame_floats;
            for k in dirty_k_lo..dirty_k_hi {
                let cell = row_off + k;
                if touched[cell] {
                    budget.charge(1)?;
                    let g32 = db_to_linear(gain_db_grid[cell]) as f32;
                    ws.spec[spec_row + 2 * k] *= g32;
                    ws.spec[spec_row + 2 * k + 1] *= g32;
                }
            }
        }
    }
    Ok(())
}

/// Heal localized coughs/squeaks/clicks in a mono signal using 2D spectrogram inpainting.
pub fn apply_spot_heal(
    samples: &[f64],
    config: SpectralConfig,
    heals: &[SpectralSpotHeal],
) -> Result<Vec<f64>, SpectralEditorError> {
    let mut budget = WorkBudget::default();
    apply_spot_heal_with_budget(samples, config, heals, &mut budget)
}

/// Heal localized defects in a mono signal with an explicit [`WorkBudget`].
pub fn apply_spot_heal_with_budget(
    samples: &[f64],
    config: SpectralConfig,
    heals: &[SpectralSpotHeal],
    budget: &mut WorkBudget,
) -> Result<Vec<f64>, SpectralEditorError> {
    let cfg = config.validate()?;
    let n = validate_mono_samples_with_budget(samples, "samples", budget)?;
    if heals.len() > MAX_MASKS {
        return Err(SpectralEditorError::LimitExceeded {
            limit: "MAX_MASKS",
            actual: heals.len() as u64,
            max: MAX_MASKS as u64,
        });
    }
    let mut validated = Vec::with_capacity(heals.len());
    for heal in heals {
        let region = heal.region.validate_against_signal(n, cfg.sample_rate_hz)?;
        validated.push(SpectralSpotHeal::new(
            region,
            heal.neighborhood_radius,
            heal.strength,
        )?);
    }

    let mut ws = forward_stft_chunked(samples, cfg, budget)?;
    apply_spot_heals_to_workspace(&mut ws, cfg.sample_rate_hz, &validated, budget)?;
    inverse_stft_ola(&ws, budget)
}

/// Apply 2D spot healing across a multi-channel block (`1..=16` channels).
pub fn apply_spot_heal_block(
    channels: &[&[f64]],
    config: SpectralConfig,
    heals: &[SpectralSpotHeal],
) -> Result<Vec<Vec<f64>>, SpectralEditorError> {
    let mut budget = WorkBudget::default();
    let cfg = config.validate()?;
    let n = validate_audio_block_with_budget(channels, MIN_CHANNELS, MAX_CHANNELS, &mut budget)?;
    if heals.len() > MAX_MASKS {
        return Err(SpectralEditorError::LimitExceeded {
            limit: "MAX_MASKS",
            actual: heals.len() as u64,
            max: MAX_MASKS as u64,
        });
    }
    let mut validated = Vec::with_capacity(heals.len());
    for heal in heals {
        let region = heal.region.validate_against_signal(n, cfg.sample_rate_hz)?;
        validated.push(SpectralSpotHeal::new(
            region,
            heal.neighborhood_radius,
            heal.strength,
        )?);
    }

    let mut out = Vec::with_capacity(channels.len());
    for ch in channels {
        let mut ws = forward_stft_chunked(ch, cfg, &mut budget)?;
        apply_spot_heals_to_workspace(&mut ws, cfg.sample_rate_hz, &validated, &mut budget)?;
        out.push(inverse_stft_ola(&ws, &mut budget)?);
    }
    Ok(out)
}

fn apply_spot_heals_to_workspace(
    ws: &mut StftWorkspace,
    sample_rate_hz: f64,
    heals: &[SpectralSpotHeal],
    budget: &mut WorkBudget,
) -> Result<(), SpectralEditorError> {
    if heals.is_empty() {
        return Ok(());
    }
    let total_cells = ws.num_frames * ws.bins;
    let frame_floats = ws.bins * 2;

    // Allocate and populate spectrogram scratch grids ONCE per channel.
    budget.charge((total_cells as u64).saturating_mul(3))?;
    let mut mags = Vec::with_capacity(total_cells);
    let mut work_re = Vec::with_capacity(total_cells);
    let mut work_im = Vec::with_capacity(total_cells);
    for m in 0..ws.num_frames {
        let row = m * frame_floats;
        for k in 0..ws.bins {
            let re = ws.spec[row + 2 * k] as f64;
            let im = ws.spec[row + 2 * k + 1] as f64;
            mags.push((re * re + im * im).sqrt());
            work_re.push(re);
            work_im.push(im);
        }
    }
    let mut known = vec![true; total_cells];

    for heal in heals {
        budget.charge(1)?;
        if heal.strength == 0.0 {
            continue;
        }
        let mapped = map_region_to_grid(&heal.region, ws, sample_rate_hz);
        let r = heal.neighborhood_radius;

        let core_rows = mapped.m_hi.saturating_sub(mapped.m_lo);
        let core_cols = mapped.k_hi.saturating_sub(mapped.k_lo);
        let core_cells = core_rows.saturating_mul(core_cols);
        let patch_rows = mapped.ext_m_hi.saturating_sub(mapped.ext_m_lo);
        let patch_cols = mapped.ext_k_hi.saturating_sub(mapped.ext_k_lo);
        let patch_cells = patch_rows.saturating_mul(patch_cols);

        // Charge core build + O(K log K) sort + local patch backup BEFORE allocating/sorting.
        let sort_log = (core_cells.max(2).ilog2() as u64).max(1);
        let core_cost = (core_cells as u64).saturating_mul(1 + sort_log);
        budget.charge(core_cost.saturating_add(patch_cells as u64))?;

        let mut orig_patch_mags = Vec::with_capacity(patch_cells);
        for m in mapped.ext_m_lo..mapped.ext_m_hi {
            let row = m * ws.bins;
            orig_patch_mags.extend_from_slice(&mags[row + mapped.ext_k_lo..row + mapped.ext_k_hi]);
        }

        let mut core_order: Vec<(usize, usize, usize)> = Vec::with_capacity(core_cells);
        for m in mapped.m_lo..mapped.m_hi {
            for k in mapped.k_lo..mapped.k_hi {
                known[m * ws.bins + k] = false;
                let d_left = if mapped.m_lo > 0 { m - mapped.m_lo + 1 } else { usize::MAX };
                let d_right = if mapped.m_hi < ws.num_frames { mapped.m_hi - m } else { usize::MAX };
                let d_down = if mapped.k_lo > 0 { k - mapped.k_lo + 1 } else { usize::MAX };
                let d_up = if mapped.k_hi < ws.bins { mapped.k_hi - k } else { usize::MAX };
                let ring = d_left.min(d_right).min(d_down).min(d_up);
                core_order.push((ring, m, k));
            }
        }
        // Sort outer-to-inner so onion-peel inpainting uses already-healed outer rings.
        core_order.sort_unstable();

        // 1. Heal core cells from outside inward (in-place on local patch).
        for &(ring, m, k) in &core_order {
            let cell = m * ws.bins + k;
            if ring == usize::MAX {
                known[cell] = true;
                continue;
            }
            let m_start = m.saturating_sub(r);
            let m_stop = (m + r + 1).min(ws.num_frames);
            let k_start = k.saturating_sub(r);
            let k_stop = (k + r + 1).min(ws.bins);
            budget.charge(((m_stop - m_start) as u64).saturating_mul((k_stop - k_start) as u64))?;

            let mut w_sum = 0.0_f64;
            let mut mag_sum = 0.0_f64;
            let mut re_sum = 0.0_f64;
            let mut im_sum = 0.0_f64;
            for nm in m_start..m_stop {
                let dm = m.abs_diff(nm) as f64;
                for nk in k_start..k_stop {
                    let n_cell = nm * ws.bins + nk;
                    if !known[n_cell] {
                        continue;
                    }
                    let dk = k.abs_diff(nk) as f64;
                    let d2 = dm * dm + dk * dk;
                    if d2 > 0.0 {
                        let w = 1.0 / d2;
                        w_sum += w;
                        mag_sum += w * mags[n_cell];
                        re_sum += w * work_re[n_cell];
                        im_sum += w * work_im[n_cell];
                    }
                }
            }

            if w_sum > 0.0 {
                let target_mag = mag_sum / w_sum;
                let orig_mag = orig_patch_mags[(m - mapped.ext_m_lo) * patch_cols + (k - mapped.ext_k_lo)];
                let new_mag = orig_mag * (1.0 - heal.strength) + target_mag * heal.strength;
                let (u_re, u_im) = if orig_mag > 1.0e-12 {
                    (work_re[cell] / orig_mag, work_im[cell] / orig_mag)
                } else {
                    let n_mag = (re_sum * re_sum + im_sum * im_sum).sqrt();
                    if n_mag > 1.0e-12 {
                        (re_sum / n_mag, im_sum / n_mag)
                    } else {
                        (1.0, 0.0)
                    }
                };
                mags[cell] = new_mag;
                work_re[cell] = new_mag * u_re;
                work_im[cell] = new_mag * u_im;
            }
            known[cell] = true;
        }

        // 2. Feather skirt outside core.
        for m in mapped.ext_m_lo..mapped.ext_m_hi {
            let wt = raised_cosine_weight(m, mapped.m_lo, mapped.m_hi, mapped.feather_frames);
            for k in mapped.ext_k_lo..mapped.ext_k_hi {
                if m >= mapped.m_lo && m < mapped.m_hi && k >= mapped.k_lo && k < mapped.k_hi {
                    continue;
                }
                let wf = raised_cosine_weight(k, mapped.k_lo, mapped.k_hi, mapped.feather_bins);
                let eff_alpha = wt * wf * heal.strength;
                if eff_alpha <= 0.0 {
                    continue;
                }
                let m_start = m.saturating_sub(r);
                let m_stop = (m + r + 1).min(ws.num_frames);
                let k_start = k.saturating_sub(r);
                let k_stop = (k + r + 1).min(ws.bins);
                budget.charge(((m_stop - m_start) as u64).saturating_mul((k_stop - k_start) as u64))?;

                let mut w_sum = 0.0_f64;
                let mut mag_sum = 0.0_f64;
                for nm in m_start..m_stop {
                    let dm = m.abs_diff(nm) as f64;
                    for nk in k_start..k_stop {
                        if nm == m && nk == k {
                            continue;
                        }
                        let dk = k.abs_diff(nk) as f64;
                        let w = 1.0 / (dm * dm + dk * dk);
                        w_sum += w;
                        mag_sum += w * mags[nm * ws.bins + nk];
                    }
                }
                if w_sum > 0.0 {
                    let cell = m * ws.bins + k;
                    let target_mag = mag_sum / w_sum;
                    let orig_mag = orig_patch_mags[(m - mapped.ext_m_lo) * patch_cols + (k - mapped.ext_k_lo)];
                    let new_mag = orig_mag * (1.0 - eff_alpha) + target_mag * eff_alpha;
                    if orig_mag > 1.0e-12 {
                        let scale = new_mag / orig_mag;
                        work_re[cell] *= scale;
                        work_im[cell] *= scale;
                    }
                    mags[cell] = new_mag;
                }
            }
        }

        // Write back ONLY this heal's local patch to ws.spec.
        for m in mapped.ext_m_lo..mapped.ext_m_hi {
            let row = m * frame_floats;
            for k in mapped.ext_k_lo..mapped.ext_k_hi {
                let cell = m * ws.bins + k;
                ws.spec[row + 2 * k] = work_re[cell] as f32;
                ws.spec[row + 2 * k + 1] = work_im[cell] as f32;
            }
        }
    }
    Ok(())
}
