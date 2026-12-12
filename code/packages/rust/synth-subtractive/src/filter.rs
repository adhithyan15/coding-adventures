//! Resonant Zero-Delay-Feedback State Variable Filter (`ZdfSvfFilter`) and
//! 24 dB/oct 4-Pole ZDF Ladder Filter (`LadderFilter`) with `tanh` nonlinear
//! saturation, bounded cutoff (`20.0..=0.45 * sr`), proved stability on all
//! finite inputs, and FTZ denormal hygiene (`1e-30`).

use std::f64::consts::PI;

use crate::error::{
    finalize_energy_sq, flush_coeff, flush_denormal, safe_tanh, safe_tanh_scaled,
    validate_block_frames, validate_filter_cutoff, validate_range, validate_sample_rate,
    SynthError, FILTER_NYQUIST_RATIO, MAX_FILTER_DRIVE, MAX_LADDER_RESONANCE, MAX_SVF_RESONANCE,
    MIN_CUTOFF_HZ, MIN_FILTER_DRIVE,
};

/// Filter response mode shared by [`ZdfSvfFilter`] and [`LadderFilter`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FilterMode {
    /// Low-pass response (12 dB/oct SVF, 24 dB/oct Ladder).
    Lowpass,
    /// High-pass response (12 dB/oct SVF, 24 dB/oct Ladder).
    Highpass,
    /// Band-pass response (6 dB/oct per skirt SVF, 12 dB/oct per skirt Ladder).
    Bandpass,
    /// Band-reject / notch response.
    Notch,
}

/// Configuration for [`ZdfSvfFilter`].
#[derive(Debug, Clone, PartialEq)]
pub struct ZdfSvfConfig {
    /// Selected filter response mode.
    pub mode: FilterMode,
    /// Cutoff frequency in Hertz (`20.0..=0.45 * sr`).
    pub cutoff_hz: f64,
    /// Normalized resonance (`0.0..=0.995`, corresponding to damping `k >= 0.01`).
    pub resonance: f64,
    /// Nonlinear `tanh` input saturation drive (`0.1..=10.0`).
    pub drive: f64,
}

impl Default for ZdfSvfConfig {
    fn default() -> Self {
        Self {
            mode: FilterMode::Lowpass,
            cutoff_hz: 1000.0,
            resonance: 0.25,
            drive: 1.0,
        }
    }
}

/// Zero-Delay-Feedback Trapezoidal State Variable Filter (`ZdfSvfFilter`).
///
/// # Stability & Energy Decay
///
/// With integrator gain `g = tan(pi * fc / sr) > 0` and damping
/// `k = 2 * (1 - resonance) >= 0.01`, the trapezoidal state variables
/// `(ic1eq, ic2eq)` satisfy the exact discrete Lyapunov balance:
///
/// ```text
/// E[n] = ic1eq[n]^2 + ic2eq[n]^2
/// E[n] - E[n-1] = 4 * g * v1 * x_in - 4 * g * k * v1^2
/// ```
///
/// On zero input (`x_in = 0`), `E[n] <= E[n-1]` monotonically on every sample,
/// even when `fc` varies per sample. For arbitrary finite `x in [-f64::MAX, f64::MAX]`,
/// `x_in = safe_tanh(drive * x) in [-1, 1]` guarantees `E[n]` and all filter
/// outputs remain strictly bounded and finite.
#[derive(Debug, Clone)]
pub struct ZdfSvfFilter {
    sample_rate_hz: f64,
    config: ZdfSvfConfig,
    g: f64,
    k: f64,
    a1: f64,
    a2: f64,
    a3: f64,
    ic1eq: f64,
    ic2eq: f64,
}

impl ZdfSvfFilter {
    /// Creates a validated [`ZdfSvfFilter`].
    pub fn new(sample_rate_hz: f64, config: ZdfSvfConfig) -> Result<Self, SynthError> {
        let sr = validate_sample_rate(sample_rate_hz)?;
        validate_filter_cutoff(config.cutoff_hz, sr)?;
        validate_range("resonance", config.resonance, 0.0, MAX_SVF_RESONANCE)?;
        validate_range("drive", config.drive, MIN_FILTER_DRIVE, MAX_FILTER_DRIVE)?;

        let mut f = Self {
            sample_rate_hz: sr,
            config,
            g: 0.0,
            k: 0.0,
            a1: 0.0,
            a2: 0.0,
            a3: 0.0,
            ic1eq: 0.0,
            ic2eq: 0.0,
        };
        f.recompute_coeffs();
        Ok(f)
    }

    /// Returns the configured sample rate in Hertz.
    #[must_use]
    pub const fn sample_rate_hz(&self) -> f64 {
        self.sample_rate_hz
    }

    /// Returns the filter configuration.
    #[must_use]
    pub const fn config(&self) -> &ZdfSvfConfig {
        &self.config
    }

    /// Returns the stored normalized integrator gain `g` (guaranteed `0.0` or `>= 1e-30`).
    #[must_use]
    pub const fn g_coeff(&self) -> f64 {
        self.g
    }

    /// Resets integrator state to zero.
    pub fn reset(&mut self) {
        self.ic1eq = 0.0;
        self.ic2eq = 0.0;
    }

    /// Updates filter cutoff, resonance, and drive (**CWE-20**).
    pub fn set_params(
        &mut self,
        cutoff_hz: f64,
        resonance: f64,
        drive: f64,
    ) -> Result<(), SynthError> {
        let fc = validate_filter_cutoff(cutoff_hz, self.sample_rate_hz)?;
        let res = validate_range("resonance", resonance, 0.0, MAX_SVF_RESONANCE)?;
        let drv = validate_range("drive", drive, MIN_FILTER_DRIVE, MAX_FILTER_DRIVE)?;
        self.config.cutoff_hz = fc;
        self.config.resonance = res;
        self.config.drive = drv;
        self.recompute_coeffs();
        Ok(())
    }

    /// Updates filter cutoff frequency in Hertz (`20.0..=0.45 * sr`).
    pub fn set_cutoff(&mut self, cutoff_hz: f64) -> Result<(), SynthError> {
        let fc = validate_filter_cutoff(cutoff_hz, self.sample_rate_hz)?;
        self.config.cutoff_hz = fc;
        self.recompute_coeffs();
        Ok(())
    }

    /// Clamps and updates cutoff frequency for real-time per-sample envelope/LFO modulation.
    #[inline]
    pub(crate) fn set_cutoff_clamped(&mut self, cutoff_hz: f64) {
        let max_hz = (FILTER_NYQUIST_RATIO * self.sample_rate_hz).max(MIN_CUTOFF_HZ);
        let fc = if cutoff_hz.is_finite() {
            cutoff_hz.clamp(MIN_CUTOFF_HZ, max_hz)
        } else {
            self.config.cutoff_hz
        };
        if (fc - self.config.cutoff_hz).abs() > 1.0e-9 {
            self.config.cutoff_hz = fc;
            self.recompute_coeffs();
        }
    }

    /// Changes filter output mode without resetting integrator state.
    pub fn set_mode(&mut self, mode: FilterMode) {
        self.config.mode = mode;
    }

    fn recompute_coeffs(&mut self) {
        let g = (PI * self.config.cutoff_hz / self.sample_rate_hz).tan();
        let k = 2.0 * (1.0 - self.config.resonance);
        let a1 = 1.0 / (1.0 + g * (g + k));
        let a2 = g * a1;
        let a3 = g * a2;
        self.g = flush_coeff(g);
        self.k = flush_coeff(k);
        self.a1 = flush_coeff(a1);
        self.a2 = flush_coeff(a2);
        self.a3 = flush_coeff(a3);
    }

    /// Returns stored Lyapunov state energy `ic1eq^2 + ic2eq^2`, clamped and FTZ-flushed.
    #[must_use]
    pub fn total_energy_sq(&self) -> f64 {
        finalize_energy_sq(self.ic1eq * self.ic1eq + self.ic2eq * self.ic2eq)
    }

    /// Processes a single sample with `tanh` input saturation and FTZ flushing.
    #[inline]
    pub fn process_sample(&mut self, x: f64) -> Result<f64, SynthError> {
        let x_in = safe_tanh_scaled(x, self.config.drive)?;
        let v3 = x_in - self.ic2eq;
        let v1 = self.a1 * self.ic1eq + self.a2 * v3;
        let v2 = self.ic2eq + self.a2 * self.ic1eq + self.a3 * v3;

        self.ic1eq = flush_denormal(2.0 * v1 - self.ic1eq)?;
        self.ic2eq = flush_denormal(2.0 * v2 - self.ic2eq)?;

        let y = match self.config.mode {
            FilterMode::Lowpass => v2,
            FilterMode::Bandpass => v1,
            FilterMode::Highpass => x_in - self.k * v1 - v2,
            FilterMode::Notch => x_in - self.k * v1,
        };
        flush_denormal(y)
    }

    /// Processes `input` into `output` transactionally: never mutates `output` or `self` on error.
    pub fn process_block(&mut self, input: &[f64], output: &mut [f64]) -> Result<(), SynthError> {
        if input.len() != output.len() {
            return Err(SynthError::ShapeMismatch {
                detail: format!("input len {} != output len {}", input.len(), output.len()),
            });
        }
        let frames = validate_block_frames(input.len())?;
        if frames == 0 {
            return Ok(());
        }
        let mut staged = self.clone();
        let mut out = Vec::with_capacity(frames);
        for &x in input {
            out.push(staged.process_sample(x)?);
        }
        *self = staged;
        output.copy_from_slice(&out);
        Ok(())
    }

    /// Processes a block in-place transactionally: never mutates `buf` or `self` on error.
    pub fn process_block_in_place(&mut self, buf: &mut [f64]) -> Result<(), SynthError> {
        let frames = validate_block_frames(buf.len())?;
        if frames == 0 {
            return Ok(());
        }
        let mut staged = self.clone();
        let mut out = Vec::with_capacity(frames);
        for &x in buf.iter() {
            out.push(staged.process_sample(x)?);
        }
        *self = staged;
        buf.copy_from_slice(&out);
        Ok(())
    }
}

/// Configuration for [`LadderFilter`] (24 dB/oct 4-pole ZDF resonant ladder).
#[derive(Debug, Clone, PartialEq)]
pub struct LadderFilterConfig {
    /// Selected filter response mode.
    pub mode: FilterMode,
    /// Cutoff frequency in Hertz (`20.0..=0.45 * sr`).
    pub cutoff_hz: f64,
    /// Normalized resonance (`0.0..=0.99`, mapped to `k = 4 * resonance <= 3.96 < 4.0`).
    pub resonance: f64,
    /// Nonlinear `tanh` saturation drive (`0.1..=10.0`).
    pub drive: f64,
}

impl Default for LadderFilterConfig {
    fn default() -> Self {
        Self {
            mode: FilterMode::Lowpass,
            cutoff_hz: 1000.0,
            resonance: 0.25,
            drive: 1.0,
        }
    }
}

/// 24 dB/oct 4-Pole Zero-Delay-Feedback Nonlinear Ladder Filter (`LadderFilter`).
///
/// Combines four cascaded TPT 1-pole stages with closed-form zero-delay global
/// feedback (`k = 4 * resonance <= 3.96 < 4.0`) and odd sector-bounded `tanh`
/// saturation (`2 * tanh(0.5 * u0)`), yielding Oberheim/Xpander pole-mixing
/// `Lowpass`, `Highpass`, `Bandpass`, and `Notch` responses that stay strictly
/// bounded and finite for all finite inputs.
#[derive(Debug, Clone)]
pub struct LadderFilter {
    sample_rate_hz: f64,
    config: LadderFilterConfig,
    g: f64,
    big_g: f64,
    h: f64,
    k: f64,
    s: [f64; 4],
}

impl LadderFilter {
    /// Creates a validated [`LadderFilter`].
    pub fn new(sample_rate_hz: f64, config: LadderFilterConfig) -> Result<Self, SynthError> {
        let sr = validate_sample_rate(sample_rate_hz)?;
        validate_filter_cutoff(config.cutoff_hz, sr)?;
        validate_range("resonance", config.resonance, 0.0, MAX_LADDER_RESONANCE)?;
        validate_range("drive", config.drive, MIN_FILTER_DRIVE, MAX_FILTER_DRIVE)?;

        let mut f = Self {
            sample_rate_hz: sr,
            config,
            g: 0.0,
            big_g: 0.0,
            h: 0.0,
            k: 0.0,
            s: [0.0; 4],
        };
        f.recompute_coeffs();
        Ok(f)
    }

    /// Returns the configured sample rate in Hertz.
    #[must_use]
    pub const fn sample_rate_hz(&self) -> f64 {
        self.sample_rate_hz
    }

    /// Returns the filter configuration.
    #[must_use]
    pub const fn config(&self) -> &LadderFilterConfig {
        &self.config
    }

    /// Returns the stored normalized integrator gain `g` (guaranteed `0.0` or `>= 1e-30`).
    #[must_use]
    pub const fn g_coeff(&self) -> f64 {
        self.g
    }

    /// Resets all 4 integrator states to zero.
    pub fn reset(&mut self) {
        self.s = [0.0; 4];
    }

    /// Updates cutoff, resonance, and drive (**CWE-20**).
    pub fn set_params(
        &mut self,
        cutoff_hz: f64,
        resonance: f64,
        drive: f64,
    ) -> Result<(), SynthError> {
        let fc = validate_filter_cutoff(cutoff_hz, self.sample_rate_hz)?;
        let res = validate_range("resonance", resonance, 0.0, MAX_LADDER_RESONANCE)?;
        let drv = validate_range("drive", drive, MIN_FILTER_DRIVE, MAX_FILTER_DRIVE)?;
        self.config.cutoff_hz = fc;
        self.config.resonance = res;
        self.config.drive = drv;
        self.recompute_coeffs();
        Ok(())
    }

    /// Updates filter cutoff frequency in Hertz (`20.0..=0.45 * sr`).
    pub fn set_cutoff(&mut self, cutoff_hz: f64) -> Result<(), SynthError> {
        let fc = validate_filter_cutoff(cutoff_hz, self.sample_rate_hz)?;
        self.config.cutoff_hz = fc;
        self.recompute_coeffs();
        Ok(())
    }

    /// Clamps and updates cutoff frequency for real-time per-sample envelope/LFO modulation.
    #[inline]
    pub(crate) fn set_cutoff_clamped(&mut self, cutoff_hz: f64) {
        let max_hz = (FILTER_NYQUIST_RATIO * self.sample_rate_hz).max(MIN_CUTOFF_HZ);
        let fc = if cutoff_hz.is_finite() {
            cutoff_hz.clamp(MIN_CUTOFF_HZ, max_hz)
        } else {
            self.config.cutoff_hz
        };
        if (fc - self.config.cutoff_hz).abs() > 1.0e-9 {
            self.config.cutoff_hz = fc;
            self.recompute_coeffs();
        }
    }

    /// Changes filter output mode without resetting state.
    pub fn set_mode(&mut self, mode: FilterMode) {
        self.config.mode = mode;
    }

    fn recompute_coeffs(&mut self) {
        let g = (PI * self.config.cutoff_hz / self.sample_rate_hz).tan();
        let h = 1.0 / (1.0 + g);
        let big_g = g * h;
        let k = 4.0 * self.config.resonance;
        self.g = flush_coeff(g);
        self.big_g = flush_coeff(big_g);
        self.h = flush_coeff(h);
        self.k = flush_coeff(k);
    }

    /// Returns summed squared state energy `sum_i s[i]^2`, clamped and FTZ-flushed.
    #[must_use]
    pub fn total_energy_sq(&self) -> f64 {
        let sum = self.s[0] * self.s[0]
            + self.s[1] * self.s[1]
            + self.s[2] * self.s[2]
            + self.s[3] * self.s[3];
        finalize_energy_sq(sum)
    }

    /// Processes a single sample with `tanh` nonlinear saturation and FTZ flushing.
    #[inline]
    pub fn process_sample(&mut self, x: f64) -> Result<f64, SynthError> {
        let x_in = safe_tanh_scaled(x, self.config.drive)?;
        let g1 = self.big_g;
        let g2 = g1 * g1;
        let g3 = g2 * g1;
        let g4 = g2 * g2;

        let s_sum = self.h * (g3 * self.s[0] + g2 * self.s[1] + g1 * self.s[2] + self.s[3]);
        let u0 = (x_in - self.k * s_sum) / (1.0 + self.k * g4);
        let u0_sat = 2.0 * safe_tanh(0.5 * u0);

        let v1 = (u0_sat - self.s[0]) * g1;
        let y1 = v1 + self.s[0];
        self.s[0] = flush_denormal(y1 + v1)?;

        let v2 = (y1 - self.s[1]) * g1;
        let y2 = v2 + self.s[1];
        self.s[1] = flush_denormal(y2 + v2)?;

        let v3 = (y2 - self.s[2]) * g1;
        let y3 = v3 + self.s[2];
        self.s[2] = flush_denormal(y3 + v3)?;

        let v4 = (y3 - self.s[3]) * g1;
        let y4 = v4 + self.s[3];
        self.s[3] = flush_denormal(y4 + v4)?;

        let out = match self.config.mode {
            FilterMode::Lowpass => y4,
            FilterMode::Highpass => u0_sat - 4.0 * y1 + 6.0 * y2 - 4.0 * y3 + y4,
            FilterMode::Bandpass => 4.0 * (y2 - 2.0 * y3 + y4),
            FilterMode::Notch => u0_sat - 4.0 * y1 + 8.0 * y2 - 8.0 * y3 + 4.0 * y4,
        };
        flush_denormal(out)
    }

    /// Processes `input` into `output` transactionally: never mutates `output` or `self` on error.
    pub fn process_block(&mut self, input: &[f64], output: &mut [f64]) -> Result<(), SynthError> {
        if input.len() != output.len() {
            return Err(SynthError::ShapeMismatch {
                detail: format!("input len {} != output len {}", input.len(), output.len()),
            });
        }
        let frames = validate_block_frames(input.len())?;
        if frames == 0 {
            return Ok(());
        }
        let mut staged = self.clone();
        let mut out = Vec::with_capacity(frames);
        for &x in input {
            out.push(staged.process_sample(x)?);
        }
        *self = staged;
        output.copy_from_slice(&out);
        Ok(())
    }

    /// Processes a block in-place transactionally: never mutates `buf` or `self` on error.
    pub fn process_block_in_place(&mut self, buf: &mut [f64]) -> Result<(), SynthError> {
        let frames = validate_block_frames(buf.len())?;
        if frames == 0 {
            return Ok(());
        }
        let mut staged = self.clone();
        let mut out = Vec::with_capacity(frames);
        for &x in buf.iter() {
            out.push(staged.process_sample(x)?);
        }
        *self = staged;
        buf.copy_from_slice(&out);
        Ok(())
    }
}
