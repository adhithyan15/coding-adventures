//! Tanpura continuous drone synthesizer (`IND02`).
//!
//! ## Physical Model
//!
//! Supports 4-string (*Pa-Sa-Sa-Sa*, *Ma-Sa-Sa-Sa*, *Ni-Sa-Sa-Sa*), 5-string, and
//! custom tunings up to [`crate::MAX_STRINGS`] (`32`). A sample-accurate cyclic
//! pluck scheduler triggers strings sequentially at `pluck_interval_seconds`.
//! Each string terminates on an open-*jawari* curved bridge with *jiva*
//! cotton-thread grazing buzz, feeding a passive *tumbi* gourd resonator.

use crate::error::{
    validate_block_len, validate_frequency, validate_range, validate_sample_rate,
    validate_string_count, validate_unit_interval, IndianInstrumentError, SplitMix64,
    MAX_CONTROL_SECONDS, MAX_STRING_FREQ_HZ, MIN_STRING_FREQ_HZ,
};
use crate::instruments::ModalBodyResonator;
use crate::jawari::JawariConfig;
use crate::waveguide::{PluckedString, StringParams};

/// Traditional Tanpura tuning schemes relative to tonic `sa_hz`.
#[derive(Debug, Clone, PartialEq)]
pub enum TanpuraTuning {
    /// 4-string *Pa - Sa - Sa - Sa_low* (`[3/4, 1, 1, 1/2] * sa_hz`).
    PaSaSaSa,
    /// 4-string *Ma - Sa - Sa - Sa_low* (`[2/3, 1, 1, 1/2] * sa_hz`).
    MaSaSaSa,
    /// 4-string *Ni - Sa - Sa - Sa_low* (`[15/16, 1, 1, 1/2] * sa_hz`).
    NiSaSaSa,
    /// 5-string *Pa - Sa - Sa - Ni - Sa_low* (`[3/4, 1, 1, 15/16, 1/2] * sa_hz`).
    FiveStringPaSaSaSa,
    /// Custom string frequencies in Hz (`1..=MAX_STRINGS`).
    Custom(Vec<f64>),
}

impl TanpuraTuning {
    /// Resolve string fundamental frequencies in Hz for tonic `sa_hz`.
    pub fn resolve_frequencies(&self, sa_hz: f64) -> Vec<f64> {
        match self {
            Self::PaSaSaSa => vec![sa_hz * 0.75, sa_hz, sa_hz, sa_hz * 0.5],
            Self::MaSaSaSa => vec![sa_hz * (2.0 / 3.0), sa_hz, sa_hz, sa_hz * 0.5],
            Self::NiSaSaSa => vec![sa_hz * (15.0 / 16.0), sa_hz, sa_hz, sa_hz * 0.5],
            Self::FiveStringPaSaSaSa => {
                vec![sa_hz * 0.75, sa_hz, sa_hz, sa_hz * (15.0 / 16.0), sa_hz * 0.5]
            }
            Self::Custom(freqs) => freqs.clone(),
        }
    }
}

/// Configuration for [`TanpuraSynth`].
#[derive(Debug, Clone, PartialEq)]
pub struct TanpuraConfig {
    /// Tonic *Madhya Sa* frequency in Hz (typically `110.0`–`220.0` Hz).
    pub sa_hz: f64,
    /// Drone string tuning preset or custom frequency list.
    pub tuning: TanpuraTuning,
    /// Time interval between consecutive string plucks in seconds (`(0.05, 60.0]`).
    pub pluck_interval_seconds: f64,
    /// Base pluck velocity in `[0.0, 1.0]`.
    pub pluck_velocity: f64,
    /// Curved *jawari* bridge + *jiva* cotton-thread configuration.
    pub jawari: JawariConfig,
    /// Passive *tumbi* gourd resonance wet mix in `[0.0, 1.0]`.
    pub body_resonance: f64,
    /// Deterministic PRNG seed.
    pub seed: u64,
}

impl Default for TanpuraConfig {
    fn default() -> Self {
        Self::new(130.81, TanpuraTuning::PaSaSaSa)
    }
}

impl TanpuraConfig {
    /// Create a default Tanpura configuration for tonic `sa_hz` and `tuning`.
    pub fn new(sa_hz: f64, tuning: TanpuraTuning) -> Self {
        Self {
            sa_hz,
            tuning,
            pluck_interval_seconds: 0.70,
            pluck_velocity: 0.78,
            jawari: JawariConfig::tanpura(),
            body_resonance: 0.40,
            seed: 0x7A4B_0001,
        }
    }
}

/// Continuous-cycle Tanpura synthesizer with curved *jawari* bridge and *jiva* shimmer.
#[derive(Debug, Clone)]
pub struct TanpuraSynth {
    sample_rate_hz: f64,
    strings: Vec<PluckedString>,
    body: ModalBodyResonator,
    pluck_interval_samples: u64,
    samples_until_next_pluck: u64,
    next_string_index: usize,
    pluck_velocity: f64,
    auto_cycle: bool,
    norm_scale: f64,
    rng: SplitMix64,
}

impl TanpuraSynth {
    /// Construct a validated [`TanpuraSynth`].
    pub fn new(sample_rate_hz: f64, config: TanpuraConfig) -> Result<Self, IndianInstrumentError> {
        let sr = validate_sample_rate(sample_rate_hz)?;
        let _sa = validate_frequency("sa_hz", config.sa_hz, sr)?;
        let freqs = config.tuning.resolve_frequencies(config.sa_hz);
        validate_string_count("tanpura_strings", freqs.len())?;
        for &f in &freqs {
            validate_frequency("tanpura_string_freq_hz", f, sr)?;
        }

        let interval = validate_range(
            "pluck_interval_seconds",
            config.pluck_interval_seconds,
            0.05,
            MAX_CONTROL_SECONDS,
        )?;
        let vel = validate_unit_interval("pluck_velocity", config.pluck_velocity)?;
        let jawari = config.jawari.validate()?;
        let body_res = validate_unit_interval("body_resonance", config.body_resonance)?;

        let max_freq = (sr * 0.45).min(MAX_STRING_FREQ_HZ);
        let mut strings = Vec::with_capacity(freqs.len());
        for (i, &freq_hz) in freqs.iter().enumerate() {
            // Subtle unison detuning between middle Sa pair (strings 1 and 2) yields classic beating.
            let detune_ratio = if freqs.len() >= 4 && i == 2 { 1.0007 } else { 1.0 };
            let f_eff = (freq_hz * detune_ratio).clamp(MIN_STRING_FREQ_HZ, max_freq);
            strings.push(PluckedString::new(
                sr,
                StringParams {
                    freq_hz: f_eff,
                    decay: 0.9986,
                    damping: 0.14,
                    pluck_pos: 0.11,
                    bend_smoothing_seconds: 0.0,
                    jawari: Some(jawari),
                },
                config.seed ^ ((i as u64 + 1) * 0x9e37_79b9),
            )?);
        }

        let body = ModalBodyResonator::tanpura_tumbi(sr, body_res)?;
        let pluck_interval_samples = (interval * sr).round().max(1.0) as u64;
        let norm_scale = 1.0 / (strings.len() as f64).sqrt();

        Ok(Self {
            sample_rate_hz: sr,
            strings,
            body,
            pluck_interval_samples,
            samples_until_next_pluck: 0,
            next_string_index: 0,
            pluck_velocity: vel,
            auto_cycle: true,
            norm_scale,
            rng: SplitMix64::new(config.seed ^ 0xCAFE_BABE),
        })
    }

    /// Number of drone strings (`4`, `5`, or custom up to `MAX_STRINGS`).
    #[inline]
    pub fn string_count(&self) -> usize {
        self.strings.len()
    }

    /// Index of the next string to be plucked in the cycle.
    #[inline]
    pub fn next_string_index(&self) -> usize {
        self.next_string_index
    }

    /// Enable or disable the automatic cyclic pluck scheduler (useful to inspect passive decay).
    pub fn set_auto_cycle(&mut self, enabled: bool) {
        self.auto_cycle = enabled;
    }

    /// Trigger the next string in the drone cycle manually.
    pub fn trigger_next_pluck(&mut self) -> Result<usize, IndianInstrumentError> {
        let idx = self.next_string_index;
        let micro_var = 0.92 + 0.08 * self.rng.next_unit();
        let vel = (self.pluck_velocity * micro_var).clamp(0.0, 1.0);
        self.strings[idx].pluck(vel, None, Some(0.75))?;
        self.next_string_index = (idx + 1) % self.strings.len();
        Ok(idx)
    }

    /// Sum of squared delay-line energies across all drone strings.
    pub fn total_string_energy(&self) -> f64 {
        self.strings.iter().map(PluckedString::energy).sum()
    }

    /// Reset all strings, body resonator, and cyclic pluck scheduler.
    pub fn reset(&mut self) {
        for s in &mut self.strings {
            s.reset();
        }
        self.body.reset();
        self.samples_until_next_pluck = 0;
        self.next_string_index = 0;
    }

    /// Render one Tanpura audio sample (zero allocation).
    #[inline]
    pub fn process_sample(&mut self) -> f64 {
        if self.auto_cycle {
            if self.samples_until_next_pluck == 0 {
                let _ = self.trigger_next_pluck();
                self.samples_until_next_pluck = self.pluck_interval_samples;
            } else {
                self.samples_until_next_pluck -= 1;
            }
        }

        let mut sum = 0.0;
        for s in &mut self.strings {
            sum += s.process_sample();
        }
        let mix = sum * self.norm_scale * 0.9;
        self.body.process_sample(mix).clamp(-1.0, 1.0)
    }

    /// Render a block of Tanpura samples (`output.len() <= MAX_BLOCK_SAMPLES`).
    pub fn render_block(&mut self, output: &mut [f64]) -> Result<(), IndianInstrumentError> {
        validate_block_len(output.len())?;
        for slot in output.iter_mut() {
            *slot = self.process_sample();
        }
        Ok(())
    }

    /// Configured sample rate in Hz.
    #[inline]
    pub fn sample_rate_hz(&self) -> f64 {
        self.sample_rate_hz
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tanpura_4_and_5_string_cycle_advances_strings_passively() {
        for tuning in [
            TanpuraTuning::PaSaSaSa,
            TanpuraTuning::MaSaSaSa,
            TanpuraTuning::NiSaSaSa,
            TanpuraTuning::FiveStringPaSaSaSa,
        ] {
            let expected_count = match tuning {
                TanpuraTuning::FiveStringPaSaSaSa => 5,
                _ => 4,
            };
            let mut cfg = TanpuraConfig::new(130.81, tuning);
            cfg.pluck_interval_seconds = 0.06;
            let mut tanpura = TanpuraSynth::new(48_000.0, cfg).unwrap();
            assert_eq!(tanpura.string_count(), expected_count);

            let mut buf = [0.0; 4096];
            tanpura.render_block(&mut buf).unwrap();
            assert!(buf.iter().any(|&v| v.abs() > 1e-3));
            assert!(tanpura.next_string_index() > 0 || expected_count == 1);

            // Disable auto cycle and confirm passive decay.
            tanpura.set_auto_cycle(false);
            let e_before = tanpura.total_string_energy();
            for _ in 0..8 {
                tanpura.render_block(&mut buf).unwrap();
            }
            let e_after = tanpura.total_string_energy();
            assert!(e_after < e_before, "tanpura energy must decay passively: {e_before} -> {e_after}");
        }
    }
}
