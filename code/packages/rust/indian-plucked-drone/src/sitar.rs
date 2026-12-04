//! Sitar physical/waveguide synthesizer (`IND02`).
//!
//! ## Architecture
//!
//! - **Main *baj* melody string**: Plucked waveguide with *jawari* curved-bridge
//!   nonlinearity and continuous *meend* string-pulling pitch bend up to `+700` cents
//!   without fret-step quantization artifacts.
//! - ***Chikari* rhythmic drone strings**: 2–3 high-pitched rhythmic drone strings.
//! - **Sympathetic *taraf* bank**: 11–13 (up to [`crate::MAX_TARAF_STRINGS`] = `16`)
//!   sympathetic strings coupled passively to the main bridge via admittance `|k| < 1.0`.
//! - ***Tumba* / *tabli* body**: Parallel coupled-form modal body resonator.

use crate::error::{
    validate_block_len, validate_frequency, validate_meend_cents, validate_range,
    validate_sample_rate, validate_string_count, validate_taraf_count, validate_unit_interval,
    IndianInstrumentError, MAX_STRINGS,
};
use crate::instruments::ModalBodyResonator;
use crate::jawari::JawariConfig;
use crate::taraf::{TarafBank, TarafConfig};
use crate::waveguide::{PluckedString, StringParams};

/// Configuration for [`SitarSynth`].
#[derive(Debug, Clone, PartialEq)]
pub struct SitarConfig {
    /// Tonic *Sa* frequency in Hz.
    pub sa_hz: f64,
    /// Initial main *baj* string frequency in Hz.
    pub baj_freq_hz: f64,
    /// Rhythmic *chikari* drone string frequencies in Hz.
    pub chikari_freqs_hz: Vec<f64>,
    /// Sympathetic *taraf* string configuration (`11..=13` typical, max `16`).
    pub taraf: TarafConfig,
    /// Curved *jawari* bridge configuration.
    pub jawari: JawariConfig,
    /// *Tumba* / *tabli* modal body wet mix in `[0.0, 1.0]`.
    pub body_resonance: f64,
    /// Deterministic PRNG seed.
    pub seed: u64,
}

impl SitarConfig {
    /// Default 11-*taraf* Raga Yaman Sitar preset tuned to `sa_hz`.
    pub fn yaman_11(sa_hz: f64) -> Self {
        Self {
            sa_hz,
            baj_freq_hz: sa_hz,
            chikari_freqs_hz: vec![sa_hz * 2.0, sa_hz * 3.0, sa_hz * 4.0],
            taraf: TarafConfig::sitar_yaman_11(sa_hz),
            jawari: JawariConfig::sitar(),
            body_resonance: 0.34,
            seed: 0x517A_0011,
        }
    }

    /// Default 13-*taraf* Raga Bhairav Sitar preset tuned to `sa_hz`.
    pub fn bhairav_13(sa_hz: f64) -> Self {
        Self {
            sa_hz,
            baj_freq_hz: sa_hz,
            chikari_freqs_hz: vec![sa_hz * 2.0, sa_hz * 3.0],
            taraf: TarafConfig::sitar_bhairav_13(sa_hz),
            jawari: JawariConfig::sitar(),
            body_resonance: 0.34,
            seed: 0x517A_0013,
        }
    }
}

/// Sitar waveguide synthesizer with continuous *meend*, *chikari* drones, and
/// passively coupled *taraf* sympathetic string bank.
#[derive(Debug, Clone)]
pub struct SitarSynth {
    sample_rate_hz: f64,
    baj: PluckedString,
    chikari: Vec<PluckedString>,
    taraf: TarafBank,
    body: ModalBodyResonator,
}

impl SitarSynth {
    /// Construct a validated [`SitarSynth`].
    pub fn new(sample_rate_hz: f64, config: SitarConfig) -> Result<Self, IndianInstrumentError> {
        let sr = validate_sample_rate(sample_rate_hz)?;
        let _sa = validate_frequency("sa_hz", config.sa_hz, sr)?;
        validate_taraf_count(config.taraf.frequencies_hz.len())?;
        let total = 1usize
            .checked_add(config.chikari_freqs_hz.len())
            .and_then(|n| n.checked_add(config.taraf.frequencies_hz.len()))
            .ok_or(IndianInstrumentError::LimitExceeded {
                limit: "MAX_STRINGS",
                actual: usize::MAX,
                max: MAX_STRINGS,
            })?;
        validate_string_count("sitar_total_strings", total)?;

        let jawari = config.jawari.validate()?;
        let body_res = validate_unit_interval("body_resonance", config.body_resonance)?;

        let baj = PluckedString::new(
            sr,
            StringParams {
                freq_hz: config.baj_freq_hz,
                decay: 0.9968,
                damping: 0.20,
                pluck_pos: 0.14,
                bend_smoothing_seconds: 0.010,
                jawari: Some(jawari),
            },
            config.seed,
        )?;

        let mut chikari = Vec::with_capacity(config.chikari_freqs_hz.len());
        for (i, &f) in config.chikari_freqs_hz.iter().enumerate() {
            chikari.push(PluckedString::new(
                sr,
                StringParams {
                    freq_hz: f,
                    decay: 0.9942,
                    damping: 0.22,
                    pluck_pos: 0.15,
                    bend_smoothing_seconds: 0.0,
                    jawari: Some(jawari),
                },
                config.seed ^ ((i as u64 + 1) * 0x9e37_79b9),
            )?);
        }

        let taraf = TarafBank::new(sr, config.taraf, config.seed ^ 0x517A_FFFF)?;
        let body = ModalBodyResonator::sitar_tumba(sr, body_res)?;

        Ok(Self {
            sample_rate_hz: sr,
            baj,
            chikari,
            taraf,
            body,
        })
    }

    /// Pluck the main *baj* string at `freq_hz` with normalized `velocity` and `pluck_pos` (`[0.02, 0.5]`).
    ///
    /// Transactional: validates all arguments before mutating string state.
    pub fn pluck_baj(
        &mut self,
        freq_hz: f64,
        velocity: f64,
        pluck_pos: f64,
    ) -> Result<(), IndianInstrumentError> {
        let freq = validate_frequency("freq_hz", freq_hz, self.sample_rate_hz)?;
        let vel = validate_unit_interval("velocity", velocity)?;
        let pos = validate_range("pluck_pos", pluck_pos, 0.02, 0.5)?;
        self.baj.set_target_frequency(freq, 0.0)?;
        self.baj.pluck(vel, Some(pos), Some(0.84))
    }

    /// Set continuous *meend* string-pull pitch bend in `[0.0, 700.0]` cents.
    pub fn set_meend_cents(&mut self, cents: f64) -> Result<(), IndianInstrumentError> {
        let c = validate_meend_cents(cents)?;
        self.baj.set_pitch_bend_cents_bounded(c, 0.0, 700.0)
    }

    /// Strum all *chikari* rhythmic drone strings.
    pub fn strum_chikari(&mut self, velocity: f64) -> Result<(), IndianInstrumentError> {
        let vel = validate_unit_interval("velocity", velocity)?;
        for c in &mut self.chikari {
            c.pluck(vel * 0.72, None, Some(0.76))?;
        }
        Ok(())
    }

    /// Pluck a single *chikari* drone string by index.
    pub fn pluck_chikari(
        &mut self,
        index: usize,
        velocity: f64,
    ) -> Result<(), IndianInstrumentError> {
        let vel = validate_unit_interval("velocity", velocity)?;
        let len = self.chikari.len();
        let s = self.chikari.get_mut(index).ok_or(IndianInstrumentError::OutOfRange {
            field: "chikari_index",
            detail: format!("index {index} out of bounds for {len} chikari strings"),
        })?;
        s.pluck(vel, None, Some(0.76))
    }

    /// Current instantaneous effective frequency of the *baj* string in Hz.
    #[inline]
    pub fn baj_effective_freq_hz(&self) -> f64 {
        self.baj.effective_freq_hz()
    }

    /// Current delay length of the *baj* string in fractional samples.
    #[inline]
    pub fn baj_delay_samples(&self) -> f64 {
        self.baj.current_delay_samples()
    }

    /// Read-only access to the *taraf* sympathetic string bank.
    #[inline]
    pub fn taraf(&self) -> &TarafBank {
        &self.taraf
    }

    /// Mutable access to the *taraf* sympathetic string bank.
    #[inline]
    pub fn taraf_mut(&mut self) -> &mut TarafBank {
        &mut self.taraf
    }

    /// Total string count (`1 baj + chikari + taraf`).
    #[inline]
    pub fn total_strings(&self) -> usize {
        1 + self.chikari.len() + self.taraf.len()
    }

    /// Reset all strings, sympathetic bank, and body resonator.
    pub fn reset(&mut self) {
        self.baj.reset();
        for c in &mut self.chikari {
            c.reset();
        }
        self.taraf.reset();
        self.body.reset();
    }

    /// Render one Sitar audio sample (zero allocation).
    #[inline]
    pub fn process_sample(&mut self) -> f64 {
        let (_baj_bridge, baj_audio) = self.baj.tick_with_excitation(0.0);
        let mut chikari_sum = 0.0;
        for c in &mut self.chikari {
            chikari_sum += c.process_sample();
        }
        let taraf_out = self.taraf.process_sample(baj_audio);
        let mix = baj_audio * 0.72 + chikari_sum * 0.16 + taraf_out * 0.42;
        self.body.process_sample(mix).clamp(-1.0, 1.0)
    }

    /// Render a block of Sitar samples (`output.len() <= MAX_BLOCK_SAMPLES`).
    ///
    /// Transactional: returns `Err` without mutating state if `output.len() > MAX_BLOCK_SAMPLES`.
    pub fn render_block(&mut self, output: &mut [f64]) -> Result<(), IndianInstrumentError> {
        validate_block_len(output.len())?;
        for slot in output.iter_mut() {
            *slot = self.process_sample();
        }
        Ok(())
    }

    /// Render a block driven by a per-sample continuous *meend* pitch-bend curve (`[0.0, 700.0]` cents).
    ///
    /// **Transactional**: validates `output.len() <= MAX_BLOCK_SAMPLES`,
    /// `meend_cents_curve.len() == output.len()`, and every element of `meend_cents_curve`
    /// *before* mutating any internal DSP state or touching `output`.
    pub fn render_block_with_meend(
        &mut self,
        meend_cents_curve: &[f64],
        output: &mut [f64],
    ) -> Result<(), IndianInstrumentError> {
        validate_block_len(output.len())?;
        if meend_cents_curve.len() != output.len() {
            return Err(IndianInstrumentError::LengthMismatch {
                field: "meend_cents_curve",
                expected: output.len(),
                actual: meend_cents_curve.len(),
            });
        }
        for &c in meend_cents_curve {
            validate_meend_cents(c)?;
        }

        for (slot, &cents) in output.iter_mut().zip(meend_cents_curve.iter()) {
            self.baj.set_pitch_bend_immediate_bounded(cents, 0.0, 700.0)?;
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
    fn sitar_yaman_11_and_bhairav_13_taraf_resonate_selectively() {
        let sa = 261.63;
        let mut sitar = SitarSynth::new(48_000.0, SitarConfig::yaman_11(sa)).unwrap();
        assert_eq!(sitar.taraf().len(), 11);

        // Pluck baj at Sa (index 1 in yaman_11 is 1.0 * sa).
        sitar.pluck_baj(sa, 0.95, 0.14).unwrap();
        let mut buf = [0.0; 4096];
        for _ in 0..4 {
            sitar.render_block(&mut buf).unwrap();
        }
        let e_sa = sitar.taraf().delay_line_energy(1).unwrap();      // Sa (261.63 Hz)
        let e_tivra_ma = sitar.taraf().delay_line_energy(4).unwrap(); // Ma# (367.92 Hz)
        assert!(
            e_sa > e_tivra_ma * 4.0,
            "matching taraf Sa ({e_sa}) should resonate strongly over Ma# ({e_tivra_ma})"
        );
    }

    #[test]
    fn sitar_meend_up_to_700_cents_smooth_and_transactional_error() {
        let sa = 261.63;
        let mut sitar = SitarSynth::new(48_000.0, SitarConfig::bhairav_13(sa)).unwrap();
        assert_eq!(sitar.taraf().len(), 13);
        sitar.pluck_baj(sa, 0.85, 0.14).unwrap();

        let mut curve = vec![0.0; 256];
        for (i, c) in curve.iter_mut().enumerate() {
            *c = (i as f64) / 255.0 * 700.0;
        }
        let mut out = vec![0.0; 256];
        sitar.render_block_with_meend(&curve, &mut out).unwrap();
        assert!((sitar.baj_effective_freq_hz() - sa * (700.0_f64 / 1200.0).exp2()).abs() < 0.5);

        // Poisoned meend curve at index 128 must fail without mutating state.
        let snapshot_freq = sitar.baj_effective_freq_hz();
        let snapshot_delay = sitar.baj_delay_samples();
        let mut bad_curve = vec![100.0; 256];
        bad_curve[128] = 701.0;
        let mut untouched = vec![99.0; 256];
        assert!(sitar.render_block_with_meend(&bad_curve, &mut untouched).is_err());
        assert_eq!(sitar.baj_effective_freq_hz(), snapshot_freq);
        assert_eq!(sitar.baj_delay_samples(), snapshot_delay);
        assert!(untouched.iter().all(|&v| v == 99.0));
    }
}
