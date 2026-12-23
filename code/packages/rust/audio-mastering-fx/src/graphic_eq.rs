//! 31-Band ISO 1/3-Octave Graphic EQ and FFT-Based Match EQ (`AUD05`).
//!
//! - Uses standard 31 ISO R 266 / ANSI S1.11 1/3-octave center frequencies from
//!   `20.0 Hz` to `20_000.0 Hz`.
//! - Any band whose center exceeds `0.45 * sample_rate_hz` is safely disabled/skipped
//!   rather than approaching Nyquist instability.
//! - Each active band is a self-contained RBJ peaking biquad (`BiquadDf2t`)
//!   verified via Jury stability triangle + exact pole magnitude `< 1.0`.
//! - [`MatchEq`] computes Hann-windowed `dsp_fft::rfft_scalar` spectral profiles,
//!   smooths the 31-band difference `(reference - source)` with a normalized
//!   triangular kernel, clamps strictly to `[-18.0, +18.0] dB`, and applies the
//!   fitted curve via [`GraphicEq`].

use std::f64::consts::PI;

use daw_mixer::AudioBlock;
use dsp_fft::rfft_scalar;

use crate::error::{
    begin_block_budget, canonicalize_sample, flush_denormal_unchecked, validate_channels,
    validate_finite, validate_mutable_block_samples, validate_mutable_block_shape,
    validate_positive_nonzero, validate_range, validate_readonly_block_samples,
    validate_readonly_block_shape, validate_sample_rate, verify_biquad_poles, MasteringError,
    WorkBudget, MAX_INPUT_FRAMES, MIN_GAIN_DB, NYQUIST_GUARD_RATIO,
};
use crate::multiband::{BiquadCoeffs, BiquadState};

/// Number of 1/3-octave bands in [`GraphicEq`] and [`MatchEq`].
pub const NUM_GRAPHIC_BANDS: usize = 31;

/// Minimum graphic EQ band gain in decibels (`-18.0 dB`).
pub const MIN_GRAPHIC_GAIN_DB: f64 = -18.0;

/// Maximum graphic EQ band gain in decibels (`+18.0 dB`).
pub const MAX_GRAPHIC_GAIN_DB: f64 = 18.0;

/// Standard 1/3-octave bandwidth Q factor (`sqrt(2^(1/3)) / (2^(1/3) - 1)`).
pub const DEFAULT_GRAPHIC_Q: f64 = 4.318_472_538_105_241;

/// Minimum supported Q factor (**CWE-20 / CWE-369**).
pub const MIN_GRAPHIC_Q: f64 = 0.1;

/// Maximum supported Q factor (**CWE-20**).
pub const MAX_GRAPHIC_Q: f64 = 20.0;

/// FFT frame size used by [`MatchEq::measure_profile`].
pub const MATCH_EQ_FFT_SIZE: usize = 8_192;

/// Standard 31-band ISO 1/3-octave center frequencies in Hertz (`20 Hz..20 kHz`).
pub const ISO_31_BAND_CENTERS_HZ: [f64; NUM_GRAPHIC_BANDS] = [
    20.0, 25.0, 31.5, 40.0, 50.0, 63.0, 80.0, 100.0, 125.0, 160.0, 200.0, 250.0, 315.0, 400.0,
    500.0, 630.0, 800.0, 1_000.0, 1_250.0, 1_600.0, 2_000.0, 2_500.0, 3_150.0, 4_000.0, 5_000.0,
    6_300.0, 8_000.0, 10_000.0, 12_500.0, 16_000.0, 20_000.0,
];

#[derive(Debug, Clone, PartialEq)]
struct GraphicBandSlot {
    center_hz: f64,
    gain_db: f64,
    in_nyquist: bool,
    coeffs: Option<BiquadCoeffs>,
    states: Vec<BiquadState>,
}

/// 31-Band ISO 1/3-Octave DFII-T Graphic Equalizer (`AUD05`).
#[derive(Debug, Clone, PartialEq)]
pub struct GraphicEq {
    sample_rate_hz: f64,
    channels: usize,
    q: f64,
    bands: Vec<GraphicBandSlot>,
}

impl GraphicEq {
    /// Construct a 31-band ISO Graphic EQ with all bands initially flat (`0.0 dB`).
    pub fn new(sample_rate_hz: f64, channels: usize) -> Result<Self, MasteringError> {
        Self::with_gains_and_q(sample_rate_hz, channels, &[0.0; NUM_GRAPHIC_BANDS], DEFAULT_GRAPHIC_Q)
    }

    /// Construct a 31-band ISO Graphic EQ with explicit per-band gains in `[-18.0, +18.0] dB`
    /// and a positive `q` (`0.0` rejected as `ZeroDivision`).
    pub fn with_gains_and_q(
        sample_rate_hz: f64,
        channels: usize,
        gains_db: &[f64; NUM_GRAPHIC_BANDS],
        q: f64,
    ) -> Result<Self, MasteringError> {
        let sr = validate_sample_rate(sample_rate_hz)?;
        let ch = validate_channels(channels)?;
        let valid_q = validate_positive_nonzero("q", q, MIN_GRAPHIC_Q, MAX_GRAPHIC_Q)?;
        let nyquist_limit = NYQUIST_GUARD_RATIO * sr;

        let mut bands = Vec::with_capacity(NUM_GRAPHIC_BANDS);
        for (&center_hz, &raw_gain) in ISO_31_BAND_CENTERS_HZ.iter().zip(gains_db.iter()) {
            let gain_db = validate_range(
                "gain_db",
                raw_gain,
                MIN_GRAPHIC_GAIN_DB,
                MAX_GRAPHIC_GAIN_DB,
            )?;
            let in_nyquist = center_hz <= nyquist_limit;
            let coeffs = if in_nyquist {
                Some(design_peaking_biquad(sr, center_hz, valid_q, gain_db)?)
            } else {
                None
            };
            bands.push(GraphicBandSlot {
                center_hz,
                gain_db,
                in_nyquist,
                coeffs,
                states: vec![BiquadState::default(); ch],
            });
        }

        Ok(Self {
            sample_rate_hz: sr,
            channels: ch,
            q: valid_q,
            bands,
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

    /// Configured peaking Q factor.
    #[inline]
    pub fn q(&self) -> f64 {
        self.q
    }

    /// Return whether band `index` (`0..31`) is active below `0.45 * sample_rate_hz`.
    pub fn is_band_in_nyquist(&self, index: usize) -> Option<bool> {
        self.bands.get(index).map(|b| b.in_nyquist)
    }

    /// Return the proved maximum discrete pole magnitude `< 1.0` for an in-Nyquist band,
    /// or `None` if `index` is out of range or above `0.45 * sample_rate_hz`.
    pub fn band_max_pole_radius(&self, index: usize) -> Option<f64> {
        self.bands
            .get(index)
            .and_then(|b| b.coeffs.map(|c| c.max_pole_radius))
    }

    /// Current gain array in decibels across all 31 bands.
    pub fn gains_db(&self) -> [f64; NUM_GRAPHIC_BANDS] {
        let mut out = [0.0_f64; NUM_GRAPHIC_BANDS];
        for (i, slot) in self.bands.iter().enumerate() {
            out[i] = slot.gain_db;
        }
        out
    }

    /// Atomically update a single band's gain in `[-18.0, +18.0] dB`.
    pub fn set_band_gain_db(&mut self, index: usize, gain_db: f64) -> Result<(), MasteringError> {
        if index >= NUM_GRAPHIC_BANDS {
            return Err(MasteringError::OutOfRange {
                field: "band_index",
                detail: format!("band index {index} >= {NUM_GRAPHIC_BANDS}"),
            });
        }
        let g = validate_range("gain_db", gain_db, MIN_GRAPHIC_GAIN_DB, MAX_GRAPHIC_GAIN_DB)?;
        let coeffs = if self.bands[index].in_nyquist {
            Some(design_peaking_biquad(
                self.sample_rate_hz,
                self.bands[index].center_hz,
                self.q,
                g,
            )?)
        } else {
            None
        };
        self.bands[index].gain_db = g;
        self.bands[index].coeffs = coeffs;
        Ok(())
    }

    /// Atomically replace all 31 band gains (`[-18.0, +18.0] dB`).
    pub fn set_gains_db(
        &mut self,
        gains_db: &[f64; NUM_GRAPHIC_BANDS],
    ) -> Result<(), MasteringError> {
        let mut next_coeffs = [None; NUM_GRAPHIC_BANDS];
        let mut clean_gains = [0.0_f64; NUM_GRAPHIC_BANDS];
        for i in 0..NUM_GRAPHIC_BANDS {
            let g = validate_range(
                "gain_db",
                gains_db[i],
                MIN_GRAPHIC_GAIN_DB,
                MAX_GRAPHIC_GAIN_DB,
            )?;
            clean_gains[i] = g;
            if self.bands[i].in_nyquist {
                next_coeffs[i] = Some(design_peaking_biquad(
                    self.sample_rate_hz,
                    self.bands[i].center_hz,
                    self.q,
                    g,
                )?);
            }
        }
        for i in 0..NUM_GRAPHIC_BANDS {
            self.bands[i].gain_db = clean_gains[i];
            self.bands[i].coeffs = next_coeffs[i];
        }
        Ok(())
    }

    /// Reset all biquad filter states without changing band gains.
    pub fn reset(&mut self) {
        for slot in &mut self.bands {
            slot.states.fill(BiquadState::default());
        }
    }

    /// Process planar audio slices in-place with upfront & per-band work-budget
    /// accounting and atomic rollback on error.
    pub fn process_block(&mut self, channels: &mut [&mut [f64]]) -> Result<(), MasteringError> {
        let mut budget = WorkBudget::default_max();
        self.process_block_with_budget(channels, &mut budget)
    }

    /// Process a [`daw_mixer::AudioBlock`] in-place through [`Self::process_block`].
    pub fn process_audio_block(&mut self, block: &mut AudioBlock) -> Result<(), MasteringError> {
        let mut budget = WorkBudget::default_max();
        self.process_audio_block_with_budget(block, &mut budget)
    }

    /// Process a [`daw_mixer::AudioBlock`] in-place against an explicit [`WorkBudget`].
    pub fn process_audio_block_with_budget(
        &mut self,
        block: &mut AudioBlock,
        budget: &mut WorkBudget,
    ) -> Result<(), MasteringError> {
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
            .checked_mul(NUM_GRAPHIC_BANDS as u64)
            .ok_or(MasteringError::CheckedOverflow {
                field: "graphic_eq work",
            })?;
        let total_est = upfront
            .checked_add(inner_est)
            .ok_or(MasteringError::CheckedOverflow {
                field: "graphic_eq total work",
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
        {
            let mut refs: Vec<&mut [f64]> = planar.iter_mut().map(|v| v.as_mut_slice()).collect();
            self.process_block_with_budget(&mut refs, budget)?;
        }
        for (ch, data) in planar.iter().enumerate() {
            let dst = block
                .channel_mut(ch)
                .map_err(|e| MasteringError::UpstreamError {
                    source: e.to_string(),
                })?;
            dst.copy_from_slice(data);
        }
        Ok(())
    }

    /// Process planar audio slices in-place against a caller-supplied [`WorkBudget`].
    pub fn process_block_with_budget(
        &mut self,
        channels: &mut [&mut [f64]],
        budget: &mut WorkBudget,
    ) -> Result<(), MasteringError> {
        let frames = validate_mutable_block_shape(self.channels, channels)?;
        let ch_u64 = self.channels as u64;
        let fr_u64 = frames as u64;
        let upfront = ch_u64
            .checked_mul(fr_u64)
            .ok_or(MasteringError::CheckedOverflow {
                field: "channels * frames",
            })?;
        let inner_est = upfront
            .checked_mul(NUM_GRAPHIC_BANDS as u64)
            .ok_or(MasteringError::CheckedOverflow {
                field: "graphic_eq work",
            })?;
        let total_est = upfront
            .checked_add(inner_est)
            .ok_or(MasteringError::CheckedOverflow {
                field: "graphic_eq total work",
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
        for (ch, ch_buf) in staged_out.iter_mut().enumerate().take(self.channels) {
            for sample_ref in ch_buf.iter_mut().take(frames) {
                let mut x = flush_denormal_unchecked(*sample_ref);
                for slot in &mut trial.bands {
                    local_budget.charge(1)?;
                    if !slot.in_nyquist || slot.gain_db == 0.0 {
                        continue;
                    }
                    if let Some(c) = slot.coeffs {
                        x = slot.states[ch].process(c, x)?;
                    }
                }
                *sample_ref = canonicalize_sample(x)?;
            }
        }

        *self = trial;
        *budget = local_budget;
        for (dst, src) in channels.iter_mut().zip(staged_out.iter()) {
            dst.copy_from_slice(src);
        }
        Ok(())
    }
}

/// 31-band ISO 1/3-octave spectral profile in dB.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SpectralProfile {
    /// Energy level per ISO 1/3-octave band in dB.
    pub band_db: [f64; NUM_GRAPHIC_BANDS],
}

impl Default for SpectralProfile {
    fn default() -> Self {
        Self {
            band_db: [MIN_GAIN_DB; NUM_GRAPHIC_BANDS],
        }
    }
}

/// Spectral Match Equalizer built over [`GraphicEq`] and `dsp-fft` (`AUD05`).
#[derive(Debug, Clone, PartialEq)]
pub struct MatchEq {
    eq: GraphicEq,
    matched_curve_db: [f64; NUM_GRAPHIC_BANDS],
}

impl MatchEq {
    /// Construct a flat [`MatchEq`] (`0.0 dB` across all 31 bands).
    pub fn new(sample_rate_hz: f64, channels: usize) -> Result<Self, MasteringError> {
        Ok(Self {
            eq: GraphicEq::new(sample_rate_hz, channels)?,
            matched_curve_db: [0.0; NUM_GRAPHIC_BANDS],
        })
    }

    /// Borrow the underlying 31-band [`GraphicEq`].
    #[inline]
    pub fn graphic_eq(&self) -> &GraphicEq {
        &self.eq
    }

    /// Fitted EQ curve in dB (`[-18.0, +18.0]` per band).
    #[inline]
    pub fn matched_curve_db(&self) -> [f64; NUM_GRAPHIC_BANDS] {
        self.matched_curve_db
    }

    /// Measure a 31-band ISO 1/3-octave [`SpectralProfile`] from an audio block
    /// using Hann-windowed `dsp_fft::rfft_scalar`.
    pub fn measure_profile(
        sample_rate_hz: f64,
        channels: &[&[f64]],
    ) -> Result<SpectralProfile, MasteringError> {
        let mut budget = WorkBudget::default_max();
        Self::measure_profile_with_budget(sample_rate_hz, channels, &mut budget)
    }

    /// Measure a 31-band ISO 1/3-octave [`SpectralProfile`] against an explicit [`WorkBudget`].
    pub fn measure_profile_with_budget(
        sample_rate_hz: f64,
        channels: &[&[f64]],
        budget: &mut WorkBudget,
    ) -> Result<SpectralProfile, MasteringError> {
        let sr = validate_sample_rate(sample_rate_hz)?;
        let (ch_count, frames) = validate_readonly_block_shape(None, None, channels)?;
        if frames == 0 {
            return Ok(SpectralProfile::default());
        }

        let fft_size = MATCH_EQ_FFT_SIZE;
        let hop = fft_size / 2;
        let half_bins = fft_size / 2 + 1;
        let bin_hz = sr / (fft_size as f64);
        let fft_work_per_block = (fft_size as u64) * (fft_size.ilog2() as u64);

        let upfront = (ch_count as u64)
            .checked_mul(frames as u64)
            .ok_or(MasteringError::CheckedOverflow {
                field: "channels * frames",
            })?;
        // Pre-compute exact inner work across all overlapping blocks before scanning samples.
        let mut inner_est: u64 = 0;
        let mut sim_start = 0_usize;
        loop {
            let avail = (frames - sim_start).min(fft_size);
            let block_work = (avail as u64)
                .checked_mul(ch_count as u64)
                .and_then(|v| v.checked_add(fft_work_per_block))
                .and_then(|v| v.checked_add(NUM_GRAPHIC_BANDS as u64))
                .ok_or(MasteringError::CheckedOverflow {
                    field: "measure_profile work",
                })?;
            inner_est = inner_est
                .checked_add(block_work)
                .ok_or(MasteringError::CheckedOverflow {
                    field: "measure_profile total work",
                })?;
            if sim_start + fft_size >= frames {
                break;
            }
            sim_start += hop;
        }
        let total_est = upfront
            .checked_add(inner_est)
            .ok_or(MasteringError::CheckedOverflow {
                field: "measure_profile total",
            })?;
        if total_est > budget.remaining() {
            return Err(MasteringError::WorkBudgetExceeded {
                requested: total_est,
                remaining: budget.remaining(),
                limit: budget.limit(),
            });
        }
        let mut local_budget = *budget;
        let _ = begin_block_budget(ch_count, frames, inner_est)?;
        local_budget.charge(upfront)?;
        validate_readonly_block_samples(channels)?;

        let band_factor = 2.0_f64.powf(1.0 / 6.0);
        let mut band_power = [0.0_f64; NUM_GRAPHIC_BANDS];
        let mut total_blocks = 0_usize;

        let mut fft_in = vec![0.0_f32; fft_size];
        let mut start = 0_usize;
        loop {
            fft_in.fill(0.0);
            let avail = (frames - start).min(fft_size);
            local_budget.charge((avail * ch_count) as u64 + fft_work_per_block)?;

            let mut win_energy = 0.0_f64;
            for (i, out_slot) in fft_in.iter_mut().enumerate().take(avail) {
                let w_i = if avail > 1 {
                    0.5 * (1.0 - (2.0 * PI * (i as f64) / (avail as f64)).cos())
                } else {
                    1.0
                };
                win_energy += w_i * w_i;
                let mut mono = 0.0_f64;
                for ch_slice in channels.iter().take(ch_count) {
                    mono += flush_denormal_unchecked(ch_slice[start + i]);
                }
                mono /= ch_count as f64;
                *out_slot = (mono * w_i) as f32;
            }
            if !win_energy.is_finite() || win_energy <= 0.0 {
                return Err(MasteringError::NonFiniteOutput);
            }
            let block_norm = (fft_size as f64) * win_energy;

            let spectrum = rfft_scalar(&fft_in).map_err(|e| MasteringError::UpstreamError {
                source: e.to_string(),
            })?;

            for (b_idx, &fc) in ISO_31_BAND_CENTERS_HZ.iter().enumerate() {
                local_budget.charge(1)?;
                if fc > NYQUIST_GUARD_RATIO * sr {
                    continue;
                }
                let lo_hz = fc / band_factor;
                let hi_hz = fc * band_factor;
                let k_lo = ((lo_hz / bin_hz).ceil() as usize).clamp(1, half_bins - 1);
                let k_hi = ((hi_hz / bin_hz).floor() as usize).clamp(1, half_bins - 1);
                let (idx_start, idx_end) = if k_lo <= k_hi {
                    (k_lo, k_hi)
                } else {
                    let nearest = ((fc / bin_hz).round() as usize).clamp(1, half_bins - 1);
                    (nearest, nearest)
                };
                let mut sum_sq = 0.0_f64;
                let count = (idx_end - idx_start + 1) as f64;
                for k in idx_start..=idx_end {
                    let re = f64::from(spectrum[2 * k]);
                    let im = f64::from(spectrum[2 * k + 1]);
                    sum_sq += re * re + im * im;
                }
                band_power[b_idx] += (sum_sq / count) / block_norm;
            }

            total_blocks += 1;
            if start + fft_size >= frames {
                break;
            }
            start += hop;
        }

        let mut band_db = [MIN_GAIN_DB; NUM_GRAPHIC_BANDS];
        let denom = total_blocks.max(1) as f64;
        for (i, &p) in band_power.iter().enumerate() {
            let mean_p = p / denom;
            if mean_p > 0.0 && mean_p.is_finite() {
                let db = (10.0 * mean_p.log10()).max(MIN_GAIN_DB);
                band_db[i] = flush_denormal_unchecked(db);
            }
        }

        *budget = local_budget;
        Ok(SpectralProfile { band_db })
    }

    /// Compute a smoothed, bounded `[-18.0, +18.0] dB` match curve from `source`
    /// toward `reference` (`amount in [0.0, 1.0]`, `smoothing_bands in 0..=31`).
    pub fn compute_match_curve(
        source: &SpectralProfile,
        reference: &SpectralProfile,
        smoothing_bands: usize,
        amount: f64,
    ) -> Result<[f64; NUM_GRAPHIC_BANDS], MasteringError> {
        let amt = validate_range("amount", amount, 0.0, 1.0)?;
        if smoothing_bands > NUM_GRAPHIC_BANDS {
            return Err(MasteringError::OutOfRange {
                field: "smoothing_bands",
                detail: format!(
                    "smoothing_bands {smoothing_bands} exceeds {NUM_GRAPHIC_BANDS}"
                ),
            });
        }
        let mut raw_diff = [0.0_f64; NUM_GRAPHIC_BANDS];
        for (i, slot) in raw_diff.iter_mut().enumerate() {
            let s = validate_finite("source.band_db", source.band_db[i])?;
            let r = validate_finite("reference.band_db", reference.band_db[i])?;
            *slot = r - s;
        }

        let mut curve = [0.0_f64; NUM_GRAPHIC_BANDS];
        for (i, out_db) in curve.iter_mut().enumerate() {
            let lo = i.saturating_sub(smoothing_bands);
            let hi = (i + smoothing_bands).min(NUM_GRAPHIC_BANDS - 1);
            let mut weighted_sum = 0.0_f64;
            let mut weight_total = 0.0_f64;
            for (j, &diff_val) in raw_diff.iter().enumerate().take(hi + 1).skip(lo) {
                let dist = i.abs_diff(j);
                let w = ((smoothing_bands + 1) - dist) as f64;
                weighted_sum += w * diff_val;
                weight_total += w;
            }
            let smoothed = (weighted_sum / weight_total) * amt;
            if !smoothed.is_finite() {
                return Err(MasteringError::NonFiniteOutput);
            }
            let clamped = smoothed.clamp(MIN_GRAPHIC_GAIN_DB, MAX_GRAPHIC_GAIN_DB);
            *out_db = flush_denormal_unchecked(clamped);
        }

        Ok(curve)
    }

    /// Fit [`MatchEq`] from two 31-band [`SpectralProfile`]s and atomically update the EQ.
    pub fn fit_profiles(
        &mut self,
        source: &SpectralProfile,
        reference: &SpectralProfile,
        smoothing_bands: usize,
        amount: f64,
    ) -> Result<[f64; NUM_GRAPHIC_BANDS], MasteringError> {
        let curve = Self::compute_match_curve(source, reference, smoothing_bands, amount)?;
        self.eq.set_gains_db(&curve)?;
        self.matched_curve_db = curve;
        Ok(curve)
    }

    /// Measure profiles of `source_audio` and `reference_audio` and fit [`MatchEq`] atomically.
    pub fn fit_audio(
        &mut self,
        source_audio: &[&[f64]],
        reference_audio: &[&[f64]],
        smoothing_bands: usize,
        amount: f64,
    ) -> Result<[f64; NUM_GRAPHIC_BANDS], MasteringError> {
        let mut budget = WorkBudget::default_max();
        self.fit_audio_with_budget(
            source_audio,
            reference_audio,
            smoothing_bands,
            amount,
            &mut budget,
        )
    }

    /// Measure profiles of `source_audio` and `reference_audio` and fit [`MatchEq`]
    /// atomically against a single shared [`WorkBudget`].
    pub fn fit_audio_with_budget(
        &mut self,
        source_audio: &[&[f64]],
        reference_audio: &[&[f64]],
        smoothing_bands: usize,
        amount: f64,
        budget: &mut WorkBudget,
    ) -> Result<[f64; NUM_GRAPHIC_BANDS], MasteringError> {
        let mut local_budget = *budget;
        let src_prof = Self::measure_profile_with_budget(
            self.eq.sample_rate_hz(),
            source_audio,
            &mut local_budget,
        )?;
        let ref_prof = Self::measure_profile_with_budget(
            self.eq.sample_rate_hz(),
            reference_audio,
            &mut local_budget,
        )?;
        let curve = self.fit_profiles(&src_prof, &ref_prof, smoothing_bands, amount)?;
        *budget = local_budget;
        Ok(curve)
    }

    /// Reset internal EQ filter memory while keeping the fitted match curve.
    pub fn reset(&mut self) {
        self.eq.reset();
    }

    /// Process planar audio slices in-place through the fitted 31-band EQ.
    pub fn process_block(&mut self, channels: &mut [&mut [f64]]) -> Result<(), MasteringError> {
        self.eq.process_block(channels)
    }

    /// Process planar audio slices in-place through the fitted 31-band EQ against
    /// an explicit [`WorkBudget`].
    pub fn process_block_with_budget(
        &mut self,
        channels: &mut [&mut [f64]],
        budget: &mut WorkBudget,
    ) -> Result<(), MasteringError> {
        self.eq.process_block_with_budget(channels, budget)
    }
}

/// Design a Jury-verified DFII-T RBJ peaking biquad (`|p| < 1.0`).
fn design_peaking_biquad(
    fs: f64,
    freq_hz: f64,
    q: f64,
    gain_db: f64,
) -> Result<BiquadCoeffs, MasteringError> {
    let w0 = (2.0 * PI * freq_hz) / fs;
    let cos_w0 = w0.cos();
    let sin_w0 = w0.sin();
    let alpha = sin_w0 / (2.0 * q);
    let amp = 10.0_f64.powf(gain_db / 40.0);
    if !alpha.is_finite() || !amp.is_finite() || amp <= 0.0 {
        return Err(MasteringError::UnstableFilter {
            detail: "non-finite peaking biquad parameters".to_string(),
        });
    }
    let b0 = 1.0 + alpha * amp;
    let b1 = -2.0 * cos_w0;
    let b2 = 1.0 - alpha * amp;
    let a0 = 1.0 + alpha / amp;
    let a1 = -2.0 * cos_w0;
    let a2 = 1.0 - alpha / amp;
    if !a0.is_finite() || a0 == 0.0 {
        return Err(MasteringError::ZeroDivision { field: "a0" });
    }
    let inv_a0 = 1.0 / a0;
    let b0n = b0 * inv_a0;
    let b1n = b1 * inv_a0;
    let b2n = b2 * inv_a0;
    let a1n = a1 * inv_a0;
    let a2n = a2 * inv_a0;
    if !b0n.is_finite() || !b1n.is_finite() || !b2n.is_finite() {
        return Err(MasteringError::UnstableFilter {
            detail: "non-finite peaking biquad numerator".to_string(),
        });
    }
    let max_pole_radius = verify_biquad_poles(a1n, a2n)?;
    Ok(BiquadCoeffs {
        b0: b0n,
        b1: b1n,
        b2: b2n,
        a1: a1n,
        a2: a2n,
        max_pole_radius,
    })
}
