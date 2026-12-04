//! Modal body resonators and Sarod, Rudra/Saraswati Veena, and Santoor synthesizers (`IND02`).
//!
//! All body resonators use parallel coupled-form 2D Givens-rotation damped
//! resonators (`<= MAX_MODES = 32`) whose Euclidean norm decays strictly by `r < 1.0`
//! per sample, guaranteeing unconditional passivity at every sample rate in
//! `[8000, 384000]` Hz without depending on `dsp-filters` (`AF-04a`).

use crate::error::{
    flush_denormal_unchecked, validate_block_len, validate_frequency, validate_mode_count,
    validate_range, validate_sample_rate, validate_string_count, validate_unit_interval,
    IndianInstrumentError, MAX_CONTROL_SECONDS, MAX_MODES, MAX_STRINGS, MAX_STRING_FREQ_HZ,
    MAX_TARAF_STRINGS, MIN_STRING_FREQ_HZ,
};
use crate::jawari::JawariConfig;
use crate::taraf::{TarafBank, TarafConfig};
use crate::waveguide::{PluckedString, StringParams};

/// Specification for one damped modal resonance in a [`ModalBodyResonator`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ModalSpec {
    /// Center resonance frequency in Hz.
    pub freq_hz: f64,
    /// Pole radius in `(0.0, 0.9995]` controlling modal ring time.
    pub decay_radius: f64,
    /// Normalized modal contribution gain in `[0.0, 1.0]`.
    pub gain: f64,
}

#[derive(Debug, Clone)]
struct CoupledMode {
    cos_w: f64,
    sin_w: f64,
    radius: f64,
    input_scale: f64,
    u: f64,
    v: f64,
}

impl CoupledMode {
    fn new(sample_rate_hz: f64, spec: ModalSpec) -> Result<Self, IndianInstrumentError> {
        let freq = validate_frequency("mode_freq_hz", spec.freq_hz, sample_rate_hz)?;
        let radius = validate_range("mode_decay_radius", spec.decay_radius, 0.01, 0.9995)?;
        let gain = validate_unit_interval("mode_gain", spec.gain)?;
        let w = 2.0 * std::f64::consts::PI * freq / sample_rate_hz;
        let (sin_w, cos_w) = w.sin_cos();
        let input_scale = gain * (1.0 - radius);
        Ok(Self {
            cos_w,
            sin_w,
            radius,
            input_scale,
            u: 0.0,
            v: 0.0,
        })
    }

    #[inline]
    fn tick(&mut self, x: f64) -> f64 {
        let rot_u = self.cos_w * self.u - self.sin_w * self.v;
        let rot_v = self.sin_w * self.u + self.cos_w * self.v;
        self.u = flush_denormal_unchecked(self.radius * rot_u + self.input_scale * x);
        self.v = flush_denormal_unchecked(self.radius * rot_v);
        self.u
    }

    fn reset(&mut self) {
        self.u = 0.0;
        self.v = 0.0;
    }
}

/// Passive parallel coupled-form modal body resonator (up to [`MAX_MODES`] = `32`).
#[derive(Debug, Clone)]
pub struct ModalBodyResonator {
    modes: Vec<CoupledMode>,
    dry_mix: f64,
    wet_mix: f64,
    norm_scale: f64,
}

impl ModalBodyResonator {
    /// Construct a validated [`ModalBodyResonator`] with up to [`MAX_MODES`] modes.
    pub fn new(
        sample_rate_hz: f64,
        specs: &[ModalSpec],
        dry_mix: f64,
        wet_mix: f64,
    ) -> Result<Self, IndianInstrumentError> {
        let sr = validate_sample_rate(sample_rate_hz)?;
        validate_mode_count(specs.len())?;
        let dry = validate_unit_interval("dry_mix", dry_mix)?;
        let wet = validate_unit_interval("wet_mix", wet_mix)?;

        let mut modes = Vec::with_capacity(specs.len());
        for &spec in specs {
            modes.push(CoupledMode::new(sr, spec)?);
        }
        let norm_scale = if modes.is_empty() {
            0.0
        } else {
            1.0 / (modes.len() as f64).sqrt()
        };
        Ok(Self {
            modes,
            dry_mix: dry,
            wet_mix: wet,
            norm_scale,
        })
    }

    fn clamp_specs_to_sr(sr: f64, raw: &[(f64, f64, f64)]) -> Vec<ModalSpec> {
        let max_f = sr * 0.42;
        raw.iter()
            .filter(|&&(f, _, _)| f >= 25.0 && f <= max_f)
            .take(MAX_MODES)
            .map(|&(freq_hz, decay_radius, gain)| ModalSpec {
                freq_hz,
                decay_radius,
                gain,
            })
            .collect()
    }

    /// Hollow *tumbi* gourd body preset for Tanpura.
    pub fn tanpura_tumbi(sample_rate_hz: f64, wet_mix: f64) -> Result<Self, IndianInstrumentError> {
        let sr = validate_sample_rate(sample_rate_hz)?;
        let specs = Self::clamp_specs_to_sr(
            sr,
            &[
                (115.0, 0.992, 0.55),
                (195.0, 0.990, 0.50),
                (285.0, 0.986, 0.42),
                (430.0, 0.980, 0.35),
                (680.0, 0.972, 0.25),
                (1120.0, 0.960, 0.18),
            ],
        );
        Self::new(sr, &specs, 0.72, wet_mix)
    }

    /// Sitar *tumba* gourd and *tabli* soundboard modal preset.
    pub fn sitar_tumba(sample_rate_hz: f64, wet_mix: f64) -> Result<Self, IndianInstrumentError> {
        let sr = validate_sample_rate(sample_rate_hz)?;
        let specs = Self::clamp_specs_to_sr(
            sr,
            &[
                (135.0, 0.990, 0.48),
                (245.0, 0.988, 0.50),
                (390.0, 0.983, 0.42),
                (640.0, 0.978, 0.32),
                (980.0, 0.970, 0.24),
                (1520.0, 0.962, 0.18),
            ],
        );
        Self::new(sr, &specs, 0.76, wet_mix)
    }

    /// Warm lower-brightness *chamra* goatskin + wood cavity preset for Sarod.
    pub fn sarod_chamra(sample_rate_hz: f64, wet_mix: f64) -> Result<Self, IndianInstrumentError> {
        let sr = validate_sample_rate(sample_rate_hz)?;
        let specs = Self::clamp_specs_to_sr(
            sr,
            &[
                (145.0, 0.986, 0.58),
                (235.0, 0.982, 0.52),
                (340.0, 0.976, 0.40),
                (510.0, 0.968, 0.28),
                (760.0, 0.955, 0.16),
            ],
        );
        Self::new(sr, &specs, 0.74, wet_mix)
    }

    /// Deep hollow *tumbi* gourd preset for Rudra / Saraswati Veena.
    pub fn veena_tumbi(
        sample_rate_hz: f64,
        variant: VeenaVariant,
        wet_mix: f64,
    ) -> Result<Self, IndianInstrumentError> {
        let sr = validate_sample_rate(sample_rate_hz)?;
        let raw = match variant {
            VeenaVariant::Rudra => &[
                (98.0, 0.994, 0.65),
                (165.0, 0.992, 0.58),
                (260.0, 0.988, 0.46),
                (385.0, 0.982, 0.34),
                (570.0, 0.975, 0.24),
                (890.0, 0.965, 0.16),
                (1320.0, 0.955, 0.12),
            ][..],
            VeenaVariant::Saraswati => &[
                (122.0, 0.992, 0.58),
                (210.0, 0.989, 0.52),
                (330.0, 0.984, 0.44),
                (510.0, 0.978, 0.34),
                (790.0, 0.970, 0.24),
                (1240.0, 0.960, 0.16),
                (1850.0, 0.950, 0.11),
            ][..],
        };
        let specs = Self::clamp_specs_to_sr(sr, raw);
        Self::new(sr, &specs, 0.70, wet_mix)
    }

    /// Bright wooden trapezoid box-zither modal preset for Santoor.
    pub fn santoor_box(sample_rate_hz: f64, wet_mix: f64) -> Result<Self, IndianInstrumentError> {
        let sr = validate_sample_rate(sample_rate_hz)?;
        let specs = Self::clamp_specs_to_sr(
            sr,
            &[
                (240.0, 0.982, 0.42),
                (420.0, 0.978, 0.46),
                (690.0, 0.972, 0.42),
                (1080.0, 0.965, 0.34),
                (1640.0, 0.955, 0.25),
                (2420.0, 0.945, 0.18),
            ],
        );
        Self::new(sr, &specs, 0.78, wet_mix)
    }

    /// Number of active resonant modes (`0..=MAX_MODES`).
    #[inline]
    pub fn mode_count(&self) -> usize {
        self.modes.len()
    }

    /// Reset all modal states to `0.0`.
    pub fn reset(&mut self) {
        for m in &mut self.modes {
            m.reset();
        }
    }

    /// Process one input sample through the parallel modal bank.
    #[inline]
    pub fn process_sample(&mut self, input: f64) -> f64 {
        let x = flush_denormal_unchecked(input).clamp(-4.0, 4.0);
        let mut sum = 0.0;
        for m in &mut self.modes {
            sum += m.tick(x);
        }
        let wet = sum * self.norm_scale * self.wet_mix;
        flush_denormal_unchecked(self.dry_mix * x + wet)
    }
}

// ============================================================================
// Sarod
// ============================================================================

/// Configuration for [`SarodSynth`].
#[derive(Debug, Clone, PartialEq)]
pub struct SarodConfig {
    /// Tonic *Sa* frequency in Hz.
    pub sa_hz: f64,
    /// Initial fretless *baj* string frequency in Hz.
    pub baj_freq_hz: f64,
    /// Rhythmic *chikari* drone string frequencies in Hz.
    pub chikari_freqs_hz: Vec<f64>,
    /// Sympathetic *taraf* bank configuration.
    pub taraf: TarafConfig,
    /// Warm *chamra* bridge configuration.
    pub jawari: JawariConfig,
    /// *Java* plectrum attack transient crispness in `[0.0, 1.0]`.
    pub java_crispness: f64,
    /// Body resonance wet mix in `[0.0, 1.0]`.
    pub body_resonance: f64,
    /// Deterministic PRNG seed.
    pub seed: u64,
}

impl SarodConfig {
    /// Default Sarod preset tuned to `sa_hz` (e.g. `196.0` Hz G3).
    pub fn new(sa_hz: f64) -> Self {
        Self {
            sa_hz,
            baj_freq_hz: sa_hz,
            chikari_freqs_hz: vec![sa_hz * 2.0, sa_hz * 3.0],
            taraf: TarafConfig::sarod_15(sa_hz),
            jawari: JawariConfig::sarod(),
            java_crispness: 0.72,
            body_resonance: 0.42,
            seed: 0x5A20_D001,
        }
    }
}

/// Fretless Sarod waveguide synthesizer with *java* transient, *chikari*, *taraf*,
/// and warm lower-brightness *chamra* body resonance.
#[derive(Debug, Clone)]
pub struct SarodSynth {
    sample_rate_hz: f64,
    baj: PluckedString,
    chikari: Vec<PluckedString>,
    taraf: TarafBank,
    body: ModalBodyResonator,
    warmth_lp: f64,
    warmth_coeff: f64,
    java_crispness: f64,
    java_env: f64,
    java_decay: f64,
}

impl SarodSynth {
    /// Construct a validated [`SarodSynth`].
    pub fn new(sample_rate_hz: f64, config: SarodConfig) -> Result<Self, IndianInstrumentError> {
        let sr = validate_sample_rate(sample_rate_hz)?;
        let _sa = validate_frequency("sa_hz", config.sa_hz, sr)?;
        let total_strings = 1usize
            .checked_add(config.chikari_freqs_hz.len())
            .and_then(|n| n.checked_add(config.taraf.frequencies_hz.len()))
            .ok_or(IndianInstrumentError::LimitExceeded {
                limit: "MAX_STRINGS",
                actual: usize::MAX,
                max: MAX_STRINGS,
            })?;
        validate_string_count("sarod_total_strings", total_strings)?;
        if config.taraf.frequencies_hz.len() > MAX_TARAF_STRINGS {
            return Err(IndianInstrumentError::LimitExceeded {
                limit: "MAX_TARAF_STRINGS",
                actual: config.taraf.frequencies_hz.len(),
                max: MAX_TARAF_STRINGS,
            });
        }

        let java_crispness = validate_unit_interval("java_crispness", config.java_crispness)?;
        let body_res = validate_unit_interval("body_resonance", config.body_resonance)?;
        let jawari = config.jawari.validate()?;

        let baj = PluckedString::new(
            sr,
            StringParams {
                freq_hz: config.baj_freq_hz,
                decay: 0.9958,
                damping: 0.34,
                pluck_pos: 0.12,
                bend_smoothing_seconds: 0.015,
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
                    decay: 0.9935,
                    damping: 0.28,
                    pluck_pos: 0.16,
                    bend_smoothing_seconds: 0.0,
                    jawari: Some(jawari),
                },
                config.seed ^ ((i as u64 + 10) * 0x517c_c1b7),
            )?);
        }

        let taraf = TarafBank::new(sr, config.taraf, config.seed ^ 0xA5A5_1234)?;
        let body = ModalBodyResonator::sarod_chamra(sr, body_res)?;

        // Warm low-brightness filter (~2.8 kHz pole) modeling gut/chamra body warmth.
        let cutoff = 2_800.0_f64.min(sr * 0.4);
        let warmth_coeff = (-2.0 * std::f64::consts::PI * cutoff / sr).exp();
        let java_decay = (-1.0 / (0.004 * sr)).exp();

        Ok(Self {
            sample_rate_hz: sr,
            baj,
            chikari,
            taraf,
            body,
            warmth_lp: 0.0,
            warmth_coeff,
            java_crispness,
            java_env: 0.0,
            java_decay,
        })
    }

    /// Pluck the fretless *baj* string at `freq_hz` with *java* plectrum transient.
    ///
    /// Transactional: validates all arguments before mutating string state.
    pub fn pluck_baj(
        &mut self,
        freq_hz: f64,
        velocity: f64,
        glide_seconds: f64,
    ) -> Result<(), IndianInstrumentError> {
        let freq = validate_frequency("freq_hz", freq_hz, self.sample_rate_hz)?;
        let vel = validate_unit_interval("velocity", velocity)?;
        let glide = validate_range("glide_seconds", glide_seconds, 0.0, MAX_CONTROL_SECONDS)?;
        self.baj.set_target_frequency(freq, glide)?;
        self.baj.pluck(vel, None, Some(0.68))?;
        // Crisp coconut-shell java plectrum transient burst.
        self.baj.inject_transient(0.28 * vel * self.java_crispness);
        self.java_env = (self.java_env + 0.35 * vel * self.java_crispness).min(0.6);
        Ok(())
    }

    /// Glide the fretless *baj* string smoothly to `freq_hz` without re-plucking (*meend*).
    pub fn glide_to(&mut self, freq_hz: f64, glide_seconds: f64) -> Result<(), IndianInstrumentError> {
        self.baj.set_target_frequency(freq_hz, glide_seconds)
    }

    /// Set continuous *meend* pitch bend in `[-700.0, 700.0]` cents.
    pub fn set_meend_cents(&mut self, cents: f64) -> Result<(), IndianInstrumentError> {
        self.baj.set_pitch_bend_cents_bounded(cents, -700.0, 700.0)
    }

    /// Strum all *chikari* rhythmic drone strings.
    pub fn strum_chikari(&mut self, velocity: f64) -> Result<(), IndianInstrumentError> {
        let vel = validate_unit_interval("velocity", velocity)?;
        for c in &mut self.chikari {
            c.pluck(vel * 0.75, None, Some(0.62))?;
        }
        Ok(())
    }

    /// Current effective pitch of the *baj* string in Hz.
    #[inline]
    pub fn baj_effective_freq_hz(&self) -> f64 {
        self.baj.effective_freq_hz()
    }

    /// Read-only access to the *taraf* sympathetic bank.
    #[inline]
    pub fn taraf(&self) -> &TarafBank {
        &self.taraf
    }

    /// Mutable access to the *taraf* sympathetic bank.
    #[inline]
    pub fn taraf_mut(&mut self) -> &mut TarafBank {
        &mut self.taraf
    }

    /// Reset all strings, sympathetic bank, and body resonance.
    pub fn reset(&mut self) {
        self.baj.reset();
        for c in &mut self.chikari {
            c.reset();
        }
        self.taraf.reset();
        self.body.reset();
        self.warmth_lp = 0.0;
        self.java_env = 0.0;
    }

    /// Render one Sarod audio sample (zero allocation).
    #[inline]
    pub fn process_sample(&mut self) -> f64 {
        let (_baj_bridge, baj_audio) = self.baj.tick_with_excitation(0.0);
        let mut chikari_sum = 0.0;
        for c in &mut self.chikari {
            chikari_sum += c.process_sample();
        }
        let taraf_out = self.taraf.process_sample(baj_audio);

        let java_click = self.java_env * 0.18;
        self.java_env = flush_denormal_unchecked(self.java_env * self.java_decay);

        let raw_mix = baj_audio * 0.72 + chikari_sum * 0.20 + taraf_out * 0.35 + java_click;
        let body_out = self.body.process_sample(raw_mix);
        self.warmth_lp = flush_denormal_unchecked(
            (1.0 - self.warmth_coeff) * body_out + self.warmth_coeff * self.warmth_lp,
        );
        self.warmth_lp.clamp(-1.0, 1.0)
    }

    /// Render a block of Sarod audio samples (`output.len() <= MAX_BLOCK_SAMPLES`).
    pub fn render_block(&mut self, output: &mut [f64]) -> Result<(), IndianInstrumentError> {
        validate_block_len(output.len())?;
        for slot in output.iter_mut() {
            *slot = self.process_sample();
        }
        Ok(())
    }

    /// Return configured sample rate in Hz.
    #[inline]
    pub fn sample_rate_hz(&self) -> f64 {
        self.sample_rate_hz
    }
}

// ============================================================================
// Rudra / Saraswati Veena
// ============================================================================

/// Veena instrument variant selecting *tumbi* gourd resonance characteristics.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VeenaVariant {
    /// Rudra Veena (deep twin *tumbi* gourd resonators).
    Rudra,
    /// Saraswati Veena (jackfruit wood body + secondary gourd resonator).
    Saraswati,
}

/// Configuration for [`VeenaSynth`].
#[derive(Debug, Clone, PartialEq)]
pub struct VeenaConfig {
    /// Rudra or Saraswati Veena body voicing.
    pub variant: VeenaVariant,
    /// Tonic *Sa* frequency in Hz.
    pub sa_hz: f64,
    /// Initial melody string pitch in Hz.
    pub melody_freq_hz: f64,
    /// *Tala* / *chikari* drone string frequencies in Hz.
    pub tala_freqs_hz: Vec<f64>,
    /// Bridge configuration.
    pub jawari: JawariConfig,
    /// *Gamaka* / *kampita* deflection modulation rate in Hz (`[0.0, 25.0]`).
    pub gamaka_rate_hz: f64,
    /// *Gamaka* / *kampita* deflection depth in cents (`[0.0, 700.0]`).
    pub gamaka_depth_cents: f64,
    /// *Tumbi* modal body mix in `[0.0, 1.0]`.
    pub body_resonance: f64,
    /// Deterministic PRNG seed.
    pub seed: u64,
}

impl VeenaConfig {
    /// Preset for Rudra or Saraswati Veena tuned to `sa_hz`.
    pub fn new(variant: VeenaVariant, sa_hz: f64) -> Self {
        Self {
            variant,
            sa_hz,
            melody_freq_hz: sa_hz,
            tala_freqs_hz: vec![sa_hz * 1.5, sa_hz * 2.0, sa_hz],
            jawari: JawariConfig::veena(),
            gamaka_rate_hz: 4.5,
            gamaka_depth_cents: 45.0,
            body_resonance: 0.55,
            seed: 0xBEE4_A001,
        }
    }
}

/// Rudra / Saraswati Veena waveguide synthesizer with *gamaka*/*kampita* deflection
/// modulation and hollow *tumbi* modal gourd body resonator.
#[derive(Debug, Clone)]
pub struct VeenaSynth {
    sample_rate_hz: f64,
    variant: VeenaVariant,
    melody: PluckedString,
    tala: Vec<PluckedString>,
    body: ModalBodyResonator,
    gamaka_rate_hz: f64,
    gamaka_depth_cents: f64,
    gamaka_phase: f64,
    base_bend_cents: f64,
}

impl VeenaSynth {
    /// Construct a validated [`VeenaSynth`].
    pub fn new(sample_rate_hz: f64, config: VeenaConfig) -> Result<Self, IndianInstrumentError> {
        let sr = validate_sample_rate(sample_rate_hz)?;
        let _sa = validate_frequency("sa_hz", config.sa_hz, sr)?;
        let total = 1usize
            .checked_add(config.tala_freqs_hz.len())
            .ok_or(IndianInstrumentError::LimitExceeded {
                limit: "MAX_STRINGS",
                actual: usize::MAX,
                max: MAX_STRINGS,
            })?;
        validate_string_count("veena_total_strings", total)?;

        let gamaka_rate_hz = validate_range("gamaka_rate_hz", config.gamaka_rate_hz, 0.0, 25.0)?;
        let gamaka_depth_cents =
            validate_range("gamaka_depth_cents", config.gamaka_depth_cents, 0.0, 700.0)?;
        let body_res = validate_unit_interval("body_resonance", config.body_resonance)?;
        let jawari = config.jawari.validate()?;

        let melody = PluckedString::new(
            sr,
            StringParams {
                freq_hz: config.melody_freq_hz,
                decay: 0.9972,
                damping: 0.24,
                pluck_pos: 0.18,
                bend_smoothing_seconds: 0.0,
                jawari: Some(jawari),
            },
            config.seed,
        )?;

        let mut tala = Vec::with_capacity(config.tala_freqs_hz.len());
        for (i, &f) in config.tala_freqs_hz.iter().enumerate() {
            tala.push(PluckedString::new(
                sr,
                StringParams {
                    freq_hz: f,
                    decay: 0.9960,
                    damping: 0.26,
                    pluck_pos: 0.16,
                    bend_smoothing_seconds: 0.0,
                    jawari: Some(jawari),
                },
                config.seed ^ ((i as u64 + 1) * 0x9e37_79b9),
            )?);
        }

        let body = ModalBodyResonator::veena_tumbi(sr, config.variant, body_res)?;

        Ok(Self {
            sample_rate_hz: sr,
            variant: config.variant,
            melody,
            tala,
            body,
            gamaka_rate_hz,
            gamaka_depth_cents,
            gamaka_phase: 0.0,
            base_bend_cents: 0.0,
        })
    }

    /// Return configured Veena variant.
    #[inline]
    pub fn variant(&self) -> VeenaVariant {
        self.variant
    }

    /// Configure *gamaka* / *kampita* deflection modulation rate (`[0, 25]` Hz) and depth (`[0, 700]` cents).
    ///
    /// Transactional: validates both parameters before mutating state.
    pub fn set_gamaka(
        &mut self,
        rate_hz: f64,
        depth_cents: f64,
    ) -> Result<(), IndianInstrumentError> {
        let rate = validate_range("gamaka_rate_hz", rate_hz, 0.0, 25.0)?;
        let depth = validate_range("gamaka_depth_cents", depth_cents, 0.0, 700.0)?;
        self.gamaka_rate_hz = rate;
        self.gamaka_depth_cents = depth;
        Ok(())
    }

    /// Set steady upward string deflection bias in `[0.0, 700.0]` cents.
    pub fn set_base_deflection_cents(&mut self, cents: f64) -> Result<(), IndianInstrumentError> {
        self.base_bend_cents = validate_range("base_deflection_cents", cents, 0.0, 700.0)?;
        Ok(())
    }

    /// Pluck the main Veena string at `freq_hz`.
    ///
    /// Transactional: validates both parameters before mutating state.
    pub fn pluck_melody(
        &mut self,
        freq_hz: f64,
        velocity: f64,
    ) -> Result<(), IndianInstrumentError> {
        let freq = validate_frequency("freq_hz", freq_hz, self.sample_rate_hz)?;
        let vel = validate_unit_interval("velocity", velocity)?;
        self.melody.set_target_frequency(freq, 0.0)?;
        self.melody.pluck(vel, None, Some(0.70))
    }

    /// Strum *tala* drone strings.
    pub fn strum_tala(&mut self, velocity: f64) -> Result<(), IndianInstrumentError> {
        let vel = validate_unit_interval("velocity", velocity)?;
        for s in &mut self.tala {
            s.pluck(vel * 0.7, None, Some(0.60))?;
        }
        Ok(())
    }

    /// Current effective melody pitch in Hz (including *gamaka* deflection).
    #[inline]
    pub fn effective_melody_freq_hz(&self) -> f64 {
        self.melody.effective_freq_hz()
    }

    /// Number of modes in the *tumbi* body resonator.
    #[inline]
    pub fn body_mode_count(&self) -> usize {
        self.body.mode_count()
    }

    /// Reset all strings, *gamaka* phase, and *tumbi* resonator.
    pub fn reset(&mut self) {
        self.melody.reset();
        for s in &mut self.tala {
            s.reset();
        }
        self.body.reset();
        self.gamaka_phase = 0.0;
    }

    /// Render one Veena audio sample (zero allocation).
    #[inline]
    pub fn process_sample(&mut self) -> f64 {
        // Kampita deflection pulls string laterally -> upward-biased half-rectified/raised-sine excursion.
        let lfo = 0.5 * (1.0 - (2.0 * std::f64::consts::PI * self.gamaka_phase).cos());
        let total_cents = (self.base_bend_cents + self.gamaka_depth_cents * lfo).clamp(0.0, 700.0);
        let _ = self
            .melody
            .set_pitch_bend_immediate_bounded(total_cents, 0.0, 700.0);
        self.gamaka_phase += self.gamaka_rate_hz / self.sample_rate_hz;
        if self.gamaka_phase >= 1.0 {
            self.gamaka_phase -= self.gamaka_phase.floor();
        }

        let melody_out = self.melody.process_sample();
        let mut tala_sum = 0.0;
        for s in &mut self.tala {
            tala_sum += s.process_sample();
        }
        let mix = melody_out * 0.78 + tala_sum * 0.18;
        self.body.process_sample(mix).clamp(-1.0, 1.0)
    }

    /// Render a block of Veena samples (`output.len() <= MAX_BLOCK_SAMPLES`).
    pub fn render_block(&mut self, output: &mut [f64]) -> Result<(), IndianInstrumentError> {
        validate_block_len(output.len())?;
        for slot in output.iter_mut() {
            *slot = self.process_sample();
        }
        Ok(())
    }
}

// ============================================================================
// Santoor
// ============================================================================

/// Specification for one multi-string course on a [`SantoorSynth`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SantoorCourse {
    /// Nominal course pitch in Hz.
    pub freq_hz: f64,
    /// Number of unison-detuned strings in this course (`1..=4`).
    pub strings_in_course: usize,
    /// Symmetric course detune spread in cents (`[0.0, 25.0]`).
    pub detune_cents: f64,
}

/// Configuration for [`SantoorSynth`].
#[derive(Debug, Clone, PartialEq)]
pub struct SantoorConfig {
    /// Hammered string courses (total strings across courses must be `1..=MAX_STRINGS`).
    pub courses: Vec<SantoorCourse>,
    /// Dual-strike *mezrab* mallet bounce delay in seconds (`[0.0005, 0.02]`).
    pub dual_strike_delay_seconds: f64,
    /// Secondary *mezrab* strike amplitude ratio in `[0.0, 0.8]`.
    pub dual_strike_ratio: f64,
    /// Box resonator mix in `[0.0, 1.0]`.
    pub body_resonance: f64,
    /// Deterministic PRNG seed.
    pub seed: u64,
}

impl SantoorConfig {
    /// Standard 10-course triple-string Kashmiri Santoor preset (30 strings <= `MAX_STRINGS`).
    pub fn standard_10_courses(sa_hz: f64) -> Self {
        let ratios = [
            1.0,
            9.0 / 8.0,
            5.0 / 4.0,
            4.0 / 3.0,
            3.0 / 2.0,
            5.0 / 3.0,
            15.0 / 8.0,
            2.0,
            9.0 / 4.0,
            5.0 / 2.0,
        ];
        let courses = ratios
            .iter()
            .map(|&r| SantoorCourse {
                freq_hz: sa_hz * r,
                strings_in_course: 3,
                detune_cents: 3.0,
            })
            .collect();
        Self {
            courses,
            dual_strike_delay_seconds: 0.0028,
            dual_strike_ratio: 0.48,
            body_resonance: 0.36,
            seed: 0x5A47_0001,
        }
    }
}

#[derive(Debug, Clone)]
struct CourseSlot {
    start_idx: usize,
    count: usize,
    pending_bounce_samples: Option<usize>,
    pending_bounce_velocity: f64,
}

/// Hammered box-zither Santoor synthesizer with multi-course detune shimmer,
/// dual-strike *mezrab* excitation, short bright decay, and wooden box resonance.
#[derive(Debug, Clone)]
pub struct SantoorSynth {
    sample_rate_hz: f64,
    strings: Vec<PluckedString>,
    courses: Vec<CourseSlot>,
    body: ModalBodyResonator,
    dual_strike_samples: usize,
    dual_strike_ratio: f64,
    norm_scale: f64,
}

impl SantoorSynth {
    /// Construct a validated [`SantoorSynth`].
    pub fn new(sample_rate_hz: f64, config: SantoorConfig) -> Result<Self, IndianInstrumentError> {
        let sr = validate_sample_rate(sample_rate_hz)?;
        if config.courses.is_empty() {
            return Err(IndianInstrumentError::EmptyInput { field: "courses" });
        }
        let dual_delay = validate_range(
            "dual_strike_delay_seconds",
            config.dual_strike_delay_seconds,
            0.0005,
            0.02,
        )?;
        let dual_ratio = validate_range("dual_strike_ratio", config.dual_strike_ratio, 0.0, 0.8)?;
        let body_res = validate_unit_interval("body_resonance", config.body_resonance)?;

        let mut total_strings = 0usize;
        let mut validated_courses = Vec::with_capacity(config.courses.len());
        for c in &config.courses {
            if c.strings_in_course == 0 || c.strings_in_course > 4 {
                return Err(IndianInstrumentError::OutOfRange {
                    field: "strings_in_course",
                    detail: format!("must be in [1, 4], got {}", c.strings_in_course),
                });
            }
            let freq_hz = validate_frequency("course_freq_hz", c.freq_hz, sr)?;
            let detune_cents = validate_range("detune_cents", c.detune_cents, 0.0, 25.0)?;
            total_strings = total_strings.checked_add(c.strings_in_course).ok_or(
                IndianInstrumentError::LimitExceeded {
                    limit: "MAX_STRINGS",
                    actual: usize::MAX,
                    max: MAX_STRINGS,
                },
            )?;
            validated_courses.push(SantoorCourse {
                freq_hz,
                strings_in_course: c.strings_in_course,
                detune_cents,
            });
        }
        validate_string_count("santoor_total_strings", total_strings)?;

        let max_freq = (sr * 0.45).min(MAX_STRING_FREQ_HZ);
        let mut strings = Vec::with_capacity(total_strings);
        let mut courses = Vec::with_capacity(validated_courses.len());
        let mut seed_counter = 1u64;

        for c in &validated_courses {
            let start_idx = strings.len();
            let n = c.strings_in_course;
            for i in 0..n {
                let offset_cents = if n == 1 {
                    0.0
                } else {
                    let norm = (i as f64) / ((n - 1) as f64) * 2.0 - 1.0;
                    norm * c.detune_cents
                };
                let f = (c.freq_hz * (offset_cents / 1200.0).exp2())
                    .clamp(MIN_STRING_FREQ_HZ, max_freq);
                strings.push(PluckedString::new(
                    sr,
                    StringParams {
                        freq_hz: f,
                        decay: 0.9922, // short bright hammered decay
                        damping: 0.08,
                        pluck_pos: 0.22,
                        bend_smoothing_seconds: 0.0,
                        jawari: None,
                    },
                    config.seed ^ seed_counter.wrapping_mul(0x9e37_79b9),
                )?);
                seed_counter += 1;
            }
            courses.push(CourseSlot {
                start_idx,
                count: n,
                pending_bounce_samples: None,
                pending_bounce_velocity: 0.0,
            });
        }

        let body = ModalBodyResonator::santoor_box(sr, body_res)?;
        let dual_strike_samples = (dual_delay * sr).round().max(1.0) as usize;
        let norm_scale = 1.0 / (total_strings as f64).sqrt().max(1.0);

        Ok(Self {
            sample_rate_hz: sr,
            strings,
            courses,
            body,
            dual_strike_samples,
            dual_strike_ratio: dual_ratio,
            norm_scale,
        })
    }

    /// Number of multi-string courses.
    #[inline]
    pub fn course_count(&self) -> usize {
        self.courses.len()
    }

    /// Total physical strings across all courses (`<= MAX_STRINGS`).
    #[inline]
    pub fn total_strings(&self) -> usize {
        self.strings.len()
    }

    /// Strike a course with *mezrab* mallet excitation (triggers primary hit + scheduled dual-strike bounce).
    pub fn strike_course(
        &mut self,
        course_index: usize,
        velocity: f64,
    ) -> Result<(), IndianInstrumentError> {
        let vel = validate_unit_interval("velocity", velocity)?;
        let course_len = self.courses.len();
        let slot = self.courses.get_mut(course_index).ok_or(IndianInstrumentError::OutOfRange {
            field: "course_index",
            detail: format!("index {course_index} out of bounds for {course_len} courses"),
        })?;
        for s in &mut self.strings[slot.start_idx..slot.start_idx + slot.count] {
            s.pluck(vel, Some(0.24), Some(0.92))?;
            s.inject_transient(0.22 * vel);
        }
        if self.dual_strike_ratio > 0.0 && vel > 0.0 {
            slot.pending_bounce_samples = Some(self.dual_strike_samples);
            slot.pending_bounce_velocity = vel * self.dual_strike_ratio;
        }
        Ok(())
    }

    /// Reset all courses, pending bounces, and box resonator.
    pub fn reset(&mut self) {
        for s in &mut self.strings {
            s.reset();
        }
        for c in &mut self.courses {
            c.pending_bounce_samples = None;
            c.pending_bounce_velocity = 0.0;
        }
        self.body.reset();
    }

    /// Render one Santoor audio sample (zero allocation).
    #[inline]
    pub fn process_sample(&mut self) -> f64 {
        for c in &mut self.courses {
            if let Some(rem) = c.pending_bounce_samples {
                if rem == 0 {
                    let bvel = c.pending_bounce_velocity;
                    for s in &mut self.strings[c.start_idx..c.start_idx + c.count] {
                        let _ = s.pluck(bvel, Some(0.18), Some(0.95));
                    }
                    c.pending_bounce_samples = None;
                } else {
                    c.pending_bounce_samples = Some(rem - 1);
                }
            }
        }

        let mut sum = 0.0;
        for s in &mut self.strings {
            sum += s.process_sample();
        }
        let mixed = sum * self.norm_scale * 1.6;
        self.body.process_sample(mixed).clamp(-1.0, 1.0)
    }

    /// Render a block of Santoor samples (`output.len() <= MAX_BLOCK_SAMPLES`).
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
    fn sarod_fretless_glide_and_java_transient() {
        let mut sarod = SarodSynth::new(48_000.0, SarodConfig::new(196.0)).unwrap();
        sarod.pluck_baj(196.0, 0.85, 0.0).unwrap();
        sarod.glide_to(293.66, 0.05).unwrap();
        let mut buf = [0.0; 1024];
        sarod.render_block(&mut buf).unwrap();
        assert!(buf.iter().any(|&v| v.abs() > 1e-3));
        assert!(sarod.baj_effective_freq_hz() > 210.0);
    }

    #[test]
    fn veena_gamaka_modulates_melody_pitch() {
        let mut veena = VeenaSynth::new(48_000.0, VeenaConfig::new(VeenaVariant::Rudra, 130.81)).unwrap();
        veena.set_gamaka(5.0, 150.0).unwrap();
        veena.pluck_melody(130.81, 0.9).unwrap();
        let f0 = veena.effective_melody_freq_hz();
        let mut buf = [0.0; 2400];
        veena.render_block(&mut buf).unwrap();
        let f1 = veena.effective_melody_freq_hz();
        assert!(f1 > f0, "gamaka should deflect melody frequency upward: {f0} -> {f1}");
        assert!(veena.body_mode_count() > 0 && veena.body_mode_count() <= MAX_MODES);
    }

    #[test]
    fn santoor_dual_strike_and_course_detune_shimmer() {
        let mut santoor = SantoorSynth::new(48_000.0, SantoorConfig::standard_10_courses(261.63)).unwrap();
        assert_eq!(santoor.course_count(), 10);
        assert_eq!(santoor.total_strings(), 30);
        santoor.strike_course(0, 0.9).unwrap();
        let mut early = [0.0; 512];
        let mut late = [0.0; 4096];
        santoor.render_block(&mut early).unwrap();
        for _ in 0..8 {
            santoor.render_block(&mut late).unwrap();
        }
        let rms = |xs: &[f64]| (xs.iter().map(|v| v * v).sum::<f64>() / xs.len() as f64).sqrt();
        assert!(rms(&early) > 0.005);
        assert!(rms(&late) < rms(&early));
    }
}
