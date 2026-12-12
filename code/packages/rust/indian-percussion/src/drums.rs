//! Physical modal and Helmholtz cavity models for Mridangam, Pakhawaj, Ghatam, Kanjira, and Dholak (`IND04`).

use crate::error::{
    cents_to_ratio, flush_denormal_unchecked, safe_soft_clip, validate_block_len,
    validate_coupling, validate_frequency_hz, validate_sample_rate,
    validate_unit, PercussionError,
};
use crate::modal::{HelmholtzCavity, ModalBank, ModeSpec, SplitMix64, StrikeExcitation};

// ============================================================================
// Shared Modal Tables
// ============================================================================

/// *Soru*/*karanai*-loaded treble head (*valanthalai* / *dayan*) harmonic partials + *chapu* ring.
const BARREL_TREBLE_SPECS: [ModeSpec; 7] = [
    ModeSpec {
        ratio: 1.00,
        gain: 1.05,
        decay_seconds: 0.46,
    },
    ModeSpec {
        ratio: 2.00,
        gain: 0.90,
        decay_seconds: 0.38,
    },
    ModeSpec {
        ratio: 3.00,
        gain: 0.65,
        decay_seconds: 0.28,
    },
    ModeSpec {
        ratio: 4.00,
        gain: 0.42,
        decay_seconds: 0.20,
    },
    ModeSpec {
        ratio: 5.00,
        gain: 0.25,
        decay_seconds: 0.14,
    },
    ModeSpec {
        ratio: 1.52,
        gain: 0.48,
        decay_seconds: 0.30,
    },
    ModeSpec {
        ratio: 2.51,
        gain: 0.34,
        decay_seconds: 0.18,
    },
];

/// Flour/*atta*-loaded bass head (*thoppi* / *bayan*) deep pitch-drop modes.
const BARREL_BASS_SPECS: [ModeSpec; 5] = [
    ModeSpec {
        ratio: 1.00,
        gain: 1.25,
        decay_seconds: 0.60,
    },
    ModeSpec {
        ratio: 1.48,
        gain: 0.58,
        decay_seconds: 0.34,
    },
    ModeSpec {
        ratio: 2.02,
        gain: 0.46,
        decay_seconds: 0.25,
    },
    ModeSpec {
        ratio: 2.75,
        gain: 0.26,
        decay_seconds: 0.13,
    },
    ModeSpec {
        ratio: 3.60,
        gain: 0.15,
        decay_seconds: 0.08,
    },
];

/// Baked clay pot (*Ghatam*) ceramic shell modal partials (high-Q).
const GHATAM_SHELL_SPECS: [ModeSpec; 6] = [
    ModeSpec {
        ratio: 1.00,
        gain: 0.85,
        decay_seconds: 0.24,
    },
    ModeSpec {
        ratio: 2.76,
        gain: 0.95,
        decay_seconds: 0.20,
    },
    ModeSpec {
        ratio: 4.18,
        gain: 0.72,
        decay_seconds: 0.16,
    },
    ModeSpec {
        ratio: 5.92,
        gain: 0.55,
        decay_seconds: 0.12,
    },
    ModeSpec {
        ratio: 7.64,
        gain: 0.38,
        decay_seconds: 0.09,
    },
    ModeSpec {
        ratio: 9.35,
        gain: 0.24,
        decay_seconds: 0.06,
    },
];

/// *Kanjira* lizard-skin membrane modal ratios.
const KANJIRA_MEMBRANE_SPECS: [ModeSpec; 5] = [
    ModeSpec {
        ratio: 1.00,
        gain: 1.15,
        decay_seconds: 0.32,
    },
    ModeSpec {
        ratio: 1.59,
        gain: 0.72,
        decay_seconds: 0.22,
    },
    ModeSpec {
        ratio: 2.14,
        gain: 0.50,
        decay_seconds: 0.16,
    },
    ModeSpec {
        ratio: 2.65,
        gain: 0.34,
        decay_seconds: 0.11,
    },
    ModeSpec {
        ratio: 3.16,
        gain: 0.22,
        decay_seconds: 0.07,
    },
];

/// *Kanjira* brass *jingle*/*ghungroo* burst modes relative to `2000 Hz`.
const KANJIRA_JINGLE_SPECS: [ModeSpec; 4] = [
    ModeSpec {
        ratio: 2.10,
        gain: 0.65,
        decay_seconds: 0.09,
    },
    ModeSpec {
        ratio: 2.92,
        gain: 0.72,
        decay_seconds: 0.075,
    },
    ModeSpec {
        ratio: 3.81,
        gain: 0.60,
        decay_seconds: 0.06,
    },
    ModeSpec {
        ratio: 4.73,
        gain: 0.48,
        decay_seconds: 0.048,
    },
];

/// *Dholak* crisp *chaati* treble membrane modes.
const DHOLAK_TREBLE_SPECS: [ModeSpec; 5] = [
    ModeSpec {
        ratio: 1.00,
        gain: 1.00,
        decay_seconds: 0.32,
    },
    ModeSpec {
        ratio: 1.72,
        gain: 0.85,
        decay_seconds: 0.24,
    },
    ModeSpec {
        ratio: 2.38,
        gain: 0.62,
        decay_seconds: 0.18,
    },
    ModeSpec {
        ratio: 3.12,
        gain: 0.42,
        decay_seconds: 0.12,
    },
    ModeSpec {
        ratio: 4.05,
        gain: 0.24,
        decay_seconds: 0.08,
    },
];

/// *Dholak* *dugga* bass head modes.
const DHOLAK_BASS_SPECS: [ModeSpec; 4] = [
    ModeSpec {
        ratio: 1.00,
        gain: 1.20,
        decay_seconds: 0.46,
    },
    ModeSpec {
        ratio: 1.56,
        gain: 0.55,
        decay_seconds: 0.26,
    },
    ModeSpec {
        ratio: 2.12,
        gain: 0.38,
        decay_seconds: 0.16,
    },
    ModeSpec {
        ratio: 2.88,
        gain: 0.20,
        decay_seconds: 0.09,
    },
];

// ============================================================================
// Shared Double-Headed Barrel Drum Core (Mridangam & Pakhawaj)
// ============================================================================

#[derive(Debug, Clone, PartialEq)]
struct BarrelDrumCore {
    treble_bank: ModalBank,
    bass_bank: ModalBank,
    cavity: HelmholtzCavity,
    treble_exc: StrikeExcitation,
    bass_exc: StrikeExcitation,
    gumki_pressure: f64,
    last_bass_bend_cents: f64,
    bend_dirty: bool,
}

impl BarrelDrumCore {
    #[allow(clippy::too_many_arguments)]
    fn new(
        sr: f64,
        treble_hz: f64,
        bass_hz: f64,
        cavity_hz: f64,
        cavity_coupling: f64,
        gumki_pressure: f64,
        seed: u64,
    ) -> Result<Self, PercussionError> {
        let treble_bank = ModalBank::from_specs(sr, treble_hz, &BARREL_TREBLE_SPECS)?;
        let bass_bank = ModalBank::from_specs(sr, bass_hz, &BARREL_BASS_SPECS)?;
        let cavity = HelmholtzCavity::new(sr, cavity_hz, 0.45, cavity_coupling, 0.55)?;
        let treble_exc = StrikeExcitation::new(sr, seed)?;
        let bass_exc = StrikeExcitation::new(sr, seed ^ 0x9E37_79B9_7F4A_7C15)?;
        Ok(Self {
            treble_bank,
            bass_bank,
            cavity,
            treble_exc,
            bass_exc,
            gumki_pressure,
            last_bass_bend_cents: 0.0,
            bend_dirty: false,
        })
    }

    fn set_gumki_pressure(&mut self, pressure: f64) -> Result<(), PercussionError> {
        self.gumki_pressure = validate_unit("gumki_pressure", pressure)?;
        self.bend_dirty = true;
        Ok(())
    }

    #[inline]
    fn sample_rate_hz(&self) -> f64 {
        self.treble_bank.sample_rate_hz()
    }

    fn reset(&mut self) {
        self.treble_bank.reset();
        self.bass_bank.reset();
        self.cavity.reset();
        self.treble_exc.reset();
        self.bass_exc.reset();
        self.last_bass_bend_cents = 0.0;
        self.bend_dirty = false;
    }

    fn max_pole_radius(&self) -> f64 {
        let t_max = self
            .treble_bank
            .modes()
            .iter()
            .map(|m| m.pole_radius())
            .fold(0.0_f64, f64::max);
        let b_max = self
            .bass_bank
            .modes()
            .iter()
            .map(|m| m.pole_radius())
            .fold(self.cavity.pole_radius(), f64::max);
        t_max.max(b_max)
    }

    #[allow(clippy::too_many_arguments)]
    fn trigger_treble(
        &mut self,
        velocity: f64,
        weights: &[f64; 7],
        decay_scale: f64,
        pulse_ms: f64,
        noise_amp: f64,
        noise_ms: f64,
    ) -> Result<(), PercussionError> {
        let mut next_bank = self.treble_bank;
        next_bank.set_stroke_weights_in_place(weights, decay_scale)?;
        let mut next_exc = self.treble_exc.clone();
        next_exc.trigger(velocity, pulse_ms, noise_amp, noise_ms, 0.0, 0.0, 20.0)?;
        self.treble_bank = next_bank;
        self.treble_exc = next_exc;
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    fn trigger_bass(
        &mut self,
        velocity: f64,
        weights: &[f64; 5],
        decay_scale: f64,
        pulse_ms: f64,
        noise_amp: f64,
        noise_ms: f64,
        b_start: f64,
        b_end: f64,
        b_ms: f64,
    ) -> Result<(), PercussionError> {
        let mut next_bank = self.bass_bank;
        next_bank.set_stroke_weights_in_place(weights, decay_scale)?;
        let mut next_exc = self.bass_exc.clone();
        next_exc.trigger(velocity, pulse_ms, noise_amp, noise_ms, b_start, b_end, b_ms)?;
        self.bass_bank = next_bank;
        self.bass_exc = next_exc;
        self.bend_dirty = true;
        Ok(())
    }

    #[inline]
    fn process_sample(&mut self, treble_mix: f64, bass_mix: f64) -> Result<f64, PercussionError> {
        let (t_drive, _) = self.treble_exc.next_step()?;
        let (b_drive, contour_cents) = self.bass_exc.next_step()?;
        let target_cents = flush_denormal_unchecked(
            (contour_cents + self.gumki_pressure * 140.0).clamp(-1200.0, 1200.0),
        );
        if self.bend_dirty || (target_cents - self.last_bass_bend_cents).abs() > 0.25 {
            let ratio = cents_to_ratio(target_cents)?;
            self.bass_bank.modulate_in_place(ratio, 1.0)?;
            self.cavity.modulate(ratio.sqrt(), 1.0)?;
            self.last_bass_bend_cents = target_cents;
            self.bend_dirty = false;
        }
        let fb = self.cavity.membrane_feedback();
        let t_out = self.treble_bank.process_sample_coupled(t_drive, fb * 0.25)?;
        let b_out = self.bass_bank.process_sample_coupled(b_drive, fb)?;
        let cav_out = self.cavity.process_sample(b_out + t_out * 0.2)?;
        safe_soft_clip(t_out * treble_mix + (b_out + cav_out) * bass_mix)
    }
}

// ============================================================================
// 1. Mridangam
// ============================================================================

/// Strokes for the South Indian **Mridangam**.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MridangamStroke {
    /// Flat-palm damped bass slap (*thoppi*).
    Tha,
    /// Open flour-loaded deep pitch-drop bass (*thoppi*).
    Thom,
    /// Crisp treble *valanthalai* harmonic ring.
    Nam,
    /// Compound *Nam* + *Thom*.
    Dhin,
    /// Characteristic off-center *chapu* singing harmonic overtone stroke.
    Chapu,
    /// Expressive *gumki* bass pitch-bend sweep.
    Gumki,
    /// Short damped *valanthalai* finger stop.
    Ki,
    /// Sharp damped *valanthalai* tap.
    Ta,
}

/// Configuration for [`Mridangam`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MridangamConfig {
    pub treble_hz: f64,
    pub bass_hz: f64,
    pub cavity_hz: f64,
    pub cavity_coupling: f64,
    /// Continuous *gumki* bass pressure in `[0.0, 1.0]`.
    pub gumki_pressure: f64,
    pub damping: f64,
    pub seed: u64,
}

impl Default for MridangamConfig {
    fn default() -> Self {
        Self {
            treble_hz: 261.63, // C4
            bass_hz: 87.31,    // F2
            cavity_hz: 118.0,
            cavity_coupling: 0.45,
            gumki_pressure: 0.30,
            damping: 0.22,
            seed: 0x1D04_0010,
        }
    }
}

impl MridangamConfig {
    /// Validate and canonicalize stored fields against `sample_rate_hz`.
    pub fn validate(&self, sample_rate_hz: f64) -> Result<Self, PercussionError> {
        let sr = validate_sample_rate(sample_rate_hz)?;
        let treble_hz = validate_frequency_hz("mridangam.treble_hz", self.treble_hz, sr)?;
        let bass_hz = validate_frequency_hz("mridangam.bass_hz", self.bass_hz, sr)?;
        let cavity_hz = validate_frequency_hz("mridangam.cavity_hz", self.cavity_hz, sr)?;
        let cavity_coupling =
            validate_coupling("mridangam.cavity_coupling", self.cavity_coupling)?;
        let gumki_pressure = validate_unit("mridangam.gumki_pressure", self.gumki_pressure)?;
        let damping = validate_unit("mridangam.damping", self.damping)?;
        Ok(Self {
            treble_hz,
            bass_hz,
            cavity_hz,
            cavity_coupling,
            gumki_pressure,
            damping,
            seed: self.seed,
        })
    }
}

/// Physical model of the South Indian **Mridangam**.
#[derive(Debug, Clone, PartialEq)]
pub struct Mridangam {
    config: MridangamConfig,
    core: BarrelDrumCore,
}

impl Mridangam {
    /// Construct a new Mridangam synthesizer.
    pub fn new(sample_rate_hz: f64, config: MridangamConfig) -> Result<Self, PercussionError> {
        let sr = validate_sample_rate(sample_rate_hz)?;
        let cfg = config.validate(sr)?;
        let core = BarrelDrumCore::new(
            sr,
            cfg.treble_hz,
            cfg.bass_hz,
            cfg.cavity_hz,
            cfg.cavity_coupling,
            cfg.gumki_pressure,
            cfg.seed,
        )?;
        Ok(Self { config: cfg, core })
    }

    /// Update continuous *gumki* bass pressure in `[0.0, 1.0]`.
    pub fn set_gumki_pressure(&mut self, pressure: f64) -> Result<(), PercussionError> {
        let p = validate_unit("mridangam.gumki_pressure", pressure)?;
        self.core.set_gumki_pressure(p)?;
        self.config.gumki_pressure = p;
        Ok(())
    }

    /// Trigger a Mridangam stroke atomically.
    pub fn trigger(&mut self, stroke: MridangamStroke, velocity: f64) -> Result<(), PercussionError> {
        let vel = validate_unit("velocity", velocity)?;
        let damp = 1.15 - 0.65 * self.config.damping;
        let mut next = self.core.clone();
        match stroke {
            MridangamStroke::Tha => {
                next.trigger_bass(
                    vel,
                    &[0.45, 0.38, 0.30, 0.55, 0.40],
                    (0.14 * damp).clamp(0.02, 8.0),
                    2.0,
                    0.68,
                    5.5,
                    0.0,
                    0.0,
                    20.0,
                )?;
            }
            MridangamStroke::Thom => {
                // Flour-loaded deep pitch drop (+280 -> 0 cents).
                next.trigger_bass(
                    vel,
                    &[1.30, 0.60, 0.45, 0.22, 0.10],
                    (1.25 * damp).clamp(0.02, 8.0),
                    5.2,
                    0.18,
                    9.0,
                    280.0,
                    0.0,
                    140.0,
                )?;
            }
            MridangamStroke::Gumki => {
                let sweep = 220.0 + self.config.gumki_pressure * 480.0;
                next.trigger_bass(
                    vel,
                    &[1.35, 0.65, 0.48, 0.24, 0.12],
                    (1.30 * damp).clamp(0.02, 8.0),
                    5.0,
                    0.16,
                    8.5,
                    -160.0,
                    sweep,
                    160.0,
                )?;
            }
            MridangamStroke::Nam => {
                next.trigger_treble(
                    vel,
                    &[0.35, 1.25, 1.00, 0.55, 0.28, 0.30, 0.20],
                    (0.95 * damp).clamp(0.02, 8.0),
                    1.5,
                    0.34,
                    5.0,
                )?;
            }
            MridangamStroke::Chapu => {
                // Singing off-center overtone partial emphasis (`1.52`, `2.0`, `2.51`).
                next.trigger_treble(
                    vel,
                    &[0.30, 1.15, 0.85, 0.45, 0.25, 1.10, 0.72],
                    (1.35 * damp).clamp(0.02, 8.0),
                    1.6,
                    0.26,
                    5.5,
                )?;
            }
            MridangamStroke::Dhin => {
                next.trigger_treble(
                    vel,
                    &[0.95, 1.05, 0.75, 0.40, 0.20, 0.32, 0.18],
                    (1.15 * damp).clamp(0.02, 8.0),
                    1.8,
                    0.28,
                    5.5,
                )?;
                next.trigger_bass(
                    vel,
                    &[1.25, 0.58, 0.42, 0.20, 0.10],
                    (1.20 * damp).clamp(0.02, 8.0),
                    5.0,
                    0.18,
                    8.5,
                    240.0,
                    0.0,
                    130.0,
                )?;
            }
            MridangamStroke::Ki | MridangamStroke::Ta => {
                next.trigger_treble(
                    vel,
                    &[0.30, 0.26, 0.18, 0.10, 0.05, 0.48, 0.36],
                    (0.16 * damp).clamp(0.02, 8.0),
                    1.2,
                    0.56,
                    4.0,
                )?;
            }
        }
        self.core = next;
        Ok(())
    }

    /// Reset all resonator and excitation state.
    pub fn reset(&mut self) {
        self.core.reset();
    }

    /// Configured sample rate in Hertz.
    #[inline]
    pub fn sample_rate_hz(&self) -> f64 {
        self.core.sample_rate_hz()
    }

    /// Maximum pole radius across all modes (`< 1.0`).
    pub fn max_pole_radius(&self) -> f64 {
        self.core.max_pole_radius()
    }

    /// Advance by one sample (zero allocations).
    #[inline]
    pub fn process_sample(&mut self) -> Result<f64, PercussionError> {
        self.core.process_sample(0.85, 0.90)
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

// ============================================================================
// 2. Pakhawaj
// ============================================================================

/// Strokes for the North Indian **Pakhawaj** barrel drum.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PakhawajStroke {
    Ta,
    Na,
    Dhin,
    Dha,
    Kat,
    Thom,
    Ge,
    Ti,
    Ra,
    Ki,
}

/// Configuration for [`Pakhawaj`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PakhawajConfig {
    pub dayan_hz: f64,
    pub bayan_hz: f64,
    pub cavity_hz: f64,
    pub cavity_coupling: f64,
    pub gumki_pressure: f64,
    pub damping: f64,
    pub seed: u64,
}

impl Default for PakhawajConfig {
    fn default() -> Self {
        Self {
            dayan_hz: 174.61, // F3 (lower & heavier than tabla)
            bayan_hz: 65.41,  // C2 (*atta*-loaded deep bass)
            cavity_hz: 96.0,
            cavity_coupling: 0.50,
            gumki_pressure: 0.25,
            damping: 0.20,
            seed: 0x1D04_0020,
        }
    }
}

impl PakhawajConfig {
    /// Validate and canonicalize stored fields against `sample_rate_hz`.
    pub fn validate(&self, sample_rate_hz: f64) -> Result<Self, PercussionError> {
        let sr = validate_sample_rate(sample_rate_hz)?;
        let dayan_hz = validate_frequency_hz("pakhawaj.dayan_hz", self.dayan_hz, sr)?;
        let bayan_hz = validate_frequency_hz("pakhawaj.bayan_hz", self.bayan_hz, sr)?;
        let cavity_hz = validate_frequency_hz("pakhawaj.cavity_hz", self.cavity_hz, sr)?;
        let cavity_coupling =
            validate_coupling("pakhawaj.cavity_coupling", self.cavity_coupling)?;
        let gumki_pressure = validate_unit("pakhawaj.gumki_pressure", self.gumki_pressure)?;
        let damping = validate_unit("pakhawaj.damping", self.damping)?;
        Ok(Self {
            dayan_hz,
            bayan_hz,
            cavity_hz,
            cavity_coupling,
            gumki_pressure,
            damping,
            seed: self.seed,
        })
    }
}

/// Physical model of the North Indian **Pakhawaj**.
#[derive(Debug, Clone, PartialEq)]
pub struct Pakhawaj {
    config: PakhawajConfig,
    core: BarrelDrumCore,
}

impl Pakhawaj {
    /// Construct a new Pakhawaj synthesizer.
    pub fn new(sample_rate_hz: f64, config: PakhawajConfig) -> Result<Self, PercussionError> {
        let sr = validate_sample_rate(sample_rate_hz)?;
        let cfg = config.validate(sr)?;
        let core = BarrelDrumCore::new(
            sr,
            cfg.dayan_hz,
            cfg.bayan_hz,
            cfg.cavity_hz,
            cfg.cavity_coupling,
            cfg.gumki_pressure,
            cfg.seed,
        )?;
        Ok(Self { config: cfg, core })
    }

    /// Update continuous bass *gumki* modulation (`[0.0, 1.0]`).
    pub fn set_gumki_pressure(&mut self, pressure: f64) -> Result<(), PercussionError> {
        let p = validate_unit("pakhawaj.gumki_pressure", pressure)?;
        self.core.set_gumki_pressure(p)?;
        self.config.gumki_pressure = p;
        Ok(())
    }

    /// Trigger a Pakhawaj stroke atomically.
    pub fn trigger(&mut self, stroke: PakhawajStroke, velocity: f64) -> Result<(), PercussionError> {
        let vel = validate_unit("velocity", velocity)?;
        let damp = 1.15 - 0.65 * self.config.damping;
        let mut next = self.core.clone();
        match stroke {
            PakhawajStroke::Ta | PakhawajStroke::Na => {
                next.trigger_treble(
                    vel,
                    &[0.32, 1.25, 0.98, 0.52, 0.25, 0.35, 0.22],
                    (1.05 * damp).clamp(0.02, 8.0),
                    1.8,
                    0.35,
                    6.0,
                )?;
            }
            PakhawajStroke::Thom | PakhawajStroke::Ge => {
                next.trigger_bass(
                    vel,
                    &[1.35, 0.62, 0.48, 0.24, 0.12],
                    (1.35 * damp).clamp(0.02, 8.0),
                    5.8,
                    0.20,
                    10.0,
                    310.0,
                    0.0,
                    160.0,
                )?;
            }
            PakhawajStroke::Dha | PakhawajStroke::Dhin => {
                let is_dhin = matches!(stroke, PakhawajStroke::Dhin);
                let weights = if is_dhin {
                    [1.05, 1.00, 0.72, 0.38, 0.18, 0.24, 0.14]
                } else {
                    [0.38, 1.22, 0.95, 0.50, 0.24, 0.34, 0.20]
                };
                next.trigger_treble(
                    vel,
                    &weights,
                    (1.15 * damp).clamp(0.02, 8.0),
                    1.9,
                    0.32,
                    6.0,
                )?;
                next.trigger_bass(
                    vel,
                    &[1.35, 0.60, 0.45, 0.22, 0.11],
                    (1.32 * damp).clamp(0.02, 8.0),
                    5.6,
                    0.20,
                    10.0,
                    290.0,
                    0.0,
                    155.0,
                )?;
            }
            PakhawajStroke::Kat => {
                next.trigger_bass(
                    vel,
                    &[0.40, 0.45, 0.38, 0.58, 0.44],
                    (0.18 * damp).clamp(0.02, 8.0),
                    1.8,
                    0.72,
                    5.0,
                    50.0,
                    0.0,
                    25.0,
                )?;
            }
            PakhawajStroke::Ti | PakhawajStroke::Ra | PakhawajStroke::Ki => {
                next.trigger_treble(
                    vel,
                    &[0.34, 0.28, 0.18, 0.10, 0.05, 0.52, 0.40],
                    (0.17 * damp).clamp(0.02, 8.0),
                    1.3,
                    0.58,
                    4.2,
                )?;
            }
        }
        self.core = next;
        Ok(())
    }

    /// Reset all resonator and excitation state.
    pub fn reset(&mut self) {
        self.core.reset();
    }

    /// Configured sample rate in Hertz.
    #[inline]
    pub fn sample_rate_hz(&self) -> f64 {
        self.core.sample_rate_hz()
    }

    /// Maximum pole radius across all modes (`< 1.0`).
    pub fn max_pole_radius(&self) -> f64 {
        self.core.max_pole_radius()
    }

    /// Advance by one sample (zero allocations).
    #[inline]
    pub fn process_sample(&mut self) -> Result<f64, PercussionError> {
        self.core.process_sample(0.84, 0.95)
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

// ============================================================================
// 3. Ghatam
// ============================================================================

/// Strokes for the South Indian **Ghatam** (baked clay pot).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum GhatamStroke {
    /// Open palm strike over mouth/belly exciting strong Helmholtz air thump.
    Tha,
    /// Sharp knuckle/finger-tip tap emphasizing bright ceramic shell partials.
    Ki,
    /// Crisp rim/shoulder ceramic finger tap.
    Ta,
    /// Open resonant ceramic ring.
    Nam,
    /// Belly-aperture *gumki* Helmholtz pitch-modulation stroke.
    Gumki,
}

/// Configuration for [`Ghatam`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GhatamConfig {
    pub shell_hz: f64,
    pub cavity_hz: f64,
    pub cavity_coupling: f64,
    /// Continuous abdomen-aperture *gumki* pitch occlusion in `[0.0, 1.0]`.
    pub gumki_pressure: f64,
    pub damping: f64,
    pub seed: u64,
}

impl Default for GhatamConfig {
    fn default() -> Self {
        Self {
            shell_hz: 392.0, // G4 ceramic fundamental
            cavity_hz: 110.0, // A2 pot Helmholtz cavity
            cavity_coupling: 0.52,
            gumki_pressure: 0.25,
            damping: 0.18,
            seed: 0x1D04_0030,
        }
    }
}

impl GhatamConfig {
    /// Validate and canonicalize stored fields against `sample_rate_hz`.
    pub fn validate(&self, sample_rate_hz: f64) -> Result<Self, PercussionError> {
        let sr = validate_sample_rate(sample_rate_hz)?;
        let shell_hz = validate_frequency_hz("ghatam.shell_hz", self.shell_hz, sr)?;
        let cavity_hz = validate_frequency_hz("ghatam.cavity_hz", self.cavity_hz, sr)?;
        let cavity_coupling = validate_coupling("ghatam.cavity_coupling", self.cavity_coupling)?;
        let gumki_pressure = validate_unit("ghatam.gumki_pressure", self.gumki_pressure)?;
        let damping = validate_unit("ghatam.damping", self.damping)?;
        Ok(Self {
            shell_hz,
            cavity_hz,
            cavity_coupling,
            gumki_pressure,
            damping,
            seed: self.seed,
        })
    }
}

/// Physical model of the South Indian **Ghatam**.
#[derive(Debug, Clone, PartialEq)]
pub struct Ghatam {
    config: GhatamConfig,
    shell: ModalBank,
    cavity: HelmholtzCavity,
    excitation: StrikeExcitation,
    last_cavity_bend_cents: f64,
    bend_dirty: bool,
}

impl Ghatam {
    /// Construct a new Ghatam synthesizer.
    pub fn new(sample_rate_hz: f64, config: GhatamConfig) -> Result<Self, PercussionError> {
        let sr = validate_sample_rate(sample_rate_hz)?;
        let cfg = config.validate(sr)?;
        let shell = ModalBank::from_specs(sr, cfg.shell_hz, &GHATAM_SHELL_SPECS)?;
        let cavity = HelmholtzCavity::new(sr, cfg.cavity_hz, 0.36, cfg.cavity_coupling, 0.92)?;
        let excitation = StrikeExcitation::new(sr, cfg.seed)?;
        Ok(Self {
            config: cfg,
            shell,
            cavity,
            excitation,
            last_cavity_bend_cents: 0.0,
            bend_dirty: false,
        })
    }

    /// Update continuous abdomen-aperture *gumki* pitch occlusion in `[0.0, 1.0]`.
    pub fn set_gumki_pressure(&mut self, pressure: f64) -> Result<(), PercussionError> {
        let p = validate_unit("ghatam.gumki_pressure", pressure)?;
        self.config.gumki_pressure = p;
        self.bend_dirty = true;
        Ok(())
    }

    /// Configured sample rate in Hertz.
    #[inline]
    pub fn sample_rate_hz(&self) -> f64 {
        self.shell.sample_rate_hz()
    }

    /// Trigger a Ghatam stroke atomically.
    pub fn trigger(&mut self, stroke: GhatamStroke, velocity: f64) -> Result<(), PercussionError> {
        let vel = validate_unit("velocity", velocity)?;
        let damp = 1.15 - 0.60 * self.config.damping;
        let base_gumki = -self.config.gumki_pressure * 450.0;

        let (weights, decay_scale, pulse_ms, noise_amp, noise_ms, b_start, b_end, b_ms) =
            match stroke {
                GhatamStroke::Tha => (
                    [1.20, 0.65, 0.45, 0.25, 0.14, 0.08],
                    0.95,
                    3.2,
                    0.26,
                    5.0,
                    base_gumki + 90.0,
                    base_gumki,
                    70.0,
                ),
                GhatamStroke::Ki => (
                    [0.32, 0.95, 1.15, 0.95, 0.72, 0.52],
                    0.35,
                    0.65,
                    0.48,
                    2.8,
                    base_gumki,
                    base_gumki,
                    20.0,
                ),
                GhatamStroke::Ta => (
                    [0.50, 1.15, 0.95, 0.68, 0.45, 0.28],
                    0.55,
                    0.85,
                    0.38,
                    3.2,
                    base_gumki,
                    base_gumki,
                    25.0,
                ),
                GhatamStroke::Nam => (
                    [0.95, 1.05, 0.80, 0.48, 0.26, 0.14],
                    1.15,
                    1.4,
                    0.22,
                    4.0,
                    base_gumki,
                    base_gumki,
                    30.0,
                ),
                GhatamStroke::Gumki => (
                    [1.25, 0.75, 0.50, 0.30, 0.16, 0.08],
                    1.25,
                    3.6,
                    0.20,
                    6.0,
                    -380.0,
                    260.0 * (1.0 - 0.5 * self.config.gumki_pressure),
                    150.0,
                ),
            };

        let mut next_shell = self.shell;
        next_shell.set_stroke_weights_in_place(&weights, (decay_scale * damp).clamp(0.02, 8.0))?;
        let mut next_exc = self.excitation.clone();
        next_exc.trigger(vel, pulse_ms, noise_amp, noise_ms, b_start, b_end, b_ms)?;

        self.shell = next_shell;
        self.excitation = next_exc;
        self.bend_dirty = true;
        Ok(())
    }

    /// Reset ceramic shell, Helmholtz cavity, and excitation state.
    pub fn reset(&mut self) {
        self.shell.reset();
        self.cavity.reset();
        self.excitation.reset();
        self.last_cavity_bend_cents = 0.0;
        self.bend_dirty = false;
    }

    /// Maximum pole radius across shell modes and Helmholtz cavity (`< 1.0`).
    pub fn max_pole_radius(&self) -> f64 {
        self.shell
            .modes()
            .iter()
            .map(|m| m.pole_radius())
            .fold(self.cavity.pole_radius(), f64::max)
    }

    /// Advance by one sample (zero allocations).
    #[inline]
    pub fn process_sample(&mut self) -> Result<f64, PercussionError> {
        let (drive, contour_cents) = self.excitation.next_step()?;
        let cav_cents = flush_denormal_unchecked(
            (contour_cents - self.config.gumki_pressure * 220.0).clamp(-1200.0, 1200.0),
        );
        if self.bend_dirty || (cav_cents - self.last_cavity_bend_cents).abs() > 0.25 {
            let ratio = cents_to_ratio(cav_cents)?;
            self.cavity.modulate(ratio, 1.0)?;
            self.last_cavity_bend_cents = cav_cents;
            self.bend_dirty = false;
        }
        let mem = self
            .shell
            .process_sample_coupled(drive, self.cavity.membrane_feedback())?;
        let cav = self.cavity.process_coupled(drive * 0.45, mem)?;
        safe_soft_clip((mem * 0.72 + cav * 0.95) * 0.88)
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

// ============================================================================
// 4. Kanjira
// ============================================================================

/// Strokes for the South Indian **Kanjira** frame drum.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum KanjiraStroke {
    Ta,
    Tha,
    Ki,
    Nam,
    Gumki,
}

/// Configuration for [`Kanjira`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct KanjiraConfig {
    pub fundamental_hz: f64,
    /// Finger-pressure lizard-skin pitch bend in `[0.0, 1.0]`.
    pub pitch_bend: f64,
    /// Metallic *jingle*/*ghungroo* burst mix in `[0.0, 1.0]`.
    pub jingle_mix: f64,
    pub damping: f64,
    pub seed: u64,
}

impl Default for KanjiraConfig {
    fn default() -> Self {
        Self {
            fundamental_hz: 110.0,
            pitch_bend: 0.25,
            jingle_mix: 0.55,
            damping: 0.22,
            seed: 0x1D04_0040,
        }
    }
}

impl KanjiraConfig {
    /// Validate and canonicalize stored fields against `sample_rate_hz`.
    pub fn validate(&self, sample_rate_hz: f64) -> Result<Self, PercussionError> {
        let sr = validate_sample_rate(sample_rate_hz)?;
        let fundamental_hz =
            validate_frequency_hz("kanjira.fundamental_hz", self.fundamental_hz, sr)?;
        let pitch_bend = validate_unit("kanjira.pitch_bend", self.pitch_bend)?;
        let jingle_mix = validate_unit("kanjira.jingle_mix", self.jingle_mix)?;
        let damping = validate_unit("kanjira.damping", self.damping)?;
        Ok(Self {
            fundamental_hz,
            pitch_bend,
            jingle_mix,
            damping,
            seed: self.seed,
        })
    }
}

/// Physical model of the South Indian **Kanjira** (lizard-skin + metallic *ghungroo* jingle).
#[derive(Debug, Clone, PartialEq)]
pub struct Kanjira {
    config: KanjiraConfig,
    membrane: ModalBank,
    jingles: ModalBank,
    excitation: StrikeExcitation,
    jingle_rng: SplitMix64,
    jingle_burst_env: f64,
    jingle_burst_decay: f64,
    last_bend_cents: f64,
    bend_dirty: bool,
}

impl Kanjira {
    /// Construct a new Kanjira synthesizer.
    pub fn new(sample_rate_hz: f64, config: KanjiraConfig) -> Result<Self, PercussionError> {
        let sr = validate_sample_rate(sample_rate_hz)?;
        let cfg = config.validate(sr)?;
        let membrane = ModalBank::from_specs(sr, cfg.fundamental_hz, &KANJIRA_MEMBRANE_SPECS)?;
        let jingles = ModalBank::from_specs(sr, 2_000.0, &KANJIRA_JINGLE_SPECS)?;
        let excitation = StrikeExcitation::new(sr, cfg.seed)?;
        let jingle_burst_decay = (-1.0 / (0.045 * sr)).exp().clamp(0.0, 0.9999);
        Ok(Self {
            config: cfg,
            membrane,
            jingles,
            excitation,
            jingle_rng: SplitMix64::new(cfg.seed ^ 0xA5A5_5A5A_1234_5678),
            jingle_burst_env: 0.0,
            jingle_burst_decay,
            last_bend_cents: 0.0,
            bend_dirty: false,
        })
    }

    /// Update finger-pressure pitch-bend on the lizard-skin membrane (`[0.0, 1.0]`).
    pub fn set_pitch_bend(&mut self, pitch_bend: f64) -> Result<(), PercussionError> {
        let b = validate_unit("kanjira.pitch_bend", pitch_bend)?;
        self.config.pitch_bend = b;
        self.bend_dirty = true;
        Ok(())
    }

    /// Configured sample rate in Hertz.
    #[inline]
    pub fn sample_rate_hz(&self) -> f64 {
        self.membrane.sample_rate_hz()
    }

    /// Trigger a Kanjira stroke atomically.
    pub fn trigger(&mut self, stroke: KanjiraStroke, velocity: f64) -> Result<(), PercussionError> {
        let vel = validate_unit("velocity", velocity)?;
        let damp = 1.15 - 0.65 * self.config.damping;
        let bend_base = self.config.pitch_bend * 600.0;

        let (weights, decay_scale, pulse_ms, noise_amp, noise_ms, b_start, b_end, b_ms, j_burst) =
            match stroke {
                KanjiraStroke::Tha => (
                    [1.25, 0.70, 0.45, 0.25, 0.14],
                    1.15,
                    3.8,
                    0.22,
                    7.5,
                    bend_base + 180.0,
                    bend_base,
                    110.0,
                    0.85,
                ),
                KanjiraStroke::Gumki => (
                    [1.30, 0.72, 0.48, 0.28, 0.15],
                    1.25,
                    4.0,
                    0.20,
                    8.0,
                    bend_base - 150.0,
                    bend_base + 480.0,
                    140.0,
                    0.95,
                ),
                KanjiraStroke::Nam => (
                    [0.95, 0.90, 0.62, 0.35, 0.20],
                    0.85,
                    1.6,
                    0.34,
                    5.0,
                    bend_base,
                    bend_base,
                    30.0,
                    0.70,
                ),
                KanjiraStroke::Ta | KanjiraStroke::Ki => (
                    [0.45, 0.52, 0.40, 0.30, 0.22],
                    0.22,
                    1.0,
                    0.55,
                    4.0,
                    bend_base + 80.0,
                    bend_base,
                    25.0,
                    1.00,
                ),
            };

        let mut next_mem = self.membrane;
        next_mem.set_stroke_weights_in_place(&weights, (decay_scale * damp).clamp(0.02, 8.0))?;
        let mut next_exc = self.excitation.clone();
        next_exc.trigger(vel, pulse_ms, noise_amp, noise_ms, b_start, b_end, b_ms)?;

        self.membrane = next_mem;
        self.excitation = next_exc;
        let burst_norm = (1.0 - self.jingle_burst_decay).max(1.0e-5).sqrt();
        self.jingle_burst_env = flush_denormal_unchecked(vel * j_burst * burst_norm * 1.4);
        self.bend_dirty = true;
        Ok(())
    }

    /// Reset membrane, jingles, and excitation state.
    pub fn reset(&mut self) {
        self.membrane.reset();
        self.jingles.reset();
        self.excitation.reset();
        self.jingle_burst_env = 0.0;
        self.last_bend_cents = 0.0;
        self.bend_dirty = false;
    }

    /// Maximum pole radius across membrane and metallic jingle modes (`< 1.0`).
    pub fn max_pole_radius(&self) -> f64 {
        let m_max = self
            .membrane
            .modes()
            .iter()
            .map(|m| m.pole_radius())
            .fold(0.0_f64, f64::max);
        self.jingles
            .modes()
            .iter()
            .map(|m| m.pole_radius())
            .fold(m_max, f64::max)
    }

    /// Advance by one sample (zero allocations).
    #[inline]
    pub fn process_sample(&mut self) -> Result<f64, PercussionError> {
        let (drive, contour_cents) = self.excitation.next_step()?;
        let target_cents = flush_denormal_unchecked(
            (contour_cents + self.config.pitch_bend * 220.0).clamp(-1200.0, 1200.0),
        );
        if self.bend_dirty || (target_cents - self.last_bend_cents).abs() > 0.25 {
            let ratio = cents_to_ratio(target_cents)?;
            self.membrane.modulate_in_place(ratio, 1.0)?;
            self.last_bend_cents = target_cents;
            self.bend_dirty = false;
        }
        let mem_out = self.membrane.process_sample(drive)?;
        let jingle_imp = if self.jingle_burst_env > 0.0 {
            let d = self.jingle_burst_env * self.jingle_rng.next_bipolar();
            self.jingle_burst_env =
                flush_denormal_unchecked(self.jingle_burst_env * self.jingle_burst_decay);
            d
        } else {
            0.0
        };
        let jingle_out = self.jingles.process_sample_coupled(jingle_imp, mem_out * 0.25)?;
        safe_soft_clip(mem_out * 0.85 + jingle_out * self.config.jingle_mix * 0.45)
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

// ============================================================================
// 5. Dholak
// ============================================================================

/// Strokes for the North/folk **Dholak** double-headed barrel drum.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DholakStroke {
    Na,
    Ta,
    Tin,
    Ge,
    Dha,
    Dhin,
    Ke,
}

/// Configuration for [`Dholak`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DholakConfig {
    pub chaati_hz: f64,
    pub dugga_hz: f64,
    pub cavity_hz: f64,
    pub cavity_coupling: f64,
    /// *Dugga* bass pitch-bend modulation in `[0.0, 1.0]`.
    pub bass_bend: f64,
    pub damping: f64,
    pub seed: u64,
}

impl Default for DholakConfig {
    fn default() -> Self {
        Self {
            chaati_hz: 329.63, // E4 crisp chaati
            dugga_hz: 110.0,   // A2 dugga bass
            cavity_hz: 145.0,
            cavity_coupling: 0.42,
            bass_bend: 0.30,
            damping: 0.24,
            seed: 0x1D04_0050,
        }
    }
}

impl DholakConfig {
    /// Validate and canonicalize stored fields against `sample_rate_hz`.
    pub fn validate(&self, sample_rate_hz: f64) -> Result<Self, PercussionError> {
        let sr = validate_sample_rate(sample_rate_hz)?;
        let chaati_hz = validate_frequency_hz("dholak.chaati_hz", self.chaati_hz, sr)?;
        let dugga_hz = validate_frequency_hz("dholak.dugga_hz", self.dugga_hz, sr)?;
        let cavity_hz = validate_frequency_hz("dholak.cavity_hz", self.cavity_hz, sr)?;
        let cavity_coupling = validate_coupling("dholak.cavity_coupling", self.cavity_coupling)?;
        let bass_bend = validate_unit("dholak.bass_bend", self.bass_bend)?;
        let damping = validate_unit("dholak.damping", self.damping)?;
        Ok(Self {
            chaati_hz,
            dugga_hz,
            cavity_hz,
            cavity_coupling,
            bass_bend,
            damping,
            seed: self.seed,
        })
    }
}

/// Physical model of the folk **Dholak** (*chaati* treble + *dugga* pitch-bent bass).
#[derive(Debug, Clone, PartialEq)]
pub struct Dholak {
    config: DholakConfig,
    chaati: ModalBank,
    dugga: ModalBank,
    cavity: HelmholtzCavity,
    chaati_exc: StrikeExcitation,
    dugga_exc: StrikeExcitation,
    last_dugga_bend_cents: f64,
    bend_dirty: bool,
}

impl Dholak {
    /// Construct a new Dholak synthesizer.
    pub fn new(sample_rate_hz: f64, config: DholakConfig) -> Result<Self, PercussionError> {
        let sr = validate_sample_rate(sample_rate_hz)?;
        let cfg = config.validate(sr)?;
        let chaati = ModalBank::from_specs(sr, cfg.chaati_hz, &DHOLAK_TREBLE_SPECS)?;
        let dugga = ModalBank::from_specs(sr, cfg.dugga_hz, &DHOLAK_BASS_SPECS)?;
        let cavity = HelmholtzCavity::new(sr, cfg.cavity_hz, 0.38, cfg.cavity_coupling, 0.60)?;
        let chaati_exc = StrikeExcitation::new(sr, cfg.seed)?;
        let dugga_exc = StrikeExcitation::new(sr, cfg.seed ^ 0x517C_C1B7_2722_0A95)?;
        Ok(Self {
            config: cfg,
            chaati,
            dugga,
            cavity,
            chaati_exc,
            dugga_exc,
            last_dugga_bend_cents: 0.0,
            bend_dirty: false,
        })
    }

    /// Update continuous *dugga* bass pitch-bend modulation (`[0.0, 1.0]`).
    pub fn set_bass_bend(&mut self, bass_bend: f64) -> Result<(), PercussionError> {
        let b = validate_unit("dholak.bass_bend", bass_bend)?;
        self.config.bass_bend = b;
        self.bend_dirty = true;
        Ok(())
    }

    /// Configured sample rate in Hertz.
    #[inline]
    pub fn sample_rate_hz(&self) -> f64 {
        self.chaati.sample_rate_hz()
    }

    /// Trigger a Dholak stroke atomically.
    pub fn trigger(&mut self, stroke: DholakStroke, velocity: f64) -> Result<(), PercussionError> {
        let vel = validate_unit("velocity", velocity)?;
        let damp = 1.15 - 0.65 * self.config.damping;
        let bend_hi = self.config.bass_bend * 420.0;

        let mut next_chaati = self.chaati;
        let mut next_dugga = self.dugga;
        let mut next_cexc = self.chaati_exc.clone();
        let mut next_dexc = self.dugga_exc.clone();

        match stroke {
            DholakStroke::Na | DholakStroke::Ta => {
                next_chaati.set_stroke_weights_in_place(
                    &[0.30, 1.25, 0.95, 0.55, 0.30],
                    (0.85 * damp).clamp(0.02, 8.0),
                )?;
                next_cexc.trigger(vel, 1.2, 0.48, 4.5, 0.0, 0.0, 20.0)?;
            }
            DholakStroke::Tin => {
                next_chaati.set_stroke_weights_in_place(
                    &[1.05, 1.00, 0.65, 0.35, 0.18],
                    (1.10 * damp).clamp(0.02, 8.0),
                )?;
                next_cexc.trigger(vel, 1.6, 0.32, 5.5, 0.0, 0.0, 20.0)?;
            }
            DholakStroke::Ge => {
                next_dugga.set_stroke_weights_in_place(
                    &[1.30, 0.60, 0.38, 0.18],
                    (1.15 * damp).clamp(0.02, 8.0),
                )?;
                next_dexc.trigger(vel, 4.4, 0.22, 8.0, bend_hi + 160.0, bend_hi * 0.4, 110.0)?;
            }
            DholakStroke::Ke => {
                next_dugga.set_stroke_weights_in_place(
                    &[0.32, 0.30, 0.45, 0.40],
                    (0.14 * damp).clamp(0.02, 8.0),
                )?;
                next_dexc.trigger(vel, 1.5, 0.70, 4.8, 0.0, 0.0, 20.0)?;
            }
            DholakStroke::Dha | DholakStroke::Dhin => {
                let c_weights = if matches!(stroke, DholakStroke::Dhin) {
                    [1.00, 1.00, 0.65, 0.35, 0.18]
                } else {
                    [0.35, 1.22, 0.92, 0.52, 0.28]
                };
                next_chaati.set_stroke_weights_in_place(
                    &c_weights,
                    (1.00 * damp).clamp(0.02, 8.0),
                )?;
                next_cexc.trigger(vel, 1.4, 0.40, 5.0, 0.0, 0.0, 20.0)?;
                next_dugga.set_stroke_weights_in_place(
                    &[1.28, 0.58, 0.36, 0.18],
                    (1.12 * damp).clamp(0.02, 8.0),
                )?;
                next_dexc.trigger(vel, 4.2, 0.22, 8.0, bend_hi + 140.0, bend_hi * 0.4, 105.0)?;
            }
        }

        self.chaati = next_chaati;
        self.dugga = next_dugga;
        self.chaati_exc = next_cexc;
        self.dugga_exc = next_dexc;
        self.bend_dirty = true;
        Ok(())
    }

    /// Reset all heads, cavity, and excitations to silence.
    pub fn reset(&mut self) {
        self.chaati.reset();
        self.dugga.reset();
        self.cavity.reset();
        self.chaati_exc.reset();
        self.dugga_exc.reset();
        self.last_dugga_bend_cents = 0.0;
        self.bend_dirty = false;
    }

    /// Maximum pole radius across *chaati*, *dugga*, and Helmholtz cavity (`< 1.0`).
    pub fn max_pole_radius(&self) -> f64 {
        let c_max = self
            .chaati
            .modes()
            .iter()
            .map(|m| m.pole_radius())
            .fold(0.0_f64, f64::max);
        self.dugga
            .modes()
            .iter()
            .map(|m| m.pole_radius())
            .fold(c_max.max(self.cavity.pole_radius()), f64::max)
    }

    /// Advance by one sample (zero allocations).
    #[inline]
    pub fn process_sample(&mut self) -> Result<f64, PercussionError> {
        let (c_drive, _) = self.chaati_exc.next_step()?;
        let (d_drive, contour_cents) = self.dugga_exc.next_step()?;
        let target_cents = flush_denormal_unchecked(
            (contour_cents + self.config.bass_bend * 120.0).clamp(-1200.0, 1200.0),
        );
        if self.bend_dirty || (target_cents - self.last_dugga_bend_cents).abs() > 0.25 {
            let ratio = cents_to_ratio(target_cents)?;
            self.dugga.modulate_in_place(ratio, 1.0)?;
            self.cavity.modulate(ratio.sqrt(), 1.0)?;
            self.last_dugga_bend_cents = target_cents;
            self.bend_dirty = false;
        }
        let fb = self.cavity.membrane_feedback();
        let c_out = self.chaati.process_sample_coupled(c_drive, fb * 0.2)?;
        let d_out = self.dugga.process_sample_coupled(d_drive, fb)?;
        let cav_out = self.cavity.process_sample(d_out + c_out * 0.15)?;
        safe_soft_clip(c_out * 0.85 + (d_out + cav_out) * 0.90)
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
