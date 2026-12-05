//! Sympathetic *taraf* string bank coupled passively via bridge admittance (`IND02`).
//!
//! ## Physical Model
//!
//! ```text
//! main bridge velocity v_b ──► [k * v_b] ──► Taraf_0 (f_0) ──┐
//!                          ├─► [k * v_b] ──► Taraf_1 (f_1) ──┼──► weighted passive sum ──► body / bridge
//!                          └─► [k * v_b] ──► Taraf_N (f_N) ──┘
//! ```
//!
//! Each *taraf* string is a high-Q digital waveguide (`decay ~ 0.9985`) with no
//! direct pluck excitation. When the main bridge transmits partials near a *taraf*
//! string's tuned fundamental `f_i` (or harmonic `m * f_i`), round-trip phase
//! alignment accumulates sympathetic energy. Off-resonance frequencies interfere
//! destructively, keeping unaligned *taraf* strings quiet.
//!
//! Passivity is strictly enforced: `|bridge_admittance| < 1.0` and string count is
//! bounded by [`crate::MAX_TARAF_STRINGS`] (`16`).

use crate::error::{
    flush_denormal_unchecked, validate_block_len, validate_bridge_admittance, validate_frequency,
    validate_range, validate_sample_rate, validate_taraf_count, validate_unit_interval,
    IndianInstrumentError, MAX_TARAF_STRINGS,
};
use crate::waveguide::{PluckedString, StringParams};

/// Configuration for a sympathetic *taraf* string bank.
#[derive(Debug, Clone, PartialEq)]
pub struct TarafConfig {
    /// Fundamental frequencies in Hz for up to [`MAX_TARAF_STRINGS`] (`16`) strings.
    pub frequencies_hz: Vec<f64>,
    /// Passive bridge admittance `k` with `|k| < 1.0`.
    pub bridge_admittance: f64,
    /// Round-trip sympathetic string decay in `[0.9, 0.9999]`.
    pub decay: f64,
    /// High-frequency loop damping in `[0.0, 0.95]`.
    pub damping: f64,
    /// Sympathetic bank mix output gain in `[0.0, 1.0]`.
    pub output_gain: f64,
}

impl TarafConfig {
    /// Standard 11-string *taraf* tuning in Raga Yaman (tonic `sa_hz`, e.g. `261.63` Hz).
    ///
    /// Uses pure/just-like classical scale ratios: `Ni_low, Sa, Re, Ga, Ma#, Pa, Dha, Ni, Sa', Re', Ga'`.
    pub fn sitar_yaman_11(sa_hz: f64) -> Self {
        let ratios = [
            15.0 / 16.0, // Shuddha Ni (mandra)
            1.0,         // Sa
            9.0 / 8.0,   // Shuddha Re
            5.0 / 4.0,   // Shuddha Ga
            45.0 / 32.0, // Tivra Ma
            3.0 / 2.0,   // Pa
            5.0 / 3.0,   // Shuddha Dha
            15.0 / 8.0,  // Shuddha Ni
            2.0,         // Tar Sa
            9.0 / 4.0,   // Tar Re
            5.0 / 2.0,   // Tar Ga
        ];
        Self {
            frequencies_hz: ratios.iter().map(|r| sa_hz * r).collect(),
            bridge_admittance: 0.08,
            decay: 0.9988,
            damping: 0.24,
            output_gain: 0.40,
        }
    }

    /// Standard 13-string *taraf* tuning in Raga Bhairav (tonic `sa_hz`).
    pub fn sitar_bhairav_13(sa_hz: f64) -> Self {
        let ratios = [
            5.0 / 6.0,   // Komal Dha (mandra) / or Ni
            15.0 / 16.0, // Shuddha Ni (mandra)
            1.0,         // Sa
            16.0 / 15.0, // Komal Re
            5.0 / 4.0,   // Shuddha Ga
            4.0 / 3.0,   // Shuddha Ma
            3.0 / 2.0,   // Pa
            8.0 / 5.0,   // Komal Dha
            15.0 / 8.0,  // Shuddha Ni
            2.0,         // Tar Sa
            32.0 / 15.0, // Tar Komal Re
            5.0 / 2.0,   // Tar Ga
            8.0 / 3.0,   // Tar Ma
        ];
        Self {
            frequencies_hz: ratios.iter().map(|r| sa_hz * r).collect(),
            bridge_admittance: 0.08,
            decay: 0.9988,
            damping: 0.24,
            output_gain: 0.40,
        }
    }

    /// Standard 15-string *taraf* tuning for Sarod (tonic `sa_hz`).
    pub fn sarod_15(sa_hz: f64) -> Self {
        let ratios = [
            3.0 / 4.0,   // Mandra Pa
            5.0 / 6.0,   // Mandra Dha
            15.0 / 16.0, // Mandra Ni
            1.0,         // Sa
            9.0 / 8.0,   // Re
            6.0 / 5.0,   // Komal Ga
            5.0 / 4.0,   // Shuddha Ga
            4.0 / 3.0,   // Ma
            45.0 / 32.0, // Tivra Ma
            3.0 / 2.0,   // Pa
            8.0 / 5.0,   // Komal Dha
            5.0 / 3.0,   // Shuddha Dha
            9.0 / 5.0,   // Komal Ni
            15.0 / 8.0,  // Shuddha Ni
            2.0,         // Tar Sa
        ];
        Self {
            frequencies_hz: ratios.iter().map(|r| sa_hz * r).collect(),
            bridge_admittance: 0.075,
            decay: 0.9982,
            damping: 0.18,
            output_gain: 0.35,
        }
    }

    /// Validate and canonicalize all fields fail-closed.
    pub fn validate(&self, sample_rate_hz: f64) -> Result<Self, IndianInstrumentError> {
        let sr = validate_sample_rate(sample_rate_hz)?;
        validate_taraf_count(self.frequencies_hz.len())?;
        let mut frequencies_hz = Vec::with_capacity(self.frequencies_hz.len());
        for &f in &self.frequencies_hz {
            frequencies_hz.push(validate_frequency("taraf_freq_hz", f, sr)?);
        }
        Ok(Self {
            frequencies_hz,
            bridge_admittance: validate_bridge_admittance(self.bridge_admittance)?,
            decay: validate_range("taraf_decay", self.decay, 0.9, 0.9999)?,
            damping: validate_range("taraf_damping", self.damping, 0.0, 0.95)?,
            output_gain: validate_unit_interval("taraf_output_gain", self.output_gain)?,
        })
    }
}

/// Bank of up to [`MAX_TARAF_STRINGS`] (`16`) passively coupled sympathetic waveguides.
#[derive(Debug, Clone)]
pub struct TarafBank {
    strings: Vec<PluckedString>,
    bridge_admittance: f64,
    output_gain: f64,
    norm_scale: f64,
    energies: [f64; MAX_TARAF_STRINGS],
}

impl TarafBank {
    /// Construct a validated [`TarafBank`] with pre-allocated delay lines.
    pub fn new(
        sample_rate_hz: f64,
        config: TarafConfig,
        seed: u64,
    ) -> Result<Self, IndianInstrumentError> {
        let validated = config.validate(sample_rate_hz)?;
        let count = validated.frequencies_hz.len();
        let mut strings = Vec::with_capacity(count);
        for (idx, &freq_hz) in validated.frequencies_hz.iter().enumerate() {
            let params = StringParams {
                freq_hz,
                decay: validated.decay,
                damping: validated.damping,
                pluck_pos: 0.12,
                bend_smoothing_seconds: 0.0,
                jawari: None,
            };
            strings.push(PluckedString::new(
                sample_rate_hz,
                params,
                seed ^ ((idx as u64).wrapping_add(1).wrapping_mul(0x9e37_79b9)),
            )?);
        }
        let norm_scale = if count == 0 {
            0.0
        } else {
            1.0 / (count as f64).sqrt()
        };
        Ok(Self {
            strings,
            bridge_admittance: validated.bridge_admittance,
            output_gain: validated.output_gain,
            norm_scale,
            energies: [0.0; MAX_TARAF_STRINGS],
        })
    }

    /// Number of sympathetic strings in the bank (`0..=MAX_TARAF_STRINGS`).
    #[inline]
    pub fn len(&self) -> usize {
        self.strings.len()
    }

    /// Whether the bank has zero sympathetic strings.
    #[inline]
    pub fn is_empty(&self) -> bool {
        self.strings.is_empty()
    }

    /// Return the configured passive bridge admittance `k` (`|k| < 1.0`).
    #[inline]
    pub fn bridge_admittance(&self) -> f64 {
        self.bridge_admittance
    }

    /// Update passive bridge admittance (`|k| < 1.0`).
    pub fn set_bridge_admittance(&mut self, k: f64) -> Result<(), IndianInstrumentError> {
        self.bridge_admittance = validate_bridge_admittance(k)?;
        Ok(())
    }

    /// Directly pluck a specific *taraf* string (e.g. a *jod*/*jhala* brush across sympathetic strings).
    pub fn pluck_string(&mut self, index: usize, velocity: f64) -> Result<(), IndianInstrumentError> {
        let len = self.strings.len();
        let s = self.strings.get_mut(index).ok_or(IndianInstrumentError::OutOfRange {
            field: "taraf_index",
            detail: format!("index {index} out of bounds for {len} taraf strings"),
        })?;
        s.pluck(velocity, None, None)
    }

    /// Reset all sympathetic strings and cached energy meters.
    pub fn reset(&mut self) {
        for s in &mut self.strings {
            s.reset();
        }
        self.energies = [0.0; MAX_TARAF_STRINGS];
    }

    /// Return the smoothed instantaneous squared energy of string `index`.
    #[inline]
    pub fn string_energy(&self, index: usize) -> Option<f64> {
        if index < self.strings.len() {
            Some(self.energies[index])
        } else {
            None
        }
    }

    /// Return exact instantaneous delay-line energy of string `index`.
    pub fn delay_line_energy(&self, index: usize) -> Option<f64> {
        self.strings.get(index).map(PluckedString::energy)
    }

    /// Drive the sympathetic bank with one sample of main bridge velocity and return
    /// the mixed sympathetic acoustic output.
    ///
    /// Zero allocation; strictly passive (`|k| < 1.0`, `decay < 1.0`).
    #[inline]
    pub fn process_sample(&mut self, bridge_velocity: f64) -> f64 {
        if self.strings.is_empty() {
            return 0.0;
        }
        let drive = flush_denormal_unchecked(self.bridge_admittance * bridge_velocity);
        let mut sum = 0.0;
        for (idx, s) in self.strings.iter_mut().enumerate() {
            let (_bridge_tap, out) = s.tick_with_excitation(drive);
            self.energies[idx] = flush_denormal_unchecked(0.995 * self.energies[idx] + 0.005 * out * out);
            sum += out;
        }
        flush_denormal_unchecked(sum * self.norm_scale * self.output_gain)
    }

    /// Drive the sympathetic bank with an input block of bridge velocities.
    ///
    /// Transactional: validates lengths and finite inputs before mutating state.
    pub fn render_block(
        &mut self,
        bridge_velocities: &[f64],
        output: &mut [f64],
    ) -> Result<(), IndianInstrumentError> {
        validate_block_len(output.len())?;
        if bridge_velocities.len() != output.len() {
            return Err(IndianInstrumentError::LengthMismatch {
                field: "bridge_velocities",
                expected: output.len(),
                actual: bridge_velocities.len(),
            });
        }
        for &v in bridge_velocities {
            if !v.is_finite() {
                return Err(IndianInstrumentError::NonFiniteInput {
                    field: "bridge_velocities",
                });
            }
        }
        for (slot, &v) in output.iter_mut().zip(bridge_velocities.iter()) {
            *slot = self.process_sample(v);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn taraf_resonates_selectively_at_matching_frequency() {
        let sr = 48_000.0;
        let cfg = TarafConfig {
            frequencies_hz: vec![220.0, 311.13, 440.0],
            bridge_admittance: 0.08,
            decay: 0.9985,
            damping: 0.10,
            output_gain: 0.5,
        };
        let mut bank = TarafBank::new(sr, cfg, 0x1020).unwrap();

        // Excite bridge with pure 220.0 Hz sine for 0.4s.
        let n_samples = (sr * 0.4) as usize;
        for n in 0..n_samples {
            let t = (n as f64) / sr;
            let drive = 0.25 * (2.0 * std::f64::consts::PI * 220.0 * t).sin();
            let _ = bank.process_sample(drive);
        }

        let e_match_fund = bank.delay_line_energy(0).unwrap(); // 220 Hz
        let e_mismatch = bank.delay_line_energy(1).unwrap();   // 311.13 Hz (tritone)
        assert!(
            e_match_fund > e_mismatch * 10.0,
            "expected matching taraf string ({e_match_fund}) to dominate mismatched string ({e_mismatch})"
        );
    }
}
