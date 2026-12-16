//! Passive coupled-form modal resonators, Helmholtz air cavity, and strike excitation (`IND04`).
//!
//! Every modal resonator uses a 2D state-space rotation form:
//!
//! ```text
//! u[n+1] = r * (cos(w) * u[n] - sin(w) * v[n]) + g * x[n]
//! v[n+1] = r * (sin(w) * u[n] + cos(w) * v[n])
//! ```
//!
//! Because the rotation matrix `R(w)` is orthogonal (`||R(w)||_2 = 1`), the
//! poles remain strictly inside the unit circle (`|p| = r <= MAX_POLE_RADIUS < 1`)
//! even during continuous heel-pressure *meend* or *gumki* frequency modulation.

use std::f64::consts::TAU;

use crate::error::{
    cents_to_ratio, clamp_derived_freq_hz, flush_denormal_unchecked, validate_coupling,
    validate_frequency_hz, validate_mode_count, validate_pole_radius,
    validate_positive_range_finite, validate_range_finite, validate_sample_rate, validate_unit,
    MAX_BEND_CENTS, MAX_DECAY_SECONDS, MAX_MODES, MAX_POLE_RADIUS, PercussionError,
};

/// Deterministic SplitMix64 PRNG (zero ambient entropy, zero external crate dependencies).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SplitMix64 {
    state: u64,
}

impl SplitMix64 {
    /// Create a new generator from a 64-bit seed.
    #[inline]
    pub const fn new(seed: u64) -> Self {
        Self { state: seed }
    }

    /// Advance and return the next uniformly distributed `u64`.
    #[inline]
    pub fn next_u64(&mut self) -> u64 {
        self.state = self.state.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.state;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    /// Return a deterministic sample in `[-1.0, 1.0]`.
    #[inline]
    pub fn next_bipolar(&mut self) -> f64 {
        let unit = ((self.next_u64() >> 11) as f64) / ((1u64 << 53) as f64);
        flush_denormal_unchecked(unit * 2.0 - 1.0)
    }
}

/// Static modal partial specification relative to a drum head's fundamental frequency.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ModeSpec {
    /// Frequency multiplier relative to the head fundamental (e.g., `1.0`, `2.0`, `2.76`).
    pub ratio: f64,
    /// Relative excitation amplitude gain in `[0.0, 4.0]`.
    pub gain: f64,
    /// Nominal 1/e decay time constant in seconds.
    pub decay_seconds: f64,
}

impl ModeSpec {
    /// Validate and canonicalize stored fields (`-0.0` and subnormals flushed to `+0.0`).
    pub fn validate(&self) -> Result<Self, PercussionError> {
        let ratio = validate_positive_range_finite("mode.ratio", self.ratio, 0.05, 64.0)?;
        let gain = validate_range_finite("mode.gain", self.gain, 0.0, 4.0)?;
        let decay_seconds = validate_positive_range_finite(
            "mode.decay_seconds",
            self.decay_seconds,
            1.0e-4,
            MAX_DECAY_SECONDS,
        )?;
        Ok(Self {
            ratio,
            gain,
            decay_seconds,
        })
    }
}

/// Passive 2D coupled-form modal resonator (`|p| <= MAX_POLE_RADIUS < 1`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ModalResonator {
    base_freq_hz: f64,
    current_freq_hz: f64,
    base_decay_seconds: f64,
    pole_radius: f64,
    cos_w: f64,
    sin_w: f64,
    gain: f64,
    weight: f64,
    u: f64,
    v: f64,
}

impl ModalResonator {
    /// Inactive zeroed slot for fixed-size inline `ModalBank` array initialization.
    #[inline]
    const fn zeroed() -> Self {
        Self {
            base_freq_hz: 20.0,
            current_freq_hz: 20.0,
            base_decay_seconds: 0.1,
            pole_radius: 0.0,
            cos_w: 1.0,
            sin_w: 0.0,
            gain: 0.0,
            weight: 0.0,
            u: 0.0,
            v: 0.0,
        }
    }

    /// Construct a new passive modal resonator, validating `freq_hz` explicitly.
    pub fn new(
        sample_rate_hz: f64,
        freq_hz: f64,
        decay_seconds: f64,
        gain: f64,
    ) -> Result<Self, PercussionError> {
        let sr = validate_sample_rate(sample_rate_hz)?;
        let valid_freq = validate_frequency_hz("freq_hz", freq_hz, sr)?;
        let decay = validate_positive_range_finite(
            "decay_seconds",
            decay_seconds,
            1.0e-4,
            MAX_DECAY_SECONDS,
        )?;
        let g = validate_range_finite("gain", gain, 0.0, 4.0)?;
        let pole_radius = Self::compute_pole_radius(sr, decay)?;
        let omega = TAU * valid_freq / sr;
        Ok(Self {
            base_freq_hz: valid_freq,
            current_freq_hz: valid_freq,
            base_decay_seconds: decay,
            pole_radius,
            cos_w: omega.cos(),
            sin_w: omega.sin(),
            gain: g,
            weight: 1.0,
            u: 0.0,
            v: 0.0,
        })
    }

    #[inline]
    fn compute_pole_radius(sr: f64, decay_seconds: f64) -> Result<f64, PercussionError> {
        let raw = (-1.0 / (decay_seconds * sr)).exp().clamp(0.0, MAX_POLE_RADIUS);
        validate_pole_radius("pole_radius", raw)
    }

    /// Update instantaneous frequency ratio and damping scale without resetting phase.
    pub fn modulate(
        &mut self,
        sample_rate_hz: f64,
        freq_ratio: f64,
        decay_scale: f64,
    ) -> Result<(), PercussionError> {
        let sr = validate_sample_rate(sample_rate_hz)?;
        let ratio = validate_positive_range_finite("freq_ratio", freq_ratio, 0.1, 16.0)?;
        let d_scale = validate_positive_range_finite("decay_scale", decay_scale, 0.01, 10.0)?;
        let target_freq = clamp_derived_freq_hz(self.base_freq_hz * ratio, sr)?;
        let target_decay = (self.base_decay_seconds * d_scale).clamp(1.0e-4, MAX_DECAY_SECONDS);
        let new_pole = Self::compute_pole_radius(sr, target_decay)?;
        let omega = TAU * target_freq / sr;
        self.current_freq_hz = target_freq;
        self.pole_radius = new_pole;
        self.cos_w = omega.cos();
        self.sin_w = omega.sin();
        Ok(())
    }

    /// Set the active stroke weight in `[0.0, 4.0]`.
    pub fn set_weight(&mut self, weight: f64) -> Result<(), PercussionError> {
        let w = validate_range_finite("mode_weight", weight, 0.0, 4.0)?;
        self.weight = w;
        Ok(())
    }

    /// Current active pole radius (`< 1.0`).
    #[inline]
    pub fn pole_radius(&self) -> f64 {
        self.pole_radius
    }

    /// Current clamped modal frequency in Hertz.
    #[inline]
    pub fn current_freq_hz(&self) -> f64 {
        self.current_freq_hz
    }

    /// Reset resonator state to silence.
    #[inline]
    pub fn reset(&mut self) {
        self.u = 0.0;
        self.v = 0.0;
    }

    /// Advance the resonator by one impulse-normalized strike sample plus a
    /// `(1 - r)`-normalized continuous coupling drive (guarantees passive BIBO stability).
    #[inline]
    pub fn process_coupled(
        &mut self,
        impulse_drive: f64,
        continuous_drive: f64,
    ) -> Result<f64, PercussionError> {
        if !impulse_drive.is_finite() || !continuous_drive.is_finite() {
            return Err(PercussionError::NonFiniteOutput);
        }
        let g = self.gain * self.weight;
        let cont_scale = g * (1.0 - self.pole_radius);
        let u_next = self.pole_radius * (self.cos_w * self.u - self.sin_w * self.v)
            + g * impulse_drive
            + cont_scale * continuous_drive;
        let v_next = self.pole_radius * (self.sin_w * self.u + self.cos_w * self.v);
        if !u_next.is_finite() || !v_next.is_finite() {
            return Err(PercussionError::NonFiniteOutput);
        }
        self.u = flush_denormal_unchecked(u_next);
        self.v = flush_denormal_unchecked(v_next);
        Ok(self.u)
    }

    /// Advance the resonator by one impulse-normalized sample (zero allocations).
    #[inline]
    pub fn process(&mut self, drive: f64) -> Result<f64, PercussionError> {
        self.process_coupled(drive, 0.0)
    }
}

/// Bounded inline bank of up to `MAX_MODES` (`32`) coupled-form modal resonators (zero heap allocations).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ModalBank {
    sample_rate_hz: f64,
    modes: [ModalResonator; MAX_MODES],
    len: usize,
}

impl ModalBank {
    /// Build a `ModalBank` at `sample_rate_hz` from explicit `fundamental_hz` and `specs`.
    pub fn from_specs(
        sample_rate_hz: f64,
        fundamental_hz: f64,
        specs: &[ModeSpec],
    ) -> Result<Self, PercussionError> {
        let sr = validate_sample_rate(sample_rate_hz)?;
        let f0 = validate_frequency_hz("fundamental_hz", fundamental_hz, sr)?;
        let count = validate_mode_count(specs.len())?;
        let mut modes = [ModalResonator::zeroed(); MAX_MODES];
        for (slot, spec) in modes[..count].iter_mut().zip(specs.iter()) {
            let clean = spec.validate()?;
            let mode_hz = clamp_derived_freq_hz(f0 * clean.ratio, sr)?;
            *slot = ModalResonator::new(sr, mode_hz, clean.decay_seconds, clean.gain)?;
        }
        Ok(Self {
            sample_rate_hz: sr,
            modes,
            len: count,
        })
    }

    /// Configured sample rate in Hertz.
    #[inline]
    pub fn sample_rate_hz(&self) -> f64 {
        self.sample_rate_hz
    }

    /// Number of active modal resonators.
    #[inline]
    pub fn len(&self) -> usize {
        self.len
    }

    /// Returns `true` if the bank is empty (always `false` for valid banks).
    #[inline]
    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// Read-only view of all active modal resonators (for pole/frequency verification).
    #[inline]
    pub fn modes(&self) -> &[ModalResonator] {
        &self.modes[..self.len]
    }

    /// Reset all active modal states to zero.
    pub fn reset(&mut self) {
        for m in &mut self.modes[..self.len] {
            m.reset();
        }
    }

    /// Apply uniform pitch bend (in cents) and damping scale across all modes atomically.
    pub fn apply_modulation(
        &mut self,
        bend_cents: f64,
        decay_scale: f64,
    ) -> Result<(), PercussionError> {
        let clamped_cents = validate_range_finite(
            "bend_cents",
            bend_cents,
            -MAX_BEND_CENTS,
            MAX_BEND_CENTS,
        )?;
        let d_scale = validate_positive_range_finite("decay_scale", decay_scale, 0.01, 10.0)?;
        let ratio = cents_to_ratio(clamped_cents)?;
        // Validate into a stack copy before mutating self so failures stay atomic (zero heap alloc).
        let mut updated = self.modes;
        for m in &mut updated[..self.len] {
            m.modulate(self.sample_rate_hz, ratio, d_scale)?;
        }
        self.modes = updated;
        Ok(())
    }

    /// Apply per-mode stroke weights and uniform damping scale atomically.
    pub fn configure_stroke(
        &mut self,
        weights: &[f64],
        decay_scale: f64,
    ) -> Result<(), PercussionError> {
        if weights.len() != self.len {
            return Err(PercussionError::InvalidConfiguration {
                detail: format!("expected {} mode weights, got {}", self.len, weights.len()),
            });
        }
        let d_scale = validate_positive_range_finite("decay_scale", decay_scale, 0.01, 10.0)?;
        let mut updated = self.modes;
        for (m, &w) in updated[..self.len].iter_mut().zip(weights.iter()) {
            m.set_weight(w)?;
            m.modulate(self.sample_rate_hz, 1.0, d_scale)?;
        }
        self.modes = updated;
        Ok(())
    }

    /// Fast hot-path frequency modulation (zero allocation) used inside `process_sample`.
    #[inline]
    pub(crate) fn modulate_in_place(
        &mut self,
        ratio: f64,
        decay_scale: f64,
    ) -> Result<(), PercussionError> {
        for m in &mut self.modes[..self.len] {
            m.modulate(self.sample_rate_hz, ratio, decay_scale)?;
        }
        Ok(())
    }

    /// Fast hot-path stroke weight + decay update (zero allocation) when weights length matches.
    #[inline]
    pub(crate) fn set_stroke_weights_in_place(
        &mut self,
        weights: &[f64],
        decay_scale: f64,
    ) -> Result<(), PercussionError> {
        debug_assert_eq!(weights.len(), self.len);
        for (m, &w) in self.modes[..self.len].iter_mut().zip(weights.iter()) {
            m.set_weight(w)?;
            m.modulate(self.sample_rate_hz, 1.0, decay_scale)?;
        }
        Ok(())
    }

    /// Process one impulse-normalized strike sample plus continuous coupling feedback.
    #[inline]
    pub fn process_sample_coupled(
        &mut self,
        impulse_drive: f64,
        continuous_drive: f64,
    ) -> Result<f64, PercussionError> {
        if !impulse_drive.is_finite() || !continuous_drive.is_finite() {
            return Err(PercussionError::NonFiniteOutput);
        }
        let mut sum = 0.0;
        for m in &mut self.modes[..self.len] {
            sum += m.process_coupled(impulse_drive, continuous_drive)?;
        }
        if !sum.is_finite() {
            return Err(PercussionError::NonFiniteOutput);
        }
        Ok(flush_denormal_unchecked(sum))
    }

    /// Process one excitation sample through all modes and return their sum.
    #[inline]
    pub fn process_sample(&mut self, drive: f64) -> Result<f64, PercussionError> {
        self.process_sample_coupled(drive, 0.0)
    }
}

/// Passive coupled Helmholtz air-cavity resonator (`|k| <= MAX_COUPLING < 1.0`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HelmholtzCavity {
    sample_rate_hz: f64,
    resonator: ModalResonator,
    coupling: f64,
    radiation_gain: f64,
    last_pressure: f64,
}

impl HelmholtzCavity {
    /// Construct a coupled Helmholtz cavity resonator, validating `cavity_freq_hz` explicitly.
    pub fn new(
        sample_rate_hz: f64,
        cavity_freq_hz: f64,
        decay_seconds: f64,
        coupling: f64,
        radiation_gain: f64,
    ) -> Result<Self, PercussionError> {
        let sr = validate_sample_rate(sample_rate_hz)?;
        let f = validate_frequency_hz("helmholtz.cavity_freq_hz", cavity_freq_hz, sr)?;
        let k = validate_coupling("helmholtz.coupling", coupling)?;
        let rad = validate_range_finite("helmholtz.radiation_gain", radiation_gain, 0.0, 2.0)?;
        let resonator = ModalResonator::new(sr, f, decay_seconds, 1.0)?;
        Ok(Self {
            sample_rate_hz: sr,
            resonator,
            coupling: k,
            radiation_gain: rad,
            last_pressure: 0.0,
        })
    }

    /// Continuous feedback force applied back into the primary membrane (`|k| < 1`).
    #[inline]
    pub fn membrane_feedback(&self) -> f64 {
        flush_denormal_unchecked(self.last_pressure * self.coupling * 0.28)
    }

    /// Current passive pole radius of the cavity resonator.
    #[inline]
    pub fn pole_radius(&self) -> f64 {
        self.resonator.pole_radius()
    }

    /// Current clamped cavity resonance frequency in Hertz.
    #[inline]
    pub fn current_freq_hz(&self) -> f64 {
        self.resonator.current_freq_hz()
    }

    /// Modulate cavity pitch ratio (e.g. belly/heel aperture shift).
    #[inline]
    pub fn modulate(&mut self, freq_ratio: f64, decay_scale: f64) -> Result<(), PercussionError> {
        self.resonator.modulate(self.sample_rate_hz, freq_ratio, decay_scale)
    }

    /// Advance the Helmholtz cavity from continuous membrane coupling + optional impulse drive.
    #[inline]
    pub fn process_sample(&mut self, membrane_disp: f64) -> Result<f64, PercussionError> {
        self.process_coupled(0.0, membrane_disp)
    }

    /// Advance the Helmholtz cavity with separate impulse and continuous membrane drives.
    #[inline]
    pub fn process_coupled(
        &mut self,
        impulse_drive: f64,
        membrane_disp: f64,
    ) -> Result<f64, PercussionError> {
        if !impulse_drive.is_finite() || !membrane_disp.is_finite() {
            return Err(PercussionError::NonFiniteOutput);
        }
        let cont = membrane_disp * self.coupling * 0.42;
        let imp = impulse_drive * self.coupling * 0.55;
        let p = self.resonator.process_coupled(imp, cont)?;
        self.last_pressure = flush_denormal_unchecked(p);
        let out = self.last_pressure * self.radiation_gain;
        if !out.is_finite() {
            return Err(PercussionError::NonFiniteOutput);
        }
        Ok(flush_denormal_unchecked(out))
    }

    /// Reset cavity pressure state.
    #[inline]
    pub fn reset(&mut self) {
        self.resonator.reset();
        self.last_pressure = 0.0;
    }
}

/// Shared mallet/finger impact pulse + deterministic noise transient + pitch contour.
#[derive(Debug, Clone, PartialEq)]
pub struct StrikeExcitation {
    sample_rate_hz: f64,
    pulse_total: usize,
    pulse_pos: usize,
    pulse_amp: f64,
    noise_env: f64,
    noise_decay_mul: f64,
    noise_amp: f64,
    noise_lp_state: f64,
    noise_lp_alpha: f64,
    bend_env: f64,
    bend_decay_mul: f64,
    bend_start_cents: f64,
    bend_end_cents: f64,
    rng: SplitMix64,
}

impl StrikeExcitation {
    const DEFAULT_NOISE_CUTOFF_HZ: f64 = 2_200.0;

    #[inline]
    fn compute_noise_lp_alpha(sr: f64, cutoff_hz: f64) -> f64 {
        (1.0 - (-TAU * cutoff_hz / sr).exp()).clamp(1.0e-6, 1.0)
    }

    /// Construct an idle excitation generator with deterministic seed.
    pub fn new(sample_rate_hz: f64, seed: u64) -> Result<Self, PercussionError> {
        let sr = validate_sample_rate(sample_rate_hz)?;
        Ok(Self {
            sample_rate_hz: sr,
            pulse_total: 0,
            pulse_pos: 0,
            pulse_amp: 0.0,
            noise_env: 0.0,
            noise_decay_mul: 0.99,
            noise_amp: 0.0,
            noise_lp_state: 0.0,
            noise_lp_alpha: Self::compute_noise_lp_alpha(sr, Self::DEFAULT_NOISE_CUTOFF_HZ),
            bend_env: 0.0,
            bend_decay_mul: 0.999,
            bend_start_cents: 0.0,
            bend_end_cents: 0.0,
            rng: SplitMix64::new(seed),
        })
    }

    /// Configure the passive 1-pole low-pass cutoff frequency (Hz) applied to the noise transient.
    pub fn set_noise_cutoff_hz(&mut self, cutoff_hz: f64) -> Result<(), PercussionError> {
        let valid_hz = validate_frequency_hz("noise_cutoff_hz", cutoff_hz, self.sample_rate_hz)?;
        self.noise_lp_alpha = Self::compute_noise_lp_alpha(self.sample_rate_hz, valid_hz);
        Ok(())
    }

    /// Trigger a new impact pulse, noise burst, and optional pitch contour.
    #[allow(clippy::too_many_arguments)]
    pub fn trigger(
        &mut self,
        velocity: f64,
        pulse_ms: f64,
        noise_amp: f64,
        noise_decay_ms: f64,
        bend_start_cents: f64,
        bend_end_cents: f64,
        bend_decay_ms: f64,
    ) -> Result<(), PercussionError> {
        let vel = validate_unit("velocity", velocity)?;
        let p_ms = validate_positive_range_finite("pulse_ms", pulse_ms, 0.1, 40.0)?;
        let n_amp = validate_range_finite("noise_amp", noise_amp, 0.0, 2.0)?;
        let n_ms = validate_positive_range_finite("noise_decay_ms", noise_decay_ms, 0.1, 500.0)?;
        let b_start = validate_range_finite(
            "bend_start_cents",
            bend_start_cents,
            -MAX_BEND_CENTS,
            MAX_BEND_CENTS,
        )?;
        let b_end = validate_range_finite(
            "bend_end_cents",
            bend_end_cents,
            -MAX_BEND_CENTS,
            MAX_BEND_CENTS,
        )?;
        let b_ms = validate_positive_range_finite("bend_decay_ms", bend_decay_ms, 1.0, 2_000.0)?;

        let p_samples = ((p_ms * 0.001) * self.sample_rate_hz)
            .round()
            .clamp(1.0, 2048.0) as usize;
        let n_samples = (n_ms * 0.001 * self.sample_rate_hz).max(1.0);
        let n_mul = (-1.0 / n_samples).exp().clamp(0.0, MAX_POLE_RADIUS);
        let b_mul = (-1.0 / (b_ms * 0.001 * self.sample_rate_hz))
            .exp()
            .clamp(0.0, MAX_POLE_RADIUS);

        self.pulse_total = p_samples;
        self.pulse_pos = 0;
        // Area-normalized half-sine pulse (~0.45 * velocity total impulse, SR-invariant).
        self.pulse_amp = flush_denormal_unchecked(
            vel * (std::f64::consts::FRAC_PI_2 / (p_samples as f64)) * 0.45,
        );
        self.noise_env = flush_denormal_unchecked(vel);
        self.noise_decay_mul = n_mul;
        // Energy-normalized noise burst (~SR-invariant RMS).
        self.noise_amp = flush_denormal_unchecked(n_amp * (1.0 / n_samples.sqrt()) * 0.85);
        self.bend_env = 1.0;
        self.bend_decay_mul = b_mul;
        self.bend_start_cents = b_start;
        self.bend_end_cents = b_end;
        Ok(())
    }

    /// Reset excitation state to idle.
    pub fn reset(&mut self) {
        self.pulse_total = 0;
        self.pulse_pos = 0;
        self.pulse_amp = 0.0;
        self.noise_env = 0.0;
        self.noise_lp_state = 0.0;
        self.bend_env = 0.0;
    }

    /// Advance one sample, returning `(drive_impulse, current_contour_cents)`.
    #[inline]
    pub fn next_step(&mut self) -> Result<(f64, f64), PercussionError> {
        let mut drive = 0.0;
        if self.pulse_pos < self.pulse_total && self.pulse_total > 0 {
            let phase = (self.pulse_pos as f64 + 0.5) / (self.pulse_total as f64);
            drive += self.pulse_amp * (std::f64::consts::PI * phase).sin();
            self.pulse_pos += 1;
        }
        if self.noise_env > 0.0 || self.noise_lp_state != 0.0 {
            let raw_noise = if self.noise_env > 0.0 {
                let r = self.noise_env * self.noise_amp * self.rng.next_bipolar();
                self.noise_env = flush_denormal_unchecked(self.noise_env * self.noise_decay_mul);
                r
            } else {
                0.0
            };
            let filtered =
                self.noise_lp_state + self.noise_lp_alpha * (raw_noise - self.noise_lp_state);
            self.noise_lp_state = flush_denormal_unchecked(filtered);
            drive += self.noise_lp_state;
        }
        let bend_cents = if self.bend_env > 0.0 {
            let c = self.bend_end_cents + (self.bend_start_cents - self.bend_end_cents) * self.bend_env;
            self.bend_env = flush_denormal_unchecked(self.bend_env * self.bend_decay_mul);
            flush_denormal_unchecked(c)
        } else {
            self.bend_end_cents
        };
        if !drive.is_finite() || !bend_cents.is_finite() {
            return Err(PercussionError::NonFiniteOutput);
        }
        Ok((flush_denormal_unchecked(drive), bend_cents))
    }
}
