//! Passive *jawari* curved-bridge nonlinearity and *jiva* cotton-thread buzz (`IND02`).
//!
//! ## Physical Model
//!
//! On Indian plucked and drone instruments (Tanpura, Sitar, Sarod, Veena), strings
//! terminate on a broad, gently curved bridge (*jawari* / *gharach*) rather than a
//! sharp knife-edge saddle:
//!
//! ```text
//! string wave x ──► [Asymmetric Grazing Gain r(x)] ──► [Bridge LP] ──► [Orthogonal Allpass] ──► reflected y
//!                             │                                                                        │
//!                             └───────────► [Jiva Thread Grazing Shimmer (output tap only)] ────► bridge_force
//! ```
//!
//! - **Asymmetric grazing contact**: Negative excursions (`x < 0`) press the string
//!   into the curved bone ramp, experiencing stronger contact damping than positive
//!   lifting excursions (`x >= 0`). This asymmetry generates even and odd upper
//!   harmonics while keeping `0 < r(x) <= 1.0`.
//! - **Envelope-modulated formant sweep**: An orthogonal 2x2 Givens-rotation allpass
//!   filter (`cos(theta), sin(theta)`) varies its dispersion angle smoothly with the
//!   vibration envelope, sweeping partial phases without ever adding energy (exact
//!   unit energy preservation `y^2 + z1'^2 == x^2 + z1^2` even under time-varying `theta`).
//! - ***Jiva* cotton-thread micro-impulses**: When `jiva_thread > 0.0`, subtle grazing
//!   buzz micro-impulses appear near the grazing threshold on the bridge output tap
//!   while the loop reflection remains strictly non-expansive (`|R_jawari| <= 1.0`).

use crate::error::{
    flush_denormal_unchecked, validate_finite, validate_range, validate_unit_interval,
    IndianInstrumentError,
};

/// Configuration for a passive *jawari* curved bridge.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct JawariConfig {
    /// Bridge grazing curvature intensity in `[0.0, 1.0]`.
    pub curvature: f64,
    /// Amplitude threshold at which string-bridge grazing becomes prominent, in `(0.0, 1.0]`.
    pub grazing_threshold: f64,
    /// *Jiva* cotton-thread buzzing intensity in `[0.0, 1.0]` (prominent on Tanpura).
    pub jiva_thread: f64,
    /// High-frequency reflection brightness in `[0.0, 1.0]`.
    pub brightness: f64,
    /// Depth of envelope-driven grazing formant sweep in `[0.0, 1.0]`.
    pub formant_sweep_depth: f64,
}

impl Default for JawariConfig {
    fn default() -> Self {
        Self {
            curvature: 0.65,
            grazing_threshold: 0.15,
            jiva_thread: 0.0,
            brightness: 0.72,
            formant_sweep_depth: 0.55,
        }
    }
}

impl JawariConfig {
    /// Preset for a resonant open-*jawari* Tanpura bridge with *jiva* cotton thread.
    pub fn tanpura() -> Self {
        Self {
            curvature: 0.85,
            grazing_threshold: 0.10,
            jiva_thread: 0.72,
            brightness: 0.78,
            formant_sweep_depth: 0.80,
        }
    }

    /// Preset for a Sitar *jawari* bridge (bright harmonic bloom, minimal *jiva* buzz).
    pub fn sitar() -> Self {
        Self {
            curvature: 0.75,
            grazing_threshold: 0.14,
            jiva_thread: 0.10,
            brightness: 0.80,
            formant_sweep_depth: 0.65,
        }
    }

    /// Preset for a Sarod bridge (tighter, warmer *chamra*-coupled termination).
    pub fn sarod() -> Self {
        Self {
            curvature: 0.30,
            grazing_threshold: 0.22,
            jiva_thread: 0.0,
            brightness: 0.45,
            formant_sweep_depth: 0.25,
        }
    }

    /// Preset for a Rudra / Saraswati Veena bridge (medium curved *kudirai* metallic buzz).
    pub fn veena() -> Self {
        Self {
            curvature: 0.58,
            grazing_threshold: 0.16,
            jiva_thread: 0.18,
            brightness: 0.65,
            formant_sweep_depth: 0.50,
        }
    }

    /// Validate all fields fail-closed.
    pub fn validate(&self) -> Result<Self, IndianInstrumentError> {
        let gt_raw = validate_finite("grazing_threshold", self.grazing_threshold)?;
        if gt_raw == 0.0 {
            return Err(IndianInstrumentError::ZeroDivision {
                field: "grazing_threshold",
            });
        }
        let grazing_threshold = validate_range("grazing_threshold", gt_raw, 1.0e-6, 1.0)?;
        Ok(Self {
            curvature: validate_unit_interval("curvature", self.curvature)?,
            grazing_threshold,
            jiva_thread: validate_unit_interval("jiva_thread", self.jiva_thread)?,
            brightness: validate_unit_interval("brightness", self.brightness)?,
            formant_sweep_depth: validate_unit_interval(
                "formant_sweep_depth",
                self.formant_sweep_depth,
            )?,
        })
    }
}

/// Stateful passive *jawari* curved-bridge termination filter.
#[derive(Debug, Clone)]
pub struct JawariBridge {
    config: JawariConfig,
    envelope: f64,
    lp_state: f64,
    ap_state: f64,
    prev_in: f64,
}

impl JawariBridge {
    /// Construct a validated [`JawariBridge`].
    pub fn new(config: JawariConfig) -> Result<Self, IndianInstrumentError> {
        let cfg = config.validate()?;
        Ok(Self {
            config: cfg,
            envelope: 0.0,
            lp_state: 0.0,
            ap_state: 0.0,
            prev_in: 0.0,
        })
    }

    /// Return the active bridge configuration.
    #[inline]
    pub fn config(&self) -> JawariConfig {
        self.config
    }

    /// Update bridge configuration atomically after validation.
    pub fn set_config(&mut self, config: JawariConfig) -> Result<(), IndianInstrumentError> {
        self.config = config.validate()?;
        Ok(())
    }

    /// Reset internal envelope and filter states to `0.0`.
    pub fn reset(&mut self) {
        self.envelope = 0.0;
        self.lp_state = 0.0;
        self.ap_state = 0.0;
        self.prev_in = 0.0;
    }

    /// Compute the instantaneous passive reflection factor `R_jawari(incoming)` in `(0.0, 1.0]`.
    ///
    /// Guaranteed `|R_jawari(x)| <= 1.0` for every finite input `x`.
    #[inline]
    pub fn effective_reflection_gain(&self, incoming: f64) -> f64 {
        let x = flush_denormal_unchecked(incoming);
        let mag = x.abs();
        let contact = mag / (self.config.grazing_threshold + mag);
        let asym_gain = if x < 0.0 {
            1.0 - self.config.curvature * 0.42 * contact
        } else {
            1.0 - self.config.curvature * 0.10 * contact
        };
        let dist = (x + self.config.grazing_threshold).abs() / (self.config.grazing_threshold + 1.0e-6);
        let buzz_gate = (-dist * dist * 6.0).exp();
        let jiva_atten = 1.0 - 0.08 * self.config.jiva_thread * buzz_gate;
        (asym_gain * jiva_atten).clamp(0.0, 1.0)
    }

    /// Process one incoming string wave sample `incoming` through the passive *jawari* bridge.
    ///
    /// Returns `(reflected_into_string, bridge_force_output)`:
    /// - `reflected_into_string`: strictly passive wave reflected back into the string loop.
    /// - `bridge_force_output`: acoustic bridge velocity tap including *jawari* harmonic bloom
    ///   and bounded *jiva* cotton-thread buzzing micro-impulses.
    ///
    /// Zero allocation; strictly finite and FTZ-flushed.
    #[inline]
    pub fn reflect(&mut self, incoming: f64) -> (f64, f64) {
        let x = flush_denormal_unchecked(incoming).clamp(-4.0, 4.0);

        // 1. Track vibration envelope for slow formant dispersion sweep.
        self.envelope = flush_denormal_unchecked(0.996 * self.envelope + 0.004 * x.abs());

        // 2. Asymmetric curved-bridge grazing reflection (0 < r <= 1.0).
        let r = self.effective_reflection_gain(x);
        let grazed = r * x;

        // 3. Passive one-pole bridge damping lowpass (convex combination, gain <= 1.0).
        let lp_pole = 0.04 + 0.56 * (1.0 - self.config.brightness);
        let damped = (1.0 - lp_pole) * grazed + lp_pole * self.lp_state;
        self.lp_state = flush_denormal_unchecked(damped);

        // 4. Time-varying passive DC-preserving orthogonal symmetric lattice allpass:
        //    Q = [[sin(theta), cos(theta)], [cos(theta), -sin(theta)]] preserves exact
        //    unit energy y^2 + ap_state'^2 == damped^2 + ap_state^2 even when theta varies,
        //    with H(z) = (sin(theta) + z^-1) / (1 + sin(theta) * z^-1) so H(1) = +1.
        let env_norm = self.envelope / (0.20 + self.envelope);
        let theta = 0.05 + self.config.formant_sweep_depth * 0.22 * env_norm;
        let (sin_t, cos_t) = theta.sin_cos();
        let ap_out = sin_t * damped + cos_t * self.ap_state;
        self.ap_state = flush_denormal_unchecked(cos_t * damped - sin_t * self.ap_state);

        // 5. Bounded jiva cotton-thread grazing micro-impulse on the bridge output tap.
        let bridge_out = if self.config.jiva_thread > 0.0 && self.envelope > 1.0e-5 {
            let dist = (x + self.config.grazing_threshold).abs()
                / (self.config.grazing_threshold + 1.0e-6);
            let buzz_gate = (-dist * dist * 6.0).exp();
            let slope = (x - self.prev_in).clamp(-0.8, 0.8);
            let micro_impulse =
                0.24 * self.config.jiva_thread * buzz_gate * slope * (self.envelope / (0.08 + self.envelope));
            ap_out * (1.0 - 0.12 * self.config.jiva_thread * buzz_gate) + micro_impulse
        } else {
            ap_out
        };

        self.prev_in = x;
        (
            flush_denormal_unchecked(ap_out),
            flush_denormal_unchecked(bridge_out),
        )
    }

    /// Current smoothed bridge vibration envelope.
    #[inline]
    pub fn envelope(&self) -> f64 {
        self.envelope
    }

    /// Instantaneous low-frequency group delay (in samples) contributed by the
    /// bridge LP and DC-preserving symmetric lattice allpass.
    #[inline]
    pub fn nominal_group_delay_samples(&self) -> f64 {
        let lp_pole = 0.04 + 0.56 * (1.0 - self.config.brightness);
        let lp_delay = lp_pole / (1.0 - lp_pole);
        let env_norm = self.envelope / (0.20 + self.envelope);
        let theta = 0.05 + self.config.formant_sweep_depth * 0.22 * env_norm;
        let sin_t = theta.sin();
        let ap_delay = (1.0 - sin_t) / (1.0 + sin_t);
        lp_delay + ap_delay
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn jawari_reflection_gain_is_strictly_passive() {
        let configs = [
            JawariConfig::default(),
            JawariConfig::tanpura(),
            JawariConfig::sitar(),
            JawariConfig::sarod(),
            JawariConfig::veena(),
        ];
        for cfg in configs {
            let bridge = JawariBridge::new(cfg).unwrap();
            for i in -200..=200 {
                let x = (i as f64) * 0.01;
                let r = bridge.effective_reflection_gain(x);
                assert!(
                    (0.0..=1.0).contains(&r),
                    "non-passive gain {r} at x={x}"
                );
            }
        }
    }

    #[test]
    fn jawari_zero_input_decays_to_zero_without_self_oscillation() {
        let mut bridge = JawariBridge::new(JawariConfig::tanpura()).unwrap();
        let _ = bridge.reflect(0.8);
        for _ in 0..65_000 {
            let (refl, out) = bridge.reflect(0.0);
            assert!(refl.is_finite() && out.is_finite());
        }
        let (refl, out) = bridge.reflect(0.0);
        assert_eq!(refl, 0.0);
        assert_eq!(out, 0.0);
    }

    #[test]
    fn jawari_energy_remains_bounded_under_unit_impulse() {
        let mut bridge = JawariBridge::new(JawariConfig::tanpura()).unwrap();
        let mut total_out_energy = 0.0;
        let (r0, _) = bridge.reflect(1.0);
        total_out_energy += r0 * r0;
        for _ in 0..2000 {
            let (r, _) = bridge.reflect(0.0);
            total_out_energy += r * r;
        }
        assert!(
            total_out_energy <= 1.0 + 1e-12,
            "reflected loop energy {total_out_energy} exceeded input energy 1.0"
        );
    }
}
