//! Modulated Stereo & Ping-Pong Tape Delay (`TapeDelay`, `DelayMode`).
//!
//! Implements 4-point cubic Hermite fractional delay interpolation up to
//! [`MAX_DELAY_SECONDS`] (`10.0 s`), bounded feedback (`|g| <= 0.995`) with
//! proved passive energy decay, optional LFO wow/flutter delay modulation,
//! 1-pole tape damping lowpass, soft `tanh` tape saturation, and FTZ denormal
//! flushing.

use crate::error::{
    advance_phase, convex_mix, finalize_energy_sq, flush_denormal, lowpass_pole,
    seconds_to_samples_checked, validate_block_mutable, validate_channels, validate_feedback,
    validate_nyquist_freq, validate_range, validate_sample_rate, RingDelayLine, StagedDelayView,
    TimeFxError, MAX_DELAY_SECONDS, MAX_DRIVE, MAX_LFO_RATE_HZ, MAX_MOD_DEPTH_MS,
};

/// Stereo routing topology for [`TapeDelay`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DelayMode {
    /// Independent per-channel feedback loops.
    Stereo,
    /// Cross-channel feedback (`c` feeds from `(c + 1) % channels`; L <-> R in stereo).
    PingPong,
}

/// Configuration for [`TapeDelay`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TapeDelayConfig {
    /// Delay routing topology (`Stereo` or `PingPong`).
    pub mode: DelayMode,
    /// Primary delay time in seconds (`0.0..=MAX_DELAY_SECONDS`).
    pub delay_seconds: f64,
    /// Optional separate right/odd-channel delay time in seconds (`0.0..=MAX_DELAY_SECONDS`).
    pub right_delay_seconds: Option<f64>,
    /// Feedback gain `g` in `[-MAX_FEEDBACK, MAX_FEEDBACK]` (`|g| <= 0.995`).
    pub feedback: f64,
    /// Optional 1-pole lowpass cutoff in Hz (`< 0.495 * sample_rate_hz`); `None` uses a safe default.
    pub damping_hz: Option<f64>,
    /// Wow/flutter LFO rate in Hz (`0.0..=MAX_LFO_RATE_HZ`).
    pub wow_flutter_rate_hz: f64,
    /// Wow/flutter modulation depth in milliseconds (`0.0..=MAX_MOD_DEPTH_MS`).
    pub wow_flutter_depth_ms: f64,
    /// Tape soft-saturation drive (`0.0..=MAX_DRIVE`, `0.0` bypasses `tanh` shaping).
    pub saturation_drive: f64,
    /// Dry/wet mix in `[0.0, 1.0]`.
    pub mix: f64,
}

impl Default for TapeDelayConfig {
    fn default() -> Self {
        Self {
            mode: DelayMode::Stereo,
            delay_seconds: 0.25,
            right_delay_seconds: None,
            feedback: 0.4,
            damping_hz: None,
            wow_flutter_rate_hz: 0.5,
            wow_flutter_depth_ms: 0.5,
            saturation_drive: 1.0,
            mix: 0.35,
        }
    }
}

/// Modulated Stereo & Ping-Pong Tape Delay processor (`DAW06`).
#[derive(Debug, Clone, PartialEq)]
pub struct TapeDelay {
    sample_rate_hz: f64,
    channels: usize,
    config: TapeDelayConfig,
    damping_alpha: f64,
    lines: Vec<RingDelayLine>,
    lp_state: Vec<f64>,
    lfo_phase: f64,
}

impl TapeDelay {
    /// Creates a new [`TapeDelay`] sized to the configured delay plus modulation headroom.
    pub fn new(
        sample_rate_hz: f64,
        channels: usize,
        config: TapeDelayConfig,
    ) -> Result<Self, TimeFxError> {
        let sr = validate_sample_rate(sample_rate_hz)?;
        let ch = validate_channels(channels)?;
        let (damping_alpha, max_delay_samples) = validate_tape_config(sr, ch, &config)?;

        let mut lines = Vec::with_capacity(ch);
        for _ in 0..ch {
            lines.push(RingDelayLine::new(max_delay_samples)?);
        }

        Ok(Self {
            sample_rate_hz: sr,
            channels: ch,
            config,
            damping_alpha,
            lines,
            lp_state: vec![0.0; ch],
            lfo_phase: 0.0,
        })
    }

    /// Creates a new [`TapeDelay`] with pre-allocated delay capacity up to `max_delay_seconds`.
    pub fn with_max_delay(
        sample_rate_hz: f64,
        channels: usize,
        max_delay_seconds: f64,
        config: TapeDelayConfig,
    ) -> Result<Self, TimeFxError> {
        let sr = validate_sample_rate(sample_rate_hz)?;
        let ch = validate_channels(channels)?;
        validate_range("max_delay_seconds", max_delay_seconds, 0.0, MAX_DELAY_SECONDS)?;
        let (damping_alpha, needed_samples) = validate_tape_config(sr, ch, &config)?;
        let cap_samples =
            seconds_to_samples_checked("max_delay_seconds", max_delay_seconds, sr)?
                .max(needed_samples);

        let mut lines = Vec::with_capacity(ch);
        for _ in 0..ch {
            lines.push(RingDelayLine::new(cap_samples)?);
        }

        Ok(Self {
            sample_rate_hz: sr,
            channels: ch,
            config,
            damping_alpha,
            lines,
            lp_state: vec![0.0; ch],
            lfo_phase: 0.0,
        })
    }

    /// Updates delay configuration transactionally; grows buffers only if needed.
    pub fn set_config(&mut self, config: TapeDelayConfig) -> Result<(), TimeFxError> {
        let (damping_alpha, needed_samples) =
            validate_tape_config(self.sample_rate_hz, self.channels, &config)?;
        if needed_samples > self.lines[0].max_delay_samples {
            let mut new_lines = Vec::with_capacity(self.channels);
            for line in &self.lines {
                let mut grown = RingDelayLine::new(needed_samples)?;
                let keep = line.buf.len().min(grown.buf.len());
                for back in 1..=keep {
                    let src_idx =
                        (line.write_idx + line.buf.len() - back) % line.buf.len();
                    let dst_idx = (grown.buf.len() - back) % grown.buf.len();
                    grown.buf[dst_idx] = line.buf[src_idx];
                }
                new_lines.push(grown);
            }
            self.lines = new_lines;
        }
        self.config = config;
        self.damping_alpha = damping_alpha;
        Ok(())
    }

    /// Resets all delay lines, damping filters, and LFO phase to zero.
    pub fn reset(&mut self) {
        for line in &mut self.lines {
            line.reset();
        }
        self.lp_state.fill(0.0);
        self.lfo_phase = 0.0;
    }

    /// Returns the configured sample rate in Hz.
    pub fn sample_rate_hz(&self) -> f64 {
        self.sample_rate_hz
    }

    /// Returns the channel count.
    pub fn channels(&self) -> usize {
        self.channels
    }

    /// Returns the active configuration.
    pub fn config(&self) -> TapeDelayConfig {
        self.config
    }

    /// Returns the Lyapunov delay-line plus damping-filter energy `V[n]` over each
    /// channel's active feedback delay window (`V[n] <= V[n-1]` on zero input when
    /// `wow_flutter_depth_ms == 0.0`), clamped to `f64::MAX` and FTZ-flushed.
    pub fn total_energy_sq(&self) -> f64 {
        let max_d = self.lines[0].max_delay_samples as f64;
        let base_left_s = self.config.delay_seconds;
        let base_right_s = self.config.right_delay_seconds.unwrap_or(base_left_s);
        let mod_samples = self.config.wow_flutter_depth_ms * 0.001 * self.sample_rate_hz;
        let a = self.damping_alpha;
        let lp_weight = if a < 1.0 { a / (1.0 - a) } else { 0.0 };

        let mut total = 0.0;
        for (c, line) in self.lines.iter().enumerate() {
            let base_s = if c % 2 == 0 { base_left_s } else { base_right_s };
            let d_c = (base_s * self.sample_rate_hz + mod_samples).clamp(1.0, max_d);
            let active_window_c = if self.config.wow_flutter_depth_ms == 0.0 && d_c.fract() == 0.0
            {
                d_c as usize
            } else if d_c < 2.0 {
                2
            } else {
                (d_c.floor() as usize).saturating_add(2)
            }
            .min(line.buf.len());
            total += line.active_energy_sq(active_window_c);
            let lp = self.lp_state[c];
            if lp_weight > 0.0 && lp != 0.0 {
                total += lp_weight * (lp * lp);
            }
        }
        finalize_energy_sq(total)
    }

    /// Processes a multichannel block in-place with strict transactional error atomicity.
    pub fn process_block(&mut self, channels: &mut [&mut [f64]]) -> Result<(), TimeFxError> {
        let frames = validate_block_mutable(channels, self.channels)?;
        if frames == 0 {
            return Ok(());
        }

        let mut views: Vec<StagedDelayView<'_>> = self
            .lines
            .iter()
            .map(|line| line.staged_view(frames))
            .collect();
        let mut next_lp = self.lp_state.clone();
        let mut phase = self.lfo_phase;
        let mut staged_out = vec![vec![0.0; frames]; self.channels];

        let max_d = self.lines[0].max_delay_samples as f64;
        let base_left_s = self.config.delay_seconds;
        let base_right_s = self.config.right_delay_seconds.unwrap_or(base_left_s);
        let depth_samples = self.config.wow_flutter_depth_ms * 0.001 * self.sample_rate_hz;
        let a = self.damping_alpha;
        let one_minus_a = 1.0 - a;
        let drive = self.config.saturation_drive;
        let fb = self.config.feedback;
        let mix = self.config.mix;

        for f in 0..frames {
            let lfo_u = 0.5 * (1.0 + phase.sin());
            let mod_samples = depth_samples * lfo_u;

            let mut wet_taps = vec![0.0; self.channels];
            let mut fb_taps = vec![0.0; self.channels];

            for (c, view) in views.iter().enumerate() {
                let dry = channels[c][f];
                let base_s = if c % 2 == 0 { base_left_s } else { base_right_s };
                let d = (base_s * self.sample_rate_hz + mod_samples).clamp(0.0, max_d);
                let wet = view.read_fractional(d, Some(dry))?;
                let fb_tap = if d < 1.0 {
                    view.read_fractional(1.0, None)?
                } else {
                    wet
                };
                wet_taps[c] = wet;
                fb_taps[c] = fb_tap;
            }

            for c in 0..self.channels {
                let dry = channels[c][f];
                let src_c = match self.config.mode {
                    DelayMode::Stereo => c,
                    DelayMode::PingPong => (c + 1) % self.channels,
                };
                let raw_fb = fb_taps[src_c];
                let lp = flush_denormal(one_minus_a * raw_fb + a * next_lp[c])?;
                next_lp[c] = lp;

                let shaped = tape_saturate(lp, drive)?;
                let write_sample = flush_denormal(dry + fb * shaped)?;
                views[c].push(write_sample)?;
                staged_out[c][f] = convex_mix(dry, wet_taps[c], mix)?;
            }

            phase = advance_phase(phase, self.config.wow_flutter_rate_hz, self.sample_rate_hz);
        }

        // All frames succeeded cleanly: commit state and caller buffers atomically.
        let staged_writes: Vec<Vec<f64>> = views.into_iter().map(|v| v.staged).collect();
        for (c, writes) in staged_writes.iter().enumerate() {
            self.lines[c].commit_staged(writes);
            channels[c].copy_from_slice(&staged_out[c]);
        }
        self.lp_state = next_lp;
        self.lfo_phase = phase;
        Ok(())
    }
}

/// Validates [`TapeDelayConfig`] and returns `(damping_alpha, required_delay_samples)`.
fn validate_tape_config(
    sample_rate_hz: f64,
    channels: usize,
    config: &TapeDelayConfig,
) -> Result<(f64, usize), TimeFxError> {
    if config.mode == DelayMode::PingPong && channels < 2 {
        return Err(TimeFxError::ShapeMismatch {
            detail: "DelayMode::PingPong requires at least 2 channels".to_string(),
        });
    }
    validate_range("delay_seconds", config.delay_seconds, 0.0, MAX_DELAY_SECONDS)?;
    let right_s = match config.right_delay_seconds {
        Some(r) => validate_range("right_delay_seconds", r, 0.0, MAX_DELAY_SECONDS)?,
        None => config.delay_seconds,
    };
    validate_feedback("feedback", config.feedback)?;
    let damping_hz = match config.damping_hz {
        Some(hz) => validate_nyquist_freq("damping_hz", hz, sample_rate_hz)?,
        None => (0.35 * sample_rate_hz).min(6_000.0),
    };
    validate_range(
        "wow_flutter_rate_hz",
        config.wow_flutter_rate_hz,
        0.0,
        MAX_LFO_RATE_HZ,
    )?;
    validate_range(
        "wow_flutter_depth_ms",
        config.wow_flutter_depth_ms,
        0.0,
        MAX_MOD_DEPTH_MS,
    )?;
    validate_range("saturation_drive", config.saturation_drive, 0.0, MAX_DRIVE)?;
    validate_range("mix", config.mix, 0.0, 1.0)?;

    let max_base_s = config.delay_seconds.max(right_s);
    let total_s = (max_base_s + config.wow_flutter_depth_ms * 0.001).min(MAX_DELAY_SECONDS);
    let needed_samples = seconds_to_samples_checked("delay_seconds", total_s, sample_rate_hz)?.max(2);
    let alpha = lowpass_pole(damping_hz, sample_rate_hz);
    Ok((alpha, needed_samples))
}

/// Odd passive soft saturation `tanh(drive * x) / drive` satisfying `|sat(x)| <= |x|`.
#[inline]
fn tape_saturate(x: f64, drive: f64) -> Result<f64, TimeFxError> {
    if drive < 1.0e-6 {
        return flush_denormal(x);
    }
    let arg = drive * x;
    let out = if arg.is_finite() {
        arg.tanh() / drive
    } else {
        x.signum() / drive
    };
    flush_denormal(out)
}
