//! ITU-R BS.1770-4 Loudness (Momentary, Short-Term, Integrated Gated LUFS),
//! RMS, and 4x Polyphase True-Peak Meter (`DAW05`).
//!
//! ## K-Weighting Pre-Filter
//!
//! - At `48_000 Hz`, uses the exact ITU-R BS.1770-4 Table 1 (high-shelf) and
//!   Table 2 (RLB high-pass) biquad coefficients.
//! - At general sample rates (`8_000.0..=384_000.0 Hz`), uses bilinear-warped
//!   coefficients derived from the BS.1770 analog prototype, verified for pole
//!   stability (`|p| < 1`) via [`crate::eq::verify_biquad_poles`].
//!
//! ## O(1)-Memory Integrated Gated LUFS (**CWE-400**)
//!
//! Each `400 ms` gating block (four consecutive `100 ms` sub-blocks, `75%`
//! overlap) is accumulated into a fixed `14_000`-bin (`0.01 LU` resolution over
//! `[-120.0, +20.0) LUFS`) histogram storing `(count, ScaledPower)`. This bounds
//! heap memory strictly to `O(1)` regardless of stream duration while computing
//! both the `-70.0 LUFS` absolute gate and `-10.0 LU` relative gate without
//! floating-point square overflow on extreme inputs.

use std::f64::consts::PI;

use crate::eq::verify_biquad_poles;
use crate::error::{
    eval_polyphase_window, flush_denormal_unchecked, linear_to_db_floored, validate_channels,
    validate_finite, validate_loudness_sample_rate, validate_readonly_audio_block,
    EqDynamicsError, ScaledPower, ScaledSqAccum, MIN_GAIN_DB,
};

const ABSOLUTE_GATE_LUFS: f64 = -70.0;
const RELATIVE_GATE_OFFSET_LU: f64 = -10.0;
const SHORT_TERM_SUBBLOCKS: usize = 30;
const MOMENTARY_SUBBLOCKS: usize = 4;

// Fixed 0.01-LU histogram for O(1)-memory integrated gated LUFS (`[-120.0, +20.0)` LUFS).
const HIST_MIN_LUFS: f64 = -120.0;
const HIST_MAX_LUFS: f64 = 20.0;
const HIST_BIN_WIDTH_LU: f64 = 0.01;
const HIST_NUM_BINS: usize = 14_000;

/// Surround channel power weight (`+1.5 dB` = `10^(1.5 / 10)`) per ITU-R BS.1770-4.
pub const SURROUND_WEIGHT: f64 = 1.412_537_544_622_754_4;

/// Loudness and peak measurement snapshot returned by [`LoudnessMeter`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LoudnessSnapshot {
    /// Momentary K-weighted loudness (`400 ms` sliding window) in LUFS (`>= -144.0`).
    pub momentary_lufs: f64,
    /// Short-term K-weighted loudness (`3.0 s` sliding window) in LUFS (`>= -144.0`).
    pub short_term_lufs: f64,
    /// Two-stage gated integrated loudness in LUFS (`>= -144.0`).
    pub integrated_lufs: f64,
    /// Unweighted cumulative RMS amplitude across all processed samples.
    pub rms_linear: f64,
    /// Unweighted cumulative RMS in dBFS (`>= -144.0`).
    pub rms_dbfs: f64,
    /// Maximum absolute sample amplitude observed (`>= 0.0`).
    pub sample_peak: f64,
    /// Maximum 4x polyphase true-peak amplitude observed (`>= sample_peak`).
    pub true_peak: f64,
    /// Maximum 4x polyphase true-peak in dBTP (`>= -144.0`).
    pub true_peak_dbfs: f64,
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct KWeightBiquad {
    b0: f64,
    b1: f64,
    b2: f64,
    a1: f64,
    a2: f64,
}

impl KWeightBiquad {
    #[inline]
    fn step(&self, x: f64, s: &mut [f64; 2]) -> Result<f64, EqDynamicsError> {
        let y = self.b0 * x + s[0];
        let s0_next = self.b1 * x - self.a1 * y + s[1];
        let s1_next = self.b2 * x - self.a2 * y;
        if !y.is_finite() || !s0_next.is_finite() || !s1_next.is_finite() {
            return Err(EqDynamicsError::NonFiniteOutput);
        }
        s[0] = flush_denormal_unchecked(s0_next);
        s[1] = flush_denormal_unchecked(s1_next);
        Ok(flush_denormal_unchecked(y))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Default)]
struct HistBin {
    count: u64,
    power_sum: ScaledPower,
}

/// ITU-R BS.1770-4 LUFS, RMS, and 4x Polyphase True-Peak Meter (`DAW05`).
#[derive(Debug, Clone, PartialEq)]
pub struct LoudnessMeter {
    sample_rate_hz: f64,
    channels: usize,
    channel_weights: Vec<f64>,
    stage1: KWeightBiquad,
    stage2: KWeightBiquad,
    stage1_state: Vec<[f64; 2]>,
    stage2_state: Vec<[f64; 2]>,
    hop_frames: usize,
    hop_accum_sq: Vec<ScaledSqAccum>,
    hop_pos: usize,
    /// Ring buffer of the last 30 `100 ms` weighted-sum mean-square sub-blocks.
    subblocks: [ScaledPower; SHORT_TERM_SUBBLOCKS],
    subblock_head: usize,
    subblock_count: u64,
    hist: Vec<HistBin>,
    total_frames: u64,
    total_unweighted_sq: ScaledSqAccum,
    sample_peak: f64,
    true_peak: f64,
    tp_hist: Vec<[f64; 3]>,
}

impl LoudnessMeter {
    /// Construct a [`LoudnessMeter`] with ITU-R BS.1770-4 default channel weights:
    /// - 1-3 ch: `1.0` (L, R, C)
    /// - 4 ch: `[1.0, 1.0, SURROUND_WEIGHT, SURROUND_WEIGHT]`
    /// - 5 ch: `[1.0, 1.0, 1.0, SURROUND_WEIGHT, SURROUND_WEIGHT]`
    /// - 6+ ch (5.1+): `[1.0, 1.0, 1.0, 0.0 (LFE), SURROUND_WEIGHT, SURROUND_WEIGHT, 1.0...]`
    pub fn new(sample_rate_hz: f64, channels: usize) -> Result<Self, EqDynamicsError> {
        let ch = validate_channels(channels)?;
        let weights = default_channel_weights(ch);
        Self::with_channel_weights(sample_rate_hz, &weights)
    }

    /// Construct a [`LoudnessMeter`] with explicit non-negative finite channel weights.
    pub fn with_channel_weights(
        sample_rate_hz: f64,
        channel_weights: &[f64],
    ) -> Result<Self, EqDynamicsError> {
        let sr = validate_loudness_sample_rate(sample_rate_hz)?;
        let ch = validate_channels(channel_weights.len())?;
        let mut weights = Vec::with_capacity(ch);
        for &w in channel_weights {
            let wf = validate_finite("channel_weight", w)?;
            if !(0.0..=16.0).contains(&wf) {
                return Err(EqDynamicsError::OutOfRange {
                    field: "channel_weight",
                    detail: format!("must be in [0.0, 16.0], got {wf}"),
                });
            }
            weights.push(flush_denormal_unchecked(wf));
        }

        let (stage1, stage2) = design_k_weighting(sr)?;
        let hop_frames = ((0.1 * sr).round() as usize).max(1);

        Ok(Self {
            sample_rate_hz: sr,
            channels: ch,
            channel_weights: weights,
            stage1,
            stage2,
            stage1_state: vec![[0.0; 2]; ch],
            stage2_state: vec![[0.0; 2]; ch],
            hop_frames,
            hop_accum_sq: vec![ScaledSqAccum::default(); ch],
            hop_pos: 0,
            subblocks: [ScaledPower::default(); SHORT_TERM_SUBBLOCKS],
            subblock_head: 0,
            subblock_count: 0,
            hist: vec![HistBin::default(); HIST_NUM_BINS],
            total_frames: 0,
            total_unweighted_sq: ScaledSqAccum::default(),
            sample_peak: 0.0,
            true_peak: 0.0,
            tp_hist: vec![[0.0; 3]; ch],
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

    /// Configured ITU-R BS.1770 channel weights.
    #[inline]
    pub fn channel_weights(&self) -> &[f64] {
        &self.channel_weights
    }

    /// Discrete `100 ms` gating hop size in frames.
    #[inline]
    pub fn hop_frames(&self) -> usize {
        self.hop_frames
    }

    /// Reset all filters, sub-blocks, gating histogram, and peak meters without reallocating.
    pub fn reset(&mut self) {
        self.stage1_state.fill([0.0; 2]);
        self.stage2_state.fill([0.0; 2]);
        for acc in &mut self.hop_accum_sq {
            acc.reset();
        }
        self.hop_pos = 0;
        self.subblocks.fill(ScaledPower::default());
        self.subblock_head = 0;
        self.subblock_count = 0;
        self.hist.fill(HistBin::default());
        self.total_frames = 0;
        self.total_unweighted_sq.reset();
        self.sample_peak = 0.0;
        self.true_peak = 0.0;
        self.tp_hist.fill([0.0; 3]);
    }

    /// Feed a read-only multi-channel audio block and return updated [`LoudnessSnapshot`].
    ///
    /// Transactional on error: validates channels, equal slice lengths (`<= MAX_BLOCK_FRAMES`),
    /// and finiteness of every sample, committing meter state only if all frames succeed.
    pub fn process_block(
        &mut self,
        channels: &[&[f64]],
    ) -> Result<LoudnessSnapshot, EqDynamicsError> {
        let frames = validate_readonly_audio_block(self.channels, channels)?;
        let mut trial = self.clone();
        let snap = trial.process_block_staged(channels, frames)?;
        *self = trial;
        Ok(snap)
    }

    fn process_block_staged(
        &mut self,
        channels: &[&[f64]],
        frames: usize,
    ) -> Result<LoudnessSnapshot, EqDynamicsError> {
        for f in 0..frames {
            for (ch, slice) in channels.iter().enumerate() {
                let s = flush_denormal_unchecked(slice[f]);
                let abs_s = s.abs();
                if abs_s > self.sample_peak {
                    self.sample_peak = abs_s;
                }
                if abs_s > self.true_peak {
                    self.true_peak = abs_s;
                }

                // Interior causal 4-tap polyphase true-peak window `[x[k-3], x[k-2], x[k-1], x[k]]`
                // once at least 3 samples have arrived (`total_frames >= 2`, with `h0 = 0.0` at `k = 2`).
                let [h0, h1, h2] = self.tp_hist[ch];
                if self.total_frames >= 2 {
                    let tp = eval_polyphase_window([h0, h1, h2, s])?;
                    if tp > self.true_peak {
                        self.true_peak = tp;
                    }
                }
                self.tp_hist[ch] = [h1, h2, s];

                // Overflow-safe unweighted RMS power.
                self.total_unweighted_sq.add_sample(s);

                // K-weighting cascade (Stage 1 shelf -> Stage 2 RLB HPF).
                let k1 = self.stage1.step(s, &mut self.stage1_state[ch])?;
                let k2 = self.stage2.step(k1, &mut self.stage2_state[ch])?;
                self.hop_accum_sq[ch].add_sample(k2);
            }

            self.total_frames = self.total_frames.saturating_add(1);
            self.hop_pos += 1;

            if self.hop_pos == self.hop_frames {
                self.commit_hop()?;
            }
        }

        self.snapshot()
    }

    /// Compute the current [`LoudnessSnapshot`] without advancing frames.
    pub fn snapshot(&self) -> Result<LoudnessSnapshot, EqDynamicsError> {
        let momentary_power = self.window_mean_power(MOMENTARY_SUBBLOCKS);
        let short_term_power = self.window_mean_power(SHORT_TERM_SUBBLOCKS);

        let momentary_lufs = power_to_lufs_floored(momentary_power)?;
        let short_term_lufs = power_to_lufs_floored(short_term_power)?;
        let integrated_lufs = self.compute_integrated_lufs()?;

        let total_samples = self.total_frames.saturating_mul(self.channels as u64);
        let rms_linear = self.total_unweighted_sq.mean_rms(total_samples)?;

        // Non-destructively include end-of-stream zero-flush polyphase windows when >= 2 frames arrived.
        let mut true_peak = self.true_peak;
        if self.total_frames >= 2 {
            for &[h0, h1, h2] in &self.tp_hist {
                true_peak = true_peak.max(eval_polyphase_window([h0, h1, h2, 0.0])?);
                true_peak = true_peak.max(eval_polyphase_window([h1, h2, 0.0, 0.0])?);
            }
        }
        let clean_tp = flush_denormal_unchecked(true_peak);

        Ok(LoudnessSnapshot {
            momentary_lufs,
            short_term_lufs,
            integrated_lufs,
            rms_linear,
            rms_dbfs: linear_to_db_floored(rms_linear, MIN_GAIN_DB)?,
            sample_peak: flush_denormal_unchecked(self.sample_peak),
            true_peak: clean_tp,
            true_peak_dbfs: linear_to_db_floored(clean_tp, MIN_GAIN_DB)?,
        })
    }

    fn commit_hop(&mut self) -> Result<(), EqDynamicsError> {
        let mut weighted_power = ScaledPower::default();
        for (ch, acc) in self.hop_accum_sq.iter().enumerate() {
            let ch_mean = acc.mean_power(self.hop_frames);
            weighted_power.add_weighted(ch_mean, self.channel_weights[ch]);
        }

        self.subblocks[self.subblock_head] = weighted_power;
        self.subblock_head = (self.subblock_head + 1) % SHORT_TERM_SUBBLOCKS;
        self.subblock_count = self.subblock_count.saturating_add(1);
        for acc in &mut self.hop_accum_sq {
            acc.reset();
        }
        self.hop_pos = 0;

        // Every 100 ms hop once at least 4 sub-blocks (400 ms) exist forms a gating block.
        if self.subblock_count >= MOMENTARY_SUBBLOCKS as u64 {
            let block_power = self.completed_window_mean(MOMENTARY_SUBBLOCKS);
            if let Some(lufs) = block_power.to_lufs()? {
                if lufs > ABSOLUTE_GATE_LUFS {
                    let bin = lufs_to_bin(lufs);
                    self.hist[bin].count = self.hist[bin].count.saturating_add(1);
                    self.hist[bin].power_sum.add_weighted(block_power, 1.0);
                }
            }
        }
        Ok(())
    }

    fn completed_window_mean(&self, max_subblocks: usize) -> ScaledPower {
        let count = (self.subblock_count as usize).min(max_subblocks);
        if count == 0 {
            return ScaledPower::default();
        }
        let mut sum = ScaledPower::default();
        for k in 1..=count {
            let idx = (self.subblock_head + SHORT_TERM_SUBBLOCKS - k) % SHORT_TERM_SUBBLOCKS;
            sum.add_weighted(self.subblocks[idx], 1.0);
        }
        sum.div_count(count as u64)
    }

    fn window_mean_power(&self, max_subblocks: usize) -> ScaledPower {
        if self.subblock_count > 0 {
            return self.completed_window_mean(max_subblocks);
        }
        if self.hop_pos == 0 {
            return ScaledPower::default();
        }
        let mut weighted = ScaledPower::default();
        for (ch, acc) in self.hop_accum_sq.iter().enumerate() {
            let ch_mean = acc.mean_power(self.hop_pos);
            weighted.add_weighted(ch_mean, self.channel_weights[ch]);
        }
        weighted
    }

    fn compute_integrated_lufs(&self) -> Result<f64, EqDynamicsError> {
        let mut abs_count = 0_u64;
        let mut abs_power_sum = ScaledPower::default();
        for bin in &self.hist {
            if bin.count > 0 {
                abs_count = abs_count.saturating_add(bin.count);
                abs_power_sum.add_weighted(bin.power_sum, 1.0);
            }
        }
        let abs_mean = abs_power_sum.div_count(abs_count);
        let Some(abs_lufs) = abs_mean.to_lufs()? else {
            return Ok(MIN_GAIN_DB);
        };
        let rel_threshold = abs_lufs + RELATIVE_GATE_OFFSET_LU;

        let mut rel_count = 0_u64;
        let mut rel_power_sum = ScaledPower::default();
        for bin in &self.hist {
            if bin.count == 0 {
                continue;
            }
            if let Some(bin_lufs) = bin.power_sum.div_count(bin.count).to_lufs()? {
                if bin_lufs > rel_threshold {
                    rel_count = rel_count.saturating_add(bin.count);
                    rel_power_sum.add_weighted(bin.power_sum, 1.0);
                }
            }
        }
        if rel_count == 0 {
            return Ok(MIN_GAIN_DB);
        }
        power_to_lufs_floored(rel_power_sum.div_count(rel_count))
    }
}

#[inline]
fn lufs_to_bin(lufs: f64) -> usize {
    if lufs <= HIST_MIN_LUFS {
        return 0;
    }
    if lufs >= HIST_MAX_LUFS {
        return HIST_NUM_BINS - 1;
    }
    let idx = ((lufs - HIST_MIN_LUFS) / HIST_BIN_WIDTH_LU).floor() as usize;
    idx.min(HIST_NUM_BINS - 1)
}

#[inline]
fn power_to_lufs_floored(power: ScaledPower) -> Result<f64, EqDynamicsError> {
    match power.to_lufs()? {
        Some(lufs) => Ok(flush_denormal_unchecked(lufs.max(MIN_GAIN_DB))),
        None => Ok(MIN_GAIN_DB),
    }
}

fn default_channel_weights(channels: usize) -> Vec<f64> {
    match channels {
        1 => vec![1.0],
        2 => vec![1.0, 1.0],
        3 => vec![1.0, 1.0, 1.0],
        4 => vec![1.0, 1.0, SURROUND_WEIGHT, SURROUND_WEIGHT],
        5 => vec![1.0, 1.0, 1.0, SURROUND_WEIGHT, SURROUND_WEIGHT],
        _ => {
            let mut w = vec![1.0; channels];
            w[3] = 0.0; // LFE excluded per ITU-R BS.1770-4
            w[4] = SURROUND_WEIGHT;
            w[5] = SURROUND_WEIGHT;
            w
        }
    }
}

/// Design ITU-R BS.1770-4 Stage 1 (head-shelf) and Stage 2 (RLB high-pass) biquads.
fn design_k_weighting(fs: f64) -> Result<(KWeightBiquad, KWeightBiquad), EqDynamicsError> {
    let (s1, s2) = if (fs - 48_000.0).abs() <= 1.0e-6 {
        (
            KWeightBiquad {
                b0: 1.535_124_859_586_97,
                b1: -2.691_696_189_406_38,
                b2: 1.198_392_810_852_85,
                a1: -1.690_659_293_182_41,
                a2: 0.732_480_774_215_85,
            },
            KWeightBiquad {
                b0: 1.0,
                b1: -2.0,
                b2: 1.0,
                a1: -1.990_047_454_833_98,
                a2: 0.990_072_250_366_21,
            },
        )
    } else {
        // Bilinear-warped BS.1770-4 analog prototype parameters.
        let f0_1 = 1_681.974_450_955_533;
        let db_gain = 3.999_843_853_973_347;
        let q1 = 0.707_175_236_955_419_6;
        let vh = 10.0_f64.powf(db_gain / 20.0);
        let vb = vh.powf(0.499_666_774_154_541_6);
        let k1 = (PI * f0_1 / fs).tan();
        let d1 = 1.0 + k1 / q1 + k1 * k1;
        let s1 = KWeightBiquad {
            b0: (vh + vb * k1 / q1 + k1 * k1) / d1,
            b1: 2.0 * (k1 * k1 - vh) / d1,
            b2: (vh - vb * k1 / q1 + k1 * k1) / d1,
            a1: 2.0 * (k1 * k1 - 1.0) / d1,
            a2: (1.0 - k1 / q1 + k1 * k1) / d1,
        };

        let f0_2 = 38.135_470_876_024_44;
        let q2 = 0.500_327_037_323_877_3;
        let k2 = (PI * f0_2 / fs).tan();
        let d2 = 1.0 + k2 / q2 + k2 * k2;
        let s2 = KWeightBiquad {
            b0: 1.0,
            b1: -2.0,
            b2: 1.0,
            a1: 2.0 * (k2 * k2 - 1.0) / d2,
            a2: (1.0 - k2 / q2 + k2 * k2) / d2,
        };
        (s1, s2)
    };

    let _ = verify_biquad_poles(s1.a1, s1.a2)?;
    let _ = verify_biquad_poles(s2.a1, s2.a2)?;
    Ok((s1, s2))
}
