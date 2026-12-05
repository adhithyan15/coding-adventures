//! **Sarangi** — Bowed fretless lute with 3 main gut strings and up to
//! `MAX_TARAF_STRINGS = 36` sympathetic strings (`IND03`).
//!
//! Combines:
//! - Friedlander/Helmholtz stick-slip bow-string friction interaction across
//!   3 main gut strings (*Baaj*, *Madhyam*, *Kharaj*)
//! - Continuous fingernail-slide *meend* and *gamaka*/*murki* expression
//! - Up to `MAX_TARAF_STRINGS = 36` pre-allocated sympathetic *taraf* strings
//!   coupled passively via a normalized Kelly-Lochbaum scattering bridge
//!   junction (`|k| < 1`, strictly dissipative when unbowed)
//! - Passive skin-and-wood belly `FormantBank` (`<= MAX_FORMANTS = 16`, `|p| < 1`)

use std::f64::consts::PI;

use crate::bore::{
    DcBlocker, FormantBank, FormantSpec, OnePoleLoss, PitchExpression, SplitMix64, WaveguideDelay,
};
use crate::error::{
    flush_denormal_unchecked, safe_soft_clip, validate_block_len, validate_bridge_coupling,
    validate_frequency_hz, validate_pole_radius, validate_range_finite, validate_sample_rate,
    InstrumentError, MAX_FORMANTS, MAX_MAIN_STRINGS, MAX_TARAF_STRINGS, MIN_FREQ_HZ,
};

/// Configuration for a single sympathetic *taraf* string.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TarafStringConfig {
    /// Resonant frequency in Hz (`[20.0, (sr * 0.45).min(20_000.0)]`).
    pub freq_hz: f64,
    /// String reflection lowpass damping pole (`[0.0, MAX_POLE_RADIUS]`).
    pub damping: f64,
    /// Passive bridge coupling admittance scale (`(-MAX_BRIDGE_COUPLING ..= MAX_BRIDGE_COUPLING)`, `|k| < 1`).
    pub coupling: f64,
}

impl TarafStringConfig {
    /// Validate and canonicalize all fields against `sample_rate_hz`.
    pub fn validate(&self, sample_rate_hz: f64) -> Result<Self, InstrumentError> {
        let sr = validate_sample_rate(sample_rate_hz)?;
        let freq_hz = validate_frequency_hz("taraf.freq_hz", self.freq_hz, sr)?;
        let damping = validate_pole_radius("taraf.damping", self.damping)?;
        if damping < 0.0 {
            return Err(InstrumentError::OutOfRange {
                field: "taraf.damping",
                detail: format!("must be >= 0.0, got {damping}"),
            });
        }
        let coupling = validate_bridge_coupling("taraf.coupling", self.coupling)?;
        Ok(Self {
            freq_hz,
            damping,
            coupling,
        })
    }
}

/// Configuration for a [`Sarangi`] bowed fretless lute.
#[derive(Debug, Clone, PartialEq)]
pub struct SarangiConfig {
    /// Sample rate in Hz (`[8_000.0, 384_000.0]`).
    pub sample_rate_hz: f64,
    /// Base tuning of the 3 main gut strings (`Baaj`, `Madhyam`, `Kharaj`).
    pub main_string_freqs_hz: [f64; MAX_MAIN_STRINGS],
    /// Initial active main string index (`0..3`).
    pub active_string: usize,
    /// Bow downward force (`[0.0, 2.0]`).
    pub bow_force: f64,
    /// Bow velocity (`[-2.0, 2.0]`).
    pub bow_velocity: f64,
    /// Bow contact position ratio along string (`[0.02, 0.45]`).
    pub bow_position: f64,
    /// Main gut string reflection damping (`[0.0, MAX_POLE_RADIUS]`).
    pub string_damping: f64,
    /// Global passive bridge coupling (`[0.0, MAX_BRIDGE_COUPLING]`, `|k| < 1`).
    pub bridge_coupling: f64,
    /// Continuous fingernail-slide *meend* glide time in seconds (`[0.0, MAX_GLIDE_SECONDS]`).
    pub meend_glide_seconds: f64,
    /// *Gamaka* vibrato rate in Hz (`[0.0, 30.0]`).
    pub gamaka_rate_hz: f64,
    /// *Gamaka* vibrato depth in cents (`[0.0, MAX_ORNAMENT_CENTS]`).
    pub gamaka_depth_cents: f64,
    /// Sympathetic *taraf* string bank (`<= MAX_TARAF_STRINGS = 36`).
    pub taraf_strings: Vec<TarafStringConfig>,
    /// Skin-and-wood body formant bank (`<= MAX_FORMANTS = 16`).
    pub body_formants: Vec<FormantSpec>,
    /// Deterministic PRNG seed for subtle bow-hair rosin micro-texture.
    pub seed: u64,
}

impl SarangiConfig {
    /// Default skin-and-wood body formants adapted for `sample_rate_hz`.
    pub fn default_body_formants_for(
        sample_rate_hz: f64,
    ) -> Result<Vec<FormantSpec>, InstrumentError> {
        let sr = validate_sample_rate(sample_rate_hz)?;
        let nyq_safe = (sr * 0.42).min(20_000.0);
        let specs = [
            FormantSpec {
                freq_hz: 260.0,
                bandwidth_hz: 85.0,
                gain: 1.15,
            },
            FormantSpec {
                freq_hz: 540.0,
                bandwidth_hz: 130.0,
                gain: 1.35,
            },
            FormantSpec {
                freq_hz: 1_180.0,
                bandwidth_hz: 190.0,
                gain: 1.20,
            },
            FormantSpec {
                freq_hz: 2_350.0,
                bandwidth_hz: 280.0,
                gain: 0.90,
            },
        ];
        Ok(specs
            .into_iter()
            .filter(|s| s.freq_hz <= nyq_safe)
            .collect())
    }

    /// Sensible default Sarangi configuration with 11 sympathetic *taraf* strings.
    pub fn default_for(sample_rate_hz: f64) -> Result<Self, InstrumentError> {
        let sr = validate_sample_rate(sample_rate_hz)?;
        let sa = 261.625_565_300_598_6_f64.min(sr * 0.35);
        let ratios = [
            1.0,
            9.0 / 8.0,
            5.0 / 4.0,
            4.0 / 3.0,
            3.0 / 2.0,
            5.0 / 3.0,
            15.0 / 8.0,
            2.0,
            2.0 * (9.0 / 8.0),
            2.0 * (5.0 / 4.0),
            2.0 * (3.0 / 2.0),
        ];
        let nyq_safe = (sr * 0.42).min(20_000.0);
        let taraf_strings = ratios
            .into_iter()
            .map(|r| TarafStringConfig {
                freq_hz: (sa * r).clamp(MIN_FREQ_HZ, nyq_safe),
                damping: 0.12,
                coupling: 0.75,
            })
            .collect();
        let body_formants = Self::default_body_formants_for(sr)?;
        Ok(Self {
            sample_rate_hz: sr,
            main_string_freqs_hz: [sa, (sa * 0.75).max(MIN_FREQ_HZ), (sa * 0.5).max(MIN_FREQ_HZ)],
            active_string: 0,
            bow_force: 0.85,
            bow_velocity: 0.42,
            bow_position: 0.21,
            string_damping: 0.04,
            bridge_coupling: 0.65,
            meend_glide_seconds: 0.045,
            gamaka_rate_hz: 5.8,
            gamaka_depth_cents: 14.0,
            taraf_strings,
            body_formants,
            seed: 0x5A2A_0001_0000_0001,
        })
    }

    /// Validate and canonicalize all fields, rejecting `taraf_strings.len() > MAX_TARAF_STRINGS`
    /// and `body_formants.len() > MAX_FORMANTS`.
    pub fn validate(&self) -> Result<Self, InstrumentError> {
        let sample_rate_hz = validate_sample_rate(self.sample_rate_hz)?;
        let mut main_string_freqs_hz = [0.0; MAX_MAIN_STRINGS];
        for (i, &f) in self.main_string_freqs_hz.iter().enumerate() {
            main_string_freqs_hz[i] =
                validate_frequency_hz("main_string_freqs_hz", f, sample_rate_hz)?;
        }
        if self.active_string >= MAX_MAIN_STRINGS {
            return Err(InstrumentError::InvalidVoiceIndex {
                index: self.active_string,
                max: MAX_MAIN_STRINGS,
            });
        }
        let bow_force = validate_range_finite("bow_force", self.bow_force, 0.0, 2.0)?;
        let bow_velocity = validate_range_finite("bow_velocity", self.bow_velocity, -2.0, 2.0)?;
        let bow_position = validate_range_finite("bow_position", self.bow_position, 0.02, 0.45)?;
        let string_damping = validate_pole_radius("string_damping", self.string_damping)?;
        if string_damping < 0.0 {
            return Err(InstrumentError::OutOfRange {
                field: "string_damping",
                detail: format!("must be >= 0.0, got {string_damping}"),
            });
        }
        let bridge_coupling = validate_bridge_coupling("bridge_coupling", self.bridge_coupling)?;
        if bridge_coupling < 0.0 {
            return Err(InstrumentError::OutOfRange {
                field: "bridge_coupling",
                detail: format!("must be >= 0.0, got {bridge_coupling}"),
            });
        }

        let _ = PitchExpression::new(
            sample_rate_hz,
            main_string_freqs_hz[0],
            self.meend_glide_seconds,
            self.gamaka_rate_hz,
            self.gamaka_depth_cents,
        )?;

        if self.taraf_strings.len() > MAX_TARAF_STRINGS {
            return Err(InstrumentError::LimitExceeded {
                limit: "MAX_TARAF_STRINGS",
                actual: self.taraf_strings.len(),
                max: MAX_TARAF_STRINGS,
            });
        }
        let mut taraf_strings = Vec::with_capacity(self.taraf_strings.len());
        for t in &self.taraf_strings {
            taraf_strings.push(t.validate(sample_rate_hz)?);
        }

        if self.body_formants.len() > MAX_FORMANTS {
            return Err(InstrumentError::LimitExceeded {
                limit: "MAX_FORMANTS",
                actual: self.body_formants.len(),
                max: MAX_FORMANTS,
            });
        }
        let mut body_formants = Vec::with_capacity(self.body_formants.len());
        for spec in &self.body_formants {
            body_formants.push(spec.validate(sample_rate_hz)?);
        }

        Ok(Self {
            sample_rate_hz,
            main_string_freqs_hz,
            active_string: self.active_string,
            bow_force,
            bow_velocity,
            bow_position,
            string_damping,
            bridge_coupling,
            meend_glide_seconds: flush_denormal_unchecked(self.meend_glide_seconds),
            gamaka_rate_hz: flush_denormal_unchecked(self.gamaka_rate_hz),
            gamaka_depth_cents: flush_denormal_unchecked(self.gamaka_depth_cents),
            taraf_strings,
            body_formants,
            seed: self.seed,
        })
    }
}

#[derive(Debug, Clone)]
struct MainString {
    nut_out: WaveguideDelay,
    nut_in: WaveguideDelay,
    bridge_out: WaveguideDelay,
    bridge_in: WaveguideDelay,
    nut_loss: OnePoleLoss,
    bridge_loss: OnePoleLoss,
    g_nut: f64,
    g_bridge: f64,
    expr: PitchExpression,
}

impl MainString {
    fn new(
        cfg: &SarangiConfig,
        base_freq_hz: f64,
        max_delay: usize,
    ) -> Result<Self, InstrumentError> {
        let g_nut = cfg.string_damping;
        let g_bridge = (cfg.string_damping * 0.7).min(0.9999);
        Ok(Self {
            nut_out: WaveguideDelay::new(max_delay)?,
            nut_in: WaveguideDelay::new(max_delay)?,
            bridge_out: WaveguideDelay::new(max_delay)?,
            bridge_in: WaveguideDelay::new(max_delay)?,
            nut_loss: OnePoleLoss::new(g_nut)?,
            bridge_loss: OnePoleLoss::new(g_bridge)?,
            g_nut,
            g_bridge,
            expr: PitchExpression::new(
                cfg.sample_rate_hz,
                base_freq_hz,
                cfg.meend_glide_seconds,
                cfg.gamaka_rate_hz,
                cfg.gamaka_depth_cents,
            )?,
        })
    }

    #[inline]
    fn phase_delay_samples(&self, freq_hz: f64, sr: f64) -> f64 {
        let w = 2.0 * PI * freq_hz / sr;
        if w <= 0.0 {
            return 0.0;
        }
        let d_nut = if self.g_nut > 0.0 {
            (self.g_nut * w.sin()).atan2(1.0 - self.g_nut * w.cos()) / w
        } else {
            0.0
        };
        let d_bridge = if self.g_bridge > 0.0 {
            (self.g_bridge * w.sin()).atan2(1.0 - self.g_bridge * w.cos()) / w
        } else {
            0.0
        };
        d_nut + d_bridge
    }

    fn reset(&mut self) {
        self.nut_out.reset();
        self.nut_in.reset();
        self.bridge_out.reset();
        self.bridge_in.reset();
        self.nut_loss.reset();
        self.bridge_loss.reset();
        self.expr.reset();
    }
}

#[derive(Debug, Clone)]
struct TarafString {
    config: TarafStringConfig,
    delay: WaveguideDelay,
    loss: OnePoleLoss,
    last_wave: f64,
}

impl TarafString {
    fn new(config: TarafStringConfig, max_delay: usize) -> Result<Self, InstrumentError> {
        Ok(Self {
            config,
            delay: WaveguideDelay::new(max_delay)?,
            loss: OnePoleLoss::new(config.damping)?,
            last_wave: 0.0,
        })
    }

    fn reset(&mut self) {
        self.delay.reset();
        self.loss.reset();
        self.last_wave = 0.0;
    }
}

/// Bowed fretless Sarangi synthesizer with 3 main strings and up to 36 sympathetic *taraf* strings.
#[derive(Debug, Clone)]
pub struct Sarangi {
    sample_rate_hz: f64,
    active_string: usize,
    bow_force: f64,
    bow_velocity: f64,
    bow_position: f64,
    bridge_coupling: f64,
    main_strings: [MainString; MAX_MAIN_STRINGS],
    taraf_strings: Vec<TarafString>,
    body_formants: FormantBank,
    bridge_dc: DcBlocker,
    dc_blocker: DcBlocker,
    rng: SplitMix64,
    seed: u64,
}

impl Sarangi {
    /// Construct and pre-allocate a [`Sarangi`] from a validated [`SarangiConfig`].
    pub fn new(config: SarangiConfig) -> Result<Self, InstrumentError> {
        let cfg = config.validate()?;
        let max_delay = ((cfg.sample_rate_hz / MIN_FREQ_HZ).ceil() as usize).max(16);

        let s0 = MainString::new(&cfg, cfg.main_string_freqs_hz[0], max_delay)?;
        let s1 = MainString::new(&cfg, cfg.main_string_freqs_hz[1], max_delay)?;
        let s2 = MainString::new(&cfg, cfg.main_string_freqs_hz[2], max_delay)?;

        let mut taraf_strings = Vec::with_capacity(MAX_TARAF_STRINGS);
        for &tc in &cfg.taraf_strings {
            let t_max = ((cfg.sample_rate_hz / tc.freq_hz).ceil() as usize + 8)
                .clamp(16, max_delay);
            taraf_strings.push(TarafString::new(tc, t_max)?);
        }

        let body_formants = FormantBank::new(&cfg.body_formants, cfg.sample_rate_hz)?;
        let bridge_dc = DcBlocker::new(0.992)?;
        let dc_blocker = DcBlocker::new(0.995)?;

        Ok(Self {
            sample_rate_hz: cfg.sample_rate_hz,
            active_string: cfg.active_string,
            bow_force: cfg.bow_force,
            bow_velocity: cfg.bow_velocity,
            bow_position: cfg.bow_position,
            bridge_coupling: cfg.bridge_coupling,
            main_strings: [s0, s1, s2],
            taraf_strings,
            body_formants,
            bridge_dc,
            dc_blocker,
            rng: SplitMix64::new(cfg.seed),
            seed: cfg.seed,
        })
    }

    /// Configured sample rate in Hz.
    #[inline]
    pub fn sample_rate_hz(&self) -> f64 {
        self.sample_rate_hz
    }

    /// Active bowed main string index (`0..3`).
    #[inline]
    pub fn active_string(&self) -> usize {
        self.active_string
    }

    /// Number of sympathetic *taraf* strings (`<= MAX_TARAF_STRINGS = 36`).
    #[inline]
    pub fn taraf_count(&self) -> usize {
        self.taraf_strings.len()
    }

    /// Current global passive bridge coupling `k in [0.0, MAX_BRIDGE_COUPLING]`.
    #[inline]
    pub fn bridge_coupling(&self) -> f64 {
        self.bridge_coupling
    }

    /// Read instantaneous sympathetic wave amplitude on *taraf* string `index` (for diagnostics/tests).
    pub fn taraf_wave_amplitude(&self, index: usize) -> Result<f64, InstrumentError> {
        if index >= self.taraf_strings.len() {
            return Err(InstrumentError::InvalidVoiceIndex {
                index,
                max: self.taraf_strings.len(),
            });
        }
        Ok(self.taraf_strings[index].last_wave.abs())
    }

    /// Transactionally select which of the 3 main gut strings (`0..3`) is bowed.
    pub fn select_main_string(&mut self, index: usize) -> Result<(), InstrumentError> {
        if index >= MAX_MAIN_STRINGS {
            return Err(InstrumentError::InvalidVoiceIndex {
                index,
                max: MAX_MAIN_STRINGS,
            });
        }
        self.active_string = index;
        Ok(())
    }

    /// Transactionally set bow force (`[0.0, 2.0]`) and velocity (`[-2.0, 2.0]`).
    pub fn set_bow(&mut self, force: f64, velocity: f64) -> Result<(), InstrumentError> {
        let f = validate_range_finite("bow_force", force, 0.0, 2.0)?;
        let v = validate_range_finite("bow_velocity", velocity, -2.0, 2.0)?;
        self.bow_force = f;
        self.bow_velocity = v;
        Ok(())
    }

    /// Transactionally set bow position along the string (`[0.02, 0.45]`).
    pub fn set_bow_position(&mut self, position: f64) -> Result<(), InstrumentError> {
        let p = validate_range_finite("bow_position", position, 0.02, 0.45)?;
        self.bow_position = p;
        Ok(())
    }

    /// Transactionally set passive bridge coupling (`[0.0, MAX_BRIDGE_COUPLING]`, `|k| < 1`).
    pub fn set_bridge_coupling(&mut self, coupling: f64) -> Result<(), InstrumentError> {
        let k = validate_bridge_coupling("bridge_coupling", coupling)?;
        if k < 0.0 {
            return Err(InstrumentError::OutOfRange {
                field: "bridge_coupling",
                detail: format!("must be >= 0.0, got {k}"),
            });
        }
        self.bridge_coupling = k;
        Ok(())
    }

    /// Transactionally set continuous fingernail-slide *meend* target frequency on the active string.
    pub fn set_target_frequency(&mut self, freq_hz: f64) -> Result<(), InstrumentError> {
        self.main_strings[self.active_string]
            .expr
            .set_target_frequency(freq_hz)
    }

    /// Transactionally set continuous *meend* bend in cents on the active string (`[-2400, 2400]`).
    pub fn set_meend_cents(&mut self, cents: f64) -> Result<(), InstrumentError> {
        self.main_strings[self.active_string]
            .expr
            .set_meend_cents(cents)
    }

    /// Transactionally configure *gamaka* vibrato on the active string.
    pub fn set_gamaka(
        &mut self,
        rate_hz: f64,
        depth_cents: f64,
    ) -> Result<(), InstrumentError> {
        self.main_strings[self.active_string]
            .expr
            .set_gamaka(rate_hz, depth_cents)
    }

    /// Transactionally trigger a *murki* ornament on the active string.
    pub fn trigger_murki(
        &mut self,
        depth_cents: f64,
        duration_seconds: f64,
    ) -> Result<(), InstrumentError> {
        self.main_strings[self.active_string]
            .expr
            .trigger_murki(depth_cents, duration_seconds)
    }

    /// Transactionally reconfigure the sympathetic *taraf* string bank (`<= MAX_TARAF_STRINGS = 36`).
    pub fn set_taraf_strings(
        &mut self,
        configs: &[TarafStringConfig],
    ) -> Result<(), InstrumentError> {
        if configs.len() > MAX_TARAF_STRINGS {
            return Err(InstrumentError::LimitExceeded {
                limit: "MAX_TARAF_STRINGS",
                actual: configs.len(),
                max: MAX_TARAF_STRINGS,
            });
        }
        let mut built = Vec::with_capacity(MAX_TARAF_STRINGS);
        let max_delay = ((self.sample_rate_hz / MIN_FREQ_HZ).ceil() as usize).max(16);
        for &c in configs {
            let validated = c.validate(self.sample_rate_hz)?;
            let t_max = ((self.sample_rate_hz / validated.freq_hz).ceil() as usize + 8)
                .clamp(16, max_delay);
            built.push(TarafString::new(validated, t_max)?);
        }
        self.taraf_strings = built;
        Ok(())
    }

    /// Reset all strings, sympathetic bank, body formants, and PRNG state without reallocating.
    pub fn reset(&mut self) {
        for s in &mut self.main_strings {
            s.reset();
        }
        for t in &mut self.taraf_strings {
            t.reset();
        }
        self.body_formants.reset();
        self.bridge_dc.reset();
        self.dc_blocker.reset();
        self.rng = SplitMix64::new(self.seed);
    }

    /// Synthesize one audio sample with zero heap allocation.
    #[inline]
    pub fn process_sample(&mut self) -> Result<f64, InstrumentError> {
        let sr = self.sample_rate_hz;
        let active_idx = self.active_string;
        let bow_pos = self.bow_position;
        let bow_force = self.bow_force;
        let bow_vel = self.bow_velocity;
        let k_global = self.bridge_coupling;

        // 1. Two-rail 4-delay-line Smith waveguide reads on all 3 main strings
        let mut from_nut = [0.0_f64; MAX_MAIN_STRINGS];
        let mut from_bridge = [0.0_f64; MAX_MAIN_STRINGS];
        let mut main_bridge_in = [0.0_f64; MAX_MAIN_STRINGS];

        for (i, s) in self.main_strings.iter_mut().enumerate() {
            let freq_hz = s.expr.next_freq_hz()?;
            let loss_delay = s.phase_delay_samples(freq_hz, sr);
            let total_delay = (sr / freq_hz - loss_delay).max(4.0);
            let bridge_one_way = (0.5 * total_delay * bow_pos).max(1.0);
            let nut_one_way = (0.5 * total_delay * (1.0 - bow_pos)).max(1.0);

            from_nut[i] = s.nut_in.read_fractional(nut_one_way)?;
            from_bridge[i] = s.bridge_in.read_fractional(bridge_one_way)?;

            // Reflect at rigid nut (-1) -> push back onto nut_in rail
            let at_nut = s.nut_out.read_fractional(nut_one_way)?;
            let nut_reflected = -0.994 * s.nut_loss.process(at_nut)?;
            s.nut_in.push(nut_reflected)?;

            // Arriving wave at bridge port -> enters scattering bridge
            let at_bridge = s.bridge_out.read_fractional(bridge_one_way)?;
            main_bridge_in[i] = s.bridge_loss.process(at_bridge)?;
        }

        // 2. Read incoming waves from sympathetic taraf bank & evaluate passive Householder
        //    scattering bridge junction: U * (I - 2 q q^T) * D, ||S||_2 < 1 identically.
        let mut taraf_in = [0.0_f64; MAX_TARAF_STRINGS];
        let n_taraf = self.taraf_strings.len();

        let bridge_loss_adm = 10.0_f64;
        let main_adm = 0.08_f64;
        let mut total_adm = bridge_loss_adm + (MAX_MAIN_STRINGS as f64) * main_adm;
        let main_drive_raw = main_bridge_in[0] + main_bridge_in[1] + main_bridge_in[2];
        // Passive normalized DC blocker (||H||_inf == 1.0) removes unidirectional bow DC
        let main_drive = self.bridge_dc.process(main_drive_raw)?;
        let mut weighted_sum = main_adm * main_drive;

        for (i, t) in self.taraf_strings.iter_mut().enumerate() {
            let w_t = 2.0 * PI * t.config.freq_hz / sr;
            let loss_del = if t.config.damping > 0.0 && w_t > 0.0 {
                (t.config.damping * w_t.sin()).atan2(1.0 - t.config.damping * w_t.cos()) / w_t
            } else {
                0.0
            };
            let del = (sr / t.config.freq_hz - loss_del).clamp(1.0, t.delay.max_delay() as f64);
            let raw = t.delay.read_fractional(del)?;
            let damped = t.loss.process(raw)?;
            let y_i = k_global * t.config.coupling.abs() * 0.015;
            let pol = if t.config.coupling >= 0.0 { 1.0 } else { -1.0 };
            taraf_in[i] = damped;
            total_adm += y_i;
            weighted_sum += y_i * (pol * damped);
        }

        let v_junction = (2.0 * weighted_sum) / total_adm;
        if !v_junction.is_finite() {
            return Err(InstrumentError::NonFiniteOutput);
        }

        // 3. Push outgoing waves back into sympathetic taraf strings
        for (i, t) in self.taraf_strings.iter_mut().enumerate() {
            let outgoing = if k_global == 0.0 || t.config.coupling == 0.0 {
                0.996 * taraf_in[i]
            } else {
                let pol = if t.config.coupling >= 0.0 { 1.0 } else { -1.0 };
                flush_denormal_unchecked((taraf_in[i] - pol * v_junction).clamp(-2.0, 2.0))
            };
            t.last_wave = outgoing;
            t.delay.push(outgoing)?;
        }

        // 4. Bow-string Helmholtz stick-slip junction & bridge_in / bow rail updates
        let rosin_jitter = self.rng.next_bipolar_f64() * 0.004 * bow_force;
        for (i, s) in self.main_strings.iter_mut().enumerate() {
            let v_bridge_reflected = if k_global == 0.0 {
                -0.992 * main_bridge_in[i]
            } else {
                (v_junction - main_bridge_in[i]) * 0.992
            };
            s.bridge_in.push(safe_soft_clip(v_bridge_reflected)?)?;

            let (nut_push, bridge_push) = if i == active_idx && bow_force > 0.0 {
                let v_h = from_nut[i] + from_bridge[i];
                let v_rel = (bow_vel + rosin_jitter) - v_h;
                if !v_rel.is_finite() {
                    return Err(InstrumentError::NonFiniteOutput);
                }
                // Smith/Cook Helmholtz stick-slip bow table:
                // sticking captures v_h -> bow_vel; large |v_rel| slips cleanly.
                let slope = (1.15 - 0.42 * bow_force).clamp(0.30, 1.15);
                let x_bow = (v_rel * slope).abs() + 0.68;
                let bow_refl = x_bow.powi(-4).clamp(0.02, 0.98) * (bow_force / (0.18 + bow_force));
                let v_delta = bow_refl * v_rel;
                (
                    safe_soft_clip(from_bridge[i] + v_delta)?,
                    safe_soft_clip(from_nut[i] + v_delta)?,
                )
            } else {
                (
                    safe_soft_clip(from_bridge[i])?,
                    safe_soft_clip(from_nut[i])?,
                )
            };

            s.nut_out.push(nut_push)?;
            s.bridge_out.push(bridge_push)?;
        }

        // 5. Bridge output (AC-coupled main bridge drive + sympathetic shimmer + body formants)
        let taraf_avg = if n_taraf > 0 {
            let sum: f64 = self.taraf_strings.iter().map(|t| t.last_wave).sum();
            sum / (n_taraf as f64).sqrt()
        } else {
            0.0
        };
        let bridge_tap = 0.72 * main_drive + 0.28 * taraf_avg * k_global;
        let body = self.body_formants.process(bridge_tap)?;
        let mixed = 0.45 * bridge_tap + 0.55 * body;
        let blocked = self.dc_blocker.process(mixed)?;
        safe_soft_clip(blocked * 1.25)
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
