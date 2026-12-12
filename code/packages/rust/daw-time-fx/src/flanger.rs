//! Through-Zero Flanger (`ThroughZeroFlanger`, `ThroughZeroFlangerConfig`).
//!
//! Uses dual delay lines per channel — a fixed reference delay line (`D_ref`)
//! and a modulated delay line (`D_mod(t) = D_ref + D_depth * sin(phi)`) — so
//! the modulated signal crosses smoothly through exact zero relative delay
//! (`D_mod < D_ref`, `D_mod == D_ref`, `D_mod > D_ref`), producing true
//! through-zero comb sweeps and deep null cancellation.

use std::f64::consts::TAU;

use crate::error::{
    advance_phase, convex_mix, flush_denormal, seconds_to_samples_checked,
    validate_block_mutable, validate_channels, validate_feedback, validate_range,
    validate_sample_rate, RingDelayLine, StagedDelayView, TimeFxError, MAX_FLANGER_DELAY_MS,
    MAX_LFO_RATE_HZ,
};

/// Configuration for [`ThroughZeroFlanger`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ThroughZeroFlangerConfig {
    /// Fixed reference delay `D_ref` in milliseconds (`0.0..=MAX_FLANGER_DELAY_MS`).
    pub center_delay_ms: f64,
    /// Modulation excursion around `D_ref` in milliseconds (`0.0..=center_delay_ms`).
    pub depth_ms: f64,
    /// LFO sweep rate in Hz (`0.0..=MAX_LFO_RATE_HZ`).
    pub rate_hz: f64,
    /// Feedback gain `g` in `[-MAX_FEEDBACK, MAX_FEEDBACK]` (`|g| <= 0.995`).
    pub feedback: f64,
    /// Stereo LFO phase spread across channels in `[0.0, 1.0]`.
    pub phase_spread: f64,
    /// When `true`, subtracts modulated tap from reference tap for zero-crossing cancellation.
    pub invert: bool,
    /// Dry/wet mix in `[0.0, 1.0]`.
    pub mix: f64,
}

impl Default for ThroughZeroFlangerConfig {
    fn default() -> Self {
        Self {
            center_delay_ms: 3.0,
            depth_ms: 2.5,
            rate_hz: 0.35,
            feedback: 0.25,
            phase_spread: 0.25,
            invert: true,
            mix: 0.7,
        }
    }
}

/// Dual-delay Through-Zero Flanger processor (`DAW06`).
#[derive(Debug, Clone, PartialEq)]
pub struct ThroughZeroFlanger {
    sample_rate_hz: f64,
    channels: usize,
    config: ThroughZeroFlangerConfig,
    ref_lines: Vec<RingDelayLine>,
    mod_lines: Vec<RingDelayLine>,
    lfo_phase: f64,
}

impl ThroughZeroFlanger {
    /// Creates a new [`ThroughZeroFlanger`].
    pub fn new(
        sample_rate_hz: f64,
        channels: usize,
        config: ThroughZeroFlangerConfig,
    ) -> Result<Self, TimeFxError> {
        let sr = validate_sample_rate(sample_rate_hz)?;
        let ch = validate_channels(channels)?;
        let max_delay_samples = validate_flanger_config(sr, &config)?;

        let mut ref_lines = Vec::with_capacity(ch);
        let mut mod_lines = Vec::with_capacity(ch);
        for _ in 0..ch {
            ref_lines.push(RingDelayLine::new(max_delay_samples)?);
            mod_lines.push(RingDelayLine::new(max_delay_samples)?);
        }

        Ok(Self {
            sample_rate_hz: sr,
            channels: ch,
            config,
            ref_lines,
            mod_lines,
            lfo_phase: 0.0,
        })
    }

    /// Resets both reference and modulated delay lines and LFO phase to zero.
    pub fn reset(&mut self) {
        for line in &mut self.ref_lines {
            line.reset();
        }
        for line in &mut self.mod_lines {
            line.reset();
        }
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
    pub fn config(&self) -> ThroughZeroFlangerConfig {
        self.config
    }

    /// Returns the instantaneous relative delay `D_mod - D_ref` in samples for `channel`.
    pub fn current_relative_delay_samples(&self, channel: usize) -> Result<f64, TimeFxError> {
        if channel >= self.channels {
            return Err(TimeFxError::ShapeMismatch {
                detail: format!("channel {channel} >= {}", self.channels),
            });
        }
        let ch_phase = self.channel_phase(self.lfo_phase, channel);
        let depth_samples = self.config.depth_ms * 0.001 * self.sample_rate_hz;
        Ok(depth_samples * ch_phase.sin())
    }

    /// Processes a multichannel block in-place with strict transactional error atomicity.
    pub fn process_block(&mut self, channels: &mut [&mut [f64]]) -> Result<(), TimeFxError> {
        let frames = validate_block_mutable(channels, self.channels)?;
        if frames == 0 {
            return Ok(());
        }

        let mut ref_views: Vec<StagedDelayView<'_>> = self
            .ref_lines
            .iter()
            .map(|l| l.staged_view(frames))
            .collect();
        let mut mod_views: Vec<StagedDelayView<'_>> = self
            .mod_lines
            .iter()
            .map(|l| l.staged_view(frames))
            .collect();
        let mut phase = self.lfo_phase;
        let mut staged_out = vec![vec![0.0; frames]; self.channels];

        let d_ref = self.config.center_delay_ms * 0.001 * self.sample_rate_hz;
        let depth_samples = self.config.depth_ms * 0.001 * self.sample_rate_hz;
        let max_d = self.mod_lines[0].max_delay_samples as f64;
        let fb = self.config.feedback;
        let mix = self.config.mix;
        let sign = if self.config.invert { -1.0 } else { 1.0 };

        for f in 0..frames {
            for c in 0..self.channels {
                let dry = channels[c][f];
                let ch_phase = self.channel_phase(phase, c);
                let d_mod = (d_ref + depth_samples * ch_phase.sin()).clamp(0.0, max_d);

                let ref_tap = ref_views[c].read_fractional(d_ref, Some(dry))?;
                let mod_tap = mod_views[c].read_fractional(d_mod, Some(dry))?;
                let mod_fb_tap = if d_mod < 1.0 {
                    mod_views[c].read_fractional(1.0, None)?
                } else {
                    mod_tap
                };

                ref_views[c].push(dry)?;
                let mod_write = flush_denormal(dry + fb * mod_fb_tap)?;
                mod_views[c].push(mod_write)?;

                let wet = convex_mix(ref_tap, sign * mod_tap, 0.5)?;
                staged_out[c][f] = convex_mix(dry, wet, mix)?;
            }

            phase = advance_phase(phase, self.config.rate_hz, self.sample_rate_hz);
        }

        let staged_ref: Vec<Vec<f64>> = ref_views.into_iter().map(|v| v.staged).collect();
        let staged_mod: Vec<Vec<f64>> = mod_views.into_iter().map(|v| v.staged).collect();
        for c in 0..self.channels {
            self.ref_lines[c].commit_staged(&staged_ref[c]);
            self.mod_lines[c].commit_staged(&staged_mod[c]);
            channels[c].copy_from_slice(&staged_out[c]);
        }
        self.lfo_phase = phase;
        Ok(())
    }

    #[inline]
    fn channel_phase(&self, base_phase: f64, channel: usize) -> f64 {
        if self.channels > 1 {
            base_phase + self.config.phase_spread * TAU * (channel as f64) / (self.channels as f64)
        } else {
            base_phase
        }
    }
}

/// Validates [`ThroughZeroFlangerConfig`] and returns required delay buffer capacity in samples.
fn validate_flanger_config(
    sample_rate_hz: f64,
    config: &ThroughZeroFlangerConfig,
) -> Result<usize, TimeFxError> {
    validate_range(
        "center_delay_ms",
        config.center_delay_ms,
        0.0,
        MAX_FLANGER_DELAY_MS,
    )?;
    validate_range("depth_ms", config.depth_ms, 0.0, config.center_delay_ms)?;
    validate_range("rate_hz", config.rate_hz, 0.0, MAX_LFO_RATE_HZ)?;
    validate_feedback("feedback", config.feedback)?;
    validate_range("phase_spread", config.phase_spread, 0.0, 1.0)?;
    validate_range("mix", config.mix, 0.0, 1.0)?;

    let total_s = (config.center_delay_ms + config.depth_ms) * 0.001;
    let max_samples = seconds_to_samples_checked("flanger_delay_seconds", total_s, sample_rate_hz)?
        .max(2);
    Ok(max_samples)
}
