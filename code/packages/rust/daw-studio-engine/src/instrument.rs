//! Unified adapter composing all 18 synthesis and Indian classical instruments
//! across `synth-subtractive`, `synth-fm-wavetable`, `synth-physical-granular`,
//! `indian-music-theory`, `indian-plucked-drone`, `indian-wind-bowed-reed`,
//! `indian-percussion`, and `midi-core` (`DAW07`).

use std::f64::consts::TAU;

use indian_music_theory::{shruti_frequency_hz, DEFAULT_SA_HZ};
use indian_percussion::{Bol, PercussionInstrument};
use indian_plucked_drone::{
    SantoorConfig, SantoorSynth, SarodConfig, SarodSynth, SitarConfig, SitarSynth, TanpuraConfig,
    TanpuraSynth, TanpuraTuning, VeenaConfig, VeenaSynth, VeenaVariant,
};
use indian_wind_bowed_reed::{
    Bansuri, BansuriConfig, Harmonium, HarmoniumConfig, Sarangi, SarangiConfig, Shehnai,
    ShehnaiConfig, TuningSystem,
};
use midi_core::{mpe_note_frequency_hz, semitones_to_pitch_bend_14};
use synth_fm_wavetable::{FmWavetableSynth, SynthConfig as FmSynthConfig};
use synth_physical_granular::{
    GranularConfig, GranularSynth, KarplusStrongConfig, KarplusStrongString, ModalMode,
    ModalResonator,
};
use synth_subtractive::{SubtractiveSynth, SubtractiveSynthConfig};

use crate::error::{flush_denormal_unchecked, StudioError, SUB_BLOCK_FRAMES};
use crate::model::InstrumentKind;

/// Canonical 16-entry MIDI-to-*Bol* table used when MIDI note clips drive percussion tracks.
const MIDI_NOTE_BOLS: [Bol; 16] = [
    Bol::Dha,
    Bol::Dhin,
    Bol::Na,
    Bol::Tin,
    Bol::Ta,
    Bol::Tun,
    Bol::Te,
    Bol::Ti,
    Bol::Re,
    Bol::Ge,
    Bol::Ghe,
    Bol::Ke,
    Bol::Ka,
    Bol::Kat,
    Bol::Tit,
    Bol::Tirakit,
];

/// Pre-allocated scratch buffers so instrument rendering never allocates in audio loops.
pub struct InstrumentScratch {
    pub mono: Vec<f64>,
    pub modal: Vec<f64>,
    pub gran_l: Vec<f64>,
    pub gran_r: Vec<f64>,
}

impl InstrumentScratch {
    /// Allocate zeroed buffers sized to `SUB_BLOCK_FRAMES` (`4096`).
    #[must_use]
    pub fn new() -> Self {
        Self {
            mono: vec![0.0; SUB_BLOCK_FRAMES],
            modal: vec![0.0; SUB_BLOCK_FRAMES],
            gran_l: vec![0.0; SUB_BLOCK_FRAMES],
            gran_r: vec![0.0; SUB_BLOCK_FRAMES],
        }
    }
}

impl Default for InstrumentScratch {
    fn default() -> Self {
        Self::new()
    }
}

/// Convert MIDI note + pitch bend (cents) to frequency via `midi-core` MPE tuning,
/// clamped safely below Nyquist for waveguide/modal instruments.
fn midi_note_freq_hz(note: u8, pitch_bend_cents: f64, sample_rate_hz: f64) -> Result<f64, StudioError> {
    let bend_semis = (pitch_bend_cents / 100.0).clamp(-48.0, 48.0);
    let bend_14 = semitones_to_pitch_bend_14(bend_semis, 48)
        .map_err(|e| StudioError::InstrumentFailure(format!("pitch bend conversion failed: {e}")))?;
    let freq = mpe_note_frequency_hz(note, bend_14, 48, 440.0)
        .map_err(|e| StudioError::InstrumentFailure(format!("note frequency conversion failed: {e}")))?;
    Ok(freq.clamp(24.0, (sample_rate_hz * 0.40).max(24.0)))
}

/// Map a MIDI note (`0..=127`) to `(degree, octave_offset)` relative to C4 (`60`) for 12-TET Harmonium.
fn midi_note_to_harmonium_key(note: u8) -> (u8, i8) {
    let rel = i32::from(note) - 60;
    let octave = rel.div_euclid(12).clamp(-3, 3) as i8;
    let degree = rel.rem_euclid(12) as u8;
    (degree, octave)
}

/// Live stateful wrapper around any of the 18 [`InstrumentKind`] synthesizers.
#[derive(Debug, Clone)]
pub enum TrackInstrument {
    Subtractive(Box<SubtractiveSynth>),
    FmWavetable(Box<FmWavetableSynth>),
    PhysicalGranular {
        string: Box<KarplusStrongString>,
        modal: Box<ModalResonator>,
        granular: Box<GranularSynth>,
        active_notes: usize,
        granular_gate: f64,
        sample_rate_hz: f64,
        pluck_counter: u64,
    },
    Tanpura {
        synth: Box<TanpuraSynth>,
        active_notes: usize,
    },
    Sitar(Box<SitarSynth>),
    Sarod(Box<SarodSynth>),
    Veena {
        synth: Box<VeenaSynth>,
        sample_rate_hz: f64,
    },
    Santoor(Box<SantoorSynth>),
    Bansuri {
        synth: Box<Bansuri>,
        active_notes: usize,
    },
    Shehnai {
        synth: Box<Shehnai>,
        active_notes: usize,
    },
    Harmonium {
        synth: Box<Harmonium>,
        active_notes: usize,
    },
    Sarangi {
        synth: Box<Sarangi>,
        active_notes: usize,
    },
    Percussion(Box<PercussionInstrument>),
}

impl TrackInstrument {
    /// Construct a validated instrument instance at `sample_rate_hz` ready for deterministic playback.
    pub fn new(kind: InstrumentKind, sample_rate_hz: f64, seed: u64) -> Result<Self, StudioError> {
        let sa_hz = shruti_frequency_hz(0, DEFAULT_SA_HZ, 0)
            .map_err(|e| StudioError::InstrumentFailure(format!("shruti tonic error: {e}")))?
            .min(sample_rate_hz * 0.20);
        let sa_low = (sa_hz * 0.5).max(65.41);

        match kind {
            InstrumentKind::Subtractive => {
                let cfg = SubtractiveSynthConfig {
                    seed,
                    ..SubtractiveSynthConfig::default()
                };
                let synth = SubtractiveSynth::new(sample_rate_hz, cfg)
                    .map_err(|e| StudioError::InstrumentFailure(format!("SubtractiveSynth: {e}")))?;
                Ok(Self::Subtractive(Box::new(synth)))
            }
            InstrumentKind::FmWavetable => {
                let synth = FmWavetableSynth::new(sample_rate_hz, FmSynthConfig::default())
                    .map_err(|e| StudioError::InstrumentFailure(format!("FmWavetableSynth: {e}")))?;
                Ok(Self::FmWavetable(Box::new(synth)))
            }
            InstrumentKind::PhysicalGranular => {
                let freq = 220.0_f64.min(sample_rate_hz * 0.35);
                let string = KarplusStrongString::new(
                    sample_rate_hz,
                    KarplusStrongConfig {
                        frequency_hz: freq,
                        min_frequency_hz: Some(24.0),
                        ..KarplusStrongConfig::default()
                    },
                )
                .map_err(|e| StudioError::InstrumentFailure(format!("KarplusStrongString: {e}")))?;
                let modes = [
                    ModalMode {
                        freq_hz: 220.0_f64.min(sample_rate_hz * 0.40),
                        decay_seconds: 0.75,
                        amplitude: 0.45,
                    },
                    ModalMode {
                        freq_hz: 440.0_f64.min(sample_rate_hz * 0.40),
                        decay_seconds: 0.50,
                        amplitude: 0.30,
                    },
                ];
                let modal = ModalResonator::new(sample_rate_hz, &modes)
                    .map_err(|e| StudioError::InstrumentFailure(format!("ModalResonator: {e}")))?;
                let source: Vec<f64> = (0..256)
                    .map(|i| {
                        let phase = TAU * (i as f64) / 256.0;
                        0.6 * phase.sin() + 0.3 * (2.0 * phase).sin()
                    })
                    .collect();
                let granular = GranularSynth::new(
                    sample_rate_hz,
                    &source,
                    GranularConfig {
                        gain: 0.45,
                        seed,
                        ..GranularConfig::default()
                    },
                )
                .map_err(|e| StudioError::InstrumentFailure(format!("GranularSynth: {e}")))?;
                Ok(Self::PhysicalGranular {
                    string: Box::new(string),
                    modal: Box::new(modal),
                    granular: Box::new(granular),
                    active_notes: 0,
                    granular_gate: 0.0,
                    sample_rate_hz,
                    pluck_counter: seed ^ 0xA5A5_5A5A_0000_0001,
                })
            }
            InstrumentKind::Tanpura => {
                let mut cfg = TanpuraConfig::new(sa_low, TanpuraTuning::PaSaSaSa);
                cfg.seed = seed;
                let mut synth = TanpuraSynth::new(sample_rate_hz, cfg)
                    .map_err(|e| StudioError::InstrumentFailure(format!("TanpuraSynth: {e}")))?;
                synth.set_auto_cycle(false);
                Ok(Self::Tanpura {
                    synth: Box::new(synth),
                    active_notes: 0,
                })
            }
            InstrumentKind::Sitar => {
                let mut cfg = SitarConfig::yaman_11(sa_hz);
                cfg.seed = seed;
                let synth = SitarSynth::new(sample_rate_hz, cfg)
                    .map_err(|e| StudioError::InstrumentFailure(format!("SitarSynth: {e}")))?;
                Ok(Self::Sitar(Box::new(synth)))
            }
            InstrumentKind::Sarod => {
                let mut cfg = SarodConfig::new(sa_hz);
                cfg.seed = seed;
                let synth = SarodSynth::new(sample_rate_hz, cfg)
                    .map_err(|e| StudioError::InstrumentFailure(format!("SarodSynth: {e}")))?;
                Ok(Self::Sarod(Box::new(synth)))
            }
            InstrumentKind::Veena => {
                let mut cfg = VeenaConfig::new(VeenaVariant::Rudra, sa_low);
                cfg.seed = seed;
                let synth = VeenaSynth::new(sample_rate_hz, cfg)
                    .map_err(|e| StudioError::InstrumentFailure(format!("VeenaSynth: {e}")))?;
                Ok(Self::Veena {
                    synth: Box::new(synth),
                    sample_rate_hz,
                })
            }
            InstrumentKind::Santoor => {
                let mut cfg = SantoorConfig::standard_10_courses(sa_hz);
                cfg.seed = seed;
                let synth = SantoorSynth::new(sample_rate_hz, cfg)
                    .map_err(|e| StudioError::InstrumentFailure(format!("SantoorSynth: {e}")))?;
                Ok(Self::Santoor(Box::new(synth)))
            }
            InstrumentKind::Bansuri => {
                let mut cfg = BansuriConfig::default_for(sample_rate_hz)
                    .map_err(|e| StudioError::InstrumentFailure(format!("BansuriConfig: {e}")))?;
                cfg.seed = seed;
                cfg.breath_pressure = 0.0;
                let synth = Bansuri::new(cfg)
                    .map_err(|e| StudioError::InstrumentFailure(format!("Bansuri: {e}")))?;
                Ok(Self::Bansuri {
                    synth: Box::new(synth),
                    active_notes: 0,
                })
            }
            InstrumentKind::Shehnai => {
                let mut cfg = ShehnaiConfig::default_for(sample_rate_hz)
                    .map_err(|e| StudioError::InstrumentFailure(format!("ShehnaiConfig: {e}")))?;
                cfg.seed = seed;
                cfg.breath_pressure = 0.0;
                let synth = Shehnai::new(cfg)
                    .map_err(|e| StudioError::InstrumentFailure(format!("Shehnai: {e}")))?;
                Ok(Self::Shehnai {
                    synth: Box::new(synth),
                    active_notes: 0,
                })
            }
            InstrumentKind::Harmonium => {
                let mut cfg = HarmoniumConfig::default_for(sample_rate_hz)
                    .map_err(|e| StudioError::InstrumentFailure(format!("HarmoniumConfig: {e}")))?;
                cfg.tuning = TuningSystem::TwelveTet;
                let synth = Harmonium::new(cfg)
                    .map_err(|e| StudioError::InstrumentFailure(format!("Harmonium: {e}")))?;
                Ok(Self::Harmonium {
                    synth: Box::new(synth),
                    active_notes: 0,
                })
            }
            InstrumentKind::Sarangi => {
                let mut cfg = SarangiConfig::default_for(sample_rate_hz)
                    .map_err(|e| StudioError::InstrumentFailure(format!("SarangiConfig: {e}")))?;
                cfg.seed = seed;
                cfg.bow_force = 0.0;
                cfg.bow_velocity = 0.0;
                let synth = Sarangi::new(cfg)
                    .map_err(|e| StudioError::InstrumentFailure(format!("Sarangi: {e}")))?;
                Ok(Self::Sarangi {
                    synth: Box::new(synth),
                    active_notes: 0,
                })
            }
            InstrumentKind::Tabla => Ok(Self::Percussion(Box::new(
                PercussionInstrument::tabla_default(sample_rate_hz)
                    .map_err(|e| StudioError::InstrumentFailure(format!("Tabla: {e}")))?,
            ))),
            InstrumentKind::Mridangam => Ok(Self::Percussion(Box::new(
                PercussionInstrument::mridangam_default(sample_rate_hz)
                    .map_err(|e| StudioError::InstrumentFailure(format!("Mridangam: {e}")))?,
            ))),
            InstrumentKind::Pakhawaj => Ok(Self::Percussion(Box::new(
                PercussionInstrument::pakhawaj_default(sample_rate_hz)
                    .map_err(|e| StudioError::InstrumentFailure(format!("Pakhawaj: {e}")))?,
            ))),
            InstrumentKind::Ghatam => Ok(Self::Percussion(Box::new(
                PercussionInstrument::ghatam_default(sample_rate_hz)
                    .map_err(|e| StudioError::InstrumentFailure(format!("Ghatam: {e}")))?,
            ))),
            InstrumentKind::Kanjira => Ok(Self::Percussion(Box::new(
                PercussionInstrument::kanjira_default(sample_rate_hz)
                    .map_err(|e| StudioError::InstrumentFailure(format!("Kanjira: {e}")))?,
            ))),
            InstrumentKind::Dholak => Ok(Self::Percussion(Box::new(
                PercussionInstrument::dholak_default(sample_rate_hz)
                    .map_err(|e| StudioError::InstrumentFailure(format!("Dholak: {e}")))?,
            ))),
        }
    }

    /// Reset internal DSP delay lines, voices, and resonators to silence.
    pub fn reset(&mut self) {
        match self {
            Self::Subtractive(s) => s.reset(),
            Self::FmWavetable(s) => s.reset(),
            Self::PhysicalGranular {
                string,
                modal,
                granular,
                active_notes,
                granular_gate,
                ..
            } => {
                string.reset();
                modal.reset();
                granular.reset();
                *active_notes = 0;
                *granular_gate = 0.0;
            }
            Self::Tanpura {
                synth,
                active_notes,
            } => {
                synth.reset();
                synth.set_auto_cycle(false);
                *active_notes = 0;
            }
            Self::Sitar(s) => s.reset(),
            Self::Sarod(s) => s.reset(),
            Self::Veena { synth, .. } => synth.reset(),
            Self::Santoor(s) => s.reset(),
            Self::Bansuri {
                synth,
                active_notes,
            } => {
                synth.reset();
                let _ = synth.set_breath_pressure(0.0);
                *active_notes = 0;
            }
            Self::Shehnai {
                synth,
                active_notes,
            } => {
                synth.reset();
                let _ = synth.set_breath_pressure(0.0);
                *active_notes = 0;
            }
            Self::Harmonium {
                synth,
                active_notes,
            } => {
                synth.reset();
                *active_notes = 0;
            }
            Self::Sarangi {
                synth,
                active_notes,
            } => {
                synth.reset();
                let _ = synth.set_bow(0.0, 0.0);
                *active_notes = 0;
            }
            Self::Percussion(p) => p.reset(),
        }
    }

    /// Dispatch a sample-accurate MIDI/MPE note-on event.
    pub fn note_on(
        &mut self,
        channel: u8,
        note: u8,
        velocity: f64,
        pitch_bend_cents: f64,
    ) -> Result<(), StudioError> {
        let vel = velocity.clamp(0.0, 1.0);
        match self {
            Self::Subtractive(s) => {
                s.set_pitch_bend(channel, (pitch_bend_cents / 100.0).clamp(-96.0, 96.0))
                    .map_err(|e| StudioError::InstrumentFailure(e.to_string()))?;
                s.note_on(channel, note, vel)
                    .map_err(|e| StudioError::InstrumentFailure(e.to_string()))
            }
            Self::FmWavetable(s) => {
                s.set_pitch_bend(channel, (pitch_bend_cents / 100.0).clamp(-96.0, 96.0))
                    .map_err(|e| StudioError::InstrumentFailure(e.to_string()))?;
                s.note_on(channel, note, vel)
                    .map(|_| ())
                    .map_err(|e| StudioError::InstrumentFailure(e.to_string()))
            }
            Self::PhysicalGranular {
                string,
                modal,
                active_notes,
                granular_gate,
                sample_rate_hz,
                pluck_counter,
                ..
            } => {
                let freq = midi_note_freq_hz(note, pitch_bend_cents, *sample_rate_hz)?;
                *pluck_counter = pluck_counter.wrapping_add(1);
                string
                    .set_frequency(freq, 0.0)
                    .map_err(|e| StudioError::InstrumentFailure(e.to_string()))?;
                string
                    .pluck(vel, *pluck_counter)
                    .map_err(|e| StudioError::InstrumentFailure(e.to_string()))?;
                modal
                    .strike(vel * 0.4)
                    .map_err(|e| StudioError::InstrumentFailure(e.to_string()))?;
                *active_notes = active_notes.saturating_add(1);
                *granular_gate = vel;
                Ok(())
            }
            Self::Tanpura {
                synth,
                active_notes,
            } => {
                *active_notes = active_notes.saturating_add(1);
                synth.set_auto_cycle(true);
                synth
                    .trigger_next_pluck()
                    .map(|_| ())
                    .map_err(|e| StudioError::InstrumentFailure(e.to_string()))
            }
            Self::Sitar(s) => {
                let freq = midi_note_freq_hz(note, 0.0, s.sample_rate_hz())?;
                s.pluck_baj(freq, vel, 0.14)
                    .map_err(|e| StudioError::InstrumentFailure(e.to_string()))?;
                let meend = pitch_bend_cents.clamp(0.0, 700.0);
                s.set_meend_cents(meend)
                    .map_err(|e| StudioError::InstrumentFailure(e.to_string()))
            }
            Self::Sarod(s) => {
                let freq = midi_note_freq_hz(note, 0.0, s.sample_rate_hz())?;
                s.pluck_baj(freq, vel, 0.015)
                    .map_err(|e| StudioError::InstrumentFailure(e.to_string()))?;
                let meend = pitch_bend_cents.clamp(-700.0, 700.0);
                s.set_meend_cents(meend)
                    .map_err(|e| StudioError::InstrumentFailure(e.to_string()))
            }
            Self::Veena {
                synth,
                sample_rate_hz,
            } => {
                let freq = midi_note_freq_hz(note, 0.0, *sample_rate_hz)?;
                let _ = synth.set_base_deflection_cents(pitch_bend_cents.clamp(0.0, 700.0));
                synth
                    .pluck_melody(freq, vel)
                    .map_err(|e| StudioError::InstrumentFailure(e.to_string()))
            }
            Self::Santoor(s) => {
                let course_idx = (note as usize) % s.course_count().max(1);
                s.strike_course(course_idx, vel)
                    .map_err(|e| StudioError::InstrumentFailure(e.to_string()))
            }
            Self::Bansuri {
                synth,
                active_notes,
            } => {
                let freq = midi_note_freq_hz(note, 0.0, synth.sample_rate_hz())?;
                synth
                    .set_target_frequency(freq)
                    .map_err(|e| StudioError::InstrumentFailure(e.to_string()))?;
                synth
                    .set_meend_cents(pitch_bend_cents.clamp(-2400.0, 2400.0))
                    .map_err(|e| StudioError::InstrumentFailure(e.to_string()))?;
                synth
                    .set_breath_pressure((0.55 + 0.65 * vel).clamp(0.0, 1.5))
                    .map_err(|e| StudioError::InstrumentFailure(e.to_string()))?;
                *active_notes = active_notes.saturating_add(1);
                Ok(())
            }
            Self::Shehnai {
                synth,
                active_notes,
            } => {
                let freq = midi_note_freq_hz(note, 0.0, synth.sample_rate_hz())?;
                synth
                    .set_target_frequency(freq)
                    .map_err(|e| StudioError::InstrumentFailure(e.to_string()))?;
                synth
                    .set_meend_cents(pitch_bend_cents.clamp(-2400.0, 2400.0))
                    .map_err(|e| StudioError::InstrumentFailure(e.to_string()))?;
                synth
                    .set_breath_pressure((0.55 + 0.65 * vel).clamp(0.0, 1.5))
                    .map_err(|e| StudioError::InstrumentFailure(e.to_string()))?;
                *active_notes = active_notes.saturating_add(1);
                Ok(())
            }
            Self::Harmonium {
                synth,
                active_notes,
            } => {
                let (degree, octave) = midi_note_to_harmonium_key(note);
                synth
                    .pump_bellows(0.95)
                    .map_err(|e| StudioError::InstrumentFailure(e.to_string()))?;
                synth
                    .set_pump_rate(1.8)
                    .map_err(|e| StudioError::InstrumentFailure(e.to_string()))?;
                synth
                    .note_on(degree, octave, vel)
                    .map_err(|e| StudioError::InstrumentFailure(e.to_string()))?;
                *active_notes = active_notes.saturating_add(1);
                Ok(())
            }
            Self::Sarangi {
                synth,
                active_notes,
            } => {
                let freq = midi_note_freq_hz(note, 0.0, synth.sample_rate_hz())?;
                synth
                    .set_target_frequency(freq)
                    .map_err(|e| StudioError::InstrumentFailure(e.to_string()))?;
                synth
                    .set_meend_cents(pitch_bend_cents.clamp(-2400.0, 2400.0))
                    .map_err(|e| StudioError::InstrumentFailure(e.to_string()))?;
                synth
                    .set_bow(
                        (0.60 + 0.80 * vel).clamp(0.0, 2.0),
                        (0.35 + 0.45 * vel).clamp(-2.0, 2.0),
                    )
                    .map_err(|e| StudioError::InstrumentFailure(e.to_string()))?;
                *active_notes = active_notes.saturating_add(1);
                Ok(())
            }
            Self::Percussion(p) => {
                let bol = MIDI_NOTE_BOLS[(note as usize) % MIDI_NOTE_BOLS.len()];
                p.trigger_bol(bol, vel)
                    .map_err(|e| StudioError::InstrumentFailure(e.to_string()))
            }
        }
    }

    /// Dispatch a sample-accurate note-off event.
    pub fn note_off(&mut self, channel: u8, note: u8) -> Result<(), StudioError> {
        match self {
            Self::Subtractive(s) => s
                .note_off(channel, note)
                .map_err(|e| StudioError::InstrumentFailure(e.to_string())),
            Self::FmWavetable(s) => s
                .note_off(channel, note)
                .map(|_| ())
                .map_err(|e| StudioError::InstrumentFailure(e.to_string())),
            Self::PhysicalGranular { active_notes, .. } => {
                *active_notes = active_notes.saturating_sub(1);
                Ok(())
            }
            Self::Tanpura {
                synth,
                active_notes,
            } => {
                *active_notes = active_notes.saturating_sub(1);
                if *active_notes == 0 {
                    synth.set_auto_cycle(false);
                }
                Ok(())
            }
            Self::Sitar(_) | Self::Sarod(_) | Self::Veena { .. } | Self::Santoor(_) => Ok(()),
            Self::Bansuri {
                synth,
                active_notes,
            } => {
                *active_notes = active_notes.saturating_sub(1);
                if *active_notes == 0 {
                    synth
                        .set_breath_pressure(0.0)
                        .map_err(|e| StudioError::InstrumentFailure(e.to_string()))?;
                }
                Ok(())
            }
            Self::Shehnai {
                synth,
                active_notes,
            } => {
                *active_notes = active_notes.saturating_sub(1);
                if *active_notes == 0 {
                    synth
                        .set_breath_pressure(0.0)
                        .map_err(|e| StudioError::InstrumentFailure(e.to_string()))?;
                }
                Ok(())
            }
            Self::Harmonium {
                synth,
                active_notes,
            } => {
                let (degree, octave) = midi_note_to_harmonium_key(note);
                synth
                    .note_off(degree, octave)
                    .map_err(|e| StudioError::InstrumentFailure(e.to_string()))?;
                *active_notes = active_notes.saturating_sub(1);
                if *active_notes == 0 {
                    synth
                        .set_pump_rate(0.0)
                        .map_err(|e| StudioError::InstrumentFailure(e.to_string()))?;
                }
                Ok(())
            }
            Self::Sarangi {
                synth,
                active_notes,
            } => {
                *active_notes = active_notes.saturating_sub(1);
                if *active_notes == 0 {
                    synth
                        .set_bow(0.0, 0.0)
                        .map_err(|e| StudioError::InstrumentFailure(e.to_string()))?;
                }
                Ok(())
            }
            Self::Percussion(_) => Ok(()),
        }
    }

    /// Trigger an explicit Indian percussion *bol* stroke.
    pub fn trigger_bol(&mut self, bol: Bol, velocity: f64) -> Result<(), StudioError> {
        if let Self::Percussion(p) = self {
            p.trigger_bol(bol, velocity.clamp(0.0, 1.0))
                .map_err(|e| StudioError::InstrumentFailure(e.to_string()))?;
        }
        Ok(())
    }

    /// Render `out_l.len()` (`1..=SUB_BLOCK_FRAMES`) stereo frames into `out_l` and `out_r`.
    pub fn render_span(
        &mut self,
        out_l: &mut [f64],
        out_r: &mut [f64],
        scratch: &mut InstrumentScratch,
    ) -> Result<(), StudioError> {
        let len = out_l.len();
        if len == 0 {
            return Ok(());
        }
        debug_assert!(len <= SUB_BLOCK_FRAMES && out_r.len() == len);

        match self {
            Self::Subtractive(s) => s
                .render_block(out_l, out_r)
                .map_err(|e| StudioError::InstrumentFailure(e.to_string()))?,
            Self::FmWavetable(s) => s
                .render_block(out_l, out_r)
                .map_err(|e| StudioError::InstrumentFailure(e.to_string()))?,
            Self::PhysicalGranular {
                string,
                modal,
                granular,
                active_notes,
                granular_gate,
                ..
            } => {
                let m = &mut scratch.mono[..len];
                let res = &mut scratch.modal[..len];
                let gl = &mut scratch.gran_l[..len];
                let gr = &mut scratch.gran_r[..len];
                string
                    .process_block(None, m)
                    .map_err(|e| StudioError::InstrumentFailure(e.to_string()))?;
                modal
                    .process_block(m, res)
                    .map_err(|e| StudioError::InstrumentFailure(e.to_string()))?;
                granular
                    .render_block(gl, gr)
                    .map_err(|e| StudioError::InstrumentFailure(e.to_string()))?;
                let gran_scale = if *active_notes > 0 {
                    0.22 * *granular_gate
                } else {
                    *granular_gate *= 0.9;
                    if *granular_gate < 1.0e-6 {
                        *granular_gate = 0.0;
                    }
                    0.22 * *granular_gate
                };
                for i in 0..len {
                    let base = 0.65 * m[i] + 0.25 * res[i];
                    out_l[i] = flush_denormal_unchecked(base + gran_scale * gl[i]);
                    out_r[i] = flush_denormal_unchecked(base + gran_scale * gr[i]);
                }
            }
            Self::Tanpura { synth, .. } => {
                let m = &mut scratch.mono[..len];
                synth
                    .render_block(m)
                    .map_err(|e| StudioError::InstrumentFailure(e.to_string()))?;
                out_l.copy_from_slice(m);
                out_r.copy_from_slice(m);
            }
            Self::Sitar(s) => {
                let m = &mut scratch.mono[..len];
                s.render_block(m)
                    .map_err(|e| StudioError::InstrumentFailure(e.to_string()))?;
                out_l.copy_from_slice(m);
                out_r.copy_from_slice(m);
            }
            Self::Sarod(s) => {
                let m = &mut scratch.mono[..len];
                s.render_block(m)
                    .map_err(|e| StudioError::InstrumentFailure(e.to_string()))?;
                out_l.copy_from_slice(m);
                out_r.copy_from_slice(m);
            }
            Self::Veena { synth, .. } => {
                let m = &mut scratch.mono[..len];
                synth
                    .render_block(m)
                    .map_err(|e| StudioError::InstrumentFailure(e.to_string()))?;
                out_l.copy_from_slice(m);
                out_r.copy_from_slice(m);
            }
            Self::Santoor(s) => {
                let m = &mut scratch.mono[..len];
                s.render_block(m)
                    .map_err(|e| StudioError::InstrumentFailure(e.to_string()))?;
                out_l.copy_from_slice(m);
                out_r.copy_from_slice(m);
            }
            Self::Bansuri { synth, .. } => {
                let m = &mut scratch.mono[..len];
                synth
                    .render_block(m)
                    .map_err(|e| StudioError::InstrumentFailure(e.to_string()))?;
                out_l.copy_from_slice(m);
                out_r.copy_from_slice(m);
            }
            Self::Shehnai { synth, .. } => {
                let m = &mut scratch.mono[..len];
                synth
                    .render_block(m)
                    .map_err(|e| StudioError::InstrumentFailure(e.to_string()))?;
                out_l.copy_from_slice(m);
                out_r.copy_from_slice(m);
            }
            Self::Harmonium { synth, .. } => {
                let m = &mut scratch.mono[..len];
                synth
                    .render_block(m)
                    .map_err(|e| StudioError::InstrumentFailure(e.to_string()))?;
                out_l.copy_from_slice(m);
                out_r.copy_from_slice(m);
            }
            Self::Sarangi { synth, .. } => {
                let m = &mut scratch.mono[..len];
                synth
                    .render_block(m)
                    .map_err(|e| StudioError::InstrumentFailure(e.to_string()))?;
                out_l.copy_from_slice(m);
                out_r.copy_from_slice(m);
            }
            Self::Percussion(p) => {
                for i in 0..len {
                    let s = p
                        .process_sample()
                        .map_err(|e| StudioError::InstrumentFailure(e.to_string()))?;
                    out_l[i] = s;
                    out_r[i] = s;
                }
            }
        }
        Ok(())
    }
}
