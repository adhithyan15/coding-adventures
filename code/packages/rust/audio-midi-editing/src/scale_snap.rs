//! Western scale/mode snap and 22-Shruti / Raga microtonal lock (`AUD09`, `IND01`).
//!
//! Bridges `indian-music-theory` (`Thaat`, `Melakarta`, `Raga`, `Shruti`) to
//! both standard 12-TET MIDI notes and MPE per-note microtonal pitch-bend offsets.
//! Snapping is guaranteed strictly idempotent: `snap(snap(notes)) == snap(notes)`.

use indian_music_theory::{
    get_raga, melakarta_info, shruti_info, thaat_info, validate_sa_hz, RagaId, Thaat,
    SHRUTI_COUNT,
};

use crate::budget::WorkBudget;
use crate::error::{
    canonicalize_f64, validate_data7, MidiEditError, MAX_MPE_BEND_RANGE_SEMITONES,
};
use crate::note::{validate_note_slice, PianoRollNote};

/// Canonical Western 12-TET scales and modes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum WesternScale {
    Major,
    NaturalMinor,
    HarmonicMinor,
    MelodicMinor,
    Dorian,
    Phrygian,
    Lydian,
    Mixolydian,
    Locrian,
    PentatonicMajor,
    PentatonicMinor,
    Blues,
    WholeTone,
    Chromatic,
}

impl WesternScale {
    /// Pitch-class semitone offsets in `0..12` relative to the root.
    pub const fn semitones(self) -> &'static [u8] {
        match self {
            Self::Major => &[0, 2, 4, 5, 7, 9, 11],
            Self::NaturalMinor => &[0, 2, 3, 5, 7, 8, 10],
            Self::HarmonicMinor => &[0, 2, 3, 5, 7, 8, 11],
            Self::MelodicMinor => &[0, 2, 3, 5, 7, 9, 11],
            Self::Dorian => &[0, 2, 3, 5, 7, 9, 10],
            Self::Phrygian => &[0, 1, 3, 5, 7, 8, 10],
            Self::Lydian => &[0, 2, 4, 6, 7, 9, 11],
            Self::Mixolydian => &[0, 2, 4, 5, 7, 9, 10],
            Self::Locrian => &[0, 1, 3, 5, 6, 8, 10],
            Self::PentatonicMajor => &[0, 2, 4, 7, 9],
            Self::PentatonicMinor => &[0, 3, 5, 7, 10],
            Self::Blues => &[0, 3, 5, 6, 7, 10],
            Self::WholeTone => &[0, 2, 4, 6, 8, 10],
            Self::Chromatic => &[0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11],
        }
    }
}

/// Which Raga swara set to enforce when snapping to an Indian classical Raga.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RagaDirection {
    /// Ascending *Aroha* shrutis.
    Ascending,
    /// Descending *Avaroha* shrutis.
    Descending,
    /// Union of *Aroha* and *Avaroha* shrutis.
    Both,
}

/// Target scale or raga constraint for [`snap_notes_to_scale`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ScaleSnapMode {
    /// Western 12-TET scale anchored at `root_pitch_class` (`0..=11`).
    Western {
        root_pitch_class: u8,
        scale: WesternScale,
    },
    /// Hindustani *Thaat* anchored at `tonic_sa_midi` (`0..=127`).
    Thaat {
        tonic_sa_midi: u8,
        thaat: Thaat,
    },
    /// Carnatic *Melakarta* (`1..=72`) anchored at `tonic_sa_midi` (`0..=127`).
    Melakarta {
        tonic_sa_midi: u8,
        melakarta_number: u8,
    },
    /// Canonical Hindustani/Carnatic *Raga* anchored at `tonic_sa_midi` (`0..=127`).
    Raga {
        tonic_sa_midi: u8,
        raga_id: RagaId,
        direction: RagaDirection,
    },
    /// Explicit 22-Shruti subset (`1..=22` indices in `0..22`) anchored at `tonic_sa_midi`.
    CustomShrutis {
        tonic_sa_midi: u8,
        shruti_indices: Vec<u8>,
    },
}

/// Output tuning mode for [`snap_notes_to_scale`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum TuningOutputMode {
    /// Snap strictly to 12-TET MIDI note numbers (`0..=127`) with `pitch_bend_cents = 0.0`.
    TwelveTetMidi,
    /// Snap to exact 22-Shruti just-intonation cent offsets, emitting nearest
    /// 12-TET MIDI base note + microtonal residual `pitch_bend_cents` (`[-50.0, 50.0]`).
    MpeShrutiMicrotonal {
        /// Tonic *Sa* reference frequency (`20.0..=2000.0` Hz, validated via `indian_music_theory`).
        sa_hz: f64,
        /// MPE bend range in semitones (`1..=96`).
        bend_range_semitones: u8,
    },
}

/// Map each canonical 22-Shruti index `0..22` to its nearest 12-TET semitone (`0..=11`).
const SHRUTI_TO_12TET: [u8; SHRUTI_COUNT] = [
    0,  // 0: Sa (1/1 = 0c)
    1,  // 1: r1 (256/243 = 90c)
    1,  // 2: r2 (16/15 = 112c)
    2,  // 3: R1 (10/9 = 182c)
    2,  // 4: R2 (9/8 = 204c)
    3,  // 5: g1 (32/27 = 294c)
    3,  // 6: g2 (6/5 = 316c)
    4,  // 7: G1 (5/4 = 386c)
    4,  // 8: G2 (81/64 = 408c)
    5,  // 9: M1 (4/3 = 498c)
    5,  // 10: M2 (27/20 = 520c)
    6,  // 11: m1 (45/32 = 590c)
    6,  // 12: m2 (729/512 = 612c)
    7,  // 13: Pa (3/2 = 702c)
    8,  // 14: d1 (128/81 = 792c)
    8,  // 15: d2 (8/5 = 814c)
    9,  // 16: D1 (5/3 = 884c)
    9,  // 17: D2 (27/16 = 906c)
    10, // 18: n1 (16/9 = 996c)
    10, // 19: n2 (9/5 = 1018c)
    11, // 20: N1 (15/8 = 1088c)
    11, // 21: N2 (243/128 = 1110c)
];

/// Precomputed sorted cent targets within one octave `[0.0, 1200.0)` and 12-TET pitch classes.
struct ResolvedScale {
    tonic_midi: u8,
    octave_cents: Vec<f64>,
    tet12_semitones: Vec<u8>,
}

fn resolve_scale(mode: &ScaleSnapMode) -> Result<ResolvedScale, MidiEditError> {
    match mode {
        ScaleSnapMode::Western {
            root_pitch_class,
            scale,
        } => {
            if *root_pitch_class > 11 {
                return Err(MidiEditError::InvalidParameter {
                    field: "root_pitch_class",
                    reason: format!("root_pitch_class {root_pitch_class} out of 0..=11"),
                });
            }
            let semis = scale.semitones();
            let octave_cents = semis.iter().map(|&s| f64::from(s) * 100.0).collect();
            Ok(ResolvedScale {
                tonic_midi: *root_pitch_class,
                octave_cents,
                tet12_semitones: semis.to_vec(),
            })
        }
        ScaleSnapMode::Thaat {
            tonic_sa_midi,
            thaat,
        } => {
            validate_data7("tonic_sa_midi", *tonic_sa_midi)?;
            let info = thaat_info(*thaat);
            build_shruti_scale(*tonic_sa_midi, &info.shruti_indices)
        }
        ScaleSnapMode::Melakarta {
            tonic_sa_midi,
            melakarta_number,
        } => {
            validate_data7("tonic_sa_midi", *tonic_sa_midi)?;
            let info = melakarta_info(*melakarta_number)?;
            build_shruti_scale(*tonic_sa_midi, &info.shruti_indices)
        }
        ScaleSnapMode::Raga {
            tonic_sa_midi,
            raga_id,
            direction,
        } => {
            validate_data7("tonic_sa_midi", *tonic_sa_midi)?;
            let raga = get_raga(*raga_id);
            let mut indices = Vec::new();
            match direction {
                RagaDirection::Ascending => {
                    for s in raga.aroha {
                        indices.push(s.shruti_index);
                    }
                }
                RagaDirection::Descending => {
                    for s in raga.avaroha {
                        indices.push(s.shruti_index);
                    }
                }
                RagaDirection::Both => {
                    for s in raga.aroha.iter().chain(raga.avaroha.iter()) {
                        indices.push(s.shruti_index);
                    }
                }
            }
            build_shruti_scale(*tonic_sa_midi, &indices)
        }
        ScaleSnapMode::CustomShrutis {
            tonic_sa_midi,
            shruti_indices,
        } => {
            validate_data7("tonic_sa_midi", *tonic_sa_midi)?;
            if shruti_indices.is_empty() || shruti_indices.len() > SHRUTI_COUNT {
                return Err(MidiEditError::InvalidParameter {
                    field: "shruti_indices",
                    reason: format!(
                        "shruti_indices length {} must be in 1..={SHRUTI_COUNT}",
                        shruti_indices.len()
                    ),
                });
            }
            build_shruti_scale(*tonic_sa_midi, shruti_indices)
        }
    }
}

fn build_shruti_scale(tonic_sa_midi: u8, indices: &[u8]) -> Result<ResolvedScale, MidiEditError> {
    let mut present = [false; SHRUTI_COUNT];
    for &idx in indices {
        if usize::from(idx) >= SHRUTI_COUNT {
            return Err(MidiEditError::InvalidParameter {
                field: "shruti_index",
                reason: format!("shruti index {idx} out of 0..{SHRUTI_COUNT}"),
            });
        }
        present[usize::from(idx)] = true;
    }

    let mut octave_cents = Vec::new();
    let mut tet_present = [false; 12];
    for (idx, &flag) in present.iter().enumerate() {
        if flag {
            let info = shruti_info(idx as u8)?;
            octave_cents.push(info.ratio.to_cents());
            tet_present[usize::from(SHRUTI_TO_12TET[idx])] = true;
        }
    }
    let mut tet12_semitones = Vec::new();
    for (semi, &flag) in tet_present.iter().enumerate() {
        if flag {
            tet12_semitones.push(semi as u8);
        }
    }

    Ok(ResolvedScale {
        tonic_midi: tonic_sa_midi,
        octave_cents,
        tet12_semitones,
    })
}

fn validate_tuning(tuning: TuningOutputMode) -> Result<(), MidiEditError> {
    if let TuningOutputMode::MpeShrutiMicrotonal {
        sa_hz,
        bend_range_semitones,
    } = tuning
    {
        let _ = validate_sa_hz(sa_hz)?;
        if bend_range_semitones == 0 || bend_range_semitones > MAX_MPE_BEND_RANGE_SEMITONES {
            return Err(MidiEditError::InvalidParameter {
                field: "bend_range_semitones",
                reason: format!(
                    "bend_range_semitones {bend_range_semitones} out of 1..={MAX_MPE_BEND_RANGE_SEMITONES}"
                ),
            });
        }
    }
    Ok(())
}

/// Snap a slice of [`PianoRollNote`]s to a Western scale/mode or 22-Shruti/Raga lock.
///
/// Supports both `TwelveTetMidi` (zeroing `pitch_bend_cents`) and
/// `MpeShrutiMicrotonal` (computing exact just-intonation Shruti pitch-bend cents).
/// Strictly idempotent: calling `snap_notes_to_scale` on its own output produces
/// identical notes.
pub fn snap_notes_to_scale(
    notes: &[PianoRollNote],
    mode: &ScaleSnapMode,
    tuning: TuningOutputMode,
    budget: &mut WorkBudget,
) -> Result<Vec<PianoRollNote>, MidiEditError> {
    validate_tuning(tuning)?;
    let resolved = resolve_scale(mode)?;
    validate_note_slice(notes, budget)?;

    let mut out = budget.alloc_vec::<PianoRollNote>(notes.len(), notes.len() as u64)?;
    let tonic_i32 = i32::from(resolved.tonic_midi);

    for n in notes {
        let (snapped_note, snapped_bend) = match tuning {
            TuningOutputMode::TwelveTetMidi => {
                let mut best_midi: Option<u8> = None;
                let mut best_dist = i32::MAX;
                let orig = i32::from(n.note);
                // Search candidate octaves around note.
                let approx_oct = (orig - tonic_i32).div_euclid(12);
                for oct in (approx_oct - 1)..=(approx_oct + 1) {
                    for &semi in &resolved.tet12_semitones {
                        let cand = tonic_i32 + oct * 12 + i32::from(semi);
                        if (0..=127).contains(&cand) {
                            let d = (cand - orig).abs();
                            if d < best_dist || (d == best_dist && Some(cand as u8) < best_midi) {
                                best_dist = d;
                                best_midi = Some(cand as u8);
                            }
                        }
                    }
                }
                let m = best_midi.ok_or(MidiEditError::OutOfBounds {
                    context: "no valid MIDI note in 0..=127 for scale",
                })?;
                (m, 0.0)
            }
            TuningOutputMode::MpeShrutiMicrotonal { .. } => {
                let in_cents =
                    (f64::from(i32::from(n.note) - tonic_i32)) * 100.0 + n.pitch_bend_cents;
                let min_oct = (-tonic_i32).div_euclid(12) - 1;
                let max_oct = (127 - tonic_i32).div_euclid(12) + 1;

                let mut best_dist = f64::INFINITY;
                let mut best_midi: Option<u8> = None;
                let mut best_bend = 0.0f64;

                for oct in min_oct..=max_oct {
                    for &sc in &resolved.octave_cents {
                        let target_cents = f64::from(oct) * 1200.0 + sc;
                        let semitone_offset = (target_cents / 100.0).round() as i32;
                        let cand_midi = tonic_i32 + semitone_offset;
                        if !(0..=127).contains(&cand_midi) {
                            continue;
                        }
                        let dist = (target_cents - in_cents).abs();
                        let residual = canonicalize_f64(
                            "pitch_bend_cents",
                            target_cents - f64::from(semitone_offset) * 100.0,
                        )?;
                        let cand_u8 = cand_midi as u8;
                        if dist + 1.0e-9 < best_dist
                            || ((dist - best_dist).abs() <= 1.0e-9
                                && best_midi.is_none_or(|b| cand_u8 < b))
                        {
                            best_dist = dist;
                            best_midi = Some(cand_u8);
                            best_bend = residual;
                        }
                    }
                }

                let m = best_midi.ok_or(MidiEditError::OutOfBounds {
                    context: "no valid MPE MIDI note in 0..=127 for scale",
                })?;
                (m, best_bend)
            }
        };

        out.push(PianoRollNote::with_mpe(
            n.start_tick,
            n.duration_ticks,
            n.channel,
            snapped_note,
            n.velocity,
            snapped_bend,
            n.timbre_cc74,
            n.pressure,
        )?);
    }

    Ok(out)
}
