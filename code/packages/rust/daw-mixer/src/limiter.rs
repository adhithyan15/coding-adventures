//! Metering (Sample Peak, RMS, 4x True-Peak) and brickwall True-Peak [`SafetyLimiter`] (`DAW02`).
//!
//! ## 4x Oversampled Polyphase True-Peak Estimator
//!
//! Between consecutive samples `[s[-1], s[0], s[1], s[2]]`, four polyphase FIR
//! taps evaluate fractional offsets `0.00`, `0.25`, `0.50`, `0.75`:
//!
//! - Phase `0` (`0.00`): `[ 0.0,        1.0,       0.0,       0.0       ]` (exact input sample)
//! - Phase `1` (`0.25`): `[-0.0703125,  0.8671875, 0.2265625,-0.0234375]`
//! - Phase `2` (`0.50`): `[-0.0625,     0.5625,    0.5625,   -0.0625   ]`
//! - Phase `3` (`0.75`): `[-0.0234375,  0.2265625, 0.8671875,-0.0703125]`
//!
//! Because Phase 0 is the exact identity sample, `true_peak >= sample_peak` is
//! guaranteed for every signal, while inter-sample overshoots (such as `+0.9, +0.9`
//! yielding `+1.0125` at phase 2) are detected before DAC / `i16` / `f32` conversion.

use std::collections::VecDeque;

use crate::block::AudioBlock;
use crate::error::{
    flush_denormal_unchecked, validate_channels, validate_finite, validate_sample_rate,
    MixerError, MAX_CHANNELS, MAX_LOOKAHEAD_SECONDS, MAX_RELEASE_SECONDS, MIN_GAIN_DB,
    MIN_RELEASE_SECONDS,
};

const TRUE_PEAK_PHASES: [[f64; 4]; 3] = [
    [-0.0703125, 0.8671875, 0.2265625, -0.0234375],
    [-0.0625, 0.5625, 0.5625, -0.0625],
    [-0.0234375, 0.2265625, 0.8671875, -0.0703125],
];

/// Aggregate level measurements for an [`AudioBlock`] or channel slice.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MeterSnapshot {
    /// Maximum absolute sample amplitude across all channels.
    pub sample_peak: f64,
    /// Root-mean-square amplitude across all samples in the block.
    pub rms: f64,
    /// Maximum 4x oversampled true-peak amplitude (`>= sample_peak`).
    pub true_peak: f64,
    /// Sample peak expressed in dBFS (floored at `MIN_GAIN_DB = -144.0`).
    pub sample_peak_dbfs: f64,
    /// True peak expressed in dBFS (floored at `MIN_GAIN_DB = -144.0`).
    pub true_peak_dbfs: f64,
}

/// Telemetry returned by [`SafetyLimiter::process_block`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LimiterTelemetry {
    /// Peak amplitude observed at the input before limiting.
    pub input_true_peak: f64,
    /// Peak amplitude emitted at the output after limiting (`<= ceiling_linear`).
    pub output_peak: f64,
    /// Minimum linear gain applied during the block (`<= 1.0`).
    pub min_gain_applied: f64,
    /// Number of samples whose instantaneous amplitude required brickwall clamping.
    pub clamped_samples: usize,
}

/// Stateless/per-block Peak, RMS, and 4x True-Peak meter (`DAW02`).
#[derive(Debug, Clone, Copy, Default)]
pub struct MeterDetector;

impl MeterDetector {
    /// Measure sample peak, overflow-safe RMS, and 4x polyphase true-peak of an [`AudioBlock`].
    pub fn measure_block(block: &AudioBlock) -> Result<MeterSnapshot, MixerError> {
        let samples = block.samples();
        for &s in samples {
            let _ = validate_finite("sample", s)?;
        }

        let mut sample_peak = 0.0_f64;
        for &s in samples {
            let a = s.abs();
            if a > sample_peak {
                sample_peak = a;
            }
        }
        sample_peak = flush_denormal_unchecked(sample_peak);

        // Overflow-safe RMS: normalize by `sample_peak` when non-zero so `x * x` never overflows.
        let rms = if sample_peak == 0.0 {
            0.0
        } else {
            let mut sum_sq = 0.0_f64;
            for &s in samples {
                let norm = s / sample_peak;
                sum_sq += norm * norm;
            }
            let mean_sq = sum_sq / (samples.len() as f64);
            let val = sample_peak * mean_sq.sqrt();
            if !val.is_finite() {
                return Err(MixerError::NonFiniteOutput);
            }
            flush_denormal_unchecked(val)
        };

        let mut true_peak = sample_peak;
        for ch in 0..block.channels() {
            let ch_slice = block.channel(ch)?;
            let ch_tp = measure_channel_true_peak(ch_slice, sample_peak)?;
            if ch_tp > true_peak {
                true_peak = ch_tp;
            }
        }
        true_peak = flush_denormal_unchecked(true_peak);

        Ok(MeterSnapshot {
            sample_peak,
            rms,
            true_peak,
            sample_peak_dbfs: amplitude_to_dbfs_floored(sample_peak)?,
            true_peak_dbfs: amplitude_to_dbfs_floored(true_peak)?,
        })
    }
}

fn amplitude_to_dbfs_floored(amp: f64) -> Result<f64, MixerError> {
    if !amp.is_finite() {
        return Err(MixerError::NonFiniteOutput);
    }
    if amp <= 0.0 {
        return Ok(MIN_GAIN_DB);
    }
    let db = 20.0 * amp.log10();
    if !db.is_finite() {
        return Err(MixerError::NonFiniteOutput);
    }
    Ok(flush_denormal_unchecked(db.max(MIN_GAIN_DB)))
}

fn measure_channel_true_peak(slice: &[f64], scale_hint: f64) -> Result<f64, MixerError> {
    let mut peak = 0.0_f64;
    let n = slice.len();
    for &s in slice {
        let a = s.abs();
        if a > peak {
            peak = a;
        }
    }
    if n < 2 || peak == 0.0 {
        return Ok(peak);
    }

    // Scale down when values are huge (`> 1e150`) to prevent intermediate overflow.
    let scale = if scale_hint > 1.0e150 { scale_hint } else { 1.0 };

    for i in 0..n {
        let s0 = if i == 0 { 0.0 } else { slice[i - 1] / scale };
        let s1 = slice[i] / scale;
        let s2 = if i + 1 < n { slice[i + 1] / scale } else { 0.0 };
        let s3 = if i + 2 < n { slice[i + 2] / scale } else { 0.0 };

        for coeffs in &TRUE_PEAK_PHASES {
            let interp = (coeffs[0] * s0 + coeffs[1] * s1 + coeffs[2] * s2 + coeffs[3] * s3) * scale;
            if !interp.is_finite() {
                return Err(MixerError::NonFiniteOutput);
            }
            let a = interp.abs();
            if a > peak {
                peak = a;
            }
        }
    }
    Ok(peak)
}

/// Configuration for [`SafetyLimiter`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SafetyLimiterConfig {
    /// Linear ceiling amplitude in `(0.0, 1.0]` (e.g. `0.89125` ≈ `-1.0 dBTP`, `1.0` = `0.0 dBFS`).
    pub ceiling_linear: f64,
    /// Lookahead delay in seconds (`0.0` = instantaneous brickwall, up to `MAX_LOOKAHEAD_SECONDS = 0.02`).
    pub lookahead_seconds: f64,
    /// Gain-recovery release time constant in seconds (`[MIN_RELEASE_SECONDS, MAX_RELEASE_SECONDS]`).
    pub release_seconds: f64,
}

impl Default for SafetyLimiterConfig {
    fn default() -> Self {
        Self {
            ceiling_linear: 1.0,
            lookahead_seconds: 0.002,
            release_seconds: 0.05,
        }
    }
}

/// Brickwall True-Peak safety limiter with optional lookahead and FTZ hygiene (`DAW02`).
#[derive(Debug, Clone, PartialEq)]
pub struct SafetyLimiter {
    channels: usize,
    sample_rate_hz: f64,
    ceiling_linear: f64,
    lookahead_frames: usize,
    release_coeff: f64,
    attack_coeff: f64,
    delay_lines: Vec<Vec<f64>>,
    delay_pos: usize,
    /// Per-channel 3-sample sliding input history for streaming 4x true-peak detection.
    tp_hist: Vec<[f64; 3]>,
    /// Per-channel 3-sample sliding emitted output history for closed-form true-peak clamping.
    out_tp_hist: Vec<[f64; 3]>,
    /// Monotonic sliding-window minimum of required gain over the lookahead ring.
    gain_window: VecDeque<(u64, f64)>,
    sample_counter: u64,
    gain_envelope: f64,
}

impl SafetyLimiter {
    /// Construct a validated [`SafetyLimiter`] for `channels` at `sample_rate_hz`.
    pub fn new(
        channels: usize,
        sample_rate_hz: f64,
        config: SafetyLimiterConfig,
    ) -> Result<Self, MixerError> {
        let ch = validate_channels(channels)?;
        let sr = validate_sample_rate(sample_rate_hz)?;

        let ceiling = validate_finite("ceiling_linear", config.ceiling_linear)?;
        if !(0.0 < ceiling && ceiling <= 1.0) {
            return Err(MixerError::OutOfRange {
                field: "ceiling_linear",
                detail: format!("{ceiling} not in (0.0, 1.0]"),
            });
        }

        let lookahead = validate_finite("lookahead_seconds", config.lookahead_seconds)?;
        if !(0.0..=MAX_LOOKAHEAD_SECONDS).contains(&lookahead) {
            return Err(MixerError::OutOfRange {
                field: "lookahead_seconds",
                detail: format!("{lookahead} not in [0.0, {MAX_LOOKAHEAD_SECONDS}]"),
            });
        }

        let release = validate_finite("release_seconds", config.release_seconds)?;
        if !(MIN_RELEASE_SECONDS..=MAX_RELEASE_SECONDS).contains(&release) {
            return Err(MixerError::OutOfRange {
                field: "release_seconds",
                detail: format!("{release} not in [{MIN_RELEASE_SECONDS}, {MAX_RELEASE_SECONDS}]"),
            });
        }

        let lookahead_frames = (lookahead * sr).round() as usize;
        let delay_lines = if lookahead_frames > 0 {
            vec![vec![0.0; lookahead_frames]; ch]
        } else {
            Vec::new()
        };

        let release_coeff = (-1.0 / (release * sr)).exp();
        let attack_coeff = if lookahead_frames > 0 {
            (-3.0 / (lookahead_frames as f64)).exp()
        } else {
            0.0
        };

        Ok(Self {
            channels: ch,
            sample_rate_hz: sr,
            ceiling_linear: ceiling,
            lookahead_frames,
            release_coeff,
            attack_coeff,
            delay_lines,
            delay_pos: 0,
            tp_hist: vec![[0.0; 3]; ch],
            out_tp_hist: vec![[0.0; 3]; ch],
            gain_window: VecDeque::with_capacity(lookahead_frames.saturating_add(1)),
            sample_counter: 0,
            gain_envelope: 1.0,
        })
    }

    /// Configured channel count.
    #[inline]
    pub fn channels(&self) -> usize {
        self.channels
    }

    /// Configured sample rate in Hertz.
    #[inline]
    pub fn sample_rate_hz(&self) -> f64 {
        self.sample_rate_hz
    }

    /// Linear brickwall ceiling in `(0.0, 1.0]`.
    #[inline]
    pub fn ceiling_linear(&self) -> f64 {
        self.ceiling_linear
    }

    /// Lookahead delay in frames (`0` for instantaneous limiting).
    #[inline]
    pub fn lookahead_frames(&self) -> usize {
        self.lookahead_frames
    }

    /// Reset internal lookahead delay lines and gain envelope without reallocating.
    pub fn reset(&mut self) {
        for line in &mut self.delay_lines {
            line.fill(0.0);
        }
        self.delay_pos = 0;
        self.tp_hist.fill([0.0; 3]);
        self.out_tp_hist.fill([0.0; 3]);
        self.gain_window.clear();
        self.sample_counter = 0;
        self.gain_envelope = 1.0;
    }

    /// Process `block` in-place through the brickwall limiter.
    ///
    /// - Atomic on errors: validates channel count, sample rate, and finiteness of
    ///   all samples before mutating `self` or `block`.
    /// - Strictly guarantees every emitted sample satisfies `|s| <= ceiling_linear`
    ///   with subnormals and `-0.0` flushed to `+0.0`.
    pub fn process_block(&mut self, block: &mut AudioBlock) -> Result<LimiterTelemetry, MixerError> {
        if block.channels() != self.channels {
            return Err(MixerError::DimensionMismatch {
                expected: format!("{} channels", self.channels),
                actual: format!("{} channels", block.channels()),
            });
        }
        if (block.sample_rate_hz() - self.sample_rate_hz).abs() > f64::EPSILON {
            return Err(MixerError::DimensionMismatch {
                expected: format!("{} Hz", self.sample_rate_hz),
                actual: format!("{} Hz", block.sample_rate_hz()),
            });
        }
        for &s in block.samples() {
            let _ = validate_finite("sample", s)?;
        }

        let frames = block.frames();
        let channels = self.channels;
        let mut input_true_peak = 0.0_f64;
        let mut output_peak = 0.0_f64;
        let mut min_gain_applied = 1.0_f64;
        let mut clamped_samples = 0_usize;

        for f in 0..frames {
            let mut frame_tp = 0.0_f64;

            for (ch, hist) in self.tp_hist.iter_mut().enumerate().take(channels) {
                let s = flush_denormal_unchecked(block.channel(ch)?[f]);
                let abs_s = s.abs();
                if abs_s > frame_tp {
                    frame_tp = abs_s;
                }
                // Evaluate streaming 4-tap polyphase FIR windows including zero-future
                // and block-start boundary taps so inter-sample overshoots are detected
                // without a 1-sample lag.
                let [h0, h1, h2] = *hist;
                frame_tp = frame_tp.max(eval_polyphase_window([h0, h1, h2, s]));
                frame_tp = frame_tp.max(eval_polyphase_window([h1, h2, s, 0.0]));
                if f == 1 {
                    frame_tp = frame_tp.max(eval_polyphase_window([0.0, h2, s, 0.0]));
                } else if f == 2 {
                    frame_tp = frame_tp.max(eval_polyphase_window([0.0, h1, h2, s]));
                }
                *hist = [h1, h2, s];
            }

            if frame_tp > input_true_peak {
                input_true_peak = frame_tp;
            }

            let req_gain = if frame_tp > self.ceiling_linear {
                (self.ceiling_linear / frame_tp).clamp(0.0, 1.0)
            } else {
                1.0
            };

            let target_gain = if self.lookahead_frames > 0 {
                let idx = self.sample_counter;
                while let Some(&(_, back_g)) = self.gain_window.back() {
                    if back_g >= req_gain {
                        self.gain_window.pop_back();
                    } else {
                        break;
                    }
                }
                self.gain_window.push_back((idx, req_gain));
                let window_start = idx.saturating_sub(self.lookahead_frames as u64);
                while let Some(&(front_idx, _)) = self.gain_window.front() {
                    if front_idx < window_start {
                        self.gain_window.pop_front();
                    } else {
                        break;
                    }
                }
                self.gain_window
                    .front()
                    .map(|&(_, g)| g)
                    .unwrap_or(1.0)
            } else {
                req_gain
            };

            if target_gain < self.gain_envelope {
                if self.lookahead_frames == 0 {
                    self.gain_envelope = target_gain;
                } else {
                    self.gain_envelope =
                        target_gain + self.attack_coeff * (self.gain_envelope - target_gain);
                }
            } else {
                self.gain_envelope =
                    1.0 - self.release_coeff * (1.0 - self.gain_envelope);
            }
            self.gain_envelope = self.gain_envelope.clamp(0.0, 1.0);

            // Extract delayed/current samples for all channels in this frame.
            let mut out_samples = [0.0_f64; MAX_CHANNELS];
            for (ch, out_slot) in out_samples.iter_mut().enumerate().take(channels) {
                let ch_slice = block.channel_mut(ch)?;
                let in_s = flush_denormal_unchecked(ch_slice[f]);
                *out_slot = if self.lookahead_frames > 0 {
                    let line = &mut self.delay_lines[ch];
                    let delayed = line[self.delay_pos];
                    line[self.delay_pos] = in_s;
                    delayed
                } else {
                    in_s
                };
            }

            // Compute closed-form channel-linked frame gain `g <= self.gain_envelope`
            // guaranteeing both `|y| <= ceiling_linear` and all 4x polyphase true-peak
            // taps across `[h0, h1, h2, y]`, `[h1, h2, y, 0.0]`, `[h2, y, 0.0, 0.0]`,
            // and block-start `[0.0, h2, y, 0.0]` (`f == 1`) / `[0.0, h1, h2, y]` (`f == 2`)
            // remain `<= ceiling_linear`.
            let mut g_frame = self.gain_envelope;
            let ceiling = self.ceiling_linear;
            for (ch, &u) in out_samples.iter().enumerate().take(channels) {
                let abs_u = u.abs();
                if abs_u > 0.0 {
                    g_frame = g_frame.min((ceiling / abs_u).clamp(0.0, 1.0));
                    let [h0, h1, h2] = self.out_tp_hist[ch];
                    for coeffs in &TRUE_PEAK_PHASES {
                        // [h0, h1, h2, y]
                        g_frame = g_frame.min(constrain_true_peak_gain(
                            coeffs[0] * h0 + coeffs[1] * h1 + coeffs[2] * h2,
                            coeffs[3] * u,
                            ceiling,
                        ));
                        // [h1, h2, y, 0.0]
                        g_frame = g_frame.min(constrain_true_peak_gain(
                            coeffs[0] * h1 + coeffs[1] * h2,
                            coeffs[2] * u,
                            ceiling,
                        ));
                        // [h2, y, 0.0, 0.0]
                        g_frame = g_frame.min(constrain_true_peak_gain(
                            coeffs[0] * h2,
                            coeffs[1] * u,
                            ceiling,
                        ));
                        if f == 1 {
                            // [0.0, h2, y, 0.0]
                            g_frame = g_frame.min(constrain_true_peak_gain(
                                coeffs[1] * h2,
                                coeffs[2] * u,
                                ceiling,
                            ));
                        } else if f == 2 {
                            // [0.0, h1, h2, y]
                            g_frame = g_frame.min(constrain_true_peak_gain(
                                coeffs[1] * h1 + coeffs[2] * h2,
                                coeffs[3] * u,
                                ceiling,
                            ));
                        }
                    }
                }
            }
            g_frame = g_frame.clamp(0.0, 1.0);
            if g_frame < min_gain_applied {
                min_gain_applied = g_frame;
            }
            let was_clamped = g_frame < self.gain_envelope;

            for (ch, &u) in out_samples.iter().enumerate().take(channels) {
                if was_clamped {
                    clamped_samples += 1;
                }
                let scaled = (u * g_frame).clamp(-ceiling, ceiling);
                let clean = flush_denormal_unchecked(scaled);
                block.channel_mut(ch)?[f] = clean;
                let [_, h1, h2] = self.out_tp_hist[ch];
                self.out_tp_hist[ch] = [h1, h2, clean];
                let a = clean.abs();
                if a > output_peak {
                    output_peak = a;
                }
            }

            if self.lookahead_frames > 0 {
                self.delay_pos = (self.delay_pos + 1) % self.lookahead_frames;
            }
            self.sample_counter = self.sample_counter.saturating_add(1);
        }

        Ok(LimiterTelemetry {
            input_true_peak: flush_denormal_unchecked(input_true_peak),
            output_peak: flush_denormal_unchecked(output_peak),
            min_gain_applied: flush_denormal_unchecked(min_gain_applied),
            clamped_samples,
        })
    }
}

#[inline]
fn eval_polyphase_window(w: [f64; 4]) -> f64 {
    let scale = w[0]
        .abs()
        .max(w[1].abs())
        .max(w[2].abs())
        .max(w[3].abs());
    if scale == 0.0 {
        return 0.0;
    }
    let denom = if scale > 1.0e150 { scale } else { 1.0 };
    let x0 = w[0] / denom;
    let x1 = w[1] / denom;
    let x2 = w[2] / denom;
    let x3 = w[3] / denom;
    let mut peak = 0.0_f64;
    for coeffs in &TRUE_PEAK_PHASES {
        let interp = (coeffs[0] * x0 + coeffs[1] * x1 + coeffs[2] * x2 + coeffs[3] * x3) * denom;
        if interp.is_finite() {
            let ia = interp.abs();
            if ia > peak {
                peak = ia;
            }
        }
    }
    peak
}

/// Closed-form maximum gain `g ∈ [0.0, 1.0]` satisfying `|a + b * g| <= ceiling`.
#[inline]
fn constrain_true_peak_gain(a: f64, b: f64, ceiling: f64) -> f64 {
    if b == 0.0 {
        return 1.0;
    }
    if a.abs() > ceiling {
        return 0.0;
    }
    let raw = if b > 0.0 {
        (ceiling - a) / b
    } else {
        (-ceiling - a) / b
    };
    if raw.is_finite() {
        raw.clamp(0.0, 1.0)
    } else {
        1.0
    }
}
