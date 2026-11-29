//! Tabla physical model: loaded *syahi* *Dayan*, coupled Helmholtz *Bayan*, and compound strokes (`IND04`).

use crate::error::{
    cents_to_ratio, flush_denormal_unchecked, safe_soft_clip, validate_block_len,
    validate_coupling, validate_frequency_hz, validate_range_finite, validate_sample_rate,
    validate_unit, PercussionError,
};
use crate::modal::{HelmholtzCavity, ModalBank, ModeSpec, StrikeExcitation};

const DAYAN_NUM_MODES: usize = 7;
const BAYAN_NUM_MODES: usize = 5;

/// Default *syahi*-loaded *Dayan* modal partials: harmonic series `1..5` + two *chaati* rim modes.
const DAYAN_MODE_SPECS: [ModeSpec; DAYAN_NUM_MODES] = [
    ModeSpec {
        ratio: 1.00,
        gain: 1.00,
        decay_seconds: 0.42,
    },
    ModeSpec {
        ratio: 2.00,
        gain: 0.85,
        decay_seconds: 0.34,
    },
    ModeSpec {
        ratio: 3.00,
        gain: 0.62,
        decay_seconds: 0.25,
    },
    ModeSpec {
        ratio: 4.00,
        gain: 0.40,
        decay_seconds: 0.17,
    },
    ModeSpec {
        ratio: 5.00,
        gain: 0.26,
        decay_seconds: 0.12,
    },
    ModeSpec {
        ratio: 1.59,
        gain: 0.35,
        decay_seconds: 0.06,
    },
    ModeSpec {
        ratio: 2.92,
        gain: 0.24,
        decay_seconds: 0.045,
    },
];

/// *Bayan* bass kettle membrane modal cluster (off-center *syahi* loading).
const BAYAN_MODE_SPECS: [ModeSpec; BAYAN_NUM_MODES] = [
    ModeSpec {
        ratio: 1.00,
        gain: 1.15,
        decay_seconds: 0.55,
    },
    ModeSpec {
        ratio: 1.58,
        gain: 0.55,
        decay_seconds: 0.32,
    },
    ModeSpec {
        ratio: 2.00,
        gain: 0.48,
        decay_seconds: 0.28,
    },
    ModeSpec {
        ratio: 2.68,
        gain: 0.28,
        decay_seconds: 0.14,
    },
    ModeSpec {
        ratio: 3.45,
        gain: 0.16,
        decay_seconds: 0.08,
    },
];

/// Strokes for the *Dayan* (treble tabla drum).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DayanStroke {
    /// Crisp rim (*chaati*) stroke emphasizing 2nd & 3rd *syahi* harmonics.
    Na,
    /// Alias/variant of `Na` on the *chaati* rim.
    Ta,
    /// Open resonant *maidan*/*lav* stroke with balanced 1st–3rd harmonics.
    Tin,
    /// Open *syahi* center ring dominated by the fundamental mode.
    Tun,
    /// Heavily damped *syahi* center thud (index/middle).
    Te,
    /// Crisp damped *syahi* finger tap.
    Ti,
    /// Secondary damped *syahi* finger tap (used in `Ti Ra Ki Ta` / `Tit`).
    Re,
}

/// Strokes for the *Bayan* (bass kettle tabla drum).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum BayanStroke {
    /// Open resonant bass stroke with upward heel-pressure *meend* bloom.
    Ge,
    /// Deeper resonant variant of `Ge`.
    Ghe,
    /// Flat-palm damped bass slap.
    Ke,
    /// Crisp muted palm slap.
    Ka,
    /// Sharp rim-edge damped accent.
    Kat,
}

/// Combined *Tabla* strokes spanning single-hand and compound *bols*.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TablaStroke {
    Dayan(DayanStroke),
    Bayan(BayanStroke),
    /// Compound `Na` + `Ge`.
    Dha,
    /// Compound `Tin` + `Ge`.
    Dhin,
    /// Crisp `Te`+`Re` damped articulation.
    Tit,
    /// Rapid 4-stage articulated *bol* (`Ti-Ra-Ki-Ta` ornament).
    Tirakit,
}

/// Configuration for the *Dayan* (right-hand loaded *syahi* treble tabla).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DayanConfig {
    pub fundamental_hz: f64,
    /// Harmonic *syahi* overtone weighting in `[0.0, 1.0]`.
    pub syahi_harmonics: f64,
    /// Overall membrane damping in `[0.0, 1.0]`.
    pub damping: f64,
    pub seed: u64,
}

impl Default for DayanConfig {
    fn default() -> Self {
        Self {
            fundamental_hz: 293.66, // D4
            syahi_harmonics: 0.85,
            damping: 0.25,
            seed: 0x1D04_0001,
        }
    }
}

impl DayanConfig {
    /// Validate and canonicalize stored fields against `sample_rate_hz`.
    pub fn validate(&self, sample_rate_hz: f64) -> Result<Self, PercussionError> {
        let sr = validate_sample_rate(sample_rate_hz)?;
        let fundamental_hz =
            validate_frequency_hz("dayan.fundamental_hz", self.fundamental_hz, sr)?;
        let syahi_harmonics = validate_unit("dayan.syahi_harmonics", self.syahi_harmonics)?;
        let damping = validate_unit("dayan.damping", self.damping)?;
        Ok(Self {
            fundamental_hz,
            syahi_harmonics,
            damping,
            seed: self.seed,
        })
    }
}

/// Configuration for the *Bayan* (left-hand kettle bass tabla with Helmholtz cavity).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BayanConfig {
    pub fundamental_hz: f64,
    pub cavity_hz: f64,
    pub cavity_coupling: f64,
    /// Continuous heel-pressure pitch-bend / *meend* modulation in `[0.0, 1.0]`.
    pub heel_pressure: f64,
    pub damping: f64,
    pub seed: u64,
}

impl Default for BayanConfig {
    fn default() -> Self {
        Self {
            fundamental_hz: 98.0, // G2
            cavity_hz: 132.0,
            cavity_coupling: 0.48,
            heel_pressure: 0.35,
            damping: 0.20,
            seed: 0x1D04_0002,
        }
    }
}

impl BayanConfig {
    /// Validate and canonicalize stored fields against `sample_rate_hz`.
    pub fn validate(&self, sample_rate_hz: f64) -> Result<Self, PercussionError> {
        let sr = validate_sample_rate(sample_rate_hz)?;
        let fundamental_hz =
            validate_frequency_hz("bayan.fundamental_hz", self.fundamental_hz, sr)?;
        let cavity_hz = validate_frequency_hz("bayan.cavity_hz", self.cavity_hz, sr)?;
        let cavity_coupling = validate_coupling("bayan.cavity_coupling", self.cavity_coupling)?;
        let heel_pressure = validate_unit("bayan.heel_pressure", self.heel_pressure)?;
        let damping = validate_unit("bayan.damping", self.damping)?;
        Ok(Self {
            fundamental_hz,
            cavity_hz,
            cavity_coupling,
            heel_pressure,
            damping,
            seed: self.seed,
        })
    }
}

/// Configuration for a paired *Tabla* (*Dayan* + *Bayan*).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TablaConfig {
    pub dayan: DayanConfig,
    pub bayan: BayanConfig,
    pub dayan_level: f64,
    pub bayan_level: f64,
}

impl Default for TablaConfig {
    fn default() -> Self {
        Self {
            dayan: DayanConfig::default(),
            bayan: BayanConfig::default(),
            dayan_level: 0.90,
            bayan_level: 0.95,
        }
    }
}

impl TablaConfig {
    /// Validate and canonicalize stored fields against `sample_rate_hz`.
    pub fn validate(&self, sample_rate_hz: f64) -> Result<Self, PercussionError> {
        let sr = validate_sample_rate(sample_rate_hz)?;
        let dayan = self.dayan.validate(sr)?;
        let bayan = self.bayan.validate(sr)?;
        let dayan_level = validate_range_finite("tabla.dayan_level", self.dayan_level, 0.0, 2.0)?;
        let bayan_level = validate_range_finite("tabla.bayan_level", self.bayan_level, 0.0, 2.0)?;
        Ok(Self {
            dayan,
            bayan,
            dayan_level,
            bayan_level,
        })
    }
}

/// Synthesizes the *Dayan* (loaded *syahi* harmonic-series modal membrane).
#[derive(Debug, Clone, PartialEq)]
pub struct Dayan {
    config: DayanConfig,
    bank: ModalBank,
    excitation: StrikeExcitation,
}

impl Dayan {
    /// Construct a new *Dayan* synthesizer.
    pub fn new(sample_rate_hz: f64, config: DayanConfig) -> Result<Self, PercussionError> {
        let sr = validate_sample_rate(sample_rate_hz)?;
        let cfg = config.validate(sr)?;
        let bank = ModalBank::from_specs(sr, cfg.fundamental_hz, &DAYAN_MODE_SPECS)?;
        let excitation = StrikeExcitation::new(sr, cfg.seed)?;
        Ok(Self {
            config: cfg,
            bank,
            excitation,
        })
    }

    /// Trigger a *Dayan* stroke atomically (validates all inputs before mutating state).
    pub fn trigger(&mut self, stroke: DayanStroke, velocity: f64) -> Result<(), PercussionError> {
        let vel = validate_unit("velocity", velocity)?;
        let h = self.config.syahi_harmonics;
        let damp_factor = 1.15 - 0.70 * self.config.damping;

        let (raw_weights, stroke_decay, pulse_ms, noise_amp, noise_ms) = match stroke {
            DayanStroke::Na | DayanStroke::Ta => (
                [0.18, 1.25 * h + 0.15, 1.05 * h + 0.1, 0.60 * h, 0.32 * h, 0.52, 0.35],
                0.85,
                1.4,
                0.38,
                5.0,
            ),
            DayanStroke::Tin => (
                [0.95, 1.05 * h + 0.1, 0.68 * h, 0.35 * h, 0.18 * h, 0.25, 0.14],
                1.25,
                2.0,
                0.24,
                7.0,
            ),
            DayanStroke::Tun => (
                [1.30, 0.45 * h, 0.22 * h, 0.10 * h, 0.05 * h, 0.12, 0.06],
                1.45,
                2.5,
                0.15,
                6.0,
            ),
            DayanStroke::Te | DayanStroke::Ti => (
                [0.32, 0.22, 0.14, 0.08, 0.04, 0.62, 0.48],
                0.14,
                1.1,
                0.55,
                3.5,
            ),
            DayanStroke::Re => (
                [0.26, 0.28, 0.16, 0.09, 0.05, 0.50, 0.38],
                0.18,
                1.2,
                0.48,
                3.8,
            ),
        };

        let decay_scale = (stroke_decay * damp_factor).clamp(0.02, 8.0);
        // Validate into a cloned bank before mutating self so failures stay atomic.
        let mut next_bank = self.bank;
        next_bank.set_stroke_weights_in_place(&raw_weights, decay_scale)?;
        let mut next_exc = self.excitation.clone();
        next_exc.trigger(vel, pulse_ms, noise_amp, noise_ms, 0.0, 0.0, 20.0)?;

        self.bank = next_bank;
        self.excitation = next_exc;
        Ok(())
    }

    /// Reset modal and excitation state to silence.
    pub fn reset(&mut self) {
        self.bank.reset();
        self.excitation.reset();
    }

    /// Configured sample rate in Hertz.
    #[inline]
    pub fn sample_rate_hz(&self) -> f64 {
        self.bank.sample_rate_hz()
    }

    /// Maximum active modal pole radius (`< 1.0`).
    pub fn max_pole_radius(&self) -> f64 {
        self.bank
            .modes()
            .iter()
            .map(|m| m.pole_radius())
            .fold(0.0_f64, f64::max)
    }

    /// Advance by one sample (zero heap allocations).
    #[inline]
    pub fn process_sample(&mut self) -> Result<f64, PercussionError> {
        let (drive, _) = self.excitation.next_step()?;
        let out = self.bank.process_sample(drive)?;
        safe_soft_clip(out * 0.9)
    }

    /// Fill `output` with synthesized samples (`output.len() <= MAX_BLOCK_SAMPLES`).
    pub fn render_block(&mut self, output: &mut [f64]) -> Result<(), PercussionError> {
        validate_block_len(output.len())?;
        for slot in output.iter_mut() {
            *slot = self.process_sample()?;
        }
        Ok(())
    }
}

/// Synthesizes the *Bayan* (bass kettle membrane + Helmholtz cavity + heel-pressure *meend*).
#[derive(Debug, Clone, PartialEq)]
pub struct Bayan {
    config: BayanConfig,
    bank: ModalBank,
    cavity: HelmholtzCavity,
    excitation: StrikeExcitation,
    last_bend_cents: f64,
    bend_dirty: bool,
}

impl Bayan {
    /// Construct a new *Bayan* synthesizer.
    pub fn new(sample_rate_hz: f64, config: BayanConfig) -> Result<Self, PercussionError> {
        let sr = validate_sample_rate(sample_rate_hz)?;
        let cfg = config.validate(sr)?;
        let bank = ModalBank::from_specs(sr, cfg.fundamental_hz, &BAYAN_MODE_SPECS)?;
        let cavity = HelmholtzCavity::new(sr, cfg.cavity_hz, 0.42, cfg.cavity_coupling, 0.65)?;
        let excitation = StrikeExcitation::new(sr, cfg.seed)?;
        Ok(Self {
            config: cfg,
            bank,
            cavity,
            excitation,
            last_bend_cents: 0.0,
            bend_dirty: false,
        })
    }

    /// Update continuous heel-pressure pitch-bend / *meend* modulation (`[0.0, 1.0]`).
    pub fn set_heel_pressure(&mut self, heel_pressure: f64) -> Result<(), PercussionError> {
        let p = validate_unit("bayan.heel_pressure", heel_pressure)?;
        self.config.heel_pressure = p;
        self.bend_dirty = true;
        Ok(())
    }

    /// Configured sample rate in Hertz.
    #[inline]
    pub fn sample_rate_hz(&self) -> f64 {
        self.bank.sample_rate_hz()
    }

    /// Trigger a *Bayan* stroke atomically.
    pub fn trigger(&mut self, stroke: BayanStroke, velocity: f64) -> Result<(), PercussionError> {
        let vel = validate_unit("velocity", velocity)?;
        let damp_factor = 1.15 - 0.65 * self.config.damping;
        let heel_cents = self.config.heel_pressure * 550.0;

        let (weights, stroke_decay, pulse_ms, noise_amp, noise_ms, b_start, b_end, b_ms) =
            match stroke {
                BayanStroke::Ge => (
                    [1.20, 0.52, 0.45, 0.20, 0.10],
                    1.15,
                    4.2,
                    0.18,
                    8.0,
                    heel_cents - 110.0,
                    heel_cents + 240.0 * self.config.heel_pressure,
                    110.0,
                ),
                BayanStroke::Ghe => (
                    [1.35, 0.62, 0.52, 0.25, 0.14],
                    1.28,
                    4.8,
                    0.22,
                    9.5,
                    heel_cents - 140.0,
                    heel_cents + 300.0 * self.config.heel_pressure,
                    125.0,
                ),
                BayanStroke::Ke | BayanStroke::Ka => (
                    [0.24, 0.18, 0.16, 0.42, 0.35],
                    0.12,
                    1.6,
                    0.65,
                    5.0,
                    0.0,
                    0.0,
                    15.0,
                ),
                BayanStroke::Kat => (
                    [0.30, 0.36, 0.28, 0.55, 0.42],
                    0.20,
                    1.4,
                    0.58,
                    4.5,
                    60.0,
                    0.0,
                    25.0,
                ),
            };

        let decay_scale = (stroke_decay * damp_factor).clamp(0.02, 8.0);
        let mut next_bank = self.bank;
        next_bank.set_stroke_weights_in_place(&weights, decay_scale)?;
        let mut next_exc = self.excitation.clone();
        next_exc.trigger(vel, pulse_ms, noise_amp, noise_ms, b_start, b_end, b_ms)?;

        self.bank = next_bank;
        self.excitation = next_exc;
        self.bend_dirty = true;
        Ok(())
    }

    /// Reset membrane, Helmholtz cavity, and excitation state to silence.
    pub fn reset(&mut self) {
        self.bank.reset();
        self.cavity.reset();
        self.excitation.reset();
        self.last_bend_cents = 0.0;
        self.bend_dirty = false;
    }

    /// Maximum active pole radius across membrane and Helmholtz cavity (`< 1.0`).
    pub fn max_pole_radius(&self) -> f64 {
        self.bank
            .modes()
            .iter()
            .map(|m| m.pole_radius())
            .fold(self.cavity.pole_radius(), f64::max)
    }

    /// Advance by one sample (zero heap allocations).
    #[inline]
    pub fn process_sample(&mut self) -> Result<f64, PercussionError> {
        let (drive, contour_cents) = self.excitation.next_step()?;
        let target_cents =
            flush_denormal_unchecked((contour_cents + self.config.heel_pressure * 180.0).clamp(-1200.0, 1200.0));
        if self.bend_dirty || (target_cents - self.last_bend_cents).abs() > 0.25 {
            let ratio = cents_to_ratio(target_cents)?;
            self.bank.modulate_in_place(ratio, 1.0)?;
            self.cavity.modulate(ratio.sqrt(), 1.0)?;
            self.last_bend_cents = target_cents;
            self.bend_dirty = false;
        }
        let mem = self
            .bank
            .process_sample_coupled(drive, self.cavity.membrane_feedback())?;
        let cav = self.cavity.process_sample(mem)?;
        safe_soft_clip((mem + cav) * 0.72)
    }

    /// Fill `output` with synthesized samples (`output.len() <= MAX_BLOCK_SAMPLES`).
    pub fn render_block(&mut self, output: &mut [f64]) -> Result<(), PercussionError> {
        validate_block_len(output.len())?;
        for slot in output.iter_mut() {
            *slot = self.process_sample()?;
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct MicroTap {
    remaining_samples: usize,
    stroke: TablaStroke,
    velocity: f64,
    active: bool,
}

impl Default for MicroTap {
    fn default() -> Self {
        Self {
            remaining_samples: 0,
            stroke: TablaStroke::Dayan(DayanStroke::Re),
            velocity: 0.0,
            active: false,
        }
    }
}

/// Complete *Tabla* pair combining *Dayan* and *Bayan* with compound strokes.
#[derive(Debug, Clone, PartialEq)]
pub struct Tabla {
    sample_rate_hz: f64,
    dayan: Dayan,
    bayan: Bayan,
    dayan_level: f64,
    bayan_level: f64,
    micro_taps: [MicroTap; 4],
}

impl Tabla {
    /// Construct a paired *Tabla* synthesizer.
    pub fn new(sample_rate_hz: f64, config: TablaConfig) -> Result<Self, PercussionError> {
        let sr = validate_sample_rate(sample_rate_hz)?;
        let cfg = config.validate(sr)?;
        let dayan = Dayan::new(sr, cfg.dayan)?;
        let bayan = Bayan::new(sr, cfg.bayan)?;
        Ok(Self {
            sample_rate_hz: sr,
            dayan,
            bayan,
            dayan_level: cfg.dayan_level,
            bayan_level: cfg.bayan_level,
            micro_taps: [MicroTap::default(); 4],
        })
    }

    /// Adjust *Bayan* heel pressure (`[0.0, 1.0]`).
    pub fn set_heel_pressure(&mut self, heel_pressure: f64) -> Result<(), PercussionError> {
        self.bayan.set_heel_pressure(heel_pressure)
    }

    /// Trigger a *Tabla* stroke atomically (including compound *bols* `Dha`, `Dhin`, `Tit`, `Tirakit`).
    pub fn trigger(&mut self, stroke: TablaStroke, velocity: f64) -> Result<(), PercussionError> {
        let vel = validate_unit("velocity", velocity)?;
        let mut next_dayan = self.dayan.clone();
        let mut next_bayan = self.bayan.clone();
        let mut next_taps = [MicroTap::default(); 4];

        match stroke {
            TablaStroke::Dayan(ds) => {
                next_dayan.trigger(ds, vel)?;
            }
            TablaStroke::Bayan(bs) => {
                next_bayan.trigger(bs, vel)?;
            }
            TablaStroke::Dha => {
                next_dayan.trigger(DayanStroke::Na, vel)?;
                next_bayan.trigger(BayanStroke::Ge, vel)?;
            }
            TablaStroke::Dhin => {
                next_dayan.trigger(DayanStroke::Tin, vel)?;
                next_bayan.trigger(BayanStroke::Ge, vel)?;
            }
            TablaStroke::Tit => {
                next_dayan.trigger(DayanStroke::Te, vel)?;
                let delay = (0.045 * self.sample_rate_hz).round() as usize;
                next_taps[0] = MicroTap {
                    remaining_samples: delay.max(1),
                    stroke: TablaStroke::Dayan(DayanStroke::Re),
                    velocity: vel * 0.82,
                    active: true,
                };
            }
            TablaStroke::Tirakit => {
                next_dayan.trigger(DayanStroke::Ti, vel)?;
                let step = (0.032 * self.sample_rate_hz).round() as usize;
                let step = step.max(1);
                next_taps[0] = MicroTap {
                    remaining_samples: step,
                    stroke: TablaStroke::Dayan(DayanStroke::Re),
                    velocity: vel * 0.80,
                    active: true,
                };
                next_taps[1] = MicroTap {
                    remaining_samples: step * 2,
                    stroke: TablaStroke::Bayan(BayanStroke::Ke),
                    velocity: vel * 0.85,
                    active: true,
                };
                next_taps[2] = MicroTap {
                    remaining_samples: step * 3,
                    stroke: TablaStroke::Dayan(DayanStroke::Ta),
                    velocity: vel * 0.90,
                    active: true,
                };
            }
        }

        self.dayan = next_dayan;
        self.bayan = next_bayan;
        self.micro_taps = next_taps;
        Ok(())
    }

    /// Reset both heads and pending micro-taps to silence.
    pub fn reset(&mut self) {
        self.dayan.reset();
        self.bayan.reset();
        self.micro_taps = [MicroTap::default(); 4];
    }

    /// Configured sample rate in Hertz.
    #[inline]
    pub fn sample_rate_hz(&self) -> f64 {
        self.sample_rate_hz
    }

    /// Maximum pole radius across *Dayan* and *Bayan* (`< 1.0`).
    pub fn max_pole_radius(&self) -> f64 {
        self.dayan.max_pole_radius().max(self.bayan.max_pole_radius())
    }

    /// Advance by one sample (zero heap allocations).
    #[inline]
    pub fn process_sample(&mut self) -> Result<f64, PercussionError> {
        for tap in &mut self.micro_taps {
            if tap.active {
                if tap.remaining_samples <= 1 {
                    tap.active = false;
                    match tap.stroke {
                        TablaStroke::Dayan(ds) => self.dayan.trigger(ds, tap.velocity)?,
                        TablaStroke::Bayan(bs) => self.bayan.trigger(bs, tap.velocity)?,
                        _ => {}
                    }
                } else {
                    tap.remaining_samples -= 1;
                }
            }
        }
        let d = self.dayan.process_sample()?;
        let b = self.bayan.process_sample()?;
        safe_soft_clip(d * self.dayan_level + b * self.bayan_level)
    }

    /// Fill `output` with synthesized samples (`output.len() <= MAX_BLOCK_SAMPLES`).
    pub fn render_block(&mut self, output: &mut [f64]) -> Result<(), PercussionError> {
        validate_block_len(output.len())?;
        for slot in output.iter_mut() {
            *slot = self.process_sample()?;
        }
        Ok(())
    }
}
