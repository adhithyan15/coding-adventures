//! **Harmonium** — Indian hand-pumped free-reed aerophone (`IND03`).
//!
//! Combines:
//! - Coupled leaky bellows pressure reservoir (`pump_bellows`, `set_pump_rate`)
//! - Switchable **22-Shruti** (just-intonation Bharata ratios) and **12-TET** tuning
//! - Up to `MAX_VOICES = 32` pre-allocated polyphonic voices (zero heap
//!   allocation during `note_on` / `note_off` / `process_sample` / `render_block`)
//! - Single / Dual / Triple free-reed bank with subtle reed-beat detune and
//!   optional octave coupler
//! - Up to `MAX_DRONE_STOPS = 4` independent drone coupler stops
//! - Passive wooden cabinet `FormantBank` (`<= MAX_FORMANTS = 16`, `|p| < 1`)

use std::f64::consts::PI;

use crate::bore::{DcBlocker, FormantBank, FormantSpec};
use crate::error::{
    cents_to_ratio, clamp_derived_freq_hz, flush_denormal_unchecked, safe_soft_clip,
    validate_block_len, validate_frequency_hz, validate_positive_range_finite,
    validate_range_finite, validate_sample_rate, InstrumentError, MAX_DETUNE_CENTS,
    MAX_DRONE_STOPS, MAX_FORMANTS, MAX_VOICES,
};

/// Canonical 22-Shruti just-intonation ratios relative to Shadja (`Sa = 1/1`).
pub const SHRUTI_22_RATIOS: [f64; 22] = [
    1.0,           // 0: Sa
    256.0 / 243.0, // 1: Ati-komal Re
    16.0 / 15.0,   // 2: Komal Re
    10.0 / 9.0,    // 3: Shuddha Re (low)
    9.0 / 8.0,     // 4: Shuddha Re (high)
    32.0 / 27.0,   // 5: Komal Ga (low)
    6.0 / 5.0,     // 6: Komal Ga (high)
    5.0 / 4.0,     // 7: Shuddha Ga (low)
    81.0 / 64.0,   // 8: Shuddha Ga (high)
    4.0 / 3.0,     // 9: Shuddha Ma (low)
    27.0 / 20.0,   // 10: Shuddha Ma (high)
    45.0 / 32.0,   // 11: Tivra Ma (low)
    729.0 / 512.0, // 12: Tivra Ma (high)
    3.0 / 2.0,     // 13: Pa
    128.0 / 81.0,  // 14: Komal Dha (low)
    8.0 / 5.0,     // 15: Komal Dha (high)
    5.0 / 3.0,     // 16: Shuddha Dha (low)
    27.0 / 16.0,   // 17: Shuddha Dha (high)
    16.0 / 9.0,    // 18: Komal Ni (low)
    9.0 / 5.0,     // 19: Komal Ni (high)
    15.0 / 8.0,    // 20: Shuddha Ni (low)
    243.0 / 128.0, // 21: Shuddha Ni (high)
];

/// Pitch tuning system for [`Harmonium`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TuningSystem {
    /// 12-tone equal temperament (`0..12` semitones per octave).
    TwelveTet,
    /// Bharata 22-Shruti just intonation (`0..22` shrutis per octave).
    Shruti22,
}

/// Free-reed multiplicity per key voice.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReedBankMode {
    /// One free reed per voice.
    Single,
    /// Two free reeds with subtle reed-beat detune (`±0.5 * detune`).
    Dual,
    /// Three free reeds (center + `±detune`).
    Triple,
}

/// Configuration for one of the 4 independent drone coupler stops.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DroneStop {
    /// Whether this drone stop is engaged.
    pub enabled: bool,
    /// Scale degree (`0..12` for TwelveTet, `0..22` for Shruti22).
    pub degree: u8,
    /// Octave shift relative to `sa_freq_hz` (`-3..=3`).
    pub octave_offset: i8,
    /// Drone stop level (`[0.0, 1.0]`).
    pub gain: f64,
}

impl DroneStop {
    /// Validate drone stop parameters against `tuning`.
    pub fn validate(&self, tuning: TuningSystem) -> Result<Self, InstrumentError> {
        let max_deg = match tuning {
            TuningSystem::TwelveTet => 12,
            TuningSystem::Shruti22 => 22,
        };
        if self.degree >= max_deg {
            return Err(InstrumentError::OutOfRange {
                field: "drone_stop.degree",
                detail: format!("must be < {max_deg}, got {}", self.degree),
            });
        }
        if !(-3..=3).contains(&self.octave_offset) {
            return Err(InstrumentError::OutOfRange {
                field: "drone_stop.octave_offset",
                detail: format!("must be in [-3, 3], got {}", self.octave_offset),
            });
        }
        let gain = validate_range_finite("drone_stop.gain", self.gain, 0.0, 1.0)?;
        Ok(Self {
            enabled: self.enabled,
            degree: self.degree,
            octave_offset: self.octave_offset,
            gain,
        })
    }
}

/// Configuration for a [`Harmonium`] free-reed synthesizer.
#[derive(Debug, Clone, PartialEq)]
pub struct HarmoniumConfig {
    /// Sample rate in Hz (`[8_000.0, 384_000.0]`).
    pub sample_rate_hz: f64,
    /// Tonic *Sa* reference frequency in Hz (`[20.0, (sr * 0.45).min(20_000.0)]`).
    pub sa_freq_hz: f64,
    /// Tuning system (`Shruti22` or `TwelveTet`).
    pub tuning: TuningSystem,
    /// Free-reed bank mode (`Single`, `Dual`, `Triple`).
    pub reed_mode: ReedBankMode,
    /// Subtle reed-beat detune in cents (`[0.0, MAX_DETUNE_CENTS]`).
    pub reed_detune_cents: f64,
    /// Whether the octave coupler (-1 octave bass reed) is engaged.
    pub octave_coupler: bool,
    /// Bellows capacity scaling air decay (`[0.1, 4.0]`).
    pub bellows_capacity: f64,
    /// Natural bellows bleed rate per second (`[0.01, 5.0]`).
    pub bellows_leak_rate: f64,
    /// Passive wooden cabinet formant resonators (`<= MAX_FORMANTS = 16`).
    pub box_formants: Vec<FormantSpec>,
    /// Blend of wooden cabinet resonance (`[0.0, 1.0]`).
    pub box_mix: f64,
}

impl HarmoniumConfig {
    /// Default wooden box formants adapted for `sample_rate_hz`.
    pub fn default_box_formants_for(
        sample_rate_hz: f64,
    ) -> Result<Vec<FormantSpec>, InstrumentError> {
        let sr = validate_sample_rate(sample_rate_hz)?;
        let nyq_safe = (sr * 0.42).min(20_000.0);
        let specs = [
            FormantSpec {
                freq_hz: 220.0,
                bandwidth_hz: 90.0,
                gain: 0.9,
            },
            FormantSpec {
                freq_hz: 490.0,
                bandwidth_hz: 140.0,
                gain: 1.25,
            },
            FormantSpec {
                freq_hz: 1_100.0,
                bandwidth_hz: 210.0,
                gain: 1.10,
            },
            FormantSpec {
                freq_hz: 2_150.0,
                bandwidth_hz: 320.0,
                gain: 0.85,
            },
        ];
        Ok(specs
            .into_iter()
            .filter(|s| s.freq_hz <= nyq_safe)
            .collect())
    }

    /// Sensible default Harmonium configuration tuned to C4 *Sa* (`261.63 Hz`).
    pub fn default_for(sample_rate_hz: f64) -> Result<Self, InstrumentError> {
        let sr = validate_sample_rate(sample_rate_hz)?;
        let box_formants = Self::default_box_formants_for(sr)?;
        Ok(Self {
            sample_rate_hz: sr,
            sa_freq_hz: 261.625_565_300_598_6_f64.min(sr * 0.40),
            tuning: TuningSystem::Shruti22,
            reed_mode: ReedBankMode::Dual,
            reed_detune_cents: 4.5,
            octave_coupler: false,
            bellows_capacity: 1.0,
            bellows_leak_rate: 0.45,
            box_formants,
            box_mix: 0.55,
        })
    }

    /// Validate and canonicalize all fields (`-0.0` / subnormals flushed).
    pub fn validate(&self) -> Result<Self, InstrumentError> {
        let sample_rate_hz = validate_sample_rate(self.sample_rate_hz)?;
        let sa_freq_hz = validate_frequency_hz("sa_freq_hz", self.sa_freq_hz, sample_rate_hz)?;
        let reed_detune_cents = validate_range_finite(
            "reed_detune_cents",
            self.reed_detune_cents,
            0.0,
            MAX_DETUNE_CENTS,
        )?;
        let bellows_capacity =
            validate_positive_range_finite("bellows_capacity", self.bellows_capacity, 0.1, 4.0)?;
        let bellows_leak_rate = validate_positive_range_finite(
            "bellows_leak_rate",
            self.bellows_leak_rate,
            0.01,
            5.0,
        )?;
        let box_mix = validate_range_finite("box_mix", self.box_mix, 0.0, 1.0)?;

        if self.box_formants.len() > MAX_FORMANTS {
            return Err(InstrumentError::LimitExceeded {
                limit: "MAX_FORMANTS",
                actual: self.box_formants.len(),
                max: MAX_FORMANTS,
            });
        }
        let mut box_formants = Vec::with_capacity(self.box_formants.len());
        for spec in &self.box_formants {
            box_formants.push(spec.validate(sample_rate_hz)?);
        }

        Ok(Self {
            sample_rate_hz,
            sa_freq_hz,
            tuning: self.tuning,
            reed_mode: self.reed_mode,
            reed_detune_cents,
            octave_coupler: self.octave_coupler,
            bellows_capacity,
            bellows_leak_rate,
            box_formants,
            box_mix,
        })
    }
}

#[derive(Debug, Clone, Copy)]
struct HarmoniumVoice {
    active: bool,
    releasing: bool,
    degree: u8,
    octave_offset: i8,
    base_freq_hz: f64,
    velocity: f64,
    envelope: f64,
    age: u64,
    phases: [f64; 4], // up to 3 reeds + 1 octave coupler
}

impl HarmoniumVoice {
    const fn empty() -> Self {
        Self {
            active: false,
            releasing: false,
            degree: 0,
            octave_offset: 0,
            base_freq_hz: 261.625_565_300_598_6,
            velocity: 0.0,
            envelope: 0.0,
            age: 0,
            phases: [0.0; 4],
        }
    }
}

#[derive(Debug, Clone, Copy)]
struct DroneSlot {
    stop: DroneStop,
    freq_hz: f64,
    phases: [f64; 3],
}

impl DroneSlot {
    const fn empty() -> Self {
        Self {
            stop: DroneStop {
                enabled: false,
                degree: 0,
                octave_offset: 0,
                gain: 0.0,
            },
            freq_hz: 261.625_565_300_598_6,
            phases: [0.0; 3],
        }
    }
}

/// Polyphonic hand-pumped Indian Harmonium synthesizer.
#[derive(Debug, Clone)]
pub struct Harmonium {
    sample_rate_hz: f64,
    sa_freq_hz: f64,
    tuning: TuningSystem,
    reed_mode: ReedBankMode,
    reed_detune_cents: f64,
    octave_coupler: bool,
    bellows_capacity: f64,
    bellows_leak_rate: f64,
    bellows_pressure: f64,
    pump_rate: f64,
    box_mix: f64,
    voices: [HarmoniumVoice; MAX_VOICES],
    drones: [DroneSlot; MAX_DRONE_STOPS],
    box_formants: FormantBank,
    dc_blocker: DcBlocker,
    note_counter: u64,
}

impl Harmonium {
    /// Construct a pre-allocated [`Harmonium`] with up to `MAX_VOICES = 32` voices.
    pub fn new(config: HarmoniumConfig) -> Result<Self, InstrumentError> {
        let cfg = config.validate()?;
        let box_formants = FormantBank::new(&cfg.box_formants, cfg.sample_rate_hz)?;
        let dc_blocker = DcBlocker::new(0.995)?;
        Ok(Self {
            sample_rate_hz: cfg.sample_rate_hz,
            sa_freq_hz: cfg.sa_freq_hz,
            tuning: cfg.tuning,
            reed_mode: cfg.reed_mode,
            reed_detune_cents: cfg.reed_detune_cents,
            octave_coupler: cfg.octave_coupler,
            bellows_capacity: cfg.bellows_capacity,
            bellows_leak_rate: cfg.bellows_leak_rate,
            bellows_pressure: 0.0,
            pump_rate: 0.0,
            box_mix: cfg.box_mix,
            voices: [HarmoniumVoice::empty(); MAX_VOICES],
            drones: [DroneSlot::empty(); MAX_DRONE_STOPS],
            box_formants,
            dc_blocker,
            note_counter: 0,
        })
    }

    /// Configured sample rate in Hz.
    #[inline]
    pub fn sample_rate_hz(&self) -> f64 {
        self.sample_rate_hz
    }

    /// Current bellows pressure in `[0.0, 1.5]`.
    #[inline]
    pub fn bellows_pressure(&self) -> f64 {
        self.bellows_pressure
    }

    /// Active tuning system (`Shruti22` or `TwelveTet`).
    #[inline]
    pub fn tuning(&self) -> TuningSystem {
        self.tuning
    }

    /// Inspect one of the `MAX_DRONE_STOPS = 4` drone stop configurations.
    pub fn drone_stop(&self, index: usize) -> Result<DroneStop, InstrumentError> {
        if index >= MAX_DRONE_STOPS {
            return Err(InstrumentError::InvalidVoiceIndex {
                index,
                max: MAX_DRONE_STOPS,
            });
        }
        Ok(self.drones[index].stop)
    }

    /// Count of currently sounding voices (`<= MAX_VOICES = 32`).
    pub fn active_voice_count(&self) -> usize {
        self.voices.iter().filter(|v| v.active).count()
    }

    /// Compute the frequency in Hz for `(degree, octave_offset)` under the active
    /// tuning system (`Shruti22` or `TwelveTet`), clamped to `[MIN_FREQ_HZ, (sr * 0.45).min(MAX_FREQ_HZ)]`.
    pub fn tuning_freq_hz(&self, degree: u8, octave_offset: i8) -> Result<f64, InstrumentError> {
        if !(-3..=3).contains(&octave_offset) {
            return Err(InstrumentError::OutOfRange {
                field: "octave_offset",
                detail: format!("must be in [-3, 3], got {octave_offset}"),
            });
        }
        let ratio = match self.tuning {
            TuningSystem::TwelveTet => {
                if degree >= 12 {
                    return Err(InstrumentError::OutOfRange {
                        field: "degree",
                        detail: format!("TwelveTet degree must be < 12, got {degree}"),
                    });
                }
                2.0_f64.powf((degree as f64) / 12.0)
            }
            TuningSystem::Shruti22 => {
                if degree >= 22 {
                    return Err(InstrumentError::OutOfRange {
                        field: "degree",
                        detail: format!("Shruti22 degree must be < 22, got {degree}"),
                    });
                }
                SHRUTI_22_RATIOS[degree as usize]
            }
        };
        let oct_mult = 2.0_f64.powi(octave_offset as i32);
        clamp_derived_freq_hz(self.sa_freq_hz * ratio * oct_mult, self.sample_rate_hz)
    }

    /// Transactionally switch between `Shruti22` and `TwelveTet` tuning, retuning
    /// valid active voices and drone stops and releasing/disabling any slot whose
    /// degree is out of domain (`>= 12`) when switching to `TwelveTet`.
    pub fn set_tuning(&mut self, tuning: TuningSystem) {
        self.tuning = tuning;
        for i in 0..MAX_VOICES {
            if !self.voices[i].active {
                continue;
            }
            if let Ok(freq_hz) =
                self.tuning_freq_hz(self.voices[i].degree, self.voices[i].octave_offset)
            {
                self.voices[i].base_freq_hz = freq_hz;
            } else {
                self.voices[i].active = false;
                self.voices[i].releasing = false;
                self.voices[i].envelope = 0.0;
            }
        }
        for i in 0..MAX_DRONE_STOPS {
            let deg = self.drones[i].stop.degree;
            let oct = self.drones[i].stop.octave_offset;
            if let Ok(freq_hz) = self.tuning_freq_hz(deg, oct) {
                self.drones[i].freq_hz = freq_hz;
            } else {
                self.drones[i].stop.enabled = false;
                self.drones[i].stop.degree = 0;
                self.drones[i].freq_hz = self
                    .tuning_freq_hz(0, oct)
                    .unwrap_or(self.sa_freq_hz);
            }
        }
    }

    /// Transactionally set reed bank multiplicity and detune (`[0.0, MAX_DETUNE_CENTS]`).
    pub fn set_reed_bank(
        &mut self,
        mode: ReedBankMode,
        detune_cents: f64,
        octave_coupler: bool,
    ) -> Result<(), InstrumentError> {
        let detune =
            validate_range_finite("reed_detune_cents", detune_cents, 0.0, MAX_DETUNE_CENTS)?;
        self.reed_mode = mode;
        self.reed_detune_cents = detune;
        self.octave_coupler = octave_coupler;
        Ok(())
    }

    /// Add an instantaneous bellows hand-pump impulse (`[0.0, 1.5]`), clamping reservoir to `1.5`.
    pub fn pump_bellows(&mut self, impulse: f64) -> Result<(), InstrumentError> {
        let imp = validate_range_finite("bellows_impulse", impulse, 0.0, 1.5)?;
        self.bellows_pressure = flush_denormal_unchecked((self.bellows_pressure + imp).min(1.5));
        Ok(())
    }

    /// Set continuous bellows pumping rate (`[0.0, 4.0]`).
    pub fn set_pump_rate(&mut self, rate: f64) -> Result<(), InstrumentError> {
        let r = validate_range_finite("pump_rate", rate, 0.0, 4.0)?;
        self.pump_rate = r;
        Ok(())
    }

    /// Transactionally configure one of the `MAX_DRONE_STOPS = 4` drone coupler stops.
    pub fn set_drone_stop(
        &mut self,
        index: usize,
        stop: DroneStop,
    ) -> Result<(), InstrumentError> {
        if index >= MAX_DRONE_STOPS {
            return Err(InstrumentError::InvalidVoiceIndex {
                index,
                max: MAX_DRONE_STOPS,
            });
        }
        let validated = stop.validate(self.tuning)?;
        let freq_hz = self.tuning_freq_hz(validated.degree, validated.octave_offset)?;
        self.drones[index].stop = validated;
        self.drones[index].freq_hz = freq_hz;
        Ok(())
    }

    /// Transactionally press a harmonium key (`velocity in [0.0, 1.0]`), allocating
    /// within the pre-allocated `MAX_VOICES = 32` pool with deterministic age stealing.
    pub fn note_on(
        &mut self,
        degree: u8,
        octave_offset: i8,
        velocity: f64,
    ) -> Result<(), InstrumentError> {
        let vel = validate_range_finite("velocity", velocity, 0.0, 1.0)?;
        let freq_hz = self.tuning_freq_hz(degree, octave_offset)?;

        if vel == 0.0 {
            self.release_matching_voice(degree, octave_offset);
            return Ok(());
        }

        self.note_counter = self.note_counter.wrapping_add(1);
        let age = self.note_counter;

        // Reuse existing slot for same key, else free slot, else oldest active slot
        let mut target_idx = self
            .voices
            .iter()
            .position(|v| v.active && v.degree == degree && v.octave_offset == octave_offset);
        if target_idx.is_none() {
            target_idx = self.voices.iter().position(|v| !v.active);
        }
        if target_idx.is_none() {
            target_idx = self
                .voices
                .iter()
                .enumerate()
                .min_by_key(|(_, v)| v.age)
                .map(|(i, _)| i);
        }

        if let Some(idx) = target_idx {
            let v = &mut self.voices[idx];
            v.active = true;
            v.releasing = false;
            v.degree = degree;
            v.octave_offset = octave_offset;
            v.base_freq_hz = freq_hz;
            v.velocity = vel;
            v.age = age;
        }
        Ok(())
    }

    /// Release a sounding key cleanly (validates parameters transactionally).
    pub fn note_off(&mut self, degree: u8, octave_offset: i8) -> Result<(), InstrumentError> {
        let _ = self.tuning_freq_hz(degree, octave_offset)?;
        self.release_matching_voice(degree, octave_offset);
        Ok(())
    }

    fn release_matching_voice(&mut self, degree: u8, octave_offset: i8) {
        for v in &mut self.voices {
            if v.active && v.degree == degree && v.octave_offset == octave_offset {
                v.releasing = true;
            }
        }
    }

    /// Silence all keys, drones, bellows, and cabinet filter state without reallocating.
    pub fn reset(&mut self) {
        for v in &mut self.voices {
            *v = HarmoniumVoice::empty();
        }
        for d in &mut self.drones {
            d.phases = [0.0; 3];
        }
        self.bellows_pressure = 0.0;
        self.pump_rate = 0.0;
        self.box_formants.reset();
        self.dc_blocker.reset();
        self.note_counter = 0;
    }

    #[inline]
    fn eval_free_reed(phase: &mut f64, freq_hz: f64, sr: f64, pressure: f64) -> f64 {
        *phase = (*phase + freq_hz / sr).fract();
        let w = 2.0 * PI * *phase;
        // Free reed asymmetric pressure-driven timbre: brightness scales with pressure
        let s1 = w.sin();
        let s2 = (2.0 * w).sin();
        let s3 = (3.0 * w).sin();
        let brightness = (pressure * 0.75).clamp(0.0, 1.0);
        let raw = s1 + 0.40 * brightness * s2 + 0.22 * brightness * s3;
        flush_denormal_unchecked(raw * 0.62)
    }

    /// Synthesize one audio sample with zero heap allocation.
    #[inline]
    pub fn process_sample(&mut self) -> Result<f64, InstrumentError> {
        let sr = self.sample_rate_hz;
        let detune_ratio_pos = cents_to_ratio(self.reed_detune_cents)?;
        let detune_ratio_neg = cents_to_ratio(-self.reed_detune_cents)?;
        let dual_pos = cents_to_ratio(0.5 * self.reed_detune_cents)?;
        let dual_neg = cents_to_ratio(-0.5 * self.reed_detune_cents)?;

        // Count active load for coupled bellows drain
        let active_voices = self.voices.iter().filter(|v| v.active).count() as f64;
        let active_drones = self
            .drones
            .iter()
            .filter(|d| d.stop.enabled && d.stop.gain > 0.0)
            .count() as f64;
        let air_load = active_voices * 0.09 + active_drones * 0.06;

        let drain = (self.bellows_leak_rate + air_load) * self.bellows_pressure;
        let next_pressure = (self.bellows_pressure + (self.pump_rate - drain) / (sr * self.bellows_capacity))
            .clamp(0.0, 1.5);
        self.bellows_pressure = flush_denormal_unchecked(next_pressure);

        let p_eff = self.bellows_pressure;
        let attack_step = (1.0 / (0.012 * sr)).min(1.0);
        let release_step = (1.0 / (0.045 * sr)).min(1.0);

        let mut mix = 0.0;

        for voice in &mut self.voices {
            if !voice.active {
                continue;
            }
            if voice.releasing {
                voice.envelope = flush_denormal_unchecked((voice.envelope - release_step).max(0.0));
                if voice.envelope == 0.0 {
                    voice.active = false;
                    voice.releasing = false;
                    continue;
                }
            } else {
                voice.envelope = (voice.envelope + attack_step).min(1.0);
            }

            let f0 = clamp_derived_freq_hz(voice.base_freq_hz, sr)?;
            let reed_sum = match self.reed_mode {
                ReedBankMode::Single => {
                    Self::eval_free_reed(&mut voice.phases[0], f0, sr, p_eff)
                }
                ReedBankMode::Dual => {
                    let fp = clamp_derived_freq_hz(f0 * dual_pos, sr)?;
                    let fn_ = clamp_derived_freq_hz(f0 * dual_neg, sr)?;
                    0.5 * (Self::eval_free_reed(&mut voice.phases[0], fp, sr, p_eff)
                        + Self::eval_free_reed(&mut voice.phases[1], fn_, sr, p_eff))
                }
                ReedBankMode::Triple => {
                    let fp = clamp_derived_freq_hz(f0 * detune_ratio_pos, sr)?;
                    let fn_ = clamp_derived_freq_hz(f0 * detune_ratio_neg, sr)?;
                    (Self::eval_free_reed(&mut voice.phases[0], f0, sr, p_eff)
                        + Self::eval_free_reed(&mut voice.phases[1], fp, sr, p_eff)
                        + Self::eval_free_reed(&mut voice.phases[2], fn_, sr, p_eff))
                        / 3.0
                }
            };

            let coupled = if self.octave_coupler {
                let f_sub = clamp_derived_freq_hz(f0 * 0.5, sr)?;
                0.72 * reed_sum
                    + 0.28 * Self::eval_free_reed(&mut voice.phases[3], f_sub, sr, p_eff)
            } else {
                reed_sum
            };

            mix += coupled * voice.envelope * voice.velocity * p_eff;
        }

        for drone in &mut self.drones {
            if !drone.stop.enabled || drone.stop.gain == 0.0 {
                continue;
            }
            let f0 = clamp_derived_freq_hz(drone.freq_hz, sr)?;
            let f_det = clamp_derived_freq_hz(f0 * dual_pos, sr)?;
            let d_sig = 0.5
                * (Self::eval_free_reed(&mut drone.phases[0], f0, sr, p_eff)
                    + Self::eval_free_reed(&mut drone.phases[1], f_det, sr, p_eff));
            mix += d_sig * drone.stop.gain * p_eff;
        }

        if !mix.is_finite() {
            return Err(InstrumentError::NonFiniteOutput);
        }

        let scaled = mix * 0.35;
        let box_res = self.box_formants.process(scaled)?;
        let out = (1.0 - self.box_mix) * scaled + self.box_mix * box_res;
        let blocked = self.dc_blocker.process(out)?;
        safe_soft_clip(blocked)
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
