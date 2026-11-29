//! Granular cloud synthesizer (`GranularSynth`, `GrainWindow`, `GrainInterpolation`)
//! for `SYN03`.
//!
//! Features:
//! - Bounded grain pool (`MAX_GRAINS = 128`) and bounded mono source buffer
//!   (`MAX_SOURCE_SAMPLES = 16_777_216`) (**CWE-400**).
//! - Selectable [`GrainWindow`] (`Hann`, `Tukey`, `Gaussian`) and
//!   [`GrainInterpolation`] (`Linear`, overflow-safe 4-point `CubicHermite`).
//! - Deterministic `SplitMix64` position, pitch, and stereo pan spray.
//! - Equal-power stereo output with overlap normalization (`window_sum.max(1.0)`),
//!   FTZ denormal flushing (`1e-30`), and strict transactional `render_block`.

use std::f64::consts::{PI, TAU};

use crate::error::{
    convex_mix, flush_coeff, flush_denormal, hermite_interp, validate_block_frames,
    validate_positive_bounded, validate_range, validate_sample_rate, validate_slice_finite,
    SplitMix64, SynthError, MAX_GRAIN_DENSITY_HZ, MAX_GRAIN_DURATION_MS, MAX_GRAIN_GAIN,
    MAX_GRAINS, MAX_PITCH_RATIO, MAX_PITCH_SPRAY_SEMITONES, MAX_SOURCE_SAMPLES,
    MIN_GRAIN_DURATION_MS, MIN_PITCH_RATIO,
};

const MIN_GAUSSIAN_SIGMA: f64 = 0.05;
const MAX_GAUSSIAN_SIGMA: f64 = 1.0;

/// Window envelope shape applied to each grain in [`GranularSynth`].
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub enum GrainWindow {
    /// Raised-cosine Hann window (`0.5 * (1 - cos(2*pi*u))`).
    #[default]
    Hann,
    /// Tapered-cosine Tukey window with taper ratio `alpha in [0.0, 1.0]`.
    Tukey { alpha: f64 },
    /// Gaussian bell window with normalized width `sigma in [0.05, 1.0]`.
    Gaussian { sigma: f64 },
}

impl GrainWindow {
    /// Validates window parameters (**CWE-20 / CWE-369**).
    pub fn validate(&self) -> Result<(), SynthError> {
        match *self {
            Self::Hann => Ok(()),
            Self::Tukey { alpha } => {
                validate_range("tukey_alpha", alpha, 0.0, 1.0)?;
                Ok(())
            }
            Self::Gaussian { sigma } => {
                validate_positive_bounded(
                    "gaussian_sigma",
                    sigma,
                    MIN_GAUSSIAN_SIGMA,
                    MAX_GAUSSIAN_SIGMA,
                )?;
                Ok(())
            }
        }
    }

    /// Evaluates the normalized window weight in `[0.0, 1.0]` at phase `u in [0.0, 1.0]`.
    pub fn eval(&self, u: f64) -> f64 {
        let u = u.clamp(0.0, 1.0);
        let w = match *self {
            Self::Hann => 0.5 * (1.0 - (TAU * u).cos()),
            Self::Tukey { alpha } => {
                if alpha <= 0.0 {
                    1.0
                } else if u < 0.5 * alpha {
                    0.5 * (1.0 - (TAU * u / alpha).cos())
                } else if u <= 1.0 - 0.5 * alpha {
                    1.0
                } else {
                    0.5 * (1.0 - (TAU * (1.0 - u) / alpha).cos())
                }
            }
            Self::Gaussian { sigma } => {
                let z = (u - 0.5) / sigma;
                (-0.5 * z * z).exp()
            }
        };
        flush_coeff(w.clamp(0.0, 1.0))
    }
}

/// Source waveform interpolation mode for grain playback.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum GrainInterpolation {
    /// Linear interpolation between adjacent samples.
    Linear,
    /// Overflow-safe 4-point Catmull-Rom cubic Hermite interpolation.
    #[default]
    CubicHermite,
}

/// Configuration for [`GranularSynth`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GranularConfig {
    /// Grain envelope window shape (`Hann`, `Tukey`, `Gaussian`).
    pub window: GrainWindow,
    /// Source interpolation mode (`Linear` or `CubicHermite`).
    pub interpolation: GrainInterpolation,
    /// Normalized center read position in source buffer (`0.0..=1.0`).
    pub position: f64,
    /// Grain duration in milliseconds (`0.1..=10_000.0`).
    pub grain_duration_ms: f64,
    /// Grain spawn rate in Hertz (`0.0..=2_000.0`).
    pub density_hz: f64,
    /// Base grain playback pitch ratio (`0.0625..=16.0`).
    pub pitch_ratio: f64,
    /// Symmetric normalized source position spray (`0.0..=1.0`).
    pub position_spray: f64,
    /// Symmetric pitch spray in semitones (`0.0..=24.0`).
    pub pitch_spray_semitones: f64,
    /// Center stereo pan (`-1.0` = hard left, `0.0` = center, `+1.0` = hard right).
    pub pan: f64,
    /// Symmetric stereo pan spray (`0.0..=1.0`).
    pub pan_spray: f64,
    /// Master grain gain (`0.0..=4.0`).
    pub gain: f64,
    /// Maximum active simultaneous grains (`1..=MAX_GRAINS`).
    pub max_grains: usize,
    /// Deterministic `SplitMix64` PRNG seed for spray/pitch/pan jitter.
    pub seed: u64,
}

impl Default for GranularConfig {
    fn default() -> Self {
        Self {
            window: GrainWindow::Hann,
            interpolation: GrainInterpolation::CubicHermite,
            position: 0.5,
            grain_duration_ms: 40.0,
            density_hz: 40.0,
            pitch_ratio: 1.0,
            position_spray: 0.05,
            pitch_spray_semitones: 0.0,
            pan: 0.0,
            pan_spray: 0.1,
            gain: 1.0,
            max_grains: MAX_GRAINS,
            seed: 0x5EED_C10D_0000_0001,
        }
    }
}

#[derive(Debug, Clone, Copy)]
struct ActiveGrain {
    read_pos: f64,
    pitch_ratio: f64,
    age: usize,
    duration_samples: usize,
    left_gain: f64,
    right_gain: f64,
}

/// Stereo granular cloud synthesizer with bounded scheduler (`MAX_GRAINS = 128`)
/// and deterministic `SplitMix64` jitter (`SYN03`).
#[derive(Debug, Clone)]
pub struct GranularSynth {
    sample_rate_hz: f64,
    source: Vec<f64>,
    config: GranularConfig,
    grain_duration_samples: usize,
    grains: Vec<ActiveGrain>,
    rng: SplitMix64,
    spawn_phase: f64,
}

fn validate_source(source: &[f64]) -> Result<Vec<f64>, SynthError> {
    if source.is_empty() {
        return Err(SynthError::ZeroDimension { field: "source" });
    }
    if source.len() > MAX_SOURCE_SAMPLES {
        return Err(SynthError::LimitExceeded {
            limit: "MAX_SOURCE_SAMPLES",
            actual: source.len(),
            max: MAX_SOURCE_SAMPLES,
        });
    }
    validate_slice_finite("source", source)?;
    Ok(source.iter().map(|&s| flush_coeff(s)).collect())
}

fn validate_config(sample_rate_hz: f64, config: &GranularConfig) -> Result<usize, SynthError> {
    config.window.validate()?;
    validate_range("position", config.position, 0.0, 1.0)?;
    validate_positive_bounded(
        "grain_duration_ms",
        config.grain_duration_ms,
        MIN_GRAIN_DURATION_MS,
        MAX_GRAIN_DURATION_MS,
    )?;
    validate_range("density_hz", config.density_hz, 0.0, MAX_GRAIN_DENSITY_HZ)?;
    validate_positive_bounded(
        "pitch_ratio",
        config.pitch_ratio,
        MIN_PITCH_RATIO,
        MAX_PITCH_RATIO,
    )?;
    validate_range("position_spray", config.position_spray, 0.0, 1.0)?;
    validate_range(
        "pitch_spray_semitones",
        config.pitch_spray_semitones,
        0.0,
        MAX_PITCH_SPRAY_SEMITONES,
    )?;
    validate_range("pan", config.pan, -1.0, 1.0)?;
    validate_range("pan_spray", config.pan_spray, 0.0, 1.0)?;
    validate_range("gain", config.gain, 0.0, MAX_GRAIN_GAIN)?;

    if config.max_grains == 0 {
        return Err(SynthError::ZeroDimension {
            field: "max_grains",
        });
    }
    if config.max_grains > MAX_GRAINS {
        return Err(SynthError::LimitExceeded {
            limit: "MAX_GRAINS",
            actual: config.max_grains,
            max: MAX_GRAINS,
        });
    }

    let raw_dur = ((config.grain_duration_ms * 0.001) * sample_rate_hz).round();
    if !raw_dur.is_finite() || raw_dur > (usize::MAX as f64) {
        return Err(SynthError::CheckedOverflow {
            field: "grain_duration_samples",
        });
    }
    Ok((raw_dur as usize).max(1))
}

#[inline]
fn equal_power_pan(pan: f64, gain: f64) -> (f64, f64) {
    let theta = (pan.clamp(-1.0, 1.0) + 1.0) * 0.25 * PI;
    (flush_coeff(gain * theta.cos()), flush_coeff(gain * theta.sin()))
}

fn spawn_grain_from_rng(
    config: &GranularConfig,
    source_len: usize,
    duration_samples: usize,
    rng: &mut SplitMix64,
) -> ActiveGrain {
    let norm_pos = (config.position + rng.next_bipolar() * config.position_spray).clamp(0.0, 1.0);
    let read_pos = norm_pos * (source_len.saturating_sub(1) as f64);
    let pitch_st = rng.next_bipolar() * config.pitch_spray_semitones;
    let grain_pitch = (config.pitch_ratio * 2.0_f64.powf(pitch_st / 12.0))
        .clamp(MIN_PITCH_RATIO * 0.25, MAX_PITCH_RATIO * 4.0);
    let grain_pan = (config.pan + rng.next_bipolar() * config.pan_spray).clamp(-1.0, 1.0);
    let (left_gain, right_gain) = equal_power_pan(grain_pan, config.gain);
    ActiveGrain {
        read_pos,
        pitch_ratio: grain_pitch,
        age: 0,
        duration_samples,
        left_gain,
        right_gain,
    }
}

fn read_source_interpolated(
    source: &[f64],
    pos: f64,
    interp: GrainInterpolation,
) -> Result<f64, SynthError> {
    let last = source.len() - 1;
    if last == 0 {
        return flush_denormal(source[0]);
    }
    let clamped = pos.clamp(0.0, last as f64);
    let idx = clamped.floor() as usize;
    let frac = clamped - (idx as f64);
    if frac == 0.0 {
        return flush_denormal(source[idx]);
    }
    match interp {
        GrainInterpolation::Linear => {
            let y0 = source[idx];
            let y1 = source[(idx + 1).min(last)];
            convex_mix(y0, y1, frac)
        }
        GrainInterpolation::CubicHermite => {
            let ym1 = source[idx.saturating_sub(1)];
            let y0 = source[idx];
            let y1 = source[(idx + 1).min(last)];
            let y2 = source[(idx + 2).min(last)];
            hermite_interp(ym1, y0, y1, y2, frac)
        }
    }
}

impl GranularSynth {
    /// Creates a new [`GranularSynth`] with a validated mono `source` buffer.
    pub fn new(
        sample_rate_hz: f64,
        source: &[f64],
        config: GranularConfig,
    ) -> Result<Self, SynthError> {
        validate_sample_rate(sample_rate_hz)?;
        let clean_source = validate_source(source)?;
        let grain_duration_samples = validate_config(sample_rate_hz, &config)?;
        let rng = SplitMix64::new(config.seed);

        Ok(Self {
            sample_rate_hz,
            source: clean_source,
            config,
            grain_duration_samples,
            grains: Vec::with_capacity(config.max_grains),
            rng,
            spawn_phase: 1.0, // trigger immediately on first frame when density_hz > 0
        })
    }

    #[inline]
    pub fn sample_rate_hz(&self) -> f64 {
        self.sample_rate_hz
    }

    #[inline]
    pub fn source_len(&self) -> usize {
        self.source.len()
    }

    #[inline]
    pub fn active_grain_count(&self) -> usize {
        self.grains.len()
    }

    #[inline]
    pub fn config(&self) -> GranularConfig {
        self.config
    }

    /// Replaces the mono source buffer atomically, resetting active grains.
    pub fn set_source(&mut self, source: &[f64]) -> Result<(), SynthError> {
        let clean_source = validate_source(source)?;
        self.source = clean_source;
        self.grains.clear();
        Ok(())
    }

    /// Updates granular configuration atomically without losing valid state on error.
    pub fn set_config(&mut self, config: GranularConfig) -> Result<(), SynthError> {
        let dur_samples = validate_config(self.sample_rate_hz, &config)?;
        self.config = config;
        self.grain_duration_samples = dur_samples;
        if self.grains.len() > config.max_grains {
            self.grains.truncate(config.max_grains);
        }
        Ok(())
    }

    /// Resets active grains and re-seeds the deterministic `SplitMix64` generator.
    pub fn reset(&mut self) {
        self.grains.clear();
        self.rng = SplitMix64::new(self.config.seed);
        self.spawn_phase = 1.0;
    }

    /// Manually schedules a single grain into the bounded pool (`<= max_grains`).
    pub fn trigger_grain(
        &mut self,
        position: f64,
        pitch_ratio: f64,
        pan: f64,
        gain: f64,
    ) -> Result<(), SynthError> {
        validate_range("position", position, 0.0, 1.0)?;
        validate_positive_bounded(
            "pitch_ratio",
            pitch_ratio,
            MIN_PITCH_RATIO,
            MAX_PITCH_RATIO,
        )?;
        validate_range("pan", pan, -1.0, 1.0)?;
        validate_range("gain", gain, 0.0, MAX_GRAIN_GAIN)?;
        if self.grains.len() >= self.config.max_grains {
            return Err(SynthError::LimitExceeded {
                limit: "MAX_GRAINS",
                actual: self.grains.len() + 1,
                max: self.config.max_grains,
            });
        }
        let read_pos = position * (self.source.len().saturating_sub(1) as f64);
        let (left_gain, right_gain) = equal_power_pan(pan, gain);
        self.grains.push(ActiveGrain {
            read_pos,
            pitch_ratio,
            age: 0,
            duration_samples: self.grain_duration_samples,
            left_gain,
            right_gain,
        });
        Ok(())
    }

    /// Renders `left.len()` stereo frames with overlap normalization and FTZ.
    /// Strictly transactional: never mutates `left`, `right`, or `self` on error.
    pub fn render_block(&mut self, left: &mut [f64], right: &mut [f64]) -> Result<(), SynthError> {
        if left.len() != right.len() {
            return Err(SynthError::ShapeMismatch {
                detail: format!("left len {} != right len {}", left.len(), right.len()),
            });
        }
        let frames = validate_block_frames(left.len())?;
        if frames == 0 {
            return Ok(());
        }

        let mut grains = self.grains.clone();
        let mut rng = self.rng.clone();
        let mut spawn_phase = self.spawn_phase;
        let mut out_l = Vec::with_capacity(frames);
        let mut out_r = Vec::with_capacity(frames);
        let mut contributions: Vec<(f64, f64, f64, f64)> =
            Vec::with_capacity(self.config.max_grains);

        let phase_inc = self.config.density_hz / self.sample_rate_hz;
        let source_len = self.source.len();

        for _ in 0..frames {
            if self.config.density_hz > 0.0 {
                spawn_phase += phase_inc;
                let mut spawned_this_frame = 0usize;
                while spawn_phase >= 1.0 && spawned_this_frame < self.config.max_grains {
                    spawn_phase -= 1.0;
                    spawned_this_frame += 1;
                    if grains.len() < self.config.max_grains {
                        grains.push(spawn_grain_from_rng(
                            &self.config,
                            source_len,
                            self.grain_duration_samples,
                            &mut rng,
                        ));
                    } else {
                        spawn_phase = spawn_phase.fract();
                        break;
                    }
                }
                if spawn_phase >= 1.0 {
                    spawn_phase = spawn_phase.fract();
                }
            }

            contributions.clear();
            let mut window_sum = 0.0_f64;

            for g in &mut grains {
                let u = if g.duration_samples > 1 {
                    (g.age as f64) / ((g.duration_samples - 1) as f64)
                } else {
                    0.5
                };
                let w = self.config.window.eval(u);
                if w > 0.0 {
                    let s = read_source_interpolated(
                        &self.source,
                        g.read_pos,
                        self.config.interpolation,
                    )?;
                    window_sum += w;
                    contributions.push((w, s, g.left_gain, g.right_gain));
                }
                g.age += 1;
                g.read_pos += g.pitch_ratio;
            }

            grains.retain(|g| g.age < g.duration_samples);

            let norm = if window_sum > 1.0 { window_sum } else { 1.0 };
            let any_extreme = contributions.iter().any(|&(_, s, _, _)| s.abs() > 1.0e290);
            let (sum_l, sum_r) = if any_extreme {
                let mut sl_scaled = 0.0_f64;
                let mut sr_scaled = 0.0_f64;
                let mut abs_weight_l = 0.0_f64;
                let mut abs_weight_r = 0.0_f64;
                for &(w, s, lg, rg) in &contributions {
                    let weight = w / norm;
                    let wl = weight * lg;
                    let wr = weight * rg;
                    abs_weight_l += wl.abs();
                    abs_weight_r += wr.abs();
                    sl_scaled += wl * (s * 0.25);
                    sr_scaled += wr * (s * 0.25);
                }
                let scale_back = |scaled: f64, abs_w: f64| -> Result<f64, SynthError> {
                    if !scaled.is_finite() {
                        return Err(SynthError::NonFiniteOutput);
                    }
                    let quarter_max = f64::MAX * 0.25;
                    if scaled.abs() > quarter_max {
                        if abs_w <= 1.0 + 1.0e-12 {
                            return flush_denormal(if scaled.is_sign_positive() {
                                f64::MAX
                            } else {
                                -f64::MAX
                            });
                        }
                        return Err(SynthError::NonFiniteOutput);
                    }
                    flush_denormal(scaled * 4.0)
                };
                (
                    scale_back(sl_scaled, abs_weight_l)?,
                    scale_back(sr_scaled, abs_weight_r)?,
                )
            } else {
                let mut sl = 0.0_f64;
                let mut sr = 0.0_f64;
                for &(w, s, lg, rg) in &contributions {
                    let weight = w / norm;
                    sl = flush_denormal(sl + (weight * lg) * s)?;
                    sr = flush_denormal(sr + (weight * rg) * s)?;
                }
                (sl, sr)
            };
            out_l.push(sum_l);
            out_r.push(sum_r);
        }

        self.grains = grains;
        self.rng = rng;
        self.spawn_phase = spawn_phase;
        left.copy_from_slice(&out_l);
        right.copy_from_slice(&out_r);
        Ok(())
    }

    /// Convenience stereo slice wrapper over [`Self::render_block`].
    pub fn render_stereo(&mut self, channels: &mut [&mut [f64]]) -> Result<(), SynthError> {
        if channels.len() != 2 {
            return Err(SynthError::ShapeMismatch {
                detail: format!("expected 2 stereo channels, got {}", channels.len()),
            });
        }
        let (first, rest) = channels.split_at_mut(1);
        self.render_block(first[0], rest[0])
    }
}
