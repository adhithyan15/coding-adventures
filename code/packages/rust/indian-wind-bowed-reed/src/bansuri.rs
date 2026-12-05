//! **Bansuri** — North/South Indian bamboo side-blown flute physical model (`IND03`).
//!
//! Combines:
//! - Embouchure air-jet delay line (`jet_ratio * bore_delay`) + nonlinear
//!   jet deflection (`tanh(x - 0.32 * x^3)`)
//! - Deterministic `SplitMix64` breath turbulence noise filtered through a
//!   passive one-pole shaper
//! - Cylindrical acoustic bore waveguide with inverting open-end reflection,
//!   passive `OnePoleLoss`, and `DcBlocker`
//! - Continuous half-hole / finger-hole *meend* pitch glide plus *gamaka* and
//!   *murki* ornaments

use std::f64::consts::PI;

use crate::bore::{DcBlocker, OnePoleLoss, PitchExpression, SplitMix64, WaveguideDelay};
use crate::error::{
    flush_denormal_unchecked, safe_soft_clip, validate_block_len, validate_frequency_hz,
    validate_pole_radius, validate_positive_range_finite, validate_range_finite,
    validate_sample_rate, InstrumentError, MAX_POLE_RADIUS, MIN_FREQ_HZ,
};

/// Configuration for a [`Bansuri`] side-blown bamboo flute.
#[derive(Debug, Clone, PartialEq)]
pub struct BansuriConfig {
    /// Sample rate in Hz (`[8_000.0, 384_000.0]`).
    pub sample_rate_hz: f64,
    /// Base fundamental frequency in Hz (`[20.0, (sr * 0.45).min(20_000.0)]`).
    pub base_freq_hz: f64,
    /// Breath blowing pressure (`[0.0, 1.5]`).
    pub breath_pressure: f64,
    /// Breath turbulence noise amplitude (`[0.0, 0.5]`).
    pub breath_noise_level: f64,
    /// Embouchure jet delay ratio relative to bore length (`[0.1, 0.9]`).
    pub jet_ratio: f64,
    /// Bore reflection lowpass damping pole (`[0.0, MAX_POLE_RADIUS]`).
    pub bore_damping: f64,
    /// Continuous half-hole *meend* glide time in seconds (`[0.0, MAX_GLIDE_SECONDS]`).
    pub meend_glide_seconds: f64,
    /// *Gamaka* vibrato rate in Hz (`[0.0, 30.0]`).
    pub gamaka_rate_hz: f64,
    /// *Gamaka* vibrato depth in cents (`[0.0, MAX_ORNAMENT_CENTS]`).
    pub gamaka_depth_cents: f64,
    /// Deterministic PRNG seed for breath turbulence noise.
    pub seed: u64,
}

impl BansuriConfig {
    /// Sensible default Bansuri configuration tuned near E4 (`329.63 Hz`).
    pub fn default_for(sample_rate_hz: f64) -> Result<Self, InstrumentError> {
        let sr = validate_sample_rate(sample_rate_hz)?;
        Ok(Self {
            sample_rate_hz: sr,
            base_freq_hz: 329.627_556_912_869_9_f64.min(sr * 0.40),
            breath_pressure: 0.65,
            breath_noise_level: 0.04,
            jet_ratio: 0.48,
            bore_damping: 0.35,
            meend_glide_seconds: 0.06,
            gamaka_rate_hz: 5.5,
            gamaka_depth_cents: 12.0,
            seed: 0xBA50_0001_0000_0001,
        })
    }

    /// Validate all fields and return a canonicalized copy (flushing `-0.0` / subnormals).
    pub fn validate(&self) -> Result<Self, InstrumentError> {
        let sample_rate_hz = validate_sample_rate(self.sample_rate_hz)?;
        let base_freq_hz =
            validate_frequency_hz("base_freq_hz", self.base_freq_hz, sample_rate_hz)?;
        let breath_pressure =
            validate_range_finite("breath_pressure", self.breath_pressure, 0.0, 1.5)?;
        let breath_noise_level =
            validate_range_finite("breath_noise_level", self.breath_noise_level, 0.0, 0.5)?;
        let jet_ratio = validate_positive_range_finite("jet_ratio", self.jet_ratio, 0.1, 0.9)?;
        let bore_damping = validate_pole_radius("bore_damping", self.bore_damping)?;
        if bore_damping < 0.0 {
            return Err(InstrumentError::OutOfRange {
                field: "bore_damping",
                detail: format!("must be >= 0.0, got {bore_damping}"),
            });
        }
        let expr = PitchExpression::new(
            sample_rate_hz,
            base_freq_hz,
            self.meend_glide_seconds,
            self.gamaka_rate_hz,
            self.gamaka_depth_cents,
        )?;
        let _ = expr;
        let meend_glide_seconds = flush_denormal_unchecked(self.meend_glide_seconds);
        let gamaka_rate_hz = flush_denormal_unchecked(self.gamaka_rate_hz);
        let gamaka_depth_cents = flush_denormal_unchecked(self.gamaka_depth_cents);

        Ok(Self {
            sample_rate_hz,
            base_freq_hz,
            breath_pressure,
            breath_noise_level,
            jet_ratio,
            bore_damping,
            meend_glide_seconds,
            gamaka_rate_hz,
            gamaka_depth_cents,
            seed: self.seed,
        })
    }
}

/// Bamboo side-blown flute waveguide synthesizer.
#[derive(Debug, Clone)]
pub struct Bansuri {
    sample_rate_hz: f64,
    breath_pressure: f64,
    prev_breath_pressure: f64,
    breath_noise_level: f64,
    jet_ratio: f64,
    bore_damping: f64,
    bore_delay: WaveguideDelay,
    jet_delay: WaveguideDelay,
    bore_loss: OnePoleLoss,
    noise_shaper: OnePoleLoss,
    loop_dc: DcBlocker,
    dc_blocker: DcBlocker,
    expr: PitchExpression,
    rng: SplitMix64,
    seed: u64,
}

impl Bansuri {
    /// Construct and pre-allocate a [`Bansuri`] from a validated [`BansuriConfig`].
    pub fn new(config: BansuriConfig) -> Result<Self, InstrumentError> {
        let cfg = config.validate()?;
        let max_delay = ((cfg.sample_rate_hz / MIN_FREQ_HZ).ceil() as usize).max(16);
        let bore_delay = WaveguideDelay::new(max_delay)?;
        let jet_delay = WaveguideDelay::new(max_delay)?;
        let bore_loss = OnePoleLoss::new(cfg.bore_damping)?;
        let noise_shaper = OnePoleLoss::new(0.45)?;
        let dc_pole = (-2.0 * PI * 3.0 / cfg.sample_rate_hz)
            .exp()
            .clamp(0.95, MAX_POLE_RADIUS);
        let loop_dc = DcBlocker::new(dc_pole)?;
        let dc_blocker = DcBlocker::new(dc_pole)?;
        let expr = PitchExpression::new(
            cfg.sample_rate_hz,
            cfg.base_freq_hz,
            cfg.meend_glide_seconds,
            cfg.gamaka_rate_hz,
            cfg.gamaka_depth_cents,
        )?;
        Ok(Self {
            sample_rate_hz: cfg.sample_rate_hz,
            breath_pressure: cfg.breath_pressure,
            prev_breath_pressure: 0.0,
            breath_noise_level: cfg.breath_noise_level,
            jet_ratio: cfg.jet_ratio,
            bore_damping: cfg.bore_damping,
            bore_delay,
            jet_delay,
            bore_loss,
            noise_shaper,
            loop_dc,
            dc_blocker,
            expr,
            rng: SplitMix64::new(cfg.seed),
            seed: cfg.seed,
        })
    }

    /// Configured sample rate in Hz.
    #[inline]
    pub fn sample_rate_hz(&self) -> f64 {
        self.sample_rate_hz
    }

    /// Current breath pressure in `[0.0, 1.5]`.
    #[inline]
    pub fn breath_pressure(&self) -> f64 {
        self.breath_pressure
    }

    /// Current target frequency (base + target meend) in Hz.
    pub fn target_frequency_hz(&self) -> Result<f64, InstrumentError> {
        self.expr.target_freq_hz()
    }

    /// Transactionally set breath blowing pressure (`[0.0, 1.5]`).
    pub fn set_breath_pressure(&mut self, pressure: f64) -> Result<(), InstrumentError> {
        let p = validate_range_finite("breath_pressure", pressure, 0.0, 1.5)?;
        self.breath_pressure = p;
        Ok(())
    }

    /// Transactionally set continuous half-hole / finger-hole *meend* target frequency in Hz.
    pub fn set_target_frequency(&mut self, freq_hz: f64) -> Result<(), InstrumentError> {
        self.expr.set_target_frequency(freq_hz)
    }

    /// Transactionally set continuous *meend* pitch bend in cents (`[-2400, 2400]`).
    pub fn set_meend_cents(&mut self, cents: f64) -> Result<(), InstrumentError> {
        self.expr.set_meend_cents(cents)
    }

    /// Transactionally set *meend* glide time constant in seconds (`[0.0, 10.0]`).
    pub fn set_meend_glide_seconds(&mut self, seconds: f64) -> Result<(), InstrumentError> {
        self.expr.set_glide_seconds(seconds)
    }

    /// Transactionally configure *gamaka* (*kampita*) vibrato rate and depth.
    pub fn set_gamaka(
        &mut self,
        rate_hz: f64,
        depth_cents: f64,
    ) -> Result<(), InstrumentError> {
        self.expr.set_gamaka(rate_hz, depth_cents)
    }

    /// Transactionally trigger a fast ornamental *murki* inflection.
    pub fn trigger_murki(
        &mut self,
        depth_cents: f64,
        duration_seconds: f64,
    ) -> Result<(), InstrumentError> {
        self.expr.trigger_murki(depth_cents, duration_seconds)
    }

    /// Reset waveguide, filter, and PRNG state deterministically without reallocating.
    pub fn reset(&mut self) {
        self.bore_delay.reset();
        self.jet_delay.reset();
        self.bore_loss.reset();
        self.noise_shaper.reset();
        self.loop_dc.reset();
        self.dc_blocker.reset();
        self.expr.reset();
        self.rng = SplitMix64::new(self.seed);
        self.prev_breath_pressure = 0.0;
    }

    /// Synthesize one audio sample with zero heap allocation.
    #[inline]
    pub fn process_sample(&mut self) -> Result<f64, InstrumentError> {
        let freq_hz = self.expr.next_freq_hz()?;
        let w = 2.0 * PI * freq_hz / self.sample_rate_hz;
        let g = self.bore_damping;
        let phase_delay = if g > 0.0 && w > 0.0 {
            (g * w.sin()).atan2(1.0 - g * w.cos()) / w
        } else {
            0.0
        };
        let bore_delay_samples = (self.sample_rate_hz / freq_hz - phase_delay).max(2.0);
        let jet_delay_samples = (bore_delay_samples * self.jet_ratio).max(1.0);

        let raw_noise = self.rng.next_bipolar_f64();
        let shaped_noise = self.noise_shaper.process(raw_noise)?;
        let breath_turbulence =
            self.breath_pressure * self.breath_noise_level * shaped_noise;

        let bore_raw = self.bore_delay.read_fractional(bore_delay_samples)?;
        let bore_filtered = self.bore_loss.process(bore_raw)?;
        let bore_ac = self.loop_dc.process(bore_filtered)?;

        // Turn-on breath transient + AC-coupled bore feedback into embouchure jet
        let breath_step = self.breath_pressure - self.prev_breath_pressure;
        self.prev_breath_pressure = self.breath_pressure;
        let jet_drive = breath_step * 0.35 + breath_turbulence - bore_ac;
        if !jet_drive.is_finite() {
            return Err(InstrumentError::NonFiniteOutput);
        }

        let jet_delayed = self.jet_delay.read_fractional(jet_delay_samples)?;
        self.jet_delay.push(jet_drive)?;

        let jet_gain = if self.breath_pressure > 0.05 {
            1.35 + 1.25 * self.breath_pressure
        } else {
            0.0
        };
        let scaled_jet = (jet_delayed * jet_gain).clamp(-1.05, 1.05);
        let jet_out = (scaled_jet - scaled_jet * scaled_jet * scaled_jet).clamp(-1.0, 1.0);

        // Open-open cylindrical bore has (+1) net round-trip sign over full period
        let bore_in = safe_soft_clip(0.90 * bore_ac + 0.42 * jet_out)?;
        self.bore_delay.push(bore_in)?;

        let blocked = self.dc_blocker.process(bore_ac + 0.15 * breath_turbulence)?;
        safe_soft_clip(blocked * 1.15)
    }

    /// Render `output.len()` samples (`<= MAX_BLOCK_SAMPLES = 4096`) with zero heap allocation.
    pub fn render_block(&mut self, output: &mut [f64]) -> Result<(), InstrumentError> {
        validate_block_len(output.len())?;
        for slot in output.iter_mut() {
            *slot = self.process_sample()?;
        }
        Ok(())
    }
}
