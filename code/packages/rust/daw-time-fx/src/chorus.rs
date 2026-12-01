//! Multi-Voice Stereo/Multichannel Chorus (`Chorus`, `ChorusConfig`).
//!
//! Runs up to [`MAX_VOICES`] (`8`) LFO-modulated cubic-Hermite fractional delay
//! taps per channel with configurable phase spread across voices and channels,
//! optional bounded feedback (`|g| <= 0.995`), overflow-safe voice averaging,
//! wet/dry mix, and FTZ denormal flushing.

use std::f64::consts::TAU;

use crate::error::{
    advance_phase, convex_mix, flush_denormal, seconds_to_samples_checked,
    validate_block_mutable, validate_channels, validate_feedback, validate_range,
    validate_sample_rate, RingDelayLine, StagedDelayView, TimeFxError, MAX_CHORUS_BASE_DELAY_MS,
    MAX_LFO_RATE_HZ, MAX_MOD_DEPTH_MS, MAX_VOICES,
};

/// Configuration for [`Chorus`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ChorusConfig {
    /// Active chorus voices (`1..=MAX_VOICES`).
    pub voices: usize,
    /// LFO modulation rate in Hz (`0.0..=MAX_LFO_RATE_HZ`).
    pub rate_hz: f64,
    /// Base delay offset in milliseconds (`0.0..=MAX_CHORUS_BASE_DELAY_MS`).
    pub base_delay_ms: f64,
    /// Peak-to-peak modulation depth in milliseconds (`0.0..=MAX_MOD_DEPTH_MS`).
    pub depth_ms: f64,
    /// Normalized phase spread across voices and channels in `[0.0, 1.0]`.
    pub phase_spread: f64,
    /// Optional delay feedback in `[-MAX_FEEDBACK, MAX_FEEDBACK]`.
    pub feedback: f64,
    /// Dry/wet mix in `[0.0, 1.0]`.
    pub mix: f64,
}

impl Default for ChorusConfig {
    fn default() -> Self {
        Self {
            voices: 4,
            rate_hz: 0.8,
            base_delay_ms: 7.0,
            depth_ms: 3.5,
            phase_spread: 1.0,
            feedback: 0.0,
            mix: 0.5,
        }
    }
}

/// Multi-Voice Chorus processor (`DAW06`).
#[derive(Debug, Clone, PartialEq)]
pub struct Chorus {
    sample_rate_hz: f64,
    channels: usize,
    config: ChorusConfig,
    lines: Vec<RingDelayLine>,
    lfo_phase: f64,
}

impl Chorus {
    /// Creates a new [`Chorus`] processor.
    pub fn new(
        sample_rate_hz: f64,
        channels: usize,
        config: ChorusConfig,
    ) -> Result<Self, TimeFxError> {
        let sr = validate_sample_rate(sample_rate_hz)?;
        let ch = validate_channels(channels)?;
        let max_delay_samples = validate_chorus_config(sr, &config)?;

        let mut lines = Vec::with_capacity(ch);
        for _ in 0..ch {
            lines.push(RingDelayLine::new(max_delay_samples)?);
        }

        Ok(Self {
            sample_rate_hz: sr,
            channels: ch,
            config,
            lines,
            lfo_phase: 0.0,
        })
    }

    /// Resets all chorus delay lines and LFO phase to zero.
    pub fn reset(&mut self) {
        for line in &mut self.lines {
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
    pub fn config(&self) -> ChorusConfig {
        self.config
    }

    /// Processes a multichannel audio block in-place with strict transactional atomicity.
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
        let mut phase = self.lfo_phase;
        let mut staged_out = vec![vec![0.0; frames]; self.channels];

        let voices = self.config.voices;
        let inv_voices = 1.0 / (voices as f64);
        let base_samples = self.config.base_delay_ms * 0.001 * self.sample_rate_hz;
        let depth_samples = self.config.depth_ms * 0.001 * self.sample_rate_hz;
        let max_d = self.lines[0].max_delay_samples as f64;
        let spread_rad = self.config.phase_spread * TAU;
        let fb = self.config.feedback;
        let mix = self.config.mix;

        for f in 0..frames {
            for (c, view) in views.iter_mut().enumerate() {
                let dry = channels[c][f];
                let ch_offset = if self.channels > 1 {
                    (c as f64) * 0.5 / (self.channels as f64)
                } else {
                    0.0
                };

                let mut taps = [0.0_f64; MAX_VOICES];
                let mut fb_taps = [0.0_f64; MAX_VOICES];
                let mut max_abs = 0.0_f64;
                let mut max_fb_abs = 0.0_f64;

                for v in 0..voices {
                    let voice_phase =
                        phase + spread_rad * (((v as f64) * inv_voices) + ch_offset);
                    let lfo_u = 0.5 * (1.0 + voice_phase.sin());
                    let d = (base_samples + depth_samples * lfo_u).clamp(0.0, max_d);
                    let tap = view.read_fractional(d, Some(dry))?;
                    let fb_tap = if d < 1.0 {
                        view.read_fractional(1.0, None)?
                    } else {
                        tap
                    };
                    taps[v] = tap;
                    fb_taps[v] = fb_tap;
                    max_abs = max_abs.max(tap.abs());
                    max_fb_abs = max_fb_abs.max(fb_tap.abs());
                }

                let wet = average_taps(&taps[..voices], inv_voices, max_abs)?;
                let fb_avg = average_taps(&fb_taps[..voices], inv_voices, max_fb_abs)?;
                let write_sample = flush_denormal(dry + fb * fb_avg)?;
                view.push(write_sample)?;
                staged_out[c][f] = convex_mix(dry, wet, mix)?;
            }

            phase = advance_phase(phase, self.config.rate_hz, self.sample_rate_hz);
        }

        let staged_writes: Vec<Vec<f64>> = views.into_iter().map(|v| v.staged).collect();
        for (c, writes) in staged_writes.iter().enumerate() {
            self.lines[c].commit_staged(writes);
            channels[c].copy_from_slice(&staged_out[c]);
        }
        self.lfo_phase = phase;
        Ok(())
    }
}

/// Validates [`ChorusConfig`] and returns maximum required delay length in samples.
fn validate_chorus_config(
    sample_rate_hz: f64,
    config: &ChorusConfig,
) -> Result<usize, TimeFxError> {
    if config.voices == 0 {
        return Err(TimeFxError::ZeroDimension { field: "voices" });
    }
    if config.voices > MAX_VOICES {
        return Err(TimeFxError::LimitExceeded {
            limit: "MAX_VOICES",
            actual: config.voices,
            max: MAX_VOICES,
        });
    }
    validate_range("rate_hz", config.rate_hz, 0.0, MAX_LFO_RATE_HZ)?;
    validate_range(
        "base_delay_ms",
        config.base_delay_ms,
        0.0,
        MAX_CHORUS_BASE_DELAY_MS,
    )?;
    validate_range("depth_ms", config.depth_ms, 0.0, MAX_MOD_DEPTH_MS)?;
    validate_range("phase_spread", config.phase_spread, 0.0, 1.0)?;
    validate_feedback("feedback", config.feedback)?;
    validate_range("mix", config.mix, 0.0, 1.0)?;

    let total_s = (config.base_delay_ms + config.depth_ms) * 0.001;
    let max_samples = seconds_to_samples_checked("chorus_delay_seconds", total_s, sample_rate_hz)?
        .max(2);
    Ok(max_samples)
}

/// Overflow-safe arithmetic mean across active voices (**CWE-681**).
#[inline]
fn average_taps(taps: &[f64], inv_count: f64, max_abs: f64) -> Result<f64, TimeFxError> {
    let sum = if max_abs > 1.0e290 {
        let mut acc = 0.0;
        for &t in taps {
            acc += t * inv_count;
        }
        acc
    } else {
        let mut acc = 0.0;
        for &t in taps {
            acc += t;
        }
        acc * inv_count
    };
    flush_denormal(sum)
}
