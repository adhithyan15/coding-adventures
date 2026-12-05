//! Shared physical waveguide, passive filter, formant bank, PRNG, and
//! *meend*/*gamaka*/*murki* expression primitives (`IND03`).
//!
//! All state buffers are pre-allocated at construction time so `process_sample`
//! and `render_block` perform zero heap allocations.

use std::f64::consts::PI;

use crate::error::{
    cents_to_ratio, clamp_derived_freq_hz, flush_denormal_unchecked, validate_frequency_hz,
    validate_pole_radius, validate_positive_range_finite, validate_range_finite,
    validate_sample_rate, InstrumentError, MAX_DELAY_SAMPLES, MAX_FORMANTS, MAX_GLIDE_SECONDS,
    MAX_MEEND_CENTS, MAX_ORNAMENT_CENTS, MAX_POLE_RADIUS,
};

/// Deterministic SplitMix64 PRNG for breath turbulence and micro-jitter.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SplitMix64 {
    state: u64,
}

impl SplitMix64 {
    /// Construct a PRNG from a deterministic 64-bit seed.
    pub const fn new(seed: u64) -> Self {
        Self { state: seed }
    }

    /// Advance and return the next 64-bit pseudo-random word.
    #[inline]
    pub fn next_u64(&mut self) -> u64 {
        self.state = self.state.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.state;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    /// Return a deterministic uniform sample in `[0.0, 1.0)`.
    #[inline]
    pub fn next_unit_f64(&mut self) -> f64 {
        ((self.next_u64() >> 11) as f64) / ((1u64 << 53) as f64)
    }

    /// Return a deterministic uniform sample in `[-1.0, 1.0)`.
    #[inline]
    pub fn next_bipolar_f64(&mut self) -> f64 {
        flush_denormal_unchecked(self.next_unit_f64() * 2.0 - 1.0)
    }
}

/// Pre-allocated circular waveguide delay line with passive fractional interpolation.
#[derive(Debug, Clone)]
pub struct WaveguideDelay {
    buffer: Vec<f64>,
    write_idx: usize,
    max_delay: usize,
}

impl WaveguideDelay {
    /// Pre-allocate a circular delay buffer supporting up to `max_delay_samples`.
    pub fn new(max_delay_samples: usize) -> Result<Self, InstrumentError> {
        if max_delay_samples == 0 {
            return Err(InstrumentError::OutOfRange {
                field: "max_delay_samples",
                detail: "must be >= 1".to_string(),
            });
        }
        if max_delay_samples > MAX_DELAY_SAMPLES {
            return Err(InstrumentError::LimitExceeded {
                limit: "MAX_DELAY_SAMPLES",
                actual: max_delay_samples,
                max: MAX_DELAY_SAMPLES,
            });
        }
        let len = max_delay_samples + 4;
        Ok(Self {
            buffer: vec![0.0; len],
            write_idx: 0,
            max_delay: max_delay_samples,
        })
    }

    /// Return the configured maximum delay length in samples.
    #[inline]
    pub fn max_delay(&self) -> usize {
        self.max_delay
    }

    /// Zero all delay-line samples without reallocating.
    pub fn reset(&mut self) {
        self.buffer.fill(0.0);
        self.write_idx = 0;
    }

    /// Read a fractional sample `delay_samples` behind the write head using passive
    /// linear interpolation (unconditionally bounded `<= 1` during rapid *meend*).
    #[inline]
    pub fn read_fractional(&self, delay_samples: f64) -> Result<f64, InstrumentError> {
        if !delay_samples.is_finite() {
            return Err(InstrumentError::NonFiniteOutput);
        }
        let upper = self.max_delay as f64;
        let clamped = delay_samples.clamp(1.0, upper);
        let int_part = clamped.floor() as usize;
        let frac = clamped - (int_part as f64);
        let len = self.buffer.len();
        let idx0 = (self.write_idx + len - int_part) % len;
        let idx1 = if idx0 == 0 { len - 1 } else { idx0 - 1 };
        let s0 = self.buffer[idx0];
        let s1 = self.buffer[idx1];
        let out = s0 + frac * (s1 - s0);
        if !out.is_finite() {
            return Err(InstrumentError::NonFiniteOutput);
        }
        Ok(flush_denormal_unchecked(out))
    }

    /// Write a finite, FTZ-sanitized sample into the delay line and advance the head.
    #[inline]
    pub fn push(&mut self, sample: f64) -> Result<(), InstrumentError> {
        if !sample.is_finite() {
            return Err(InstrumentError::NonFiniteOutput);
        }
        self.buffer[self.write_idx] = flush_denormal_unchecked(sample);
        self.write_idx = (self.write_idx + 1) % self.buffer.len();
        Ok(())
    }
}

/// Passive, DC-preserving one-pole lowpass / reflection damping filter.
///
/// Difference equation: `y[n] = (1 - g) * x[n] + g * y[n - 1]` with `g in [0, MAX_POLE_RADIUS]`.
/// DC gain is identically `1.0`, and pole magnitude satisfies `|p| = g < 1`.
#[derive(Debug, Clone)]
pub struct OnePoleLoss {
    g: f64,
    state: f64,
}

impl OnePoleLoss {
    /// Construct a one-pole loss filter with pole `g` in `[0.0, MAX_POLE_RADIUS]`.
    pub fn new(g: f64) -> Result<Self, InstrumentError> {
        let g = validate_pole_radius("damping", g)?;
        if g < 0.0 {
            return Err(InstrumentError::OutOfRange {
                field: "damping",
                detail: format!("must be >= 0.0, got {g}"),
            });
        }
        Ok(Self { g, state: 0.0 })
    }

    /// Update the damping pole transactionally.
    pub fn set_damping(&mut self, g: f64) -> Result<(), InstrumentError> {
        let validated = validate_pole_radius("damping", g)?;
        if validated < 0.0 {
            return Err(InstrumentError::OutOfRange {
                field: "damping",
                detail: format!("must be >= 0.0, got {validated}"),
            });
        }
        self.g = validated;
        Ok(())
    }

    /// Reset internal filter state.
    pub fn reset(&mut self) {
        self.state = 0.0;
    }

    /// Process one sample with FTZ and non-finite guards.
    #[inline]
    pub fn process(&mut self, x: f64) -> Result<f64, InstrumentError> {
        if !x.is_finite() {
            return Err(InstrumentError::NonFiniteOutput);
        }
        let next = (1.0 - self.g) * x + self.g * self.state;
        if !next.is_finite() {
            return Err(InstrumentError::NonFiniteOutput);
        }
        let clean = flush_denormal_unchecked(next);
        self.state = clean;
        Ok(clean)
    }
}

/// First-order passive DC blocker (`|r| < 1`, `||H||_inf == 1.0`):
/// `y[n] = ((1 + r) / 2) * (x[n] - x[n-1]) + r * y[n-1]`.
#[derive(Debug, Clone)]
pub struct DcBlocker {
    r: f64,
    gain: f64,
    x_prev: f64,
    y_prev: f64,
}

impl DcBlocker {
    /// Create a passive DC blocker with pole `r` in `[0.95, MAX_POLE_RADIUS]`.
    pub fn new(r: f64) -> Result<Self, InstrumentError> {
        let r = validate_range_finite("dc_blocker_pole", r, 0.95, MAX_POLE_RADIUS)?;
        Ok(Self {
            r,
            gain: 0.5 * (1.0 + r),
            x_prev: 0.0,
            y_prev: 0.0,
        })
    }

    /// Reset filter state.
    pub fn reset(&mut self) {
        self.x_prev = 0.0;
        self.y_prev = 0.0;
    }

    /// Process one sample with FTZ and non-finite guards.
    #[inline]
    pub fn process(&mut self, x: f64) -> Result<f64, InstrumentError> {
        if !x.is_finite() {
            return Err(InstrumentError::NonFiniteOutput);
        }
        let y = self.gain * (x - self.x_prev) + self.r * self.y_prev;
        if !y.is_finite() {
            return Err(InstrumentError::NonFiniteOutput);
        }
        self.x_prev = flush_denormal_unchecked(x);
        self.y_prev = flush_denormal_unchecked(y);
        Ok(self.y_prev)
    }
}

/// Configuration for a single formant bandpass resonator.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FormantSpec {
    /// Center frequency in Hz, clamped/validated within `[MIN_FREQ_HZ, (sr * 0.45).min(MAX_FREQ_HZ)]`.
    pub freq_hz: f64,
    /// 3 dB bandwidth in Hz (`[5.0, 10_000.0]`).
    pub bandwidth_hz: f64,
    /// Linear resonator gain (`[0.0, 4.0]`).
    pub gain: f64,
}

impl FormantSpec {
    /// Validate and canonicalize all fields (`-0.0` / subnormals flushed, positive fields > `1e-30`).
    pub fn validate(&self, sample_rate_hz: f64) -> Result<Self, InstrumentError> {
        let sr = validate_sample_rate(sample_rate_hz)?;
        let freq_hz = validate_frequency_hz("formant.freq_hz", self.freq_hz, sr)?;
        let bw_upper = (sr * 0.40).min(10_000.0);
        let bandwidth_hz =
            validate_positive_range_finite("formant.bandwidth_hz", self.bandwidth_hz, 5.0, bw_upper)?;
        let gain = validate_range_finite("formant.gain", self.gain, 0.0, 4.0)?;
        Ok(Self {
            freq_hz,
            bandwidth_hz,
            gain,
        })
    }
}

/// Second-order constant-peak bandpass resonator with strict passive pole `|p| = r < 1`.
///
/// Zero gain at DC (`z = 1`) and Nyquist (`z = -1`), preventing DC accumulation.
#[derive(Debug, Clone)]
pub struct FormantFilter {
    a1: f64,
    a2: f64,
    b0: f64,
    x1: f64,
    x2: f64,
    y1: f64,
    y2: f64,
    pole_radius: f64,
}

impl FormantFilter {
    /// Construct a resonator from a validated [`FormantSpec`] and sample rate.
    pub fn new(spec: FormantSpec, sample_rate_hz: f64) -> Result<Self, InstrumentError> {
        let spec = spec.validate(sample_rate_hz)?;
        let r_raw = (-PI * spec.bandwidth_hz / sample_rate_hz).exp();
        let r = validate_pole_radius("formant.pole_radius", r_raw.clamp(0.0, MAX_POLE_RADIUS))?;
        let w0 = 2.0 * PI * spec.freq_hz / sample_rate_hz;
        let a1 = -2.0 * r * w0.cos();
        let a2 = r * r;
        let b0 = spec.gain * (1.0 - r);
        Ok(Self {
            a1: flush_denormal_unchecked(a1),
            a2: flush_denormal_unchecked(a2),
            b0: flush_denormal_unchecked(b0),
            x1: 0.0,
            x2: 0.0,
            y1: 0.0,
            y2: 0.0,
            pole_radius: r,
        })
    }

    /// Return the guaranteed passive pole radius `|p| < 1`.
    #[inline]
    pub fn pole_radius(&self) -> f64 {
        self.pole_radius
    }

    /// Reset resonator delay registers.
    pub fn reset(&mut self) {
        self.x1 = 0.0;
        self.x2 = 0.0;
        self.y1 = 0.0;
        self.y2 = 0.0;
    }

    /// Process one sample with FTZ and non-finite checks.
    #[inline]
    pub fn process(&mut self, x: f64) -> Result<f64, InstrumentError> {
        if !x.is_finite() {
            return Err(InstrumentError::NonFiniteOutput);
        }
        let y = self.b0 * (x - self.x2) - self.a1 * self.y1 - self.a2 * self.y2;
        if !y.is_finite() {
            return Err(InstrumentError::NonFiniteOutput);
        }
        self.x2 = self.x1;
        self.x1 = flush_denormal_unchecked(x);
        self.y2 = self.y1;
        self.y1 = flush_denormal_unchecked(y);
        Ok(self.y1)
    }
}

/// Parallel bank of up to `MAX_FORMANTS = 16` passive bandpass formant resonators.
#[derive(Debug, Clone)]
pub struct FormantBank {
    filters: Vec<FormantFilter>,
}

impl FormantBank {
    /// Construct a formant bank, failing closed if `sample_rate_hz` is invalid or `specs.len() > MAX_FORMANTS`.
    pub fn new(specs: &[FormantSpec], sample_rate_hz: f64) -> Result<Self, InstrumentError> {
        let sr = validate_sample_rate(sample_rate_hz)?;
        if specs.len() > MAX_FORMANTS {
            return Err(InstrumentError::LimitExceeded {
                limit: "MAX_FORMANTS",
                actual: specs.len(),
                max: MAX_FORMANTS,
            });
        }
        let mut filters = Vec::with_capacity(specs.len());
        for &spec in specs {
            filters.push(FormantFilter::new(spec, sr)?);
        }
        Ok(Self { filters })
    }

    /// Number of active formant filters (`<= MAX_FORMANTS`).
    #[inline]
    pub fn len(&self) -> usize {
        self.filters.len()
    }

    /// Whether the formant bank is empty.
    #[inline]
    pub fn is_empty(&self) -> bool {
        self.filters.is_empty()
    }

    /// Reset all filters in the bank without reallocating.
    pub fn reset(&mut self) {
        for f in &mut self.filters {
            f.reset();
        }
    }

    /// Process one sample across all resonators (scaled by `1 / sqrt(N)` when non-empty).
    #[inline]
    pub fn process(&mut self, x: f64) -> Result<f64, InstrumentError> {
        if !x.is_finite() {
            return Err(InstrumentError::NonFiniteOutput);
        }
        if self.filters.is_empty() {
            return Ok(0.0);
        }
        let mut sum = 0.0;
        for f in &mut self.filters {
            sum += f.process(x)?;
        }
        let norm = 1.0 / (self.filters.len() as f64).sqrt();
        let out = sum * norm;
        if !out.is_finite() {
            return Err(InstrumentError::NonFiniteOutput);
        }
        Ok(flush_denormal_unchecked(out))
    }
}

/// Continuous *meend* (portamento glide), *gamaka* (*kampita* vibrato), and
/// *murki* (fast ornamental turn) pitch expression controller.
#[derive(Debug, Clone)]
pub struct PitchExpression {
    base_freq_hz: f64,
    current_cents: f64,
    target_cents: f64,
    glide_seconds: f64,
    glide_coeff: f64,
    gamaka_rate_hz: f64,
    gamaka_depth_cents: f64,
    gamaka_phase: f64,
    murki_depth_cents: f64,
    murki_total_samples: usize,
    murki_elapsed_samples: usize,
    sample_rate_hz: f64,
}

impl PitchExpression {
    /// Construct a pitch expression controller with validated parameters.
    pub fn new(
        sample_rate_hz: f64,
        base_freq_hz: f64,
        glide_seconds: f64,
        gamaka_rate_hz: f64,
        gamaka_depth_cents: f64,
    ) -> Result<Self, InstrumentError> {
        let sample_rate_hz = validate_sample_rate(sample_rate_hz)?;
        let base_freq_hz = validate_frequency_hz("base_freq_hz", base_freq_hz, sample_rate_hz)?;
        let glide_seconds =
            validate_range_finite("meend_glide_seconds", glide_seconds, 0.0, MAX_GLIDE_SECONDS)?;
        let gamaka_rate_hz =
            validate_range_finite("gamaka_rate_hz", gamaka_rate_hz, 0.0, 30.0)?;
        let gamaka_depth_cents = validate_range_finite(
            "gamaka_depth_cents",
            gamaka_depth_cents,
            0.0,
            MAX_ORNAMENT_CENTS,
        )?;
        let glide_coeff = Self::compute_glide_coeff(glide_seconds, sample_rate_hz);
        Ok(Self {
            base_freq_hz,
            current_cents: 0.0,
            target_cents: 0.0,
            glide_seconds,
            glide_coeff,
            gamaka_rate_hz,
            gamaka_depth_cents,
            gamaka_phase: 0.0,
            murki_depth_cents: 0.0,
            murki_total_samples: 0,
            murki_elapsed_samples: 0,
            sample_rate_hz,
        })
    }

    #[inline]
    fn compute_glide_coeff(glide_seconds: f64, sample_rate_hz: f64) -> f64 {
        if glide_seconds <= 0.0 {
            0.0
        } else {
            let tau_samples = glide_seconds * sample_rate_hz;
            (-1.0 / tau_samples.max(1.0)).exp().clamp(0.0, MAX_POLE_RADIUS)
        }
    }

    /// Current target frequency (base + target meend cents) clamped to derived bounds.
    pub fn target_freq_hz(&self) -> Result<f64, InstrumentError> {
        let ratio = cents_to_ratio(self.target_cents)?;
        clamp_derived_freq_hz(self.base_freq_hz * ratio, self.sample_rate_hz)
    }

    /// Current smoothed meend offset in cents.
    #[inline]
    pub fn current_cents(&self) -> f64 {
        self.current_cents
    }

    /// Set continuous *meend* bend offset in cents (`[-MAX_MEEND_CENTS, MAX_MEEND_CENTS]`).
    pub fn set_meend_cents(&mut self, cents: f64) -> Result<(), InstrumentError> {
        let validated =
            validate_range_finite("meend_cents", cents, -MAX_MEEND_CENTS, MAX_MEEND_CENTS)?;
        self.target_cents = validated;
        Ok(())
    }

    /// Set target frequency while preserving continuous *meend* pitch trajectory.
    pub fn set_target_frequency(&mut self, freq_hz: f64) -> Result<(), InstrumentError> {
        let f = validate_frequency_hz("target_freq_hz", freq_hz, self.sample_rate_hz)?;
        let shift_cents = 1_200.0 * (self.base_freq_hz / f).log2();
        if !shift_cents.is_finite() {
            return Err(InstrumentError::NonFiniteOutput);
        }
        let next_current = flush_denormal_unchecked((self.current_cents + shift_cents).clamp(-12_000.0, 12_000.0));
        self.base_freq_hz = f;
        self.current_cents = next_current;
        self.target_cents = 0.0;
        Ok(())
    }

    /// Set *meend* portamento glide time in seconds.
    pub fn set_glide_seconds(&mut self, seconds: f64) -> Result<(), InstrumentError> {
        let validated =
            validate_range_finite("meend_glide_seconds", seconds, 0.0, MAX_GLIDE_SECONDS)?;
        self.glide_seconds = validated;
        self.glide_coeff = Self::compute_glide_coeff(validated, self.sample_rate_hz);
        Ok(())
    }

    /// Configure periodic *gamaka* (*kampita*) pitch oscillation.
    pub fn set_gamaka(
        &mut self,
        rate_hz: f64,
        depth_cents: f64,
    ) -> Result<(), InstrumentError> {
        let rate = validate_range_finite("gamaka_rate_hz", rate_hz, 0.0, 30.0)?;
        let depth = validate_range_finite(
            "gamaka_depth_cents",
            depth_cents,
            0.0,
            MAX_ORNAMENT_CENTS,
        )?;
        self.gamaka_rate_hz = rate;
        self.gamaka_depth_cents = depth;
        Ok(())
    }

    /// Trigger a fast ornamental *murki* pitch turn over `duration_seconds`.
    pub fn trigger_murki(
        &mut self,
        depth_cents: f64,
        duration_seconds: f64,
    ) -> Result<(), InstrumentError> {
        let depth = validate_range_finite(
            "murki_depth_cents",
            depth_cents,
            -MAX_ORNAMENT_CENTS,
            MAX_ORNAMENT_CENTS,
        )?;
        let dur = validate_positive_range_finite("murki_duration_seconds", duration_seconds, 0.005, 1.0)?;
        let total = (dur * self.sample_rate_hz).round().max(1.0) as usize;
        self.murki_depth_cents = depth;
        self.murki_total_samples = total;
        self.murki_elapsed_samples = 0;
        Ok(())
    }

    /// Reset expression phase and offsets to zero.
    pub fn reset(&mut self) {
        self.current_cents = 0.0;
        self.target_cents = 0.0;
        self.gamaka_phase = 0.0;
        self.murki_depth_cents = 0.0;
        self.murki_total_samples = 0;
        self.murki_elapsed_samples = 0;
    }

    /// Advance one sample and return the derived frequency clamped to `[MIN_FREQ_HZ, (sr * 0.45).min(MAX_FREQ_HZ)]`.
    #[inline]
    pub fn next_freq_hz(&mut self) -> Result<f64, InstrumentError> {
        // 1. Continuous meend glide
        if self.glide_coeff == 0.0 {
            self.current_cents = self.target_cents;
        } else {
            let next = self.target_cents
                + self.glide_coeff * (self.current_cents - self.target_cents);
            self.current_cents = flush_denormal_unchecked(next);
        }

        // 2. Periodic gamaka (kampita)
        let gamaka_cents = if self.gamaka_rate_hz > 0.0 && self.gamaka_depth_cents > 0.0 {
            self.gamaka_phase =
                (self.gamaka_phase + self.gamaka_rate_hz / self.sample_rate_hz).fract();
            let s = (2.0 * PI * self.gamaka_phase).sin();
            flush_denormal_unchecked(self.gamaka_depth_cents * s)
        } else {
            0.0
        };

        // 3. Fast ornamental murki turn (raised-sine turn shape)
        let murki_cents = if self.murki_elapsed_samples < self.murki_total_samples {
            let u = (self.murki_elapsed_samples as f64) / (self.murki_total_samples as f64);
            self.murki_elapsed_samples += 1;
            let turn = (2.0 * PI * u).sin() * (PI * u).sin();
            flush_denormal_unchecked(self.murki_depth_cents * turn)
        } else {
            0.0
        };

        let total_cents = (self.current_cents + gamaka_cents + murki_cents).clamp(-12_000.0, 12_000.0);
        let ratio = cents_to_ratio(total_cents)?;
        clamp_derived_freq_hz(self.base_freq_hz * ratio, self.sample_rate_hz)
    }
}
