//! # Audio Restoration Suite (`AUD03`)
//!
//! `audio-restoration` provides a pure, deterministic, `#![forbid(unsafe_code)]`,
//! `#![warn(rust_2018_idioms)]`, zero-capability audio restoration suite:
//!
//! - **Spectral Noise Reduction ([`SpectralDenoiser`])**: STFT noise profile
//!   capture (`dsp-stft` / `dsp-fft`), Ephraim-Malah decision-directed Wiener
//!   spectral gain, triangular frequency smoothing (`<= 15` bins), and safe
//!   `COLA_NORM_FLOOR = 1.0e-3` OLA synthesis.
//! - **De-Click / De-Pop ([`DeClicker`])**: `O(N)` `VecDeque` sliding-window
//!   median/MAD impulse detector with bounded cubic Hermite / linear
//!   interpolation (`<= MAX_CLICK_RUN = 128`).
//! - **De-Clip ([`DeClipper`])**: Peak clipping detector (`threshold` in
//!   `[0.1, 1.0]`) and slope-constrained cubic Hermite dome reconstruction
//!   (`<= MAX_CLIP_RUN = 128`).
//! - **Harmonic De-Hummer ([`DeHummer`])**: Self-contained pole-checked
//!   2nd-order DFII-T biquad notch cascade (`50.0` / `60.0` Hz + `1..=10`
//!   harmonics below Nyquist, `|p| < 1.0`).
//! - **Split-Band De-Esser ([`DeEsser`])**: Self-contained pole-checked LR4
//!   allpass-complementary crossover + RBJ bandpass sibilance detector
//!   (`[2000.0, 12000.0]` Hz) + smooth RMS envelope gain reduction.
//! - **DC Offset Removal ([`DcRemover`])**: Self-contained passive 1-pole
//!   DC-blocking high-pass filter (`R` in `[0.95, 0.9999]`) + Neumaier offline
//!   mean subtraction (`remove_dc_mean`, `remove_dc_mean_inplace`).
//! - **Unified [`RestorationChain`]**: Composable multi-channel (`1..=16`)
//!   chain with shared [`WorkBudget`], FTZ `1e-30` (`-0.0 -> +0.0`), zero
//!   recursion, and atomic rollback on error.

#![forbid(unsafe_code)]
#![warn(rust_2018_idioms)]

pub mod dc_remover;
pub mod declicker;
pub mod declipper;
pub mod deesser;
pub mod dehummer;
pub mod denoiser;
pub mod error;

pub use dc_remover::{remove_dc_mean, remove_dc_mean_inplace, DcRemover, DcRemoverConfig};
pub use declicker::{DeClicker, DeClickerConfig};
pub use declipper::{DeClipper, DeClipperConfig};
pub use deesser::{DeEsser, DeEsserConfig};
pub use dehummer::{DeHummer, DeHummerConfig, HumFrequency};
pub use denoiser::{SpectralDenoiser, SpectralDenoiserConfig};
pub use error::{
    canonicalize_sample, canonicalize_scalar, flush_denormal_unchecked, validate_channels,
    validate_finite_range, validate_positive_nonzero, validate_sample_rate, RestorationError,
    WorkBudget, COLA_NORM_FLOOR, MAX_CHAIN_STAGES, MAX_CHANNELS, MAX_CLICK_RUN, MAX_CLICK_WINDOW,
    MAX_CLIP_RUN, MAX_CLIP_THRESHOLD, MAX_DC_POLE_R, MAX_DEESS_FREQ_HZ, MAX_DEESS_RATIO,
    MAX_FFT_SIZE, MAX_FREQ_SMOOTHING_BINS, MAX_HUM_HARMONICS, MAX_INPUT_FRAMES,
    MAX_NOISE_STAT_FRAMES, MAX_REDUCTION_DB, MAX_SAMPLE_AMPLITUDE, MAX_SAMPLE_RATE_HZ,
    MAX_WORK_BUDGET, MIN_CHANNELS, MIN_CLIP_THRESHOLD, MIN_DC_POLE_R, MIN_DEESS_FREQ_HZ,
    MIN_DEESS_RATIO, MIN_FFT_SIZE, MIN_SAMPLE_RATE_HZ, SUBNORMAL_THRESHOLD,
};

use crate::error::validate_mutable_audio_block_with_budget;

/// One configured stage inside [`RestorationChain`].
#[derive(Debug, Clone, PartialEq)]
pub enum RestorationStage {
    /// Passive 1-pole DC offset blocker.
    DcRemove(DcRemover),
    /// 50/60 Hz harmonic biquad notch cascade.
    DeHum(DeHummer),
    /// Per-channel sliding MAD de-clickers.
    DeClick(Vec<DeClicker>),
    /// Per-channel cubic Hermite de-clippers.
    DeClip(Vec<DeClipper>),
    /// Split-band RMS sibilance reducer.
    DeEss(DeEsser),
    /// Per-channel STFT spectral denoisers.
    Denoise(Vec<SpectralDenoiser>),
}

/// Composable, transactional multi-channel audio restoration pipeline (`AUD03 §7`).
#[derive(Debug, Clone, PartialEq)]
pub struct RestorationChain {
    sample_rate_hz: f64,
    channels: usize,
    stages: Vec<RestorationStage>,
}

impl RestorationChain {
    /// Create an empty [`RestorationChain`] for `sample_rate_hz` (`[8000, 384000]`)
    /// and `channels` (`1..=16`).
    pub fn new(sample_rate_hz: f64, channels: usize) -> Result<Self, RestorationError> {
        let sr = validate_sample_rate(sample_rate_hz)?;
        let ch = validate_channels(channels)?;
        Ok(Self {
            sample_rate_hz: sr,
            channels: ch,
            stages: Vec::new(),
        })
    }

    /// Configured sample rate in Hertz.
    #[inline]
    pub fn sample_rate_hz(&self) -> f64 {
        self.sample_rate_hz
    }

    /// Configured channel count.
    #[inline]
    pub fn channels(&self) -> usize {
        self.channels
    }

    /// Number of configured restoration stages (`0..=MAX_CHAIN_STAGES`).
    #[inline]
    pub fn stage_count(&self) -> usize {
        self.stages.len()
    }

    fn check_stage_capacity(&self) -> Result<(), RestorationError> {
        if self.stages.len() >= MAX_CHAIN_STAGES {
            return Err(RestorationError::LimitExceeded {
                limit: "MAX_CHAIN_STAGES",
                actual: (self.stages.len() + 1) as u64,
                max: MAX_CHAIN_STAGES as u64,
            });
        }
        Ok(())
    }

    /// Append a [`DcRemover`] stage (atomic on error).
    pub fn add_dc_remover(&mut self, config: DcRemoverConfig) -> Result<(), RestorationError> {
        self.check_stage_capacity()?;
        let proc = DcRemover::new(self.channels, config)?;
        self.stages.push(RestorationStage::DcRemove(proc));
        Ok(())
    }

    /// Append a [`DeHummer`] stage (atomic on error).
    pub fn add_de_hummer(&mut self, config: DeHummerConfig) -> Result<(), RestorationError> {
        self.check_stage_capacity()?;
        let proc = DeHummer::new(self.sample_rate_hz, self.channels, config)?;
        self.stages.push(RestorationStage::DeHum(proc));
        Ok(())
    }

    /// Append a [`DeClicker`] stage (replicated per channel; atomic on error).
    pub fn add_de_clicker(&mut self, config: DeClickerConfig) -> Result<(), RestorationError> {
        self.check_stage_capacity()?;
        let proc = DeClicker::new(config)?;
        self.stages
            .push(RestorationStage::DeClick(vec![proc; self.channels]));
        Ok(())
    }

    /// Append a [`DeClipper`] stage (replicated per channel; atomic on error).
    pub fn add_de_clipper(&mut self, config: DeClipperConfig) -> Result<(), RestorationError> {
        self.check_stage_capacity()?;
        let proc = DeClipper::new(config)?;
        self.stages
            .push(RestorationStage::DeClip(vec![proc; self.channels]));
        Ok(())
    }

    /// Append a [`DeEsser`] stage (atomic on error).
    pub fn add_de_esser(&mut self, config: DeEsserConfig) -> Result<(), RestorationError> {
        self.check_stage_capacity()?;
        let proc = DeEsser::new(self.sample_rate_hz, self.channels, config)?;
        self.stages.push(RestorationStage::DeEss(proc));
        Ok(())
    }

    /// Append a pre-profiled [`SpectralDenoiser`] stage (replicated per channel; atomic on error).
    pub fn add_spectral_denoiser(
        &mut self,
        denoiser: SpectralDenoiser,
    ) -> Result<(), RestorationError> {
        self.check_stage_capacity()?;
        if !denoiser.has_noise_profile() {
            return Err(RestorationError::MissingNoiseProfile);
        }
        if (denoiser.config().sample_rate_hz - self.sample_rate_hz).abs() > 1.0e-6 {
            return Err(RestorationError::ShapeMismatch {
                detail: format!(
                    "denoiser sample rate {} Hz does not match chain {} Hz",
                    denoiser.config().sample_rate_hz,
                    self.sample_rate_hz
                ),
            });
        }
        let mut per_ch = Vec::with_capacity(self.channels);
        for _ in 0..self.channels {
            let mut copy = denoiser.clone();
            copy.reset_temporal_state();
            per_ch.push(copy);
        }
        self.stages.push(RestorationStage::Denoise(per_ch));
        Ok(())
    }

    /// Reset internal filter/envelope/temporal state across all stages (preserving captured noise profiles).
    pub fn reset(&mut self) {
        for stage in &mut self.stages {
            match stage {
                RestorationStage::DcRemove(p) => p.reset(),
                RestorationStage::DeHum(p) => p.reset(),
                RestorationStage::DeClick(_) | RestorationStage::DeClip(_) => {}
                RestorationStage::DeEss(p) => p.reset(),
                RestorationStage::Denoise(per_ch) => {
                    for d in per_ch {
                        d.reset_temporal_state();
                    }
                }
            }
        }
    }

    /// Process a multi-channel audio block in-place atomically under a shared [`WorkBudget`].
    pub fn process_block(&mut self, channels: &mut [&mut [f64]]) -> Result<(), RestorationError> {
        self.process_block_with_budget(channels, MAX_WORK_BUDGET)
    }

    /// Process a multi-channel audio block in-place under an explicit [`WorkBudget`] cap.
    pub fn process_block_with_budget(
        &mut self,
        channels: &mut [&mut [f64]],
        budget_limit: u64,
    ) -> Result<(), RestorationError> {
        let mut budget = WorkBudget::new(budget_limit);
        let frames =
            validate_mutable_audio_block_with_budget(self.channels, channels, &mut budget)?;
        let copy_units = (self.channels as u64)
            .checked_mul(frames as u64)
            .ok_or(RestorationError::ArithmeticOverflow {
                context: "staged_bufs_copy",
            })?;
        budget.charge(copy_units)?;
        let mut staged_stages = self.stages.clone();
        let mut staged_bufs: Vec<Vec<f64>> = channels
            .iter()
            .map(|ch| ch.iter().map(|&x| flush_denormal_unchecked(x)).collect())
            .collect();

        for stage in &mut staged_stages {
            for (ch_idx, buf) in staged_bufs.iter_mut().enumerate() {
                budget.charge(1)?;
                match stage {
                    RestorationStage::DcRemove(p) => {
                        p.process_channel_with_budget(ch_idx, buf, &mut budget)?;
                    }
                    RestorationStage::DeHum(p) => {
                        p.process_channel_with_budget(ch_idx, buf, &mut budget)?;
                    }
                    RestorationStage::DeClick(per_ch) => {
                        per_ch[ch_idx].process_with_budget(buf, &mut budget)?;
                    }
                    RestorationStage::DeClip(per_ch) => {
                        per_ch[ch_idx].process_with_budget(buf, &mut budget)?;
                    }
                    RestorationStage::DeEss(p) => {
                        p.process_channel_with_budget(ch_idx, buf, &mut budget)?;
                    }
                    RestorationStage::Denoise(per_ch) => {
                        per_ch[ch_idx].process_with_budget(buf, &mut budget)?;
                    }
                }
            }
        }

        self.stages = staged_stages;
        for (dst, src) in channels.iter_mut().zip(staged_bufs.iter()) {
            dst.copy_from_slice(src);
        }
        Ok(())
    }

    /// Process read-only multi-channel audio buffers, returning newly allocated cleaned channels.
    pub fn process(&mut self, channels: &[Vec<f64>]) -> Result<Vec<Vec<f64>>, RestorationError> {
        let mut out = channels.to_vec();
        let mut slices: Vec<&mut [f64]> = out.iter_mut().map(|v| v.as_mut_slice()).collect();
        self.process_block(&mut slices)?;
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f64::consts::PI;

    #[test]
    fn dc_remover_rejects_dc_and_mean_subtraction_centers() {
        let sr = 48_000.0;
        let n = 4_096;
        let sig: Vec<f64> = (0..n)
            .map(|i| 0.35 + 0.4 * (2.0 * PI * 440.0 * (i as f64) / sr).sin())
            .collect();

        let centered = remove_dc_mean(&sig).unwrap();
        let mean_after: f64 = centered.iter().sum::<f64>() / (n as f64);
        assert!(mean_after.abs() < 1.0e-12, "mean_after={mean_after}");

        let mut dc = DcRemover::new(1, DcRemoverConfig::default()).unwrap();
        let filtered = dc.process(0, &sig).unwrap();
        let tail_mean: f64 = filtered[n / 2..].iter().sum::<f64>() / ((n / 2) as f64);
        assert!(tail_mean.abs() < 0.01, "tail_mean={tail_mean}");
    }

    #[test]
    fn dehummer_attenuates_60hz_and_harmonics_while_passing_1khz() {
        let sr = 48_000.0;
        let n = 16_384;
        let sig: Vec<f64> = (0..n)
            .map(|i| {
                let t = (i as f64) / sr;
                0.3 * (2.0 * PI * 60.0 * t).sin()
                    + 0.2 * (2.0 * PI * 120.0 * t).sin()
                    + 0.5 * (2.0 * PI * 1_000.0 * t).sin()
            })
            .collect();
        let clean_ref: Vec<f64> = (0..n)
            .map(|i| 0.5 * (2.0 * PI * 1_000.0 * (i as f64) / sr).sin())
            .collect();

        let mut hum = DeHummer::new(
            sr,
            1,
            DeHummerConfig {
                fundamental: HumFrequency::Hz60,
                harmonics: 5,
                q: 20.0,
            },
        )
        .unwrap();
        for idx in 0..hum.stage_count() {
            assert!(hum.stage_max_pole_radius(idx).unwrap() < 1.0);
        }

        let out = hum.process(0, &sig).unwrap();
        let err_before: f64 = sig[n / 2..]
            .iter()
            .zip(&clean_ref[n / 2..])
            .map(|(a, b)| (a - b).powi(2))
            .sum::<f64>();
        let err_after: f64 = out[n / 2..]
            .iter()
            .zip(&clean_ref[n / 2..])
            .map(|(a, b)| (a - b).powi(2))
            .sum::<f64>();
        assert!(
            err_after < err_before * 0.02,
            "hum err_after={err_after} vs err_before={err_before}"
        );
    }

    #[test]
    fn declicker_repairs_impulses_and_preserves_clean_sine() {
        let sr = 48_000.0;
        let n = 1_024;
        let clean: Vec<f64> = (0..n)
            .map(|i| 0.4 * (2.0 * PI * 440.0 * (i as f64) / sr).sin())
            .collect();
        let mut clicked = clean.clone();
        clicked[200] = 0.95;
        clicked[500] = -0.98;
        clicked[501] = -0.97;
        clicked[502] = -0.96;

        let mut dc = DeClicker::new(DeClickerConfig::default()).unwrap();
        let repaired = dc.process(&clicked).unwrap();
        assert!(dc.last_repaired_samples() >= 4);
        assert!((repaired[200] - clean[200]).abs() < 0.02);
        assert!((repaired[501] - clean[501]).abs() < 0.02);
        assert!((repaired[700] - clean[700]).abs() < 1.0e-12);
    }

    #[test]
    fn declipper_reconstructs_clipped_sine_dome() {
        let sr = 48_000.0;
        let n = 1_024;
        let unclipped: Vec<f64> = (0..n)
            .map(|i| 1.2 * (2.0 * PI * 220.0 * (i as f64) / sr).sin())
            .collect();
        let clipped: Vec<f64> = unclipped.iter().map(|&x| x.clamp(-0.85, 0.85)).collect();

        let mut dclip = DeClipper::new(DeClipperConfig {
            threshold: 0.85,
            max_clip_run: 128,
            gain_headroom_db: 0.0,
        })
        .unwrap();
        let restored = dclip.process(&clipped).unwrap();
        assert!(dclip.last_repaired_samples() > 0);
        let mse_clipped: f64 = clipped
            .iter()
            .zip(&unclipped)
            .map(|(a, b)| (a - b).powi(2))
            .sum::<f64>();
        let mse_restored: f64 = restored
            .iter()
            .zip(&unclipped)
            .map(|(a, b)| (a - b).powi(2))
            .sum::<f64>();
        assert!(
            mse_restored < mse_clipped * 0.5,
            "mse_restored={mse_restored} vs mse_clipped={mse_clipped}"
        );
    }

    #[test]
    fn deesser_attenuates_sibilance_without_attenuating_200hz_vowel() {
        let sr = 48_000.0;
        let n = 4_096;
        let mut deess = DeEsser::new(
            sr,
            1,
            DeEsserConfig {
                sibilance_freq_hz: 6_500.0,
                threshold_db: -24.0,
                ratio: 8.0,
                attack_ms: 1.0,
                release_ms: 30.0,
                ..DeEsserConfig::default()
            },
        )
        .unwrap();
        assert!(deess.max_pole_radius() < 1.0);

        let low_tone: Vec<f64> = (0..n)
            .map(|i| 0.5 * (2.0 * PI * 200.0 * (i as f64) / sr).sin())
            .collect();
        let out_low = deess.process(0, &low_tone).unwrap();
        let rms_low_in = (low_tone[n / 2..].iter().map(|x| x * x).sum::<f64>() / ((n / 2) as f64)).sqrt();
        let rms_low_out = (out_low[n / 2..].iter().map(|x| x * x).sum::<f64>() / ((n / 2) as f64)).sqrt();
        assert!((rms_low_in - rms_low_out).abs() < 0.01);

        deess.reset();
        let sibilant: Vec<f64> = (0..n)
            .map(|i| 0.5 * (2.0 * PI * 6_500.0 * (i as f64) / sr).sin())
            .collect();
        let out_sib = deess.process(0, &sibilant).unwrap();
        let rms_sib_in = (sibilant[n / 2..].iter().map(|x| x * x).sum::<f64>() / ((n / 2) as f64)).sqrt();
        let rms_sib_out = (out_sib[n / 2..].iter().map(|x| x * x).sum::<f64>() / ((n / 2) as f64)).sqrt();
        assert!(
            rms_sib_out < rms_sib_in * 0.45,
            "rms_sib_out={rms_sib_out} vs rms_sib_in={rms_sib_in}"
        );
    }

    #[test]
    fn spectral_denoiser_reduces_noise_and_respects_cola_silent_edges() {
        let sr = 48_000.0;
        let n = 16_384;
        // Deterministic white-ish noise via LCG
        let mut state = 0x1234_5678_9abc_def0_u64;
        let mut noise = Vec::with_capacity(n);
        for _ in 0..n {
            state = state.wrapping_mul(6364136223846793005).wrapping_add(1);
            let v = (((state >> 33) as f64) / ((1u64 << 31) as f64) - 0.5) * 0.06;
            noise.push(v);
        }

        let mut denoiser = SpectralDenoiser::new(SpectralDenoiserConfig {
            sample_rate_hz: sr,
            fft_size: 1_024,
            hop_size: 256,
            reduction_db: 24.0,
            sensitivity: 1.5,
            freq_smoothing_bins: 3,
            time_smoothing: 0.7,
        })
        .unwrap();
        denoiser.capture_noise_profile(&noise).unwrap();

        let noisy_tone: Vec<f64> = noise
            .iter()
            .enumerate()
            .map(|(i, &nz)| nz + 0.5 * (2.0 * PI * 1_000.0 * (i as f64) / sr).sin())
            .collect();
        let clean_tone: Vec<f64> = (0..n)
            .map(|i| 0.5 * (2.0 * PI * 1_000.0 * (i as f64) / sr).sin())
            .collect();

        let out = denoiser.process(&noisy_tone).unwrap();
        let mse_in: f64 = noisy_tone[1024..n - 1024]
            .iter()
            .zip(&clean_tone[1024..n - 1024])
            .map(|(a, b)| (a - b).powi(2))
            .sum::<f64>();
        let mse_out: f64 = out[1024..n - 1024]
            .iter()
            .zip(&clean_tone[1024..n - 1024])
            .map(|(a, b)| (a - b).powi(2))
            .sum::<f64>();
        assert!(mse_out < mse_in * 0.35, "mse_out={mse_out} vs mse_in={mse_in}");

        // Silent-edge roundoff check: prefix zeros + tone must never pop on silent edges.
        denoiser.reset_temporal_state();
        let mut silent_prefix = vec![0.0_f64; 1_024];
        silent_prefix.extend_from_slice(&noisy_tone[..4_096]);
        let edge_out = denoiser.process(&silent_prefix).unwrap();
        let max_edge = edge_out[..512]
            .iter()
            .map(|x| x.abs())
            .fold(0.0_f64, f64::max);
        assert!(max_edge < 1.0e-5, "silent edge noise spike: {max_edge}");
    }

    #[test]
    fn restoration_chain_composes_all_stages() {
        let mut denoiser = SpectralDenoiser::new(SpectralDenoiserConfig {
            fft_size: 512,
            hop_size: 128,
            reduction_db: 12.0,
            ..SpectralDenoiserConfig::default()
        })
        .unwrap();
        denoiser.capture_noise_profile(&vec![0.001; 1_024]).unwrap();

        let mut chain = RestorationChain::new(48_000.0, 2).unwrap();
        chain.add_dc_remover(DcRemoverConfig::default()).unwrap();
        chain.add_de_hummer(DeHummerConfig::default()).unwrap();
        chain.add_de_clicker(DeClickerConfig::default()).unwrap();
        chain.add_de_clipper(DeClipperConfig::default()).unwrap();
        chain.add_de_esser(DeEsserConfig::default()).unwrap();
        chain.add_spectral_denoiser(denoiser).unwrap();
        assert_eq!(chain.stage_count(), 6);

        let left = vec![0.25_f64; 2_048];
        let right = vec![-0.25_f64; 2_048];
        let out = chain.process(&[left, right]).unwrap();
        assert_eq!(out.len(), 2);
        assert_eq!(out[0].len(), 2_048);
        assert!(out[0].iter().all(|x| x.is_finite()));
        assert!(out[1].iter().all(|x| x.is_finite()));
    }
}
