//! Split-Band De-Esser (`DeEsser`, `AUD03 §5`).
//!
//! ## Literate Design Overview
//!
//! A split-band de-esser isolates sibilance without dulling the entire vocal:
//!
//! 1. **LR4 Split-Band Crossover** (cascade of two pole-checked 2nd-order
//!    Butterworth low-pass biquads `LP^2` and two 2nd-order Butterworth
//!    high-pass biquads `HP^2` at `crossover_hz = 0.65 * sibilance_freq_hz`):
//!    Because `LP^2 + HP^2 = (s^2 - sqrt(2)*s + 1) / (s^2 + sqrt(2)*s + 1)`,
//!    summing `low + gain * high` yields **exact 0.0 dB flat magnitude** at
//!    all frequencies whenever `gain == 1.0`.
//! 2. **Bandpass Sibilance Detector**: a pole-checked 2nd-order RBJ constant-0-dB
//!    bandpass filter centered at `sibilance_freq_hz` in `[2000.0, 12000.0]` Hz
//!    (also strictly `< 0.495 * sample_rate_hz`).
//! 3. **Smooth RMS Envelope Gain Reduction**: exponentially smoothed squared
//!    detector energy (`attack_ms`, `release_ms`) drives soft compression above
//!    `threshold_db` with `ratio in [1.0, 20.0]`, attenuated only on the high band.

use std::f64::consts::{FRAC_1_SQRT_2, PI};

use crate::error::{
    finalize_biquad, finish_output_sample, flush_denormal_unchecked, validate_channels,
    validate_finite_range, validate_mono_samples_with_budget, validate_positive_nonzero,
    validate_sample_rate, BiquadCoeffs, BiquadState, RestorationError, WorkBudget,
    MAX_DEESS_FREQ_HZ, MAX_DEESS_RATIO, MIN_DEESS_FREQ_HZ, MIN_DEESS_RATIO, NYQUIST_GUARD_RATIO,
};

/// Configuration for [`DeEsser`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DeEsserConfig {
    /// Sibilance detector center frequency in Hz (`[2000.0, 12000.0]`, `< 0.495 * fs`).
    pub sibilance_freq_hz: f64,
    /// Detector bandpass Q factor in `[0.5, 10.0]` (default `1.5`).
    pub q: f64,
    /// Sibilance threshold in dBFS (`[-60.0, 0.0]`, default `-24.0`).
    pub threshold_db: f64,
    /// Compression ratio above threshold (`[1.0, 20.0]`, default `4.0`).
    pub ratio: f64,
    /// Envelope attack time in ms (`[0.1, 100.0]`, default `2.0`).
    pub attack_ms: f64,
    /// Envelope release time in ms (`[5.0, 500.0]`, default `50.0`).
    pub release_ms: f64,
    /// Maximum high-band attenuation in dB (`[0.0, 24.0]`, default `12.0`).
    pub max_reduction_db: f64,
}

impl Default for DeEsserConfig {
    fn default() -> Self {
        Self {
            sibilance_freq_hz: 6_000.0,
            q: 1.5,
            threshold_db: -24.0,
            ratio: 4.0,
            attack_ms: 2.0,
            release_ms: 50.0,
            max_reduction_db: 12.0,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Default)]
struct DeEssChannelState {
    lp1: BiquadState,
    lp2: BiquadState,
    hp1: BiquadState,
    hp2: BiquadState,
    bp: BiquadState,
    rms_sq: f64,
    gain_env: f64,
}

impl DeEssChannelState {
    fn new_clean() -> Self {
        Self {
            gain_env: 1.0,
            ..Self::default()
        }
    }
}

/// Self-contained pole-checked Split-Band De-Esser (`AUD03 §5`).
#[derive(Debug, Clone, PartialEq)]
pub struct DeEsser {
    sample_rate_hz: f64,
    channels: usize,
    config: DeEsserConfig,
    lp_coeffs: BiquadCoeffs,
    hp_coeffs: BiquadCoeffs,
    bp_coeffs: BiquadCoeffs,
    attack_coeff: f64,
    release_coeff: f64,
    states: Vec<DeEssChannelState>,
}

fn design_butterworth_lpf_hpf(
    sr: f64,
    freq_hz: f64,
) -> Result<(BiquadCoeffs, BiquadCoeffs), RestorationError> {
    let w0 = (2.0 * PI * freq_hz) / sr;
    let cos_w0 = w0.cos();
    let sin_w0 = w0.sin();
    let alpha = sin_w0 / (2.0 * FRAC_1_SQRT_2);
    if !alpha.is_finite() || alpha <= 0.0 {
        return Err(RestorationError::UnstableFilter {
            detail: "invalid Butterworth crossover alpha".to_string(),
        });
    }
    let lp = finalize_biquad(
        (1.0 - cos_w0) * 0.5,
        1.0 - cos_w0,
        (1.0 - cos_w0) * 0.5,
        1.0 + alpha,
        -2.0 * cos_w0,
        1.0 - alpha,
    )?;
    let hp = finalize_biquad(
        (1.0 + cos_w0) * 0.5,
        -(1.0 + cos_w0),
        (1.0 + cos_w0) * 0.5,
        1.0 + alpha,
        -2.0 * cos_w0,
        1.0 - alpha,
    )?;
    Ok((lp, hp))
}

fn design_bandpass(sr: f64, freq_hz: f64, q: f64) -> Result<BiquadCoeffs, RestorationError> {
    let w0 = (2.0 * PI * freq_hz) / sr;
    let cos_w0 = w0.cos();
    let sin_w0 = w0.sin();
    let alpha = sin_w0 / (2.0 * q);
    if !alpha.is_finite() || alpha <= 0.0 {
        return Err(RestorationError::UnstableFilter {
            detail: "invalid bandpass detector alpha".to_string(),
        });
    }
    finalize_biquad(alpha, 0.0, -alpha, 1.0 + alpha, -2.0 * cos_w0, 1.0 - alpha)
}

#[inline]
fn time_coeff(ms: f64, sr: f64) -> f64 {
    let samples = (ms * 0.001) * sr;
    if !samples.is_finite() || samples <= 0.0 {
        0.0
    } else {
        (-1.0 / samples).exp().clamp(0.0, 1.0)
    }
}

impl DeEsser {
    /// Construct a pole-checked [`DeEsser`] for `sample_rate_hz` and `channels`.
    pub fn new(
        sample_rate_hz: f64,
        channels: usize,
        config: DeEsserConfig,
    ) -> Result<Self, RestorationError> {
        let sr = validate_sample_rate(sample_rate_hz)?;
        let ch = validate_channels(channels)?;
        let sib_freq = validate_finite_range(
            "sibilance_freq_hz",
            config.sibilance_freq_hz,
            MIN_DEESS_FREQ_HZ,
            MAX_DEESS_FREQ_HZ,
        )?;
        let nyquist_limit = NYQUIST_GUARD_RATIO * sr;
        if sib_freq >= nyquist_limit {
            return Err(RestorationError::InvalidParameter {
                field: "sibilance_freq_hz",
                reason: format!(
                    "{sib_freq} Hz must be strictly below Nyquist guard {nyquist_limit} Hz"
                ),
            });
        }
        let q = validate_positive_nonzero("q", config.q, 0.5, 10.0)?;
        let threshold_db = validate_finite_range("threshold_db", config.threshold_db, -60.0, 0.0)?;
        let ratio =
            validate_positive_nonzero("ratio", config.ratio, MIN_DEESS_RATIO, MAX_DEESS_RATIO)?;
        let attack_ms = validate_positive_nonzero("attack_ms", config.attack_ms, 0.1, 100.0)?;
        let release_ms = validate_positive_nonzero("release_ms", config.release_ms, 5.0, 500.0)?;
        let max_reduction_db =
            validate_finite_range("max_reduction_db", config.max_reduction_db, 0.0, 24.0)?;

        let crossover_hz = (sib_freq * 0.65).clamp(1_000.0, 0.45 * sr);
        let (lp_coeffs, hp_coeffs) = design_butterworth_lpf_hpf(sr, crossover_hz)?;
        let bp_coeffs = design_bandpass(sr, sib_freq, q)?;

        let attack_coeff = time_coeff(attack_ms, sr);
        let release_coeff = time_coeff(release_ms, sr);

        Ok(Self {
            sample_rate_hz: sr,
            channels: ch,
            config: DeEsserConfig {
                sibilance_freq_hz: sib_freq,
                q,
                threshold_db,
                ratio,
                attack_ms,
                release_ms,
                max_reduction_db,
            },
            lp_coeffs,
            hp_coeffs,
            bp_coeffs,
            attack_coeff,
            release_coeff,
            states: vec![DeEssChannelState::new_clean(); ch],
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

    /// Maximum discrete pole radius across crossover and detector stages (`< 1.0`).
    #[inline]
    pub fn max_pole_radius(&self) -> f64 {
        self.lp_coeffs
            .max_pole_radius
            .max(self.hp_coeffs.max_pole_radius)
            .max(self.bp_coeffs.max_pole_radius)
    }

    /// Configured parameters.
    #[inline]
    pub fn config(&self) -> DeEsserConfig {
        self.config
    }

    /// Reset all crossover, detector, and envelope states.
    pub fn reset(&mut self) {
        self.states.fill(DeEssChannelState::new_clean());
    }

    /// Process a single channel slice, returning a de-essed buffer (atomic on error).
    pub fn process(&mut self, channel_idx: usize, input: &[f64]) -> Result<Vec<f64>, RestorationError> {
        let mut out = input.to_vec();
        let mut budget = WorkBudget::default();
        self.process_channel_with_budget(channel_idx, &mut out, &mut budget)?;
        Ok(out)
    }

    /// Process a single channel slice in-place atomically.
    pub fn process_inplace(
        &mut self,
        channel_idx: usize,
        samples: &mut [f64],
    ) -> Result<(), RestorationError> {
        let mut budget = WorkBudget::default();
        self.process_channel_with_budget(channel_idx, samples, &mut budget)
    }

    pub(crate) fn process_channel_with_budget(
        &mut self,
        channel_idx: usize,
        samples: &mut [f64],
        budget: &mut WorkBudget,
    ) -> Result<(), RestorationError> {
        if channel_idx >= self.channels {
            return Err(RestorationError::ShapeMismatch {
                detail: format!(
                    "channel index {channel_idx} out of range ({} channels)",
                    self.channels
                ),
            });
        }
        validate_mono_samples_with_budget(samples, "sample", budget)?;
        if samples.is_empty() {
            return Ok(());
        }

        let mut st = self.states[channel_idx];
        let mut staged = Vec::with_capacity(samples.len());
        let slope = 1.0 - (1.0 / self.config.ratio);
        let rms_alpha = self.attack_coeff.min(self.release_coeff);

        for &raw in samples.iter() {
            budget.charge(1)?;
            let x = flush_denormal_unchecked(raw);

            // 1. LR4 split-band crossover: LP^2 and HP^2.
            let lo1 = st.lp1.process_sample(&self.lp_coeffs, x)?;
            let lo = st.lp2.process_sample(&self.lp_coeffs, lo1)?;
            let hi1 = st.hp1.process_sample(&self.hp_coeffs, x)?;
            let hi = st.hp2.process_sample(&self.hp_coeffs, hi1)?;

            // 2. Bandpass sibilance detector + RMS squared-envelope follower.
            let det = st.bp.process_sample(&self.bp_coeffs, x)?;
            let det_sq = det * det;
            if !det_sq.is_finite() {
                return Err(RestorationError::NonFiniteOutput);
            }
            let next_rms_sq = flush_denormal_unchecked(
                rms_alpha * st.rms_sq + (1.0 - rms_alpha) * det_sq,
            );
            st.rms_sq = next_rms_sq;

            let rms_db = if next_rms_sq <= 1.0e-24 {
                -240.0
            } else {
                10.0 * next_rms_sq.log10()
            };
            let target_gr_db = if rms_db > self.config.threshold_db {
                ((rms_db - self.config.threshold_db) * slope).min(self.config.max_reduction_db)
            } else {
                0.0
            };
            let target_gain = 10.0_f64.powf(-target_gr_db / 20.0).clamp(0.0, 1.0);
            let env_coeff = if target_gain < st.gain_env {
                self.attack_coeff
            } else {
                self.release_coeff
            };
            st.gain_env = (env_coeff * st.gain_env + (1.0 - env_coeff) * target_gain)
                .clamp(0.0, 1.0);

            // 3. Recombine low band + attenuated high band.
            let out = finish_output_sample(lo + st.gain_env * hi)?;
            staged.push(out);
        }

        self.states[channel_idx] = st;
        samples.copy_from_slice(&staged);
        Ok(())
    }
}
