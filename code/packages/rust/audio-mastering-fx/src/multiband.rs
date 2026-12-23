//! 4-Band Linkwitz-Riley (LR4) Multiband Compressor and True-Peak Limiter (`AUD05`).
//!
//! ## Phase-Aligned 4-Band LR4 Crossover Topology
//!
//! Each crossover frequency `f_c` is realized as a 4th-order Linkwitz-Riley
//! (`LP_2^2`, `HP_2^2`) pair constructed from cascaded 2nd-order Butterworth
//! DFII-T biquads (`Q = 1/sqrt(2)`). Because `LP_4(z) + HP_4(z) = A_c(z)`
//! is an exact 2nd-order discrete all-pass sharing the Butterworth denominator,
//! splitting at `f_1` first and compensating each branch with the other
//! outer crossover's all-pass yields:
//!
//! ```text
//!   input ──► LP4(f1) ──► AP(f2) ──┬──► LP4(f0) ──► Band 0 (Low)
//!         │                        └──► HP4(f0) ──► Band 1 (Mid1)
//!         └──► HP4(f1) ──► AP(f0) ──┬──► LP4(f2) ──► Band 2 (Mid2)
//!                                   └──► HP4(f2) ──► Band 3 (High)
//! ```
//!
//! Summing all 4 bands produces `A_0(z) * A_1(z) * A_2(z)`, an exact all-pass
//! response with `|H_sum(e^{jw})| == 1.0` across `[0, Nyquist]`.

use std::f64::consts::{FRAC_1_SQRT_2, PI};

use daw_eq_dynamics::{LookaheadLimiter, LookaheadLimiterConfig};
use daw_mixer::AudioBlock;

use crate::error::{
    begin_block_budget, canonicalize_sample, db_to_linear, flush_denormal_unchecked,
    linear_to_db_floored, time_constant_coeff, validate_channels, validate_finite,
    validate_mutable_block_samples, validate_mutable_block_shape, validate_positive_nonzero,
    validate_range, validate_sample_rate, verify_biquad_poles, MasteringError, WorkBudget,
    MAX_INPUT_FRAMES, MIN_GAIN_DB, SUBNORMAL_THRESHOLD,
};

/// Number of frequency bands in [`MultibandCompressor`].
pub const NUM_MULTIBAND_BANDS: usize = 4;

/// Minimum LR4 crossover frequency in Hz (**CWE-20**).
pub const MIN_CROSSOVER_HZ: f64 = 20.0;

/// Maximum crossover frequency ratio relative to sample rate (`0.45 * sr`) (**CWE-20**).
pub const MAX_CROSSOVER_NYQUIST_RATIO: f64 = 0.45;

/// Minimum multiband compressor ratio (`1.0:1`).
pub const MIN_BAND_RATIO: f64 = 1.0;

/// Maximum multiband compressor ratio (`20.0:1`).
pub const MAX_BAND_RATIO: f64 = 20.0;

/// Minimum compressor threshold in dBFS.
pub const MIN_THRESHOLD_DB: f64 = -120.0;

/// Maximum compressor threshold in dBFS.
pub const MAX_THRESHOLD_DB: f64 = 24.0;

/// Maximum compressor attack time in milliseconds.
pub const MAX_ATTACK_MS: f64 = 5_000.0;

/// Maximum compressor release time in milliseconds.
pub const MAX_RELEASE_MS: f64 = 10_000.0;

/// Minimum per-band makeup gain in dB.
pub const MIN_MAKEUP_DB: f64 = -36.0;

/// Maximum per-band makeup gain in dB.
pub const MAX_MAKEUP_DB: f64 = 36.0;

/// Maximum soft-knee width in dB.
pub const MAX_KNEE_DB: f64 = 48.0;

/// Minimum master limiter ceiling in dBFS.
pub const MIN_CEILING_DB: f64 = -60.0;

/// Maximum master limiter ceiling in dBFS (`0.0 dBFS` = `1.0` linear).
pub const MAX_CEILING_DB: f64 = 0.0;

/// Maximum master limiter lookahead in milliseconds.
pub const MAX_LIMITER_LOOKAHEAD_MS: f64 = 50.0;

/// Chunk size bound imposed by `daw_eq_dynamics::LookaheadLimiter`.
const LIMITER_CHUNK_FRAMES: usize = daw_eq_dynamics::MAX_BLOCK_FRAMES;

/// DFII-T 2nd-order filter coefficients verified with Jury stability (`|p| < 1.0`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct BiquadCoeffs {
    pub(crate) b0: f64,
    pub(crate) b1: f64,
    pub(crate) b2: f64,
    pub(crate) a1: f64,
    pub(crate) a2: f64,
    pub(crate) max_pole_radius: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub(crate) struct BiquadState {
    z1: f64,
    z2: f64,
}

impl BiquadState {
    #[inline]
    pub(crate) fn process(&mut self, c: BiquadCoeffs, x: f64) -> Result<f64, MasteringError> {
        let out = c.b0 * x + self.z1;
        let next_z1 = c.b1 * x - c.a1 * out + self.z2;
        let next_z2 = c.b2 * x - c.a2 * out;
        if !out.is_finite() || !next_z1.is_finite() || !next_z2.is_finite() {
            return Err(MasteringError::NonFiniteOutput);
        }
        self.z1 = flush_denormal_unchecked(next_z1);
        self.z2 = flush_denormal_unchecked(next_z2);
        Ok(flush_denormal_unchecked(out))
    }
}

/// Design a Butterworth 2nd-order lowpass, highpass, and matched 2nd-order
/// all-pass compensator sharing the exact same Jury-verified poles.
pub(crate) fn design_butterworth_trio(
    sample_rate_hz: f64,
    freq_hz: f64,
) -> Result<(BiquadCoeffs, BiquadCoeffs, BiquadCoeffs), MasteringError> {
    let k = (PI * freq_hz / sample_rate_hz).tan();
    if !k.is_finite() || k <= 0.0 {
        return Err(MasteringError::UnstableFilter {
            detail: "non-positive bilinear pre-warp tangent".to_string(),
        });
    }
    let k2 = k * k;
    let sqrt2_k = std::f64::consts::SQRT_2 * k;
    let a0 = 1.0 + sqrt2_k + k2;
    if !a0.is_finite() || a0 == 0.0 {
        return Err(MasteringError::ZeroDivision { field: "a0" });
    }
    let inv_a0 = 1.0 / a0;
    let a1 = 2.0 * (k2 - 1.0) * inv_a0;
    let a2 = (1.0 - sqrt2_k + k2) * inv_a0;
    let max_pole_radius = verify_biquad_poles(a1, a2)?;

    let lp = BiquadCoeffs {
        b0: k2 * inv_a0,
        b1: 2.0 * k2 * inv_a0,
        b2: k2 * inv_a0,
        a1,
        a2,
        max_pole_radius,
    };
    let hp = BiquadCoeffs {
        b0: inv_a0,
        b1: -2.0 * inv_a0,
        b2: inv_a0,
        a1,
        a2,
        max_pole_radius,
    };
    // Exact all-pass A(z) = LP_2(z)^2 + HP_2(z)^2 = (a2 + a1*z^-1 + z^-2) / (1 + a1*z^-1 + a2*z^-2).
    let ap = BiquadCoeffs {
        b0: a2,
        b1: a1,
        b2: 1.0,
        a1,
        a2,
        max_pole_radius,
    };
    let _ = FRAC_1_SQRT_2; // Q = 1/sqrt(2) corresponds to sqrt(2) damping above.
    Ok((lp, hp, ap))
}

#[derive(Debug, Clone, Copy, PartialEq, Default)]
struct Lr4ChannelState {
    lp_f1: [BiquadState; 2],
    hp_f1: [BiquadState; 2],
    ap_f2: BiquadState,
    ap_f0: BiquadState,
    lp_f0: [BiquadState; 2],
    hp_f0: [BiquadState; 2],
    lp_f2: [BiquadState; 2],
    hp_f2: [BiquadState; 2],
}

impl Lr4ChannelState {
    #[inline]
    fn split_4_bands(
        &mut self,
        x: f64,
        c0: &(BiquadCoeffs, BiquadCoeffs, BiquadCoeffs),
        c1: &(BiquadCoeffs, BiquadCoeffs, BiquadCoeffs),
        c2: &(BiquadCoeffs, BiquadCoeffs, BiquadCoeffs),
    ) -> Result<[f64; 4], MasteringError> {
        let low_mid_1 = self.lp_f1[0].process(c1.0, x)?;
        let low_mid_raw = self.lp_f1[1].process(c1.0, low_mid_1)?;
        let low_mid = self.ap_f2.process(c2.2, low_mid_raw)?;

        let mid_high_1 = self.hp_f1[0].process(c1.1, x)?;
        let mid_high_raw = self.hp_f1[1].process(c1.1, mid_high_1)?;
        let mid_high = self.ap_f0.process(c0.2, mid_high_raw)?;

        let b0_1 = self.lp_f0[0].process(c0.0, low_mid)?;
        let b0 = self.lp_f0[1].process(c0.0, b0_1)?;

        let b1_1 = self.hp_f0[0].process(c0.1, low_mid)?;
        let b1 = self.hp_f0[1].process(c0.1, b1_1)?;

        let b2_1 = self.lp_f2[0].process(c2.0, mid_high)?;
        let b2 = self.lp_f2[1].process(c2.0, b2_1)?;

        let b3_1 = self.hp_f2[0].process(c2.1, mid_high)?;
        let b3 = self.hp_f2[1].process(c2.1, b3_1)?;

        Ok([b0, b1, b2, b3])
    }
}

/// Configuration for one frequency band's compressor in [`MultibandCompressor`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BandCompressorConfig {
    /// Threshold in dBFS (`[-120.0, 24.0]`).
    pub threshold_db: f64,
    /// Compression ratio (`[1.0, 20.0]`; `0.0` rejected as `ZeroDivision`).
    pub ratio: f64,
    /// Attack time in ms (`(0.0, 5000.0]`; `0.0` rejected as `ZeroDivision`).
    pub attack_ms: f64,
    /// Release time in ms (`(0.0, 10000.0]`; `0.0` rejected as `ZeroDivision`).
    pub release_ms: f64,
    /// Output makeup gain in dB (`[-36.0, 36.0]`).
    pub makeup_db: f64,
    /// C1-continuous soft-knee width in dB (`[0.0, 48.0]`).
    pub knee_db: f64,
    /// Solo this band (when any band is soloed, non-soloed bands are muted).
    pub solo: bool,
    /// Bypass compression and makeup gain on this band (`true` = clean pass-through).
    pub bypass: bool,
}

impl Default for BandCompressorConfig {
    fn default() -> Self {
        Self {
            threshold_db: -18.0,
            ratio: 3.0,
            attack_ms: 10.0,
            release_ms: 100.0,
            makeup_db: 0.0,
            knee_db: 4.0,
            solo: false,
            bypass: false,
        }
    }
}

/// Complete configuration for [`MultibandCompressor`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MultibandConfig {
    /// Strictly ascending LR4 crossover frequencies in `[20.0, 0.45 * sr]`.
    pub crossover_hz: [f64; 3],
    /// Independent per-band compressor settings `[low, mid1, mid2, high]`.
    pub bands: [BandCompressorConfig; NUM_MULTIBAND_BANDS],
    /// Master true-peak safety limiter ceiling in dBFS (`[-60.0, 0.0]`, default `0.0` = `1.0`).
    pub ceiling_db: f64,
    /// Master true-peak limiter lookahead in ms (`[0.0, 50.0]`, default `0.0`).
    pub limiter_lookahead_ms: f64,
    /// Master true-peak limiter release in ms (`(0.0, 10000.0]`; `0.0` -> `ZeroDivision`).
    pub limiter_release_ms: f64,
}

impl Default for MultibandConfig {
    fn default() -> Self {
        Self {
            crossover_hz: [120.0, 1_000.0, 6_000.0],
            bands: [BandCompressorConfig::default(); NUM_MULTIBAND_BANDS],
            ceiling_db: 0.0,
            limiter_lookahead_ms: 0.0,
            limiter_release_ms: 50.0,
        }
    }
}

/// Telemetry returned by [`MultibandCompressor::process_block`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MultibandTelemetry {
    /// Maximum gain reduction applied per band in dB (`<= 0.0`).
    pub band_max_gr_db: [f64; NUM_MULTIBAND_BANDS],
    /// Maximum output sample amplitude emitted after the master safety limiter.
    pub output_peak: f64,
    /// Minimum linear gain applied by the master true-peak safety limiter (`<= 1.0`).
    pub limiter_min_gain: f64,
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct BandRuntime {
    config: BandCompressorConfig,
    attack_coeff: f64,
    release_coeff: f64,
    makeup_linear: f64,
    gr_db: f64,
}

/// 4-Band Linkwitz-Riley (LR4) Multiband Compressor with master 4x true-peak limiter (`AUD05`).
#[derive(Debug, Clone, PartialEq)]
pub struct MultibandCompressor {
    sample_rate_hz: f64,
    channels: usize,
    config: MultibandConfig,
    xover_coeffs: [(BiquadCoeffs, BiquadCoeffs, BiquadCoeffs); 3],
    xover_states: Vec<Lr4ChannelState>,
    bands: [BandRuntime; NUM_MULTIBAND_BANDS],
    limiter: LookaheadLimiter,
}

impl MultibandCompressor {
    /// Construct a validated [`MultibandCompressor`].
    pub fn new(
        sample_rate_hz: f64,
        channels: usize,
        config: MultibandConfig,
    ) -> Result<Self, MasteringError> {
        let sr = validate_sample_rate(sample_rate_hz)?;
        let ch = validate_channels(channels)?;
        let validated = validate_multiband_config(sr, config)?;
        let limiter = LookaheadLimiter::new(
            sr,
            ch,
            LookaheadLimiterConfig {
                ceiling_db: validated.config.ceiling_db,
                lookahead_ms: validated.config.limiter_lookahead_ms,
                release_ms: validated.config.limiter_release_ms,
                link_channels: true,
            },
        )
        .map_err(|e| MasteringError::UpstreamError {
            source: e.to_string(),
        })?;

        Ok(Self {
            sample_rate_hz: sr,
            channels: ch,
            config: validated.config,
            xover_coeffs: validated.xover_coeffs,
            xover_states: vec![Lr4ChannelState::default(); ch],
            bands: validated.bands,
            limiter,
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

    /// Current validated configuration.
    #[inline]
    pub fn config(&self) -> MultibandConfig {
        self.config
    }

    /// Maximum discrete pole radius across all LR4 crossover filters (`< 1.0`).
    pub fn max_crossover_pole_radius(&self) -> f64 {
        let mut max_r = 0.0_f64;
        for trio in &self.xover_coeffs {
            max_r = max_r
                .max(trio.0.max_pole_radius)
                .max(trio.1.max_pole_radius)
                .max(trio.2.max_pole_radius);
        }
        max_r
    }

    /// Master safety limiter linear ceiling amplitude.
    #[inline]
    pub fn ceiling_linear(&self) -> f64 {
        self.limiter.ceiling_linear()
    }

    /// Atomically replace configuration without mutating state on validation failure.
    pub fn set_config(&mut self, config: MultibandConfig) -> Result<(), MasteringError> {
        let validated = validate_multiband_config(self.sample_rate_hz, config)?;
        let limiter_cfg = LookaheadLimiterConfig {
            ceiling_db: validated.config.ceiling_db,
            lookahead_ms: validated.config.limiter_lookahead_ms,
            release_ms: validated.config.limiter_release_ms,
            link_channels: true,
        };
        let next_limiter = if limiter_cfg == self.limiter.config() {
            self.limiter.clone()
        } else {
            LookaheadLimiter::new(self.sample_rate_hz, self.channels, limiter_cfg).map_err(|e| {
                MasteringError::UpstreamError {
                    source: e.to_string(),
                }
            })?
        };

        self.config = validated.config;
        self.xover_coeffs = validated.xover_coeffs;
        for (dst, src) in self.bands.iter_mut().zip(validated.bands.iter()) {
            let prev_gr = dst.gr_db;
            *dst = *src;
            dst.gr_db = prev_gr;
        }
        self.limiter = next_limiter;
        Ok(())
    }

    /// Reset crossover states, band envelopes, and master limiter delay lines.
    pub fn reset(&mut self) {
        self.xover_states.fill(Lr4ChannelState::default());
        for b in &mut self.bands {
            b.gr_db = 0.0;
        }
        self.limiter.reset();
    }

    /// Process planar audio slices in-place with upfront work-budget accounting
    /// and strict atomic error rollback.
    pub fn process_block(
        &mut self,
        channels: &mut [&mut [f64]],
    ) -> Result<MultibandTelemetry, MasteringError> {
        let mut budget = WorkBudget::default_max();
        self.process_block_with_budget(channels, &mut budget)
    }

    /// Process a [`daw_mixer::AudioBlock`] in-place through [`Self::process_block`].
    pub fn process_audio_block(
        &mut self,
        block: &mut AudioBlock,
    ) -> Result<MultibandTelemetry, MasteringError> {
        let mut budget = WorkBudget::default_max();
        self.process_audio_block_with_budget(block, &mut budget)
    }

    /// Process a [`daw_mixer::AudioBlock`] in-place against an explicit [`WorkBudget`].
    pub fn process_audio_block_with_budget(
        &mut self,
        block: &mut AudioBlock,
        budget: &mut WorkBudget,
    ) -> Result<MultibandTelemetry, MasteringError> {
        if block.channels() != self.channels {
            return Err(MasteringError::ShapeMismatch {
                detail: format!(
                    "expected {} channels, got {}",
                    self.channels,
                    block.channels()
                ),
            });
        }
        if (block.sample_rate_hz() - self.sample_rate_hz).abs() > 1.0e-6 {
            return Err(MasteringError::ShapeMismatch {
                detail: format!(
                    "expected sample rate {} Hz, got {} Hz",
                    self.sample_rate_hz,
                    block.sample_rate_hz()
                ),
            });
        }
        let frames = block.frames();
        if frames > MAX_INPUT_FRAMES {
            return Err(MasteringError::LimitExceeded {
                limit: "MAX_INPUT_FRAMES",
                actual: frames,
                max: MAX_INPUT_FRAMES,
            });
        }
        let upfront = (self.channels as u64)
            .checked_mul(frames as u64)
            .ok_or(MasteringError::CheckedOverflow {
                field: "channels * frames",
            })?;
        let inner_est = upfront
            .checked_mul(NUM_MULTIBAND_BANDS as u64)
            .ok_or(MasteringError::CheckedOverflow {
                field: "multiband work",
            })?;
        let total_est = upfront
            .checked_add(inner_est)
            .ok_or(MasteringError::CheckedOverflow {
                field: "multiband total work",
            })?;
        if total_est > budget.remaining() {
            return Err(MasteringError::WorkBudgetExceeded {
                requested: total_est,
                remaining: budget.remaining(),
                limit: budget.limit(),
            });
        }
        let _ = begin_block_budget(self.channels, frames, inner_est)?;

        let mut planar: Vec<Vec<f64>> = (0..self.channels)
            .map(|ch| {
                block
                    .channel(ch)
                    .map(|s| s.to_vec())
                    .map_err(|e| MasteringError::UpstreamError {
                        source: e.to_string(),
                    })
            })
            .collect::<Result<Vec<_>, _>>()?;
        let tel = {
            let mut refs: Vec<&mut [f64]> = planar.iter_mut().map(|v| v.as_mut_slice()).collect();
            self.process_block_with_budget(&mut refs, budget)?
        };
        for (ch, data) in planar.iter().enumerate() {
            let dst = block
                .channel_mut(ch)
                .map_err(|e| MasteringError::UpstreamError {
                    source: e.to_string(),
                })?;
            debug_assert_eq!(dst.len(), frames);
            dst.copy_from_slice(data);
        }
        Ok(tel)
    }

    /// Process planar audio slices in-place using an explicit caller-supplied [`WorkBudget`].
    pub fn process_block_with_budget(
        &mut self,
        channels: &mut [&mut [f64]],
        budget: &mut WorkBudget,
    ) -> Result<MultibandTelemetry, MasteringError> {
        let frames = validate_mutable_block_shape(self.channels, channels)?;
        let ch_u64 = self.channels as u64;
        let fr_u64 = frames as u64;
        let upfront = ch_u64
            .checked_mul(fr_u64)
            .ok_or(MasteringError::CheckedOverflow {
                field: "channels * frames",
            })?;
        // Upfront check: channels * frames + 4 bands per sample.
        let inner_est = upfront
            .checked_mul(NUM_MULTIBAND_BANDS as u64)
            .ok_or(MasteringError::CheckedOverflow {
                field: "multiband work",
            })?;
        let total_est = upfront
            .checked_add(inner_est)
            .ok_or(MasteringError::CheckedOverflow {
                field: "multiband total work",
            })?;
        if total_est > budget.remaining() {
            return Err(MasteringError::WorkBudgetExceeded {
                requested: total_est,
                remaining: budget.remaining(),
                limit: budget.limit(),
            });
        }
        let mut local_budget = *budget;
        let _ = begin_block_budget(self.channels, frames, inner_est)?;
        local_budget.charge(upfront)?;
        validate_mutable_block_samples(channels)?;

        let mut trial = self.clone();
        let mut staged_out: Vec<Vec<f64>> = channels.iter().map(|c| c.to_vec()).collect();
        let tel = trial.process_staged(&mut staged_out, frames, &mut local_budget)?;

        *self = trial;
        *budget = local_budget;
        for (dst, src) in channels.iter_mut().zip(staged_out.iter()) {
            dst.copy_from_slice(src);
        }
        Ok(tel)
    }

    fn process_staged(
        &mut self,
        channels: &mut [Vec<f64>],
        frames: usize,
        budget: &mut WorkBudget,
    ) -> Result<MultibandTelemetry, MasteringError> {
        let any_solo = self.bands.iter().any(|b| b.config.solo);
        let mut band_max_gr_db = [0.0_f64; NUM_MULTIBAND_BANDS];
        let num_ch = self.channels;
        let c0 = self.xover_coeffs[0];
        let c1 = self.xover_coeffs[1];
        let c2 = self.xover_coeffs[2];

        for frame in 0..frames {
            let mut per_ch_bands = [[0.0_f64; NUM_MULTIBAND_BANDS]; crate::error::MAX_CHANNELS];
            for ch in 0..num_ch {
                let x = flush_denormal_unchecked(channels[ch][frame]);
                per_ch_bands[ch] = self.xover_states[ch].split_4_bands(x, &c0, &c1, &c2)?;
            }

            let mut per_band_gain = [1.0_f64; NUM_MULTIBAND_BANDS];
            for (b_idx, band) in self.bands.iter_mut().enumerate() {
                budget.charge(num_ch as u64)?;
                if any_solo && !band.config.solo {
                    per_band_gain[b_idx] = 0.0;
                    continue;
                }
                if band.config.bypass {
                    per_band_gain[b_idx] = 1.0;
                    continue;
                }
                let mut peak = 0.0_f64;
                for ch_bands in per_ch_bands.iter().take(num_ch) {
                    let a = ch_bands[b_idx].abs();
                    if a > peak {
                        peak = a;
                    }
                }
                let level_db = linear_to_db_floored(peak)?;
                let target_gr_db = compute_soft_knee_gr_db(
                    level_db,
                    band.config.threshold_db,
                    band.config.ratio,
                    band.config.knee_db,
                );
                let coeff = if target_gr_db < band.gr_db {
                    band.attack_coeff
                } else {
                    band.release_coeff
                };
                band.gr_db = flush_denormal_unchecked(
                    coeff * band.gr_db + (1.0 - coeff) * target_gr_db,
                );
                if band.gr_db < band_max_gr_db[b_idx] {
                    band_max_gr_db[b_idx] = band.gr_db;
                }
                let lin_gr = db_to_linear(band.gr_db)?;
                let total_gain = lin_gr * band.makeup_linear;
                if !total_gain.is_finite() {
                    return Err(MasteringError::NonFiniteOutput);
                }
                per_band_gain[b_idx] = total_gain;
            }

            for (ch, out_ch) in channels.iter_mut().enumerate().take(num_ch) {
                let mut sum = 0.0_f64;
                for (b_idx, &g) in per_band_gain.iter().enumerate() {
                    sum += per_ch_bands[ch][b_idx] * g;
                }
                if !sum.is_finite() {
                    return Err(MasteringError::NonFiniteOutput);
                }
                out_ch[frame] = flush_denormal_unchecked(sum);
            }
        }

        // Run master 4x true-peak safety limiter in chunk sizes <= LIMITER_CHUNK_FRAMES.
        let mut output_peak = 0.0_f64;
        let mut limiter_min_gain = 1.0_f64;
        let mut offset = 0_usize;
        while offset < frames {
            let chunk_len = (frames - offset).min(LIMITER_CHUNK_FRAMES);
            let mut chunk_refs: Vec<&mut [f64]> = channels
                .iter_mut()
                .map(|c| &mut c[offset..offset + chunk_len])
                .collect();
            let lim_tel = self
                .limiter
                .process_block(&mut chunk_refs)
                .map_err(|e| MasteringError::UpstreamError {
                    source: e.to_string(),
                })?;
            output_peak = output_peak.max(lim_tel.output_peak);
            limiter_min_gain = limiter_min_gain.min(lim_tel.min_gain_applied);
            offset += chunk_len;
        }

        for ch_buf in channels.iter_mut().take(num_ch) {
            for s in ch_buf.iter_mut().take(frames) {
                *s = canonicalize_sample(*s)?;
            }
        }

        Ok(MultibandTelemetry {
            band_max_gr_db,
            output_peak: flush_denormal_unchecked(output_peak),
            limiter_min_gain: flush_denormal_unchecked(limiter_min_gain),
        })
    }
}

struct ValidatedMultiband {
    config: MultibandConfig,
    xover_coeffs: [(BiquadCoeffs, BiquadCoeffs, BiquadCoeffs); 3],
    bands: [BandRuntime; NUM_MULTIBAND_BANDS],
}

fn validate_multiband_config(
    sr: f64,
    config: MultibandConfig,
) -> Result<ValidatedMultiband, MasteringError> {
    let max_hz = MAX_CROSSOVER_NYQUIST_RATIO * sr;
    let mut prev = 0.0_f64;
    for (idx, &hz) in config.crossover_hz.iter().enumerate() {
        let f = validate_finite("crossover_hz", hz)?;
        if !(MIN_CROSSOVER_HZ..=max_hz).contains(&f) {
            return Err(MasteringError::OutOfRange {
                field: "crossover_hz",
                detail: format!(
                    "crossover[{idx}]={f} Hz must be in [{MIN_CROSSOVER_HZ}, {max_hz}]"
                ),
            });
        }
        if idx > 0 && f <= prev {
            return Err(MasteringError::OutOfRange {
                field: "crossover_hz",
                detail: format!(
                    "crossover_hz must be strictly ascending ({prev} >= {f})"
                ),
            });
        }
        prev = f;
    }

    let xover_coeffs = [
        design_butterworth_trio(sr, config.crossover_hz[0])?,
        design_butterworth_trio(sr, config.crossover_hz[1])?,
        design_butterworth_trio(sr, config.crossover_hz[2])?,
    ];

    let mut bands = [BandRuntime {
        config: BandCompressorConfig::default(),
        attack_coeff: 0.0,
        release_coeff: 0.0,
        makeup_linear: 1.0,
        gr_db: 0.0,
    }; NUM_MULTIBAND_BANDS];

    for (idx, &b) in config.bands.iter().enumerate() {
        let threshold_db = validate_range(
            "threshold_db",
            b.threshold_db,
            MIN_THRESHOLD_DB,
            MAX_THRESHOLD_DB,
        )?;
        let ratio = validate_positive_nonzero("ratio", b.ratio, MIN_BAND_RATIO, MAX_BAND_RATIO)?;
        let attack_ms = validate_positive_nonzero(
            "attack_ms",
            b.attack_ms,
            SUBNORMAL_THRESHOLD,
            MAX_ATTACK_MS,
        )?;
        let release_ms = validate_positive_nonzero(
            "release_ms",
            b.release_ms,
            SUBNORMAL_THRESHOLD,
            MAX_RELEASE_MS,
        )?;
        let makeup_db = validate_range("makeup_db", b.makeup_db, MIN_MAKEUP_DB, MAX_MAKEUP_DB)?;
        let knee_db = validate_range("knee_db", b.knee_db, 0.0, MAX_KNEE_DB)?;

        let clean_band = BandCompressorConfig {
            threshold_db,
            ratio,
            attack_ms,
            release_ms,
            makeup_db,
            knee_db,
            solo: b.solo,
            bypass: b.bypass,
        };
        bands[idx] = BandRuntime {
            config: clean_band,
            attack_coeff: time_constant_coeff(attack_ms, sr),
            release_coeff: time_constant_coeff(release_ms, sr),
            makeup_linear: db_to_linear(makeup_db)?,
            gr_db: 0.0,
        };
    }

    let ceiling_db = validate_range("ceiling_db", config.ceiling_db, MIN_CEILING_DB, MAX_CEILING_DB)?;
    let limiter_lookahead_ms = validate_range(
        "limiter_lookahead_ms",
        config.limiter_lookahead_ms,
        0.0,
        MAX_LIMITER_LOOKAHEAD_MS,
    )?;
    let limiter_release_ms = validate_positive_nonzero(
        "limiter_release_ms",
        config.limiter_release_ms,
        SUBNORMAL_THRESHOLD,
        MAX_RELEASE_MS,
    )?;

    Ok(ValidatedMultiband {
        config: MultibandConfig {
            crossover_hz: config.crossover_hz,
            bands: bands.map(|b| b.config),
            ceiling_db,
            limiter_lookahead_ms,
            limiter_release_ms,
        },
        xover_coeffs,
        bands,
    })
}

#[inline]
fn compute_soft_knee_gr_db(level_db: f64, threshold_db: f64, ratio: f64, knee_db: f64) -> f64 {
    if ratio <= 1.0 || level_db <= MIN_GAIN_DB {
        return 0.0;
    }
    let half_knee = 0.5 * knee_db;
    let slope = 1.0 - (1.0 / ratio);
    let diff = level_db - threshold_db;
    let out_db = if knee_db > 0.0 && diff.abs() < half_knee {
        let overshoot = diff + half_knee;
        level_db - slope * (overshoot * overshoot) / (2.0 * knee_db)
    } else if diff > 0.0 {
        threshold_db + diff / ratio
    } else {
        level_db
    };
    flush_denormal_unchecked((out_db - level_db).min(0.0))
}
