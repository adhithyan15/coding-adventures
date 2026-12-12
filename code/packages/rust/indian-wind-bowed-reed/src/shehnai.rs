//! **Shehnai** — Quadruple-reed conical oboe physical & formant model (`IND03`).
//!
//! Combines:
//! - Conical-bore waveguide with passive open-bell reflection loss and high-pass
//!   bell radiation emphasis
//! - Pressure-controlled double/quad-reed nonlinear valve (`delta_p = p_mouth - p_bore`)
//! - Nasal/piercing formant bandpass bank (`<= MAX_FORMANTS = 16`, `|p| < 1`)
//! - Continuous *gayaki* *meend*, *gamaka*, and *murki* pitch bends

use std::f64::consts::PI;

use crate::bore::{
    DcBlocker, FormantBank, FormantSpec, OnePoleLoss, PitchExpression, SplitMix64, WaveguideDelay,
};
use crate::error::{
    flush_denormal_unchecked, safe_soft_clip, validate_block_len, validate_frequency_hz,
    validate_pole_radius, validate_positive_range_finite, validate_range_finite,
    validate_sample_rate, InstrumentError, MAX_FORMANTS, MAX_POLE_RADIUS, MIN_FREQ_HZ,
};

/// Configuration for a [`Shehnai`] quadruple-reed conical oboe.
#[derive(Debug, Clone, PartialEq)]
pub struct ShehnaiConfig {
    /// Sample rate in Hz (`[8_000.0, 384_000.0]`).
    pub sample_rate_hz: f64,
    /// Base fundamental frequency in Hz (`[20.0, (sr * 0.45).min(20_000.0)]`).
    pub base_freq_hz: f64,
    /// Breath pressure driving the quadruple reed (`[0.0, 1.5]`).
    pub breath_pressure: f64,
    /// Quad-reed stiffness / equilibrium opening (`[0.05, 1.0]`).
    pub reed_stiffness: f64,
    /// Conical bore reflection lowpass pole (`[0.0, MAX_POLE_RADIUS]`).
    pub reed_damping: f64,
    /// Blend of piercing nasal formant bank (`[0.0, 1.0]`).
    pub nasal_mix: f64,
    /// Continuous *meend* glide time constant in seconds (`[0.0, MAX_GLIDE_SECONDS]`).
    pub meend_glide_seconds: f64,
    /// *Gamaka* vibrato rate in Hz (`[0.0, 30.0]`).
    pub gamaka_rate_hz: f64,
    /// *Gamaka* vibrato depth in cents (`[0.0, MAX_ORNAMENT_CENTS]`).
    pub gamaka_depth_cents: f64,
    /// Nasal/piercing formant bandpass bank (`<= MAX_FORMANTS = 16`).
    pub formants: Vec<FormantSpec>,
    /// Deterministic PRNG seed for breath micro-turbulence.
    pub seed: u64,
}

impl ShehnaiConfig {
    /// Return default piercing nasal formants adapted cleanly for `sample_rate_hz`.
    pub fn default_formants_for(sample_rate_hz: f64) -> Result<Vec<FormantSpec>, InstrumentError> {
        let sr = validate_sample_rate(sample_rate_hz)?;
        let nyq_safe = (sr * 0.42).min(20_000.0);
        let candidates = [
            FormantSpec {
                freq_hz: 580.0,
                bandwidth_hz: 110.0,
                gain: 1.15,
            },
            FormantSpec {
                freq_hz: 1_220.0,
                bandwidth_hz: 160.0,
                gain: 1.55,
            },
            FormantSpec {
                freq_hz: 2_450.0,
                bandwidth_hz: 240.0,
                gain: 1.40,
            },
            FormantSpec {
                freq_hz: 3_400.0,
                bandwidth_hz: 320.0,
                gain: 0.95,
            },
        ];
        Ok(candidates
            .into_iter()
            .filter(|f| f.freq_hz <= nyq_safe)
            .collect())
    }

    /// Sensible default Shehnai configuration tuned near D4 (`293.66 Hz`).
    pub fn default_for(sample_rate_hz: f64) -> Result<Self, InstrumentError> {
        let sr = validate_sample_rate(sample_rate_hz)?;
        let formants = Self::default_formants_for(sr)?;
        Ok(Self {
            sample_rate_hz: sr,
            base_freq_hz: 293.664_767_917_407_6_f64.min(sr * 0.40),
            breath_pressure: 0.78,
            reed_stiffness: 0.72,
            reed_damping: 0.24,
            nasal_mix: 0.72,
            meend_glide_seconds: 0.05,
            gamaka_rate_hz: 6.2,
            gamaka_depth_cents: 18.0,
            formants,
            seed: 0x5E4A_0001_0000_0001,
        })
    }

    /// Validate and canonicalize every field, rejecting `formants.len() > MAX_FORMANTS`.
    pub fn validate(&self) -> Result<Self, InstrumentError> {
        let sample_rate_hz = validate_sample_rate(self.sample_rate_hz)?;
        let base_freq_hz =
            validate_frequency_hz("base_freq_hz", self.base_freq_hz, sample_rate_hz)?;
        let breath_pressure =
            validate_range_finite("breath_pressure", self.breath_pressure, 0.0, 1.5)?;
        let reed_stiffness =
            validate_positive_range_finite("reed_stiffness", self.reed_stiffness, 0.05, 1.0)?;
        let reed_damping = validate_pole_radius("reed_damping", self.reed_damping)?;
        if reed_damping < 0.0 {
            return Err(InstrumentError::OutOfRange {
                field: "reed_damping",
                detail: format!("must be >= 0.0, got {reed_damping}"),
            });
        }
        let nasal_mix = validate_range_finite("nasal_mix", self.nasal_mix, 0.0, 1.0)?;

        let _ = PitchExpression::new(
            sample_rate_hz,
            base_freq_hz,
            self.meend_glide_seconds,
            self.gamaka_rate_hz,
            self.gamaka_depth_cents,
        )?;

        if self.formants.len() > MAX_FORMANTS {
            return Err(InstrumentError::LimitExceeded {
                limit: "MAX_FORMANTS",
                actual: self.formants.len(),
                max: MAX_FORMANTS,
            });
        }
        let mut formants = Vec::with_capacity(self.formants.len());
        for spec in &self.formants {
            formants.push(spec.validate(sample_rate_hz)?);
        }

        Ok(Self {
            sample_rate_hz,
            base_freq_hz,
            breath_pressure,
            reed_stiffness,
            reed_damping,
            nasal_mix,
            meend_glide_seconds: flush_denormal_unchecked(self.meend_glide_seconds),
            gamaka_rate_hz: flush_denormal_unchecked(self.gamaka_rate_hz),
            gamaka_depth_cents: flush_denormal_unchecked(self.gamaka_depth_cents),
            formants,
            seed: self.seed,
        })
    }
}

/// Quadruple-reed conical oboe waveguide + formant synthesizer.
#[derive(Debug, Clone)]
pub struct Shehnai {
    sample_rate_hz: f64,
    breath_pressure: f64,
    prev_breath_pressure: f64,
    reed_stiffness: f64,
    reed_damping: f64,
    nasal_mix: f64,
    bore_delay: WaveguideDelay,
    bore_loss: OnePoleLoss,
    formants: FormantBank,
    loop_dc: DcBlocker,
    dc_blocker: DcBlocker,
    expr: PitchExpression,
    rng: SplitMix64,
    prev_bell_wave: f64,
    seed: u64,
}

impl Shehnai {
    /// Construct and pre-allocate a [`Shehnai`] from a validated [`ShehnaiConfig`].
    pub fn new(config: ShehnaiConfig) -> Result<Self, InstrumentError> {
        let cfg = config.validate()?;
        let max_delay = ((cfg.sample_rate_hz / MIN_FREQ_HZ).ceil() as usize).max(16);
        let bore_delay = WaveguideDelay::new(max_delay)?;
        let bore_loss = OnePoleLoss::new(cfg.reed_damping)?;
        let formants = FormantBank::new(&cfg.formants, cfg.sample_rate_hz)?;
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
            reed_stiffness: cfg.reed_stiffness,
            reed_damping: cfg.reed_damping,
            nasal_mix: cfg.nasal_mix,
            bore_delay,
            bore_loss,
            formants,
            loop_dc,
            dc_blocker,
            expr,
            rng: SplitMix64::new(cfg.seed),
            prev_bell_wave: 0.0,
            seed: cfg.seed,
        })
    }

    /// Configured sample rate in Hz.
    #[inline]
    pub fn sample_rate_hz(&self) -> f64 {
        self.sample_rate_hz
    }

    /// Number of active nasal formant filters (`<= MAX_FORMANTS`).
    #[inline]
    pub fn formant_count(&self) -> usize {
        self.formants.len()
    }

    /// Current target frequency in Hz.
    pub fn target_frequency_hz(&self) -> Result<f64, InstrumentError> {
        self.expr.target_freq_hz()
    }

    /// Transactionally update breath pressure (`[0.0, 1.5]`).
    pub fn set_breath_pressure(&mut self, pressure: f64) -> Result<(), InstrumentError> {
        let p = validate_range_finite("breath_pressure", pressure, 0.0, 1.5)?;
        self.breath_pressure = p;
        Ok(())
    }

    /// Transactionally update continuous *meend* target frequency in Hz.
    pub fn set_target_frequency(&mut self, freq_hz: f64) -> Result<(), InstrumentError> {
        self.expr.set_target_frequency(freq_hz)
    }

    /// Transactionally update continuous *meend* offset in cents (`[-2400, 2400]`).
    pub fn set_meend_cents(&mut self, cents: f64) -> Result<(), InstrumentError> {
        self.expr.set_meend_cents(cents)
    }

    /// Transactionally configure *gamaka* vibrato.
    pub fn set_gamaka(
        &mut self,
        rate_hz: f64,
        depth_cents: f64,
    ) -> Result<(), InstrumentError> {
        self.expr.set_gamaka(rate_hz, depth_cents)
    }

    /// Transactionally trigger a fast *murki* ornament.
    pub fn trigger_murki(
        &mut self,
        depth_cents: f64,
        duration_seconds: f64,
    ) -> Result<(), InstrumentError> {
        self.expr.trigger_murki(depth_cents, duration_seconds)
    }

    /// Reset waveguide, formant bank, and PRNG state without reallocating.
    pub fn reset(&mut self) {
        self.bore_delay.reset();
        self.bore_loss.reset();
        self.formants.reset();
        self.loop_dc.reset();
        self.dc_blocker.reset();
        self.expr.reset();
        self.rng = SplitMix64::new(self.seed);
        self.prev_breath_pressure = 0.0;
        self.prev_bell_wave = 0.0;
    }

    /// Synthesize one audio sample with zero heap allocation.
    #[inline]
    pub fn process_sample(&mut self) -> Result<f64, InstrumentError> {
        let freq_hz = self.expr.next_freq_hz()?;
        let w = 2.0 * PI * freq_hz / self.sample_rate_hz;
        let g = self.reed_damping;
        let phase_delay = if g > 0.0 && w > 0.0 {
            (g * w.sin()).atan2(1.0 - g * w.cos()) / w
        } else {
            0.0
        };
        let delay_samples = (self.sample_rate_hz / freq_hz - phase_delay).max(2.0);

        let bore_raw = self.bore_delay.read_fractional(delay_samples)?;
        let bore_filtered = self.bore_loss.process(bore_raw)?;
        let bore_ac = self.loop_dc.process(bore_filtered)?;

        // Turn-on breath transient + in-loop AC-coupled conical quadruple-reed valve
        let breath_step = self.breath_pressure - self.prev_breath_pressure;
        self.prev_breath_pressure = self.breath_pressure;
        let noise = self.rng.next_bipolar_f64() * 0.015 * self.breath_pressure;

        let reed_gain = if self.breath_pressure > 0.05 {
            1.15 + 1.25 * self.breath_pressure * (0.4 + 0.6 * self.reed_stiffness)
        } else {
            0.0
        };
        let drive = bore_ac * reed_gain + breath_step * 0.65 + noise;
        if !drive.is_finite() {
            return Err(InstrumentError::NonFiniteOutput);
        }
        let x = drive.clamp(-1.15, 1.15);
        // Asymmetric quadratic + cubic reed saturation yields rich even+odd conical spectrum
        let reed_out = (x - 0.22 * x * x - 0.55 * x * x * x).clamp(-1.0, 1.0);

        let bore_in = safe_soft_clip(0.86 * bore_ac + 0.48 * reed_out)?;
        self.bore_delay.push(bore_in)?;

        // Conical bell radiation high-pass emphasis + nasal formant bank
        let bell_rad = 0.72 * bore_ac - 0.42 * self.prev_bell_wave;
        self.prev_bell_wave = flush_denormal_unchecked(bore_ac);

        let nasal = self.formants.process(bell_rad)?;
        let mixed = (1.0 - self.nasal_mix) * bell_rad + self.nasal_mix * nasal;
        let blocked = self.dc_blocker.process(mixed)?;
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
