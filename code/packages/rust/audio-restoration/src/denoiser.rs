//! Spectral Noise Reduction (`SpectralDenoiser`, `AUD03 §1`).
//!
//! ## Literate Design Overview
//!
//! Stationary broadband noise (tape hiss, mic preamp floor, HVAC) is suppressed
//! in the short-time Fourier domain:
//!
//! 1. **Noise Profile Capture (`capture_noise_profile`)**:
//!    Computes bounded STFT magnitude-squared frames via `dsp_stft::stft` (and
//!    `dsp_fft::rfft_scalar` for clips shorter than `fft_size`) with a symmetric
//!    Hann window (`dsp_stft::WindowType::Hann`). Each frequency bin blends the
//!    arithmetic mean power with the strided-median power (`<= 512` sampled
//!    frames) so occasional clicks inside the noise sample do not skew the floor.
//! 2. **Ephraim-Malah Decision-Directed Wiener Gain**:
//!    For each frame `m` and bin `k`:
//!    - A posteriori SNR: `gamma_k = |X_k|^2 / max(sensitivity * N_k, 1e-24)`
//!    - Decision-directed a priori SNR:
//!      `xi_k = alpha * G_{m-1,k}^2 * gamma_{m-1,k} + (1 - alpha) * max(gamma_k - 1, 0)`
//!    - Wiener gain: `G_k = clamp(xi_k / (1 + xi_k), 10^(-reduction_db/20), 1.0)`
//! 3. **Triangular Frequency Smoothing (`<= 15` bins)**:
//!    Smooths gains across neighboring bins `k - S ..= k + S` to eliminate
//!    isolated spectral peaks ("musical noise").
//! 4. **Safe COLA Synthesis (`COLA_NORM_FLOOR = 1.0e-3`)**:
//!    Overlap-add divides by `ola_norm[i]` only where `ola_norm[i] > 1.0e-3`,
//!    preventing `f32` IFFT roundoff noise from being amplified on silent edges.

use std::f32::consts::PI;

use dsp_fft::{irfft_scalar, rfft_scalar};
use dsp_stft::{stft, WindowType};

use crate::error::{
    checked_add_usize, checked_mul_usize, db_to_linear_clamped, finish_output_sample,
    flush_denormal_unchecked, validate_finite_range, validate_mono_samples_with_budget,
    validate_sample_rate, RestorationError, WorkBudget, COLA_NORM_FLOOR, MAX_FFT_SIZE,
    MAX_FREQ_SMOOTHING_BINS, MAX_INPUT_FRAMES, MAX_NOISE_STAT_FRAMES, MAX_REDUCTION_DB,
    MIN_FFT_SIZE,
};

/// Configuration for [`SpectralDenoiser`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SpectralDenoiserConfig {
    /// Sample rate in Hertz (`[8000.0, 384000.0]`, default `48000.0`).
    pub sample_rate_hz: f64,
    /// Power-of-two STFT FFT size in `[64, 8192]` (default `2048`).
    pub fft_size: usize,
    /// STFT hop size in `[fft_size / 8, fft_size / 2]` (default `512`).
    pub hop_size: usize,
    /// Maximum attenuation in decibels (`[0.0, 48.0]`, default `12.0`).
    pub reduction_db: f64,
    /// Noise floor sensitivity multiplier (`[0.1, 20.0]`, default `1.0`).
    pub sensitivity: f64,
    /// One-sided triangular frequency smoothing radius in bins (`0..=15`, default `3`).
    pub freq_smoothing_bins: usize,
    /// Ephraim-Malah decision-directed time smoothing factor (`[0.0, 0.99]`, default `0.7`).
    pub time_smoothing: f64,
}

impl Default for SpectralDenoiserConfig {
    fn default() -> Self {
        Self {
            sample_rate_hz: 48_000.0,
            fft_size: 2_048,
            hop_size: 512,
            reduction_db: 12.0,
            sensitivity: 1.0,
            freq_smoothing_bins: 3,
            time_smoothing: 0.7,
        }
    }
}

/// Spectral Noise Reduction processor (`AUD03 §1`).
#[derive(Debug, Clone, PartialEq)]
pub struct SpectralDenoiser {
    config: SpectralDenoiserConfig,
    gain_floor: f64,
    window_f32: Vec<f32>,
    noise_power: Option<Vec<f64>>,
    prev_gain: Vec<f64>,
    prev_gamma: Vec<f64>,
}

fn build_hann_window_f32(n_fft: usize) -> Vec<f32> {
    if n_fft <= 1 {
        return vec![1.0_f32; n_fft];
    }
    let m = (n_fft - 1) as f32;
    (0..n_fft)
        .map(|n| 0.5_f32 * (1.0_f32 - (2.0_f32 * PI * (n as f32) / m).cos()))
        .collect()
}

impl SpectralDenoiser {
    /// Construct a validated [`SpectralDenoiser`] (noise profile initially empty).
    pub fn new(config: SpectralDenoiserConfig) -> Result<Self, RestorationError> {
        let sr = validate_sample_rate(config.sample_rate_hz)?;
        if config.fft_size < MIN_FFT_SIZE {
            return Err(RestorationError::InvalidParameter {
                field: "fft_size",
                reason: format!("{} < MIN_FFT_SIZE ({MIN_FFT_SIZE})", config.fft_size),
            });
        }
        if config.fft_size > MAX_FFT_SIZE {
            return Err(RestorationError::LimitExceeded {
                limit: "MAX_FFT_SIZE",
                actual: config.fft_size as u64,
                max: MAX_FFT_SIZE as u64,
            });
        }
        if !config.fft_size.is_power_of_two() {
            return Err(RestorationError::InvalidParameter {
                field: "fft_size",
                reason: format!("fft_size {} must be a power of two", config.fft_size),
            });
        }
        let min_hop = (config.fft_size / 8).max(1);
        let max_hop = config.fft_size / 2;
        if config.hop_size == 0 {
            return Err(RestorationError::ZeroDimension { field: "hop_size" });
        }
        if config.hop_size < min_hop || config.hop_size > max_hop {
            return Err(RestorationError::InvalidParameter {
                field: "hop_size",
                reason: format!(
                    "hop_size {} must be in [{min_hop}, {max_hop}] for fft_size {}",
                    config.hop_size, config.fft_size
                ),
            });
        }
        let reduction_db =
            validate_finite_range("reduction_db", config.reduction_db, 0.0, MAX_REDUCTION_DB)?;
        let sensitivity = validate_finite_range("sensitivity", config.sensitivity, 0.1, 20.0)?;
        if config.freq_smoothing_bins > MAX_FREQ_SMOOTHING_BINS {
            return Err(RestorationError::LimitExceeded {
                limit: "MAX_FREQ_SMOOTHING_BINS",
                actual: config.freq_smoothing_bins as u64,
                max: MAX_FREQ_SMOOTHING_BINS as u64,
            });
        }
        let time_smoothing =
            validate_finite_range("time_smoothing", config.time_smoothing, 0.0, 0.99)?;

        let bins = config.fft_size / 2 + 1;
        let gain_floor = db_to_linear_clamped(-reduction_db);
        let window_f32 = build_hann_window_f32(config.fft_size);

        Ok(Self {
            config: SpectralDenoiserConfig {
                sample_rate_hz: sr,
                fft_size: config.fft_size,
                hop_size: config.hop_size,
                reduction_db,
                sensitivity,
                freq_smoothing_bins: config.freq_smoothing_bins,
                time_smoothing,
            },
            gain_floor,
            window_f32,
            noise_power: None,
            prev_gain: vec![1.0; bins],
            prev_gamma: vec![1.0; bins],
        })
    }

    /// Configured parameters.
    #[inline]
    pub fn config(&self) -> SpectralDenoiserConfig {
        self.config
    }

    /// Whether a noise profile has been captured.
    #[inline]
    pub fn has_noise_profile(&self) -> bool {
        self.noise_power.is_some()
    }

    /// Captured per-bin noise power spectrum (if captured).
    pub fn noise_profile(&self) -> Option<&[f64]> {
        self.noise_power.as_deref()
    }

    /// Reset decision-directed temporal tracking state (retaining the captured noise profile).
    pub fn reset_temporal_state(&mut self) {
        self.prev_gain.fill(1.0);
        self.prev_gamma.fill(1.0);
    }

    /// Capture a stationary noise profile from a noise-only slice (atomic on error).
    pub fn capture_noise_profile(&mut self, noise_only: &[f64]) -> Result<(), RestorationError> {
        if noise_only.is_empty() {
            return Err(RestorationError::ZeroDimension {
                field: "noise_only",
            });
        }
        let mut budget = WorkBudget::default();
        validate_mono_samples_with_budget(noise_only, "noise_only", &mut budget)?;

        let nf = self.config.fft_size;
        let hop = self.config.hop_size;
        let bins = nf / 2 + 1;

        let mut mean_acc = vec![0.0_f64; bins];
        let mut frame_count = 0usize;
        let mut sampled_bins: Vec<Vec<f64>> = vec![Vec::new(); bins];

        if noise_only.len() < nf {
            budget.charge(nf as u64)?;
            let mut padded = vec![0.0_f32; nf];
            for (i, &s) in noise_only.iter().enumerate() {
                padded[i] = (flush_denormal_unchecked(s) as f32) * self.window_f32[i];
            }
            let spec = rfft_scalar(&padded).map_err(|_| RestorationError::NonFiniteOutput)?;
            for k in 0..bins {
                budget.charge(1)?;
                let re = spec[2 * k] as f64;
                let im = spec[2 * k + 1] as f64;
                let p = re * re + im * im;
                if !p.is_finite() {
                    return Err(RestorationError::NonFiniteOutput);
                }
                mean_acc[k] = p;
                sampled_bins[k].push(p);
            }
            frame_count = 1;
        } else {
            // Process bounded chunks through dsp_stft::stft so spectrogram memory stays small
            // and never hits dsp_stft::MAX_SAMPLES even for small fft_size/hop on 1M inputs.
            let chunk_frames_cap = 256usize;
            let chunk_len = nf + (chunk_frames_cap - 1) * hop;
            let stride_step = (noise_only.len() / (hop * MAX_NOISE_STAT_FRAMES).max(1)).max(1);

            let mut offset = 0usize;
            while offset + nf <= noise_only.len() {
                let end = (offset + chunk_len).min(noise_only.len());
                budget.charge((end - offset) as u64)?;
                let seg_f32: Vec<f32> = noise_only[offset..end]
                    .iter()
                    .map(|&s| flush_denormal_unchecked(s) as f32)
                    .collect();
                let spec = stft(&seg_f32, nf as u32, hop as u32, WindowType::Hann).map_err(|e| {
                    RestorationError::InvalidParameter {
                        field: "noise_only",
                        reason: format!("STFT failure during noise profile capture: {e}"),
                    }
                })?;
                let frame_floats = bins * 2;
                let n_seg_frames = spec.len() / frame_floats;
                for m in 0..n_seg_frames {
                    let frame = &spec[m * frame_floats..(m + 1) * frame_floats];
                    let keep_for_median = frame_count.is_multiple_of(stride_step)
                        && sampled_bins[0].len() < MAX_NOISE_STAT_FRAMES;
                    for k in 0..bins {
                        budget.charge(1)?;
                        let re = frame[2 * k] as f64;
                        let im = frame[2 * k + 1] as f64;
                        let p = re * re + im * im;
                        if !p.is_finite() {
                            return Err(RestorationError::NonFiniteOutput);
                        }
                        mean_acc[k] += p;
                        if keep_for_median {
                            sampled_bins[k].push(p);
                        }
                    }
                    frame_count += 1;
                }
                if end == noise_only.len() {
                    break;
                }
                offset += n_seg_frames * hop;
            }
        }

        if frame_count == 0 {
            return Err(RestorationError::ZeroDimension {
                field: "noise_only",
            });
        }

        let mut profile = Vec::with_capacity(bins);
        for k in 0..bins {
            budget.charge(1)?;
            let mean_p = mean_acc[k] / (frame_count as f64);
            let med_p = if sampled_bins[k].is_empty() {
                mean_p
            } else {
                let v = &mut sampled_bins[k];
                v.sort_by(|a, b| a.total_cmp(b));
                let m = v.len();
                if m % 2 == 1 {
                    v[m / 2]
                } else {
                    0.5 * (v[m / 2 - 1] + v[m / 2])
                }
            };
            let blended = flush_denormal_unchecked(0.5 * mean_p + 0.5 * med_p);
            if !blended.is_finite() {
                return Err(RestorationError::NonFiniteOutput);
            }
            profile.push(blended);
        }

        self.noise_power = Some(profile);
        self.reset_temporal_state();
        Ok(())
    }

    /// Denoise a mono slice, returning a new buffer (atomic on error).
    pub fn process(&mut self, input: &[f64]) -> Result<Vec<f64>, RestorationError> {
        let mut out = input.to_vec();
        let mut budget = WorkBudget::default();
        self.process_with_budget(&mut out, &mut budget)?;
        Ok(out)
    }

    /// Denoise a mono slice in-place atomically.
    pub fn process_inplace(&mut self, samples: &mut [f64]) -> Result<(), RestorationError> {
        let mut budget = WorkBudget::default();
        self.process_with_budget(samples, &mut budget)
    }

    pub(crate) fn process_with_budget(
        &mut self,
        samples: &mut [f64],
        budget: &mut WorkBudget,
    ) -> Result<(), RestorationError> {
        let Some(noise_profile) = self.noise_power.as_ref() else {
            return Err(RestorationError::MissingNoiseProfile);
        };
        if samples.len() > MAX_INPUT_FRAMES {
            return Err(RestorationError::LimitExceeded {
                limit: "MAX_INPUT_FRAMES",
                actual: samples.len() as u64,
                max: MAX_INPUT_FRAMES as u64,
            });
        }
        validate_mono_samples_with_budget(samples, "sample", budget)?;
        if samples.is_empty() {
            return Ok(());
        }

        let n = samples.len();
        let nf = self.config.fft_size;
        let hop = self.config.hop_size;
        let bins = nf / 2 + 1;
        let pad = nf - hop;
        let min_padded = checked_add_usize(n, checked_mul_usize(2, pad, "denoiser_pad")?, "denoiser_len")?;
        let remainder = (min_padded.saturating_sub(nf)) % hop;
        let extra_tail = if remainder == 0 { 0 } else { hop - remainder };
        let padded_len = checked_add_usize(min_padded, extra_tail, "denoiser_tail")?;
        let num_frames = 1 + (padded_len - nf) / hop;

        budget.charge(padded_len as u64)?;
        let mut padded = vec![0.0_f32; padded_len];
        for (i, &s) in samples.iter().enumerate() {
            padded[pad + i] = flush_denormal_unchecked(s) as f32;
        }

        let mut ola_buf = vec![0.0_f64; padded_len];
        let mut ola_norm = vec![0.0_f64; padded_len];
        let mut windowed = vec![0.0_f32; nf];
        let mut raw_gain = vec![1.0_f64; bins];
        let mut smoothed_gain = vec![1.0_f64; bins];
        let mut staged_prev_gain = self.prev_gain.clone();
        let mut staged_prev_gamma = self.prev_gamma.clone();

        let alpha_t = self.config.time_smoothing;
        let smooth_radius = self.config.freq_smoothing_bins;
        let g_min = self.gain_floor;
        let sens = self.config.sensitivity;

        for m in 0..num_frames {
            let start = m * hop;
            budget.charge(nf as u64)?;
            for k in 0..nf {
                windowed[k] = padded[start + k] * self.window_f32[k];
            }

            let mut spec =
                rfft_scalar(&windowed).map_err(|_| RestorationError::NonFiniteOutput)?;

            budget.charge(bins as u64)?;
            for k in 0..bins {
                let re = spec[2 * k] as f64;
                let im = spec[2 * k + 1] as f64;
                let mag_sq = re * re + im * im;
                let noise_k = (noise_profile[k] * sens).max(1.0e-24);
                let gamma = (mag_sq / noise_k).min(1.0e12);
                let prior_part = alpha_t * staged_prev_gain[k] * staged_prev_gain[k] * staged_prev_gamma[k];
                let post_part = (1.0 - alpha_t) * (gamma - 1.0).max(0.0);
                let xi = prior_part + post_part;
                let wiener = xi / (1.0 + xi);
                raw_gain[k] = wiener.clamp(g_min, 1.0);
                staged_prev_gamma[k] = gamma;
            }

            if smooth_radius == 0 {
                budget.charge(bins as u64)?;
                smoothed_gain.copy_from_slice(&raw_gain);
            } else {
                for (k, out_gain) in smoothed_gain.iter_mut().enumerate().take(bins) {
                    let lo = k.saturating_sub(smooth_radius);
                    let hi = (k + smooth_radius).min(bins - 1);
                    budget.charge((hi - lo + 1) as u64)?;
                    let mut w_sum = 0.0_f64;
                    let mut g_sum = 0.0_f64;
                    for (j, &rg) in raw_gain.iter().enumerate().take(hi + 1).skip(lo) {
                        let dist = k.abs_diff(j);
                        let w = ((smooth_radius + 1) - dist) as f64;
                        w_sum += w;
                        g_sum += w * rg;
                    }
                    *out_gain = (g_sum / w_sum).clamp(g_min, 1.0);
                }
            }

            budget.charge(bins as u64)?;
            for k in 0..bins {
                let g = smoothed_gain[k];
                staged_prev_gain[k] = g;
                let g32 = g as f32;
                spec[2 * k] *= g32;
                spec[2 * k + 1] *= g32;
            }

            let time_frame = irfft_scalar(&spec, nf as u32)
                .map_err(|_| RestorationError::NonFiniteOutput)?;
            budget.charge(nf as u64)?;
            for j in 0..nf {
                let w = self.window_f32[j] as f64;
                ola_buf[start + j] += (time_frame[j] as f64) * w;
                ola_norm[start + j] += w * w;
            }
        }

        // Normalize across the full OLA buffer using COLA_NORM_FLOOR so f32 IFFT
        // roundoff noise on silent outer edges is never amplified.
        let mut staged_out = Vec::with_capacity(n);
        for i in 0..padded_len {
            budget.charge(1)?;
            let val = if ola_norm[i] > COLA_NORM_FLOOR {
                ola_buf[i] / ola_norm[i]
            } else {
                ola_buf[i]
            };
            if i >= pad && i < pad + n {
                staged_out.push(finish_output_sample(val)?);
            } else if !val.is_finite() {
                return Err(RestorationError::NonFiniteOutput);
            }
        }

        self.prev_gain = staged_prev_gain;
        self.prev_gamma = staged_prev_gamma;
        samples.copy_from_slice(&staged_out);
        Ok(())
    }
}
