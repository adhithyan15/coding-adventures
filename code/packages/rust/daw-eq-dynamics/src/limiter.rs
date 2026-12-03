//! Brickwall Lookahead True-Peak Limiter (`DAW05`).
//!
//! Enforces strict ceiling compliance across both exact samples and 4x polyphase
//! interpolated inter-sample peaks (`post.true_peak <= ceiling_linear + 1e-9`):
//!
//! 1. **Lookahead 4x True-Peak Detector**: Evaluates incoming 4-tap polyphase
//!    windows and maintains a bounded monotonic `VecDeque` sliding-window minimum
//!    of required gain over `lookahead_frames` (`lookahead_ms in [0.0, 50.0]`).
//! 2. **Envelope Follower**: Tracks downward immediately to stay `<= target_gain`
//!    and recovers exponentially according to `release_ms`.
//! 3. **Closed-Form Per-Frame Ceiling Enforcement**: Solves `|a + b * g| <= ceiling`
//!    across all 3 fractional polyphase rows and all boundary windows (`[h0, h1, h2, y]`,
//!    `[h1, h2, y, 0]`, `[h2, y, 0, 0]`, and block-start `[0, h2, y, 0]` /
//!    `[0, h1, h2, y]`), eliminating inter-sample overshoot escapes.

use std::collections::VecDeque;

use crate::error::{
    db_to_linear, eval_polyphase_window_saturating, flush_denormal_unchecked, ms_to_samples,
    time_constant_coeff, validate_channels, validate_mutable_audio_block, validate_range,
    validate_sample_rate, EqDynamicsError, MAX_CEILING_DB, MAX_CHANNELS, MAX_LOOKAHEAD_MS,
    MAX_RELEASE_MS, MIN_CEILING_DB, TRUE_PEAK_PHASES,
};

/// Configuration for [`LookaheadLimiter`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LookaheadLimiterConfig {
    /// Brickwall ceiling in dBFS (`[-60.0, 0.0]`, e.g. `-1.0` dBTP).
    pub ceiling_db: f64,
    /// Lookahead delay in milliseconds (`0.0..=50.0`).
    pub lookahead_ms: f64,
    /// Gain-recovery release time constant in milliseconds (`0.0..=10000.0`).
    pub release_ms: f64,
    /// Link gain reduction across channels (`true` preserves stereo image).
    pub link_channels: bool,
}

impl Default for LookaheadLimiterConfig {
    fn default() -> Self {
        Self {
            ceiling_db: -1.0,
            lookahead_ms: 5.0,
            release_ms: 50.0,
            link_channels: true,
        }
    }
}

/// Telemetry returned by [`LookaheadLimiter::process_block`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LimiterTelemetry {
    /// Maximum 4x true-peak amplitude observed on the input block.
    pub input_true_peak: f64,
    /// Maximum sample amplitude emitted at the output (`<= ceiling_linear`).
    pub output_peak: f64,
    /// Minimum linear gain applied during the block (`<= 1.0`).
    pub min_gain_applied: f64,
    /// Number of samples constrained below unity gain.
    pub limited_samples: usize,
}

/// Brickwall Lookahead True-Peak Limiter (`DAW05`).
#[derive(Debug, Clone, PartialEq)]
pub struct LookaheadLimiter {
    sample_rate_hz: f64,
    channels: usize,
    config: LookaheadLimiterConfig,
    ceiling_linear: f64,
    lookahead_frames: usize,
    release_coeff: f64,
    delay_lines: Vec<Vec<f64>>,
    delay_pos: usize,
    in_tp_hist: Vec<[f64; 3]>,
    out_tp_hist: Vec<[f64; 3]>,
    gain_windows: Vec<VecDeque<(u64, f64)>>,
    gain_envelopes: Vec<f64>,
    sample_counter: u64,
}

impl LookaheadLimiter {
    /// Construct a validated [`LookaheadLimiter`] for `channels` at `sample_rate_hz`.
    pub fn new(
        sample_rate_hz: f64,
        channels: usize,
        config: LookaheadLimiterConfig,
    ) -> Result<Self, EqDynamicsError> {
        let sr = validate_sample_rate(sample_rate_hz)?;
        let ch = validate_channels(channels)?;
        let validated = validate_limiter_config(sr, config)?;

        let delay_lines = if validated.lookahead_frames > 0 {
            vec![vec![0.0; validated.lookahead_frames]; ch]
        } else {
            Vec::new()
        };
        let window_slots = if validated.config.link_channels { 1 } else { ch };
        let cap = validated.lookahead_frames.saturating_add(1);
        let gain_windows = (0..window_slots)
            .map(|_| VecDeque::with_capacity(cap))
            .collect();

        Ok(Self {
            sample_rate_hz: sr,
            channels: ch,
            config: validated.config,
            ceiling_linear: validated.ceiling_linear,
            lookahead_frames: validated.lookahead_frames,
            release_coeff: validated.release_coeff,
            delay_lines,
            delay_pos: 0,
            in_tp_hist: vec![[0.0; 3]; ch],
            out_tp_hist: vec![[0.0; 3]; ch],
            gain_windows,
            gain_envelopes: vec![1.0; window_slots],
            sample_counter: 0,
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

    /// Linear ceiling amplitude (`10^(ceiling_db / 20)` in `(0.0, 1.0]`).
    #[inline]
    pub fn ceiling_linear(&self) -> f64 {
        self.ceiling_linear
    }

    /// Lookahead delay in sample frames.
    #[inline]
    pub fn lookahead_frames(&self) -> usize {
        self.lookahead_frames
    }

    /// Current validated configuration.
    #[inline]
    pub fn config(&self) -> LookaheadLimiterConfig {
        self.config
    }

    /// Reset delay lines, history taps, and gain envelopes without reallocating.
    pub fn reset(&mut self) {
        for line in &mut self.delay_lines {
            line.fill(0.0);
        }
        self.delay_pos = 0;
        self.in_tp_hist.fill([0.0; 3]);
        self.out_tp_hist.fill([0.0; 3]);
        for w in &mut self.gain_windows {
            w.clear();
        }
        self.gain_envelopes.fill(1.0);
        self.sample_counter = 0;
    }

    /// Process `channels` in-place through the brickwall true-peak limiter.
    ///
    /// Transactional on error: validates channel count, equal frame lengths
    /// (`<= MAX_BLOCK_FRAMES`), and finiteness of every sample, committing state
    /// and outputs only after all frames succeed.
    pub fn process_block(
        &mut self,
        channels: &mut [&mut [f64]],
    ) -> Result<LimiterTelemetry, EqDynamicsError> {
        let frames = validate_mutable_audio_block(self.channels, channels)?;
        let mut trial = self.clone();
        let mut staged_out: Vec<Vec<f64>> = channels.iter().map(|c| c.to_vec()).collect();
        let tel = trial.process_block_staged(&mut staged_out, frames);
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
    ) -> LimiterTelemetry {
        let mut input_true_peak = 0.0_f64;
        let mut output_peak = 0.0_f64;
        let mut min_gain_applied = 1.0_f64;
        let mut limited_samples = 0_usize;
        let ceiling = self.ceiling_linear;
        let num_ch = self.channels;

        let mut f = 0_usize;
        while f < frames {
            let mut ch_tp = [0.0_f64; MAX_CHANNELS];
            let mut frame_tp = 0.0_f64;

            for (ch, hist) in self.in_tp_hist.iter_mut().enumerate().take(num_ch) {
                let s = flush_denormal_unchecked(channels[ch][f]);
                let [h0, h1, h2] = *hist;
                let mut tp = s.abs();
                tp = tp.max(eval_polyphase_window_saturating([h0, h1, h2, s]));
                tp = tp.max(eval_polyphase_window_saturating([h1, h2, s, 0.0]));
                if f == 1 {
                    tp = tp.max(eval_polyphase_window_saturating([0.0, h2, s, 0.0]));
                } else if f == 2 {
                    tp = tp.max(eval_polyphase_window_saturating([0.0, h1, h2, s]));
                }
                *hist = [h1, h2, s];
                ch_tp[ch] = tp;
                if tp > frame_tp {
                    frame_tp = tp;
                }
            }

            if frame_tp > input_true_peak {
                input_true_peak = frame_tp;
            }

            // Pull delayed samples and push new samples into delay line.
            let mut out_samples = [0.0_f64; MAX_CHANNELS];
            for (ch, out_slot) in out_samples.iter_mut().enumerate().take(num_ch) {
                let in_s = flush_denormal_unchecked(channels[ch][f]);
                *out_slot = if self.lookahead_frames > 0 {
                    let line = &mut self.delay_lines[ch];
                    let delayed = line[self.delay_pos];
                    line[self.delay_pos] = in_s;
                    delayed
                } else {
                    in_s
                };
            }

            if self.config.link_channels {
                let req_gain = if frame_tp > ceiling {
                    (ceiling / frame_tp).clamp(0.0, 1.0)
                } else {
                    1.0
                };
                let target_gain = push_sliding_min(
                    &mut self.gain_windows[0],
                    self.sample_counter,
                    self.lookahead_frames,
                    req_gain,
                );
                let env = update_limiter_envelope(
                    &mut self.gain_envelopes[0],
                    target_gain,
                    self.release_coeff,
                );

                let mut g_frame = env;
                for (ch, &u) in out_samples.iter().enumerate().take(num_ch) {
                    g_frame = g_frame.min(closed_form_channel_gain(
                        u,
                        self.out_tp_hist[ch],
                        ceiling,
                        f,
                        g_frame,
                    ));
                }
                g_frame = g_frame.clamp(0.0, 1.0);
                if g_frame < min_gain_applied {
                    min_gain_applied = g_frame;
                }

                for (ch, &u) in out_samples.iter().enumerate().take(num_ch) {
                    if g_frame < 1.0 && u.abs() > 0.0 {
                        limited_samples += 1;
                    }
                    let scaled = (u * g_frame).clamp(-ceiling, ceiling);
                    let clean = flush_denormal_unchecked(scaled);
                    channels[ch][f] = clean;
                    let [_, h1, h2] = self.out_tp_hist[ch];
                    self.out_tp_hist[ch] = [h1, h2, clean];
                    let a = clean.abs();
                    if a > output_peak {
                        output_peak = a;
                    }
                }
            } else {
                for (ch, &u) in out_samples.iter().enumerate().take(num_ch) {
                    let req_gain = if ch_tp[ch] > ceiling {
                        (ceiling / ch_tp[ch]).clamp(0.0, 1.0)
                    } else {
                        1.0
                    };
                    let target_gain = push_sliding_min(
                        &mut self.gain_windows[ch],
                        self.sample_counter,
                        self.lookahead_frames,
                        req_gain,
                    );
                    let env = update_limiter_envelope(
                        &mut self.gain_envelopes[ch],
                        target_gain,
                        self.release_coeff,
                    );
                    let g_ch = closed_form_channel_gain(
                        u,
                        self.out_tp_hist[ch],
                        ceiling,
                        f,
                        env,
                    )
                    .clamp(0.0, 1.0);
                    if g_ch < min_gain_applied {
                        min_gain_applied = g_ch;
                    }
                    if g_ch < 1.0 && u.abs() > 0.0 {
                        limited_samples += 1;
                    }
                    let scaled = (u * g_ch).clamp(-ceiling, ceiling);
                    let clean = flush_denormal_unchecked(scaled);
                    channels[ch][f] = clean;
                    let [_, h1, h2] = self.out_tp_hist[ch];
                    self.out_tp_hist[ch] = [h1, h2, clean];
                    let a = clean.abs();
                    if a > output_peak {
                        output_peak = a;
                    }
                }
            }

            if self.lookahead_frames > 0 {
                self.delay_pos = (self.delay_pos + 1) % self.lookahead_frames;
            }
            self.sample_counter = self.sample_counter.saturating_add(1);
            f += 1;
        }

        LimiterTelemetry {
            input_true_peak: flush_denormal_unchecked(input_true_peak),
            output_peak: flush_denormal_unchecked(output_peak),
            min_gain_applied: flush_denormal_unchecked(min_gain_applied),
            limited_samples,
        }
    }
}

struct ValidatedLimiter {
    config: LookaheadLimiterConfig,
    ceiling_linear: f64,
    lookahead_frames: usize,
    release_coeff: f64,
}

fn validate_limiter_config(
    sample_rate_hz: f64,
    mut config: LookaheadLimiterConfig,
) -> Result<ValidatedLimiter, EqDynamicsError> {
    config.ceiling_db = validate_range(
        "ceiling_db",
        config.ceiling_db,
        MIN_CEILING_DB,
        MAX_CEILING_DB,
    )?;
    config.lookahead_ms = validate_range(
        "lookahead_ms",
        config.lookahead_ms,
        0.0,
        MAX_LOOKAHEAD_MS,
    )?;
    config.release_ms = validate_range("release_ms", config.release_ms, 0.0, MAX_RELEASE_MS)?;

    let ceiling_linear = db_to_linear(config.ceiling_db)?;
    if !(0.0 < ceiling_linear && ceiling_linear <= 1.0) {
        return Err(EqDynamicsError::OutOfRange {
            field: "ceiling_db",
            detail: format!("linear ceiling {ceiling_linear} out of (0.0, 1.0]"),
        });
    }
    let lookahead_frames = ms_to_samples(
        "lookahead_ms",
        config.lookahead_ms,
        MAX_LOOKAHEAD_MS,
        sample_rate_hz,
    )?;
    let release_coeff = time_constant_coeff(config.release_ms, sample_rate_hz);

    Ok(ValidatedLimiter {
        config,
        ceiling_linear,
        lookahead_frames,
        release_coeff,
    })
}

#[inline]
fn push_sliding_min(
    window: &mut VecDeque<(u64, f64)>,
    sample_idx: u64,
    lookahead_frames: usize,
    req_gain: f64,
) -> f64 {
    if lookahead_frames == 0 {
        return req_gain;
    }
    while let Some(&(_, back_g)) = window.back() {
        if back_g >= req_gain {
            window.pop_back();
        } else {
            break;
        }
    }
    window.push_back((sample_idx, req_gain));
    let start = sample_idx.saturating_sub(lookahead_frames as u64);
    while let Some(&(front_idx, _)) = window.front() {
        if front_idx < start {
            window.pop_front();
        } else {
            break;
        }
    }
    window.front().map_or(1.0, |&(_, g)| g)
}

#[inline]
fn update_limiter_envelope(envelope: &mut f64, target_gain: f64, release_coeff: f64) -> f64 {
    if target_gain <= *envelope {
        // Immediate attack clamping ensures envelope never exceeds lookahead minimum.
        *envelope = target_gain;
    } else {
        *envelope = (target_gain + release_coeff * (*envelope - target_gain)).min(1.0);
    }
    *envelope = envelope.clamp(0.0, 1.0);
    *envelope
}

/// Closed-form maximum gain `g in [0.0, initial_gain]` guaranteeing `|u * g| <= ceiling`
/// and every active 4x polyphase FIR tap remains `<= ceiling`.
#[inline]
fn closed_form_channel_gain(
    u: f64,
    out_hist: [f64; 3],
    ceiling: f64,
    frame_idx: usize,
    initial_gain: f64,
) -> f64 {
    let abs_u = u.abs();
    if abs_u == 0.0 {
        return initial_gain;
    }
    let mut g = initial_gain.min((ceiling / abs_u).clamp(0.0, 1.0));
    let [h0, h1, h2] = out_hist;
    for coeffs in &TRUE_PEAK_PHASES {
        // [h0, h1, h2, y]
        g = g.min(constrain_true_peak_gain(
            coeffs[0] * h0 + coeffs[1] * h1 + coeffs[2] * h2,
            coeffs[3] * u,
            ceiling,
        ));
        // [h1, h2, y, 0.0]
        g = g.min(constrain_true_peak_gain(
            coeffs[0] * h1 + coeffs[1] * h2,
            coeffs[2] * u,
            ceiling,
        ));
        // [h2, y, 0.0, 0.0]
        g = g.min(constrain_true_peak_gain(
            coeffs[0] * h2,
            coeffs[1] * u,
            ceiling,
        ));
        if frame_idx == 1 {
            // [0.0, h2, y, 0.0]
            g = g.min(constrain_true_peak_gain(
                coeffs[1] * h2,
                coeffs[2] * u,
                ceiling,
            ));
        } else if frame_idx == 2 {
            // [0.0, h1, h2, y]
            g = g.min(constrain_true_peak_gain(
                coeffs[1] * h1 + coeffs[2] * h2,
                coeffs[3] * u,
                ceiling,
            ));
        }
    }
    g.clamp(0.0, 1.0)
}

/// Closed-form maximum `g in [0.0, 1.0]` such that `|a + b * g| <= ceiling`.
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
