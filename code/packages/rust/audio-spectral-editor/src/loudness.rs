//! ITU-R BS.1770-4 Loudness Metering & True-Peak Normalization (`AUD04 §3`).
//!
//! ## Literate Design Overview
//!
//! 1. **Self-Contained K-Weighting Filter (`KWeightingFilter`)**:
//!    Cascades the BS.1770-4 Stage 1 high-shelf pre-filter (`+4 dB` above
//!    `~1681.97 Hz`) and Stage 2 RLB high-pass (`~38.14 Hz`). Uses exact
//!    ITU-R BS.1770-4 Table 1 coefficients at `48_000` Hz and bilinear-transformed
//!    analog prototype coefficients across `[8_000, 384_000]` Hz, with zero
//!    `dsp-filters/` dependency. Every stage is proven BIBO-stable (`|p| < 1.0`)
//!    via [`verify_biquad_poles`].
//! 2. **Channel Weights**:
//!    `1.0` for `L/R/C` (`1..=3` channels), `1.41` (`+1.5 dB`) for surround
//!    channels when `channels >= 4` (`[1.0, 1.0, 1.41, 1.41]` for 4-ch,
//!    `[1.0, 1.0, 1.0, 1.41, ...]` for `>= 5`-ch), plus optional
//!    [`ChannelWeights::Itu51WithLfe`] (`0.0` on ch 3 LFE) and custom weights.
//! 3. **Gated Loudness & LRA**:
//!    Computes `100 ms` non-negative Neumaier sub-block sums, then evaluates:
//!    - **Momentary**: `400 ms` sliding blocks (`100 ms` hop, 75% overlap).
//!    - **Short-Term**: `3000 ms` sliding blocks (`100 ms` hop).
//!    - **Integrated LUFS**: `-70.0 LKFS` absolute gate followed by `-10.0 LU`
//!      relative gate per ITU-R BS.1770-4.
//!    - **LRA**: Loudness Range (`P95 - P10` over `-20.0 LU`-gated Short-Term
//!      blocks) per EBU Tech 3342.
//! 4. **4x Polyphase True-Peak & `normalize_lufs`**:
//!    Uses a 4-phase 48-tap (12 taps/phase, `sum == 1.0` per phase) Kaiser-windowed
//!    sinc interpolator to bound inter-sample peaks under `true_peak_ceiling_dbtp`.

use std::f64::consts::PI;

use crate::error::{
    canonicalize_sample, checked_mul_usize, db_to_linear, finalize_biquad, finish_output_sample,
    flush_denormal_unchecked, neumaier_add, validate_audio_block_with_budget,
    validate_finite_range, validate_mutable_audio_block_with_budget, validate_sample_rate,
    BiquadCoeffs, BiquadState, SpectralEditorError, WorkBudget, MAX_CHANNELS, MAX_LUFS,
    MAX_TRUE_PEAK_DBTP, MIN_CHANNELS, MIN_LUFS, MIN_TRUE_PEAK_DBTP, SUBNORMAL_THRESHOLD,
};

const LUFS_OFFSET: f64 = -0.691;
const ABSOLUTE_GATE_LUFS: f64 = -70.0;
const INTEGRATED_REL_GATE_LU: f64 = -10.0;
const LRA_REL_GATE_LU: f64 = -20.0;
const SURROUND_WEIGHT: f64 = 1.41;

/// 4-phase 12-tap Kaiser-windowed sinc (`beta = 6.5`) 4x polyphase FIR coefficients.
///
/// Phase 0 is exact unit impulse (`taps[5] = 1.0`), ensuring `true_peak >= sample_peak`.
/// Every phase sums to `1.0` so DC signals interpolate without gain error.
const TRUE_PEAK_4X_PHASES: [[f64; 12]; 4] = [
    [0.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0],
    [
        -0.002_219_205_771_647,
        0.009_415_582_054_955,
        -0.026_927_822_930_988,
        0.064_784_622_145_767,
        -0.157_976_270_417_561,
        0.895_783_078_900_285,
        0.286_407_790_608_447,
        -0.099_250_996_508_165,
        0.042_266_168_565_477,
        -0.016_437_240_659_960,
        0.004_915_372_018_941,
        -0.000_761_078_005_551,
    ],
    [
        -0.001_931_505_880_082,
        0.009_756_638_454_069,
        -0.029_947_091_501_604,
        0.074_125_630_109_520,
        -0.175_592_259_458_507,
        0.623_588_588_276_605,
        0.623_588_588_276_605,
        -0.175_592_259_458_507,
        0.074_125_630_109_520,
        -0.029_947_091_501_604,
        0.009_756_638_454_069,
        -0.001_931_505_880_082,
    ],
    [
        -0.000_761_078_005_551,
        0.004_915_372_018_941,
        -0.016_437_240_659_960,
        0.042_266_168_565_477,
        -0.099_250_996_508_165,
        0.286_407_790_608_447,
        0.895_783_078_900_285,
        -0.157_976_270_417_561,
        0.064_784_622_145_767,
        -0.026_927_822_930_988,
        0.009_415_582_054_955,
        -0.002_219_205_771_647,
    ],
];

/// Channel weighting policy for ITU-R BS.1770-4 loudness measurement.
#[derive(Debug, Clone, PartialEq, Default)]
pub enum ChannelWeights {
    /// Automatic BS.1770-4 weighting: `1.0` for `L/R/C`, `1.41` for surround channels (`>= 4` ch).
    #[default]
    Auto,
    /// Standard 5.1+ layout with LFE excluded (`ch 3 = 0.0`, `ch 0..=2 = 1.0`, `ch >= 4 = 1.41`).
    Itu51WithLfe,
    /// Explicit per-channel non-negative weights (`len == channels`, each in `[0.0, 10.0]`).
    Custom(Vec<f64>),
}

/// Resolve BS.1770-4 channel weights for `channels` (`1..=16`).
pub fn resolve_channel_weights(
    channels: usize,
    policy: &ChannelWeights,
) -> Result<Vec<f64>, SpectralEditorError> {
    if channels == 0 {
        return Err(SpectralEditorError::ZeroDimension { field: "channels" });
    }
    if channels > MAX_CHANNELS {
        return Err(SpectralEditorError::LimitExceeded {
            limit: "MAX_CHANNELS",
            actual: channels as u64,
            max: MAX_CHANNELS as u64,
        });
    }
    match policy {
        ChannelWeights::Auto => {
            let w = match channels {
                1 => vec![1.0],
                2 => vec![1.0, 1.0],
                3 => vec![1.0, 1.0, 1.0],
                4 => vec![1.0, 1.0, SURROUND_WEIGHT, SURROUND_WEIGHT],
                _ => (0..channels)
                    .map(|c| if c < 3 { 1.0 } else { SURROUND_WEIGHT })
                    .collect(),
            };
            Ok(w)
        }
        ChannelWeights::Itu51WithLfe => Ok((0..channels)
            .map(|c| {
                if c < 3 {
                    1.0
                } else if c == 3 {
                    0.0
                } else {
                    SURROUND_WEIGHT
                }
            })
            .collect()),
        ChannelWeights::Custom(weights) => {
            if weights.len() != channels {
                return Err(SpectralEditorError::ShapeMismatch {
                    detail: format!(
                        "custom channel weights length {} != channels {}",
                        weights.len(),
                        channels
                    ),
                });
            }
            let mut clean = Vec::with_capacity(channels);
            for &w in weights {
                clean.push(validate_finite_range("channel_weight", w, 0.0, 10.0)?);
            }
            Ok(clean)
        }
    }
}

/// Configuration for ITU-R BS.1770-4 loudness metering and normalization.
#[derive(Debug, Clone, PartialEq)]
pub struct LoudnessConfig {
    /// Sample rate in Hertz (`[8_000.0, 384_000.0]`, default `48_000.0`).
    pub sample_rate_hz: f64,
    /// Per-channel weighting policy (default [`ChannelWeights::Auto`]).
    pub channel_weights: ChannelWeights,
}

impl Default for LoudnessConfig {
    fn default() -> Self {
        Self {
            sample_rate_hz: 48_000.0,
            channel_weights: ChannelWeights::Auto,
        }
    }
}

/// Complete ITU-R BS.1770-4 / EBU R128 loudness & 4x true-peak report.
#[derive(Debug, Clone, PartialEq)]
pub struct LoudnessReport {
    /// BS.1770-4 dual-gated Integrated loudness in LUFS (`None` if below `-70 LKFS`).
    pub integrated_lufs: Option<f64>,
    /// Maximum `400 ms` Momentary loudness in LUFS (`None` if completely silent).
    pub momentary_max_lufs: Option<f64>,
    /// Maximum `3000 ms` Short-Term loudness in LUFS (`None` if clip `< 3000 ms` or silent).
    pub short_term_max_lufs: Option<f64>,
    /// Sequence of `400 ms` Momentary loudness values (`100 ms` hop).
    pub momentary_lufs: Vec<Option<f64>>,
    /// Sequence of `3000 ms` Short-Term loudness values (`100 ms` hop).
    pub short_term_lufs: Vec<Option<f64>>,
    /// EBU Tech 3342 Loudness Range (`P95 - P10`) in LU (`>= 0.0`).
    pub lra_lu: f64,
    /// Maximum 4x oversampled True-Peak linear amplitude (`>= 0.0`).
    pub true_peak_linear: f64,
    /// Maximum 4x oversampled True-Peak level in dBTP (`None` if pure silence).
    pub true_peak_dbtp: Option<f64>,
}

/// Self-contained pole-checked ITU-R BS.1770-4 K-weighting filter (`AUD04 §3`).
#[derive(Debug, Clone, PartialEq)]
pub struct KWeightingFilter {
    sample_rate_hz: f64,
    stage1: BiquadCoeffs,
    stage2: BiquadCoeffs,
    s1_state: Vec<BiquadState>,
    s2_state: Vec<BiquadState>,
}

impl KWeightingFilter {
    /// Design and pole-verify K-weighting Stage 1 (pre-filter) and Stage 2 (RLB)
    /// for `sample_rate_hz in [8_000.0, 384_000.0]` and `channels in 1..=16`.
    pub fn new(sample_rate_hz: f64, channels: usize) -> Result<Self, SpectralEditorError> {
        let sr = validate_sample_rate(sample_rate_hz)?;
        if channels == 0 {
            return Err(SpectralEditorError::ZeroDimension { field: "channels" });
        }
        if channels > MAX_CHANNELS {
            return Err(SpectralEditorError::LimitExceeded {
                limit: "MAX_CHANNELS",
                actual: channels as u64,
                max: MAX_CHANNELS as u64,
            });
        }

        let (stage1, stage2) = if (sr - 48_000.0).abs() == 0.0 {
            // Exact ITU-R BS.1770-4 Table 1 coefficients at 48,000 Hz.
            let s1 = finalize_biquad(
                1.535_124_859_586_97,
                -2.691_696_189_406_38,
                1.198_392_810_852_85,
                1.0,
                -1.690_659_293_182_41,
                0.732_480_774_215_85,
            )?;
            let s2 = finalize_biquad(
                1.0,
                -2.0,
                1.0,
                1.0,
                -1.990_047_454_833_98,
                0.990_072_250_366_21,
            )?;
            (s1, s2)
        } else {
            // Bilinear transform of BS.1770-4 analog prototype across [8_000, 384_000] Hz.
            let db = 3.999_843_853_973_347_f64;
            let f0_1 = 1_681.974_450_955_533_f64;
            let q_1 = 0.707_175_236_955_419_6_f64;
            let k_1 = (PI * f0_1 / sr).tan();
            let vh = 10.0_f64.powf(db / 20.0);
            let vb = vh.powf(0.499_666_774_154_541_6);
            let a0_1 = 1.0 + k_1 / q_1 + k_1 * k_1;
            let s1 = finalize_biquad(
                vh + vb * k_1 / q_1 + k_1 * k_1,
                2.0 * (k_1 * k_1 - vh),
                vh - vb * k_1 / q_1 + k_1 * k_1,
                a0_1,
                2.0 * (k_1 * k_1 - 1.0),
                1.0 - k_1 / q_1 + k_1 * k_1,
            )?;

            let f0_2 = 38.135_470_876_024_44_f64;
            let q_2 = 0.500_327_037_323_877_3_f64;
            let k_2 = (PI * f0_2 / sr).tan();
            let a0_2 = 1.0 + k_2 / q_2 + k_2 * k_2;
            let s2 = finalize_biquad(
                1.0,
                -2.0,
                1.0,
                a0_2,
                2.0 * (k_2 * k_2 - 1.0),
                1.0 - k_2 / q_2 + k_2 * k_2,
            )?;
            (s1, s2)
        };

        Ok(Self {
            sample_rate_hz: sr,
            stage1,
            stage2,
            s1_state: vec![BiquadState::default(); channels],
            s2_state: vec![BiquadState::default(); channels],
        })
    }

    /// Configured sample rate in Hertz.
    #[inline]
    pub fn sample_rate_hz(&self) -> f64 {
        self.sample_rate_hz
    }

    /// Normalized Stage 1 high-shelf biquad coefficients (with Jury-verified `max_pole_radius < 1.0`).
    #[inline]
    pub fn stage1_coeffs(&self) -> BiquadCoeffs {
        self.stage1
    }

    /// Normalized Stage 2 RLB high-pass biquad coefficients (with Jury-verified `max_pole_radius < 1.0`).
    #[inline]
    pub fn stage2_coeffs(&self) -> BiquadCoeffs {
        self.stage2
    }

    /// Reset internal filter delay memory across all channels.
    pub fn reset(&mut self) {
        self.s1_state.fill(BiquadState::default());
        self.s2_state.fill(BiquadState::default());
    }

    /// Filter a single sample on `channel` (atomic on error, enforces `MAX_SAMPLE_AMPLITUDE`).
    #[inline]
    pub fn process_sample(&mut self, channel: usize, x: f64) -> Result<f64, SpectralEditorError> {
        if channel >= self.s1_state.len() {
            return Err(SpectralEditorError::ShapeMismatch {
                detail: format!(
                    "channel index {channel} out of bounds for {} channel(s)",
                    self.s1_state.len()
                ),
            });
        }
        let clean_x = canonicalize_sample("sample", x)?;
        let mut s1 = self.s1_state[channel];
        let mut s2 = self.s2_state[channel];
        let mid = s1.process_sample(&self.stage1, clean_x)?;
        let raw_out = s2.process_sample(&self.stage2, mid)?;
        let out = finish_output_sample(raw_out)?;
        self.s1_state[channel] = s1;
        self.s2_state[channel] = s2;
        Ok(out)
    }
}

/// Measure 4x oversampled polyphase True-Peak linear amplitude across all channels.
pub fn measure_true_peak_4x(channels: &[&[f64]]) -> Result<f64, SpectralEditorError> {
    let mut budget = WorkBudget::default();
    measure_true_peak_4x_with_budget(channels, &mut budget)
}

/// [`measure_true_peak_4x`] with an explicit [`WorkBudget`].
pub fn measure_true_peak_4x_with_budget(
    channels: &[&[f64]],
    budget: &mut WorkBudget,
) -> Result<f64, SpectralEditorError> {
    let frames = validate_audio_block_with_budget(channels, MIN_CHANNELS, MAX_CHANNELS, budget)?;
    measure_true_peak_4x_validated(channels, frames, budget)
}

fn measure_true_peak_4x_validated(
    channels: &[&[f64]],
    frames: usize,
    budget: &mut WorkBudget,
) -> Result<f64, SpectralEditorError> {
    let mut max_tp = 0.0_f64;

    for ch in channels {
        // Charge 4x phases per frame.
        let tp_work = checked_mul_usize(frames, 4, "true_peak_4x_work")?;
        budget.charge(tp_work as u64)?;

        for i in 0..frames {
            let direct = ch[i].abs();
            if direct > max_tp {
                max_tp = direct;
            }
            for phase in &TRUE_PEAK_4X_PHASES[1..] {
                let mut acc = 0.0_f64;
                for (t_idx, &coef) in phase.iter().enumerate() {
                    let offset = (t_idx as isize) - 5;
                    let src_idx = ((i as isize) + offset).clamp(0, (frames - 1) as isize) as usize;
                    acc += ch[src_idx] * coef;
                }
                if !acc.is_finite() {
                    return Err(SpectralEditorError::NonFiniteOutput);
                }
                let mag = acc.abs();
                if mag > max_tp {
                    max_tp = mag;
                }
            }
        }
    }

    Ok(flush_denormal_unchecked(max_tp))
}

#[inline]
fn power_to_lufs(power: f64) -> Option<f64> {
    if !power.is_finite() || power <= SUBNORMAL_THRESHOLD {
        None
    } else {
        let lufs = LUFS_OFFSET + 10.0 * power.log10();
        if lufs.is_finite() {
            Some(flush_denormal_unchecked(lufs))
        } else {
            None
        }
    }
}

/// Measure BS.1770-4 Momentary, Short-Term, Integrated LUFS, LRA, and 4x True-Peak.
pub fn measure_loudness(
    channels: &[&[f64]],
    config: LoudnessConfig,
) -> Result<LoudnessReport, SpectralEditorError> {
    let mut budget = WorkBudget::default();
    measure_loudness_with_budget(channels, config, &mut budget)
}

/// [`measure_loudness`] with an explicit [`WorkBudget`].
pub fn measure_loudness_with_budget(
    channels: &[&[f64]],
    config: LoudnessConfig,
    budget: &mut WorkBudget,
) -> Result<LoudnessReport, SpectralEditorError> {
    let frames = validate_audio_block_with_budget(channels, MIN_CHANNELS, MAX_CHANNELS, budget)?;
    measure_loudness_validated(channels, frames, config, budget)
}

fn measure_loudness_validated(
    channels: &[&[f64]],
    frames: usize,
    config: LoudnessConfig,
    budget: &mut WorkBudget,
) -> Result<LoudnessReport, SpectralEditorError> {
    let sr = validate_sample_rate(config.sample_rate_hz)?;
    let n_ch = channels.len();
    let weights = resolve_channel_weights(n_ch, &config.channel_weights)?;
    let mut k_filter = KWeightingFilter::new(sr, n_ch)?;

    let true_peak_linear = measure_true_peak_4x_validated(channels, frames, budget)?;
    let true_peak_dbtp = if true_peak_linear <= SUBNORMAL_THRESHOLD {
        None
    } else {
        Some(flush_denormal_unchecked(20.0 * true_peak_linear.log10()))
    };

    // Step size = 100 ms; Momentary = 400 ms (4 sub-blocks), Short-Term = 3000 ms (30 sub-blocks).
    let step_frames = ((0.100 * sr).round() as usize).max(1);
    let num_subblocks = frames.div_ceil(step_frames);
    let mut subblock_weighted_sq = vec![0.0_f64; num_subblocks];
    let mut subblock_len = vec![0usize; num_subblocks];

    for (c_idx, ch) in channels.iter().enumerate() {
        let g_c = weights[c_idx];
        budget.charge(frames as u64)?;
        let mut sb_idx = 0usize;
        let mut sb_count = 0usize;
        let mut sb_sum = 0.0_f64;
        let mut sb_comp = 0.0_f64;

        for &s in *ch {
            let y = k_filter.process_sample(c_idx, s)?;
            neumaier_add(&mut sb_sum, &mut sb_comp, y * y);
            sb_count += 1;
            if sb_count == step_frames {
                subblock_weighted_sq[sb_idx] += g_c * (sb_sum + sb_comp).max(0.0);
                if c_idx == 0 {
                    subblock_len[sb_idx] = sb_count;
                }
                sb_idx += 1;
                sb_count = 0;
                sb_sum = 0.0;
                sb_comp = 0.0;
            }
        }
        if sb_count > 0 {
            subblock_weighted_sq[sb_idx] += g_c * (sb_sum + sb_comp).max(0.0);
            if c_idx == 0 {
                subblock_len[sb_idx] = sb_count;
            }
        }
    }

    // Momentary (400 ms = 4 x 100 ms sub-blocks).
    let mut momentary_powers: Vec<f64> = Vec::new();
    let mut momentary_lufs: Vec<Option<f64>> = Vec::new();
    let mut momentary_max_lufs: Option<f64> = None;

    if frames < step_frames * 4 {
        let total_sq: f64 = subblock_weighted_sq.iter().sum();
        let p = total_sq / (frames as f64);
        let l = power_to_lufs(p);
        momentary_powers.push(p);
        momentary_lufs.push(l);
        momentary_max_lufs = l;
    } else {
        let full_subblocks = frames / step_frames;
        let n_blocks = full_subblocks.saturating_sub(3);
        momentary_powers.reserve(n_blocks);
        momentary_lufs.reserve(n_blocks);
        for b in 0..n_blocks {
            budget.charge(1)?;
            let sum_sq = subblock_weighted_sq[b]
                + subblock_weighted_sq[b + 1]
                + subblock_weighted_sq[b + 2]
                + subblock_weighted_sq[b + 3];
            let len = subblock_len[b]
                + subblock_len[b + 1]
                + subblock_len[b + 2]
                + subblock_len[b + 3];
            let p = sum_sq / (len.max(1) as f64);
            let l = power_to_lufs(p);
            if let Some(val) = l {
                momentary_max_lufs = Some(momentary_max_lufs.map_or(val, |m| m.max(val)));
            }
            momentary_powers.push(p);
            momentary_lufs.push(l);
        }
    }

    // Integrated LUFS: -70 LKFS absolute gate + -10 LU relative gate.
    let mut abs_sum = 0.0_f64;
    let mut abs_comp = 0.0_f64;
    let mut abs_count = 0usize;
    for (&p, &l_opt) in momentary_powers.iter().zip(momentary_lufs.iter()) {
        if let Some(l) = l_opt {
            if l > ABSOLUTE_GATE_LUFS {
                neumaier_add(&mut abs_sum, &mut abs_comp, p);
                abs_count += 1;
            }
        }
    }
    let integrated_lufs = if abs_count == 0 {
        None
    } else {
        let p_abs = (abs_sum + abs_comp) / (abs_count as f64);
        let gamma_rel = power_to_lufs(p_abs).map(|l| l + INTEGRATED_REL_GATE_LU);
        match gamma_rel {
            None => None,
            Some(rel_gate) => {
                let mut rel_sum = 0.0_f64;
                let mut rel_comp = 0.0_f64;
                let mut rel_count = 0usize;
                for (&p, &l_opt) in momentary_powers.iter().zip(momentary_lufs.iter()) {
                    if let Some(l) = l_opt {
                        if l > ABSOLUTE_GATE_LUFS && l > rel_gate {
                            neumaier_add(&mut rel_sum, &mut rel_comp, p);
                            rel_count += 1;
                        }
                    }
                }
                if rel_count == 0 {
                    None
                } else {
                    power_to_lufs((rel_sum + rel_comp) / (rel_count as f64))
                }
            }
        }
    };

    // Short-Term (3000 ms = 30 x 100 ms sub-blocks) & EBU Tech 3342 LRA.
    let full_subblocks = frames / step_frames;
    let mut short_term_powers: Vec<f64> = Vec::new();
    let mut short_term_lufs: Vec<Option<f64>> = Vec::new();
    let mut short_term_max_lufs: Option<f64> = None;

    if full_subblocks >= 30 {
        let n_st = full_subblocks - 29;
        short_term_powers.reserve(n_st);
        short_term_lufs.reserve(n_st);

        let mut win_sq = 0.0_f64;
        let mut win_len = 0usize;
        for idx in 0..30 {
            win_sq += subblock_weighted_sq[idx];
            win_len += subblock_len[idx];
        }
        for b in 0..n_st {
            budget.charge(1)?;
            let p = win_sq.max(0.0) / (win_len.max(1) as f64);
            let l = power_to_lufs(p);
            if let Some(val) = l {
                short_term_max_lufs = Some(short_term_max_lufs.map_or(val, |m| m.max(val)));
            }
            short_term_powers.push(p);
            short_term_lufs.push(l);

            if b + 30 < full_subblocks {
                win_sq = (win_sq - subblock_weighted_sq[b] + subblock_weighted_sq[b + 30]).max(0.0);
                win_len = win_len - subblock_len[b] + subblock_len[b + 30];
            }
        }
    }

    let lra_lu = compute_lra_lu(&short_term_powers, &short_term_lufs);

    Ok(LoudnessReport {
        integrated_lufs,
        momentary_max_lufs,
        short_term_max_lufs,
        momentary_lufs,
        short_term_lufs,
        lra_lu,
        true_peak_linear,
        true_peak_dbtp,
    })
}

fn compute_lra_lu(powers: &[f64], lufs: &[Option<f64>]) -> f64 {
    let mut abs_sum = 0.0_f64;
    let mut abs_comp = 0.0_f64;
    let mut abs_count = 0usize;
    for (&p, &l_opt) in powers.iter().zip(lufs.iter()) {
        if let Some(l) = l_opt {
            if l > ABSOLUTE_GATE_LUFS {
                neumaier_add(&mut abs_sum, &mut abs_comp, p);
                abs_count += 1;
            }
        }
    }
    if abs_count < 2 {
        return 0.0;
    }
    let p_avg = (abs_sum + abs_comp) / (abs_count as f64);
    let Some(avg_lufs) = power_to_lufs(p_avg) else {
        return 0.0;
    };
    let rel_gate = avg_lufs + LRA_REL_GATE_LU;
    let mut gated: Vec<f64> = lufs
        .iter()
        .filter_map(|&l_opt| l_opt.filter(|&l| l > ABSOLUTE_GATE_LUFS && l >= rel_gate))
        .collect();
    if gated.len() < 2 {
        return 0.0;
    }
    gated.sort_by(|a, b| a.total_cmp(b));
    let p10 = percentile_linear(&gated, 0.10);
    let p95 = percentile_linear(&gated, 0.95);
    flush_denormal_unchecked((p95 - p10).max(0.0))
}

fn percentile_linear(sorted: &[f64], q: f64) -> f64 {
    let n = sorted.len();
    if n == 0 {
        return 0.0;
    }
    if n == 1 {
        return sorted[0];
    }
    let pos = q * ((n - 1) as f64);
    let lo = pos.floor() as usize;
    let hi = (lo + 1).min(n - 1);
    let frac = pos - (lo as f64);
    sorted[lo] * (1.0 - frac) + sorted[hi] * frac
}

/// Normalize multi-channel audio to `target_lufs` while enforcing `true_peak_ceiling_dbtp`.
pub fn normalize_lufs(
    channels: &[&[f64]],
    config: LoudnessConfig,
    target_lufs: f64,
    true_peak_ceiling_dbtp: f64,
) -> Result<Vec<Vec<f64>>, SpectralEditorError> {
    let mut budget = WorkBudget::default();
    normalize_lufs_with_budget(
        channels,
        config,
        target_lufs,
        true_peak_ceiling_dbtp,
        &mut budget,
    )
}

/// [`normalize_lufs`] with an explicit [`WorkBudget`].
pub fn normalize_lufs_with_budget(
    channels: &[&[f64]],
    config: LoudnessConfig,
    target_lufs: f64,
    true_peak_ceiling_dbtp: f64,
    budget: &mut WorkBudget,
) -> Result<Vec<Vec<f64>>, SpectralEditorError> {
    let frames = validate_audio_block_with_budget(channels, MIN_CHANNELS, MAX_CHANNELS, budget)?;
    normalize_lufs_validated(
        channels,
        frames,
        config,
        target_lufs,
        true_peak_ceiling_dbtp,
        budget,
    )
}

fn normalize_lufs_validated(
    channels: &[&[f64]],
    frames: usize,
    config: LoudnessConfig,
    target_lufs: f64,
    true_peak_ceiling_dbtp: f64,
    budget: &mut WorkBudget,
) -> Result<Vec<Vec<f64>>, SpectralEditorError> {
    let target = validate_finite_range("target_lufs", target_lufs, MIN_LUFS, MAX_LUFS)?;
    let ceiling_db = validate_finite_range(
        "true_peak_ceiling_dbtp",
        true_peak_ceiling_dbtp,
        MIN_TRUE_PEAK_DBTP,
        MAX_TRUE_PEAK_DBTP,
    )?;

    let report = measure_loudness_validated(channels, frames, config, budget)?;
    let Some(current_lufs) = report.integrated_lufs else {
        return Err(SpectralEditorError::InsufficientSignal {
            detail: "signal is below -70.0 LKFS BS.1770-4 absolute gate".to_string(),
        });
    };

    let desired_gain = db_to_linear(target - current_lufs);
    let ceiling_lin = db_to_linear(ceiling_db);
    let applied_gain = if report.true_peak_linear > SUBNORMAL_THRESHOLD {
        desired_gain.min(ceiling_lin / report.true_peak_linear)
    } else {
        desired_gain
    };

    let total_samples = checked_mul_usize(channels.len(), frames, "normalize_lufs_output")?;
    budget.charge(total_samples as u64)?;

    let mut out = Vec::with_capacity(channels.len());
    for ch in channels {
        let mut dst = Vec::with_capacity(frames);
        for &s in *ch {
            dst.push(finish_output_sample(s * applied_gain)?);
        }
        out.push(dst);
    }
    Ok(out)
}

/// In-place loudness normalization to `target_lufs` with `true_peak_ceiling_dbtp` (atomic on error).
pub fn normalize_lufs_inplace(
    channels: &mut [Vec<f64>],
    config: LoudnessConfig,
    target_lufs: f64,
    true_peak_ceiling_dbtp: f64,
) -> Result<LoudnessReport, SpectralEditorError> {
    let mut budget = WorkBudget::default();
    let frames =
        validate_mutable_audio_block_with_budget(channels, MIN_CHANNELS, MAX_CHANNELS, &mut budget)?;
    let refs: Vec<&[f64]> = channels.iter().map(Vec::as_slice).collect();
    let staged = normalize_lufs_validated(
        &refs,
        frames,
        config.clone(),
        target_lufs,
        true_peak_ceiling_dbtp,
        &mut budget,
    )?;
    let staged_refs: Vec<&[f64]> = staged.iter().map(Vec::as_slice).collect();
    let post_report = measure_loudness_validated(&staged_refs, frames, config, &mut budget)?;
    for (dst, src) in channels.iter_mut().zip(staged) {
        *dst = src;
    }
    Ok(post_report)
}
