//! Modal body resonator bank (`ModalResonator`, `ModalMode`) for `SYN03`.
//!
//! Models up to `MAX_MODES = 64` damped 2-pole conjugate resonator modes in
//! normal (coupled) state-space form:
//!
//! ```text
//! u_i[n] = r_i cos(w_i) u_i[n-1] - r_i sin(w_i) v_i[n-1] + A_i x[n]
//! v_i[n] = r_i sin(w_i) u_i[n-1] + r_i cos(w_i) v_i[n-1]
//! ```
//!
//! With `|p_i| = r_i < 1.0`, every mode guarantees exact per-sample passive
//! energy decay (`u_i[n]^2 + v_i[n]^2 <= r_i^2 (u_i[n-1]^2 + v_i[n-1]^2)`)
//! on zero input, FTZ denormal flushing (`1e-30`), and strict transactional
//! `process_block` error atomicity.

use std::f64::consts::TAU;

use crate::error::{
    flush_coeff, flush_denormal, validate_block_frames, validate_nyquist_freq,
    validate_positive_bounded, validate_range, validate_sample_rate, validate_slice_finite,
    ScaledSqAccum, SynthError, MAX_DECAY_SECONDS, MAX_MODES, MAX_MODE_AMPLITUDE,
    MIN_DECAY_SECONDS,
};

const MAX_POLE_RADIUS: f64 = 1.0 - 1.0e-9;
// ln(1000) = 60 dB amplitude decay constant.
const LN_1000: f64 = 6.907_755_278_982_137;

/// Specification for a single damped 2-pole resonant mode in [`ModalResonator`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ModalMode {
    /// Modal resonant frequency in Hertz (`0 < freq_hz < 0.495 * sample_rate_hz`).
    pub freq_hz: f64,
    /// 60 dB amplitude decay time in seconds (`decay_seconds > 0`).
    pub decay_seconds: f64,
    /// Excitation coupling amplitude (`|amplitude| <= MAX_MODE_AMPLITUDE`).
    pub amplitude: f64,
}

impl Default for ModalMode {
    fn default() -> Self {
        Self {
            freq_hz: 440.0,
            decay_seconds: 1.0,
            amplitude: 1.0,
        }
    }
}

#[derive(Debug, Clone, Copy)]
struct CompiledMode {
    c: f64,
    s: f64,
    r: f64,
    gain: f64,
    u: f64,
    v: f64,
}

/// Damped 2-pole modal body resonator bank supporting up to `MAX_MODES = 64` modes (`SYN03`).
#[derive(Debug, Clone)]
pub struct ModalResonator {
    sample_rate_hz: f64,
    modes: Vec<CompiledMode>,
}

impl ModalResonator {
    /// Creates a new [`ModalResonator`] bank from up to `MAX_MODES = 64` [`ModalMode`] specs.
    pub fn new(sample_rate_hz: f64, mode_specs: &[ModalMode]) -> Result<Self, SynthError> {
        validate_sample_rate(sample_rate_hz)?;
        if mode_specs.is_empty() {
            return Err(SynthError::ZeroDimension { field: "modes" });
        }
        if mode_specs.len() > MAX_MODES {
            return Err(SynthError::LimitExceeded {
                limit: "MAX_MODES",
                actual: mode_specs.len(),
                max: MAX_MODES,
            });
        }

        let min_hz = (1.0e-6 * sample_rate_hz).max(1.0e-4);
        let mut compiled = Vec::with_capacity(mode_specs.len());
        for spec in mode_specs {
            validate_nyquist_freq("freq_hz", spec.freq_hz, sample_rate_hz, min_hz)?;
            validate_positive_bounded(
                "decay_seconds",
                spec.decay_seconds,
                MIN_DECAY_SECONDS,
                MAX_DECAY_SECONDS,
            )?;
            let gain = flush_coeff(validate_range(
                "amplitude",
                spec.amplitude,
                -MAX_MODE_AMPLITUDE,
                MAX_MODE_AMPLITUDE,
            )?);

            let raw_r = (-LN_1000 / (spec.decay_seconds * sample_rate_hz))
                .exp()
                .min(MAX_POLE_RADIUS);
            let r = flush_coeff(raw_r);
            let omega = TAU * spec.freq_hz / sample_rate_hz;
            let c = flush_coeff(r * omega.cos());
            let s = flush_coeff(r * omega.sin());

            compiled.push(CompiledMode {
                c,
                s,
                r,
                gain,
                u: 0.0,
                v: 0.0,
            });
        }

        Ok(Self {
            sample_rate_hz,
            modes: compiled,
        })
    }

    #[inline]
    pub fn sample_rate_hz(&self) -> f64 {
        self.sample_rate_hz
    }

    #[inline]
    pub fn mode_count(&self) -> usize {
        self.modes.len()
    }

    /// Returns the pole radii `|p_i| < 1.0` of all modes (`r == 0.0 || r >= SUBNORMAL_THRESHOLD`).
    pub fn pole_radii(&self) -> Vec<f64> {
        self.modes.iter().map(|m| m.r).collect()
    }

    /// Resets all modal state variables `(u_i, v_i)` to zero.
    pub fn reset(&mut self) {
        for m in &mut self.modes {
            m.u = 0.0;
            m.v = 0.0;
        }
    }

    /// Applies an instantaneous unit-sample impulse strike of `impulse_amplitude` across all modes.
    /// Strictly transactional on error.
    pub fn strike(&mut self, impulse_amplitude: f64) -> Result<(), SynthError> {
        let amp = validate_range(
            "impulse_amplitude",
            impulse_amplitude,
            -MAX_MODE_AMPLITUDE,
            MAX_MODE_AMPLITUDE,
        )?;
        let mut next_u = Vec::with_capacity(self.modes.len());
        for m in &self.modes {
            next_u.push(flush_denormal(m.u + m.gain * amp)?);
        }
        for (m, u_val) in self.modes.iter_mut().zip(next_u) {
            m.u = u_val;
        }
        Ok(())
    }

    /// Processes `input` through all active resonant modes into `output`.
    /// Strictly transactional: never mutates `output` or `self` on error.
    pub fn process_block(&mut self, input: &[f64], output: &mut [f64]) -> Result<(), SynthError> {
        if input.len() != output.len() {
            return Err(SynthError::ShapeMismatch {
                detail: format!("input len {} != output len {}", input.len(), output.len()),
            });
        }
        let frames = validate_block_frames(input.len())?;
        validate_slice_finite("input", input)?;
        if frames == 0 {
            return Ok(());
        }

        let mut staged_modes = self.modes.clone();
        let mut staged_out = Vec::with_capacity(frames);

        for &raw_x in input {
            let x = flush_denormal(raw_x)?;
            let mut sum = 0.0_f64;
            for m in &mut staged_modes {
                let max_uv = m.u.abs().max(m.v.abs());
                let (rot_u, rot_v) = if max_uv > 1.0e300 {
                    let us = m.u * 0.25;
                    let vs = m.v * 0.25;
                    let ru = m.c * us - m.s * vs;
                    let rv = m.s * us + m.c * vs;
                    let limit = f64::MAX * 0.25;
                    if !ru.is_finite()
                        || !rv.is_finite()
                        || ru.abs() > limit
                        || rv.abs() > limit
                    {
                        return Err(SynthError::NonFiniteOutput);
                    }
                    (ru * 4.0, rv * 4.0)
                } else {
                    (m.c * m.u - m.s * m.v, m.s * m.u + m.c * m.v)
                };

                let u_next = flush_denormal(rot_u + m.gain * x)?;
                let v_next = flush_denormal(rot_v)?;
                m.u = u_next;
                m.v = v_next;
                sum = flush_denormal(sum + u_next)?;
            }
            staged_out.push(sum);
        }

        self.modes = staged_modes;
        output.copy_from_slice(&staged_out);
        Ok(())
    }

    /// Returns total modal state energy `sum_i (u_i^2 + v_i^2)`, overflow-safe and FTZ-flushed.
    ///
    /// On zero input, `total_energy_sq()` decays strictly (`E[n] <= r_max^2 * E[n-1] < E[n-1]`).
    pub fn total_energy_sq(&self) -> f64 {
        let mut acc = ScaledSqAccum::default();
        for m in &self.modes {
            acc.add_weighted_sq(1.0, m.u);
            acc.add_weighted_sq(1.0, m.v);
        }
        acc.finish()
    }
}
