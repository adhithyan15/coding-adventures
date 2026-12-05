//! VCA / RMS Compressor with soft knee, optional external sidechain, bounded
//! lookahead (`0.0..=50.0 ms`), and multichannel linked/unlinked detection (`DAW05`).

use crate::error::{
    db_to_linear, flush_denormal_unchecked, linear_to_db_floored, ms_to_samples,
    time_constant_coeff, validate_channels, validate_mutable_audio_block,
    validate_positive_nonzero, validate_range, validate_sample_rate, validate_sidechain_block,
    EqDynamicsError, ScaledPower, ScaledSqAccum, MAX_ATTACK_MS, MAX_KNEE_DB, MAX_LOOKAHEAD_MS,
    MAX_MAKEUP_DB, MAX_RATIO, MAX_RELEASE_MS, MAX_RMS_WINDOW_MS, MAX_THRESHOLD_DB, MIN_GAIN_DB,
    MIN_KNEE_DB, MIN_MAKEUP_DB, MIN_RATIO, MIN_RMS_WINDOW_MS, MIN_THRESHOLD_DB,
};

/// Level-detection mode for [`Compressor`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DetectionMode {
    /// Instantaneous peak (`|x|`) detection (classic VCA peak).
    #[default]
    Peak,
    /// Exponential root-mean-square (`sqrt(mean(x^2))`) power detection.
    Rms,
}

/// Configuration for [`Compressor`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CompressorConfig {
    /// Peak or RMS detector mode.
    pub mode: DetectionMode,
    /// Compression threshold in dBFS (`[-120.0, 24.0]`).
    pub threshold_db: f64,
    /// Compression ratio (`1.0..=100.0`; `0.0` rejected as `ZeroDivision`).
    pub ratio: f64,
    /// C1-continuous soft-knee width in dB (`0.0..=48.0`; `0.0` = hard knee).
    pub knee_db: f64,
    /// Envelope attack time in ms (`0.0..=5000.0`).
    pub attack_ms: f64,
    /// Envelope release time in ms (`0.0..=10000.0`).
    pub release_ms: f64,
    /// Output makeup gain in dB (`-36.0..=36.0`).
    pub makeup_db: f64,
    /// Lookahead audio delay in ms (`0.0..=50.0`).
    pub lookahead_ms: f64,
    /// RMS power integration window in ms (`0.1..=500.0`, used in `DetectionMode::Rms`).
    pub rms_window_ms: f64,
    /// Stereo/multichannel linked detection (`true` = shared max-linked detector).
    pub link_channels: bool,
}

impl Default for CompressorConfig {
    fn default() -> Self {
        Self {
            mode: DetectionMode::Peak,
            threshold_db: -18.0,
            ratio: 4.0,
            knee_db: 6.0,
            attack_ms: 10.0,
            release_ms: 100.0,
            makeup_db: 0.0,
            lookahead_ms: 0.0,
            rms_window_ms: 10.0,
            link_channels: true,
        }
    }
}

/// Telemetry emitted by [`Compressor::process_block`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CompressorTelemetry {
    /// Maximum gain reduction applied during the block in dB (`<= 0.0`).
    pub max_gain_reduction_db: f64,
    /// Peak detector level observed during the block in dBFS.
    pub peak_detector_db: f64,
}

/// VCA / RMS Compressor (`DAW05`).
#[derive(Debug, Clone, PartialEq)]
pub struct Compressor {
    sample_rate_hz: f64,
    channels: usize,
    config: CompressorConfig,
    attack_coeff: f64,
    release_coeff: f64,
    rms_coeff: f64,
    makeup_linear: f64,
    lookahead_frames: usize,
    delay_lines: Vec<Vec<f64>>,
    delay_pos: usize,
    /// Per-channel smoothed gain reduction in dB (`<= 0.0`); channel 0 is shared when linked.
    gr_db: Vec<f64>,
    /// Per-channel overflow-safe scaled RMS squared power; channel 0 is shared when linked.
    rms_power: Vec<ScaledPower>,
}

impl Compressor {
    /// Construct a validated [`Compressor`] for `channels` at `sample_rate_hz`.
    pub fn new(
        sample_rate_hz: f64,
        channels: usize,
        config: CompressorConfig,
    ) -> Result<Self, EqDynamicsError> {
        let sr = validate_sample_rate(sample_rate_hz)?;
        let ch = validate_channels(channels)?;
        let validated = validate_compressor_config(sr, config)?;

        let delay_lines = if validated.lookahead_frames > 0 {
            vec![vec![0.0; validated.lookahead_frames]; ch]
        } else {
            Vec::new()
        };

        Ok(Self {
            sample_rate_hz: sr,
            channels: ch,
            config: validated.config,
            attack_coeff: validated.attack_coeff,
            release_coeff: validated.release_coeff,
            rms_coeff: validated.rms_coeff,
            makeup_linear: validated.makeup_linear,
            lookahead_frames: validated.lookahead_frames,
            delay_lines,
            delay_pos: 0,
            gr_db: vec![0.0; ch],
            rms_power: vec![ScaledPower::default(); ch],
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
    pub fn config(&self) -> CompressorConfig {
        self.config
    }

    /// Lookahead delay in discrete sample frames.
    #[inline]
    pub fn lookahead_frames(&self) -> usize {
        self.lookahead_frames
    }

    /// Atomically update configuration (leaves internal state unchanged if invalid).
    pub fn set_config(&mut self, config: CompressorConfig) -> Result<(), EqDynamicsError> {
        let validated = validate_compressor_config(self.sample_rate_hz, config)?;
        if validated.lookahead_frames != self.lookahead_frames {
            self.delay_lines = if validated.lookahead_frames > 0 {
                vec![vec![0.0; validated.lookahead_frames]; self.channels]
            } else {
                Vec::new()
            };
            self.delay_pos = 0;
        }
        self.config = validated.config;
        self.attack_coeff = validated.attack_coeff;
        self.release_coeff = validated.release_coeff;
        self.rms_coeff = validated.rms_coeff;
        self.makeup_linear = validated.makeup_linear;
        self.lookahead_frames = validated.lookahead_frames;
        Ok(())
    }

    /// Reset delay lines and envelope followers to idle zero state.
    pub fn reset(&mut self) {
        for line in &mut self.delay_lines {
            line.fill(0.0);
        }
        self.delay_pos = 0;
        self.gr_db.fill(0.0);
        self.rms_power.fill(ScaledPower::default());
    }

    /// Process `channels` in-place with optional external `sidechain`.
    ///
    /// Transactional on error: validates channel counts, frame lengths (`<= MAX_BLOCK_FRAMES`),
    /// sidechain shapes, and finiteness of every audio/sidechain sample, and only
    /// commits state and outputs if all frames succeed without non-finite output.
    pub fn process_block(
        &mut self,
        channels: &mut [&mut [f64]],
        sidechain: Option<&[&[f64]]>,
    ) -> Result<CompressorTelemetry, EqDynamicsError> {
        let frames = validate_mutable_audio_block(self.channels, channels)?;
        if let Some(sc) = sidechain {
            validate_sidechain_block(self.channels, frames, sc)?;
        }

        let mut trial = self.clone();
        let mut staged_out: Vec<Vec<f64>> = channels.iter().map(|c| c.to_vec()).collect();
        let tel = trial.process_block_staged(&mut staged_out, frames, sidechain)?;
        *self = trial;
        for (dst, src) in channels.iter_mut().zip(staged_out.iter()) {
            dst.copy_from_slice(src);
        }
        Ok(tel)
    }

    fn process_block_staged(
        &mut self,
        channels: &mut [Vec<f64>],
        frames: usize,
        sidechain: Option<&[&[f64]]>,
    ) -> Result<CompressorTelemetry, EqDynamicsError> {
        let mut max_gr_db = 0.0_f64;
        let mut peak_detector_amp = 0.0_f64;

        for f in 0..frames {
            if self.config.link_channels {
                let mut sc_amp = 0.0_f64;
                let mut frame_sq = ScaledSqAccum::default();
                let sc_count = match sidechain {
                    Some(sc) => sc.len(),
                    None => self.channels,
                };
                for c in 0..sc_count {
                    let s = match sidechain {
                        Some(sc) => flush_denormal_unchecked(sc[c][f]),
                        None => flush_denormal_unchecked(channels[c][f]),
                    };
                    let a = s.abs();
                    if a > sc_amp {
                        sc_amp = a;
                    }
                    frame_sq.add_sample(s);
                }

                let det_level = match self.config.mode {
                    DetectionMode::Peak => sc_amp,
                    DetectionMode::Rms => {
                        let mean_power = frame_sq.mean_power(sc_count);
                        self.rms_power[0].ema_step(self.rms_coeff, mean_power)?
                    }
                };

                if det_level > peak_detector_amp {
                    peak_detector_amp = det_level;
                }

                let target_gr = soft_knee_gain_reduction_db(
                    det_level,
                    self.config.threshold_db,
                    self.config.ratio,
                    self.config.knee_db,
                )?;
                let coeff = if target_gr < self.gr_db[0] {
                    self.attack_coeff
                } else {
                    self.release_coeff
                };
                let gr = flush_denormal_unchecked(
                    coeff * self.gr_db[0] + (1.0 - coeff) * target_gr,
                )
                .min(0.0);
                self.gr_db[0] = gr;
                if gr < max_gr_db {
                    max_gr_db = gr;
                }

                let lin_gain = db_to_linear(gr)? * self.makeup_linear;
                if !lin_gain.is_finite() {
                    return Err(EqDynamicsError::NonFiniteOutput);
                }

                for (ch, slice) in channels.iter_mut().enumerate() {
                    let in_s = flush_denormal_unchecked(slice[f]);
                    let dry = self.push_pop_delay(ch, in_s);
                    let out = dry * lin_gain;
                    if !out.is_finite() {
                        return Err(EqDynamicsError::NonFiniteOutput);
                    }
                    slice[f] = flush_denormal_unchecked(out);
                }
            } else {
                for (ch, slice) in channels.iter_mut().enumerate() {
                    let in_s = flush_denormal_unchecked(slice[f]);
                    let sc_s = match sidechain {
                        Some(sc) => {
                            let idx = if sc.len() == 1 { 0 } else { ch };
                            flush_denormal_unchecked(sc[idx][f])
                        }
                        None => in_s,
                    };
                    let sc_abs = sc_s.abs();
                    let det_level = match self.config.mode {
                        DetectionMode::Peak => sc_abs,
                        DetectionMode::Rms => {
                            let mut frame_sq = ScaledSqAccum::default();
                            frame_sq.add_sample(sc_s);
                            let mean_power = frame_sq.mean_power(1);
                            self.rms_power[ch].ema_step(self.rms_coeff, mean_power)?
                        }
                    };

                    if det_level > peak_detector_amp {
                        peak_detector_amp = det_level;
                    }

                    let target_gr = soft_knee_gain_reduction_db(
                        det_level,
                        self.config.threshold_db,
                        self.config.ratio,
                        self.config.knee_db,
                    )?;
                    let coeff = if target_gr < self.gr_db[ch] {
                        self.attack_coeff
                    } else {
                        self.release_coeff
                    };
                    let gr = flush_denormal_unchecked(
                        coeff * self.gr_db[ch] + (1.0 - coeff) * target_gr,
                    )
                    .min(0.0);
                    self.gr_db[ch] = gr;
                    if gr < max_gr_db {
                        max_gr_db = gr;
                    }

                    let lin_gain = db_to_linear(gr)? * self.makeup_linear;
                    if !lin_gain.is_finite() {
                        return Err(EqDynamicsError::NonFiniteOutput);
                    }
                    let dry = self.push_pop_delay(ch, in_s);
                    let out = dry * lin_gain;
                    if !out.is_finite() {
                        return Err(EqDynamicsError::NonFiniteOutput);
                    }
                    slice[f] = flush_denormal_unchecked(out);
                }
            }

            if self.lookahead_frames > 0 {
                self.delay_pos = (self.delay_pos + 1) % self.lookahead_frames;
            }
        }

        Ok(CompressorTelemetry {
            max_gain_reduction_db: flush_denormal_unchecked(max_gr_db),
            peak_detector_db: linear_to_db_floored(peak_detector_amp, MIN_GAIN_DB)?,
        })
    }

    #[inline]
    fn push_pop_delay(&mut self, ch: usize, sample: f64) -> f64 {
        if self.lookahead_frames == 0 {
            sample
        } else {
            let line = &mut self.delay_lines[ch];
            let delayed = line[self.delay_pos];
            line[self.delay_pos] = sample;
            delayed
        }
    }
}

struct ValidatedCompressor {
    config: CompressorConfig,
    attack_coeff: f64,
    release_coeff: f64,
    rms_coeff: f64,
    makeup_linear: f64,
    lookahead_frames: usize,
}

fn validate_compressor_config(
    sample_rate_hz: f64,
    mut config: CompressorConfig,
) -> Result<ValidatedCompressor, EqDynamicsError> {
    config.threshold_db = validate_range(
        "threshold_db",
        config.threshold_db,
        MIN_THRESHOLD_DB,
        MAX_THRESHOLD_DB,
    )?;
    config.ratio = validate_positive_nonzero("ratio", config.ratio, MIN_RATIO, MAX_RATIO)?;
    config.knee_db = validate_range("knee_db", config.knee_db, MIN_KNEE_DB, MAX_KNEE_DB)?;
    config.attack_ms = validate_range("attack_ms", config.attack_ms, 0.0, MAX_ATTACK_MS)?;
    config.release_ms = validate_range("release_ms", config.release_ms, 0.0, MAX_RELEASE_MS)?;
    config.makeup_db = validate_range("makeup_db", config.makeup_db, MIN_MAKEUP_DB, MAX_MAKEUP_DB)?;
    config.lookahead_ms = validate_range(
        "lookahead_ms",
        config.lookahead_ms,
        0.0,
        MAX_LOOKAHEAD_MS,
    )?;
    config.rms_window_ms = validate_positive_nonzero(
        "rms_window_ms",
        config.rms_window_ms,
        MIN_RMS_WINDOW_MS,
        MAX_RMS_WINDOW_MS,
    )?;

    let lookahead_frames = ms_to_samples(
        "lookahead_ms",
        config.lookahead_ms,
        MAX_LOOKAHEAD_MS,
        sample_rate_hz,
    )?;
    let attack_coeff = time_constant_coeff(config.attack_ms, sample_rate_hz);
    let release_coeff = time_constant_coeff(config.release_ms, sample_rate_hz);
    let rms_coeff = time_constant_coeff(config.rms_window_ms, sample_rate_hz);
    let makeup_linear = db_to_linear(config.makeup_db)?;

    Ok(ValidatedCompressor {
        config,
        attack_coeff,
        release_coeff,
        rms_coeff,
        makeup_linear,
        lookahead_frames,
    })
}

/// C1-continuous soft-knee gain reduction computation (returns `<= 0.0` dB).
#[inline]
pub(crate) fn soft_knee_gain_reduction_db(
    level_linear: f64,
    threshold_db: f64,
    ratio: f64,
    knee_db: f64,
) -> Result<f64, EqDynamicsError> {
    if !level_linear.is_finite() {
        return Err(EqDynamicsError::NonFiniteOutput);
    }
    if level_linear <= 0.0 {
        return Ok(0.0);
    }
    let x_db = (20.0 * level_linear.log10()).max(-240.0);
    let diff = x_db - threshold_db;
    let inv_ratio_minus_one = (1.0 / ratio) - 1.0;

    let gr = if knee_db <= 0.0 {
        if diff > 0.0 {
            inv_ratio_minus_one * diff
        } else {
            0.0
        }
    } else {
        let half_knee = 0.5 * knee_db;
        if diff <= -half_knee {
            0.0
        } else if diff >= half_knee {
            inv_ratio_minus_one * diff
        } else {
            let d = diff + half_knee;
            inv_ratio_minus_one * (d * d) / (2.0 * knee_db)
        }
    };

    if !gr.is_finite() {
        return Err(EqDynamicsError::NonFiniteOutput);
    }
    Ok(flush_denormal_unchecked(gr.min(0.0)))
}
