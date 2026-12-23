//! # Headless Audio/MIDI Editing, Scale/Raga Snap, Curve Thinning & Transcription (`AUD09`)
//!
//! `audio-midi-editing` is a pure, deterministic, `#![forbid(unsafe_code)]`,
//! `#![warn(rust_2018_idioms)]`, zero-ambient-capability (`"capabilities": []`)
//! library for headless piano-roll MIDI/MPE editing and transcription:
//!
//! - **Piano-Roll & `midi-core` Bridge** ([`note`]):
//!   [`PianoRollNote`] with MPE pitch-bend cents, CC74 slide, channel pressure,
//!   checked tick bounds (`MAX_TICK`), and `O(N)` SMF conversion.
//! - **Groove Templates & Quantization** ([`quantize`]):
//!   Grid divisions (`1/1`..`1/64`) with arbitrary `actual:normal` tuplets,
//!   MPC-style swing (`[0.0, 0.75]`), strength (`[0.0, 1.0]`), and repeating
//!   [`GrooveTemplate`] patterns.
//! - **Deterministic SplitMix64 Humanizer** ([`humanize`], [`rng`]):
//!   Reproducible timing, velocity, and duration jitter within bounded ranges.
//! - **Chord Generator & Arpeggiator** ([`chord_arp`]):
//!   Chord voicings with inversions/strumming and multi-octave arpeggiation
//!   (`Up`, `Down`, `UpDown`, `DownUp`, `AsPlayed`, `Random(seed)`) capped at [`MAX_EVENTS`].
//! - **Western & 22-Shruti / Raga Scale-Snap** ([`scale_snap`]):
//!   Snaps notes to 14 Western scales/modes OR Indian classical *Thaat*,
//!   72-*Melakarta*, and *Raga* (*Aroha*/*Avaroha*) frameworks from
//!   `indian-music-theory` in either 12-TET MIDI or MPE microtonal Shruti mode.
//! - **Iterative Curve Thinning (RDP) & Interpolation** ([`curve`]):
//!   Strictly iterative stack-based Ramer-Douglas-Peucker (`CWE-674`/`CWE-835`
//!   safe) plus `Linear`, `Smoothstep`, and `CubicCatmullRom` resampling.
//! - **Audio-to-MIDI Transcription** ([`transcribe`]):
//!   Bridges `music-analysis` onset/YIN/HPS tracking into [`PianoRollNote`]s
//!   and `midi_core::MidiFile`.
//! - **Zero-CVE `WorkBudget` & Memory Discipline** ([`budget`], [`error`]):
//!   Direct `&mut WorkBudget` charging (never rolled back on `Err`), upfront
//!   `check_available`/`check_alloc`, cumulative [`MAX_ALLOC_BYTES`] cap, FTZ
//!   `1e-30` canonicalization, and Warrant v1 integer invariants ([`warrant_ops`]).

#![forbid(unsafe_code)]
#![warn(rust_2018_idioms)]

pub mod budget;
pub mod capabilities;
pub mod chord_arp;
pub mod curve;
pub mod error;
pub mod humanize;
pub mod note;
pub mod quantize;
pub mod rng;
pub mod scale_snap;
pub mod transcribe;
pub mod warrant_ops;

pub use budget::WorkBudget;
pub use capabilities::PureCapabilities;
pub use chord_arp::{arpeggiate, generate_chord, ArpConfig, ArpDirection, ChordQuality};
pub use curve::{
    interpolate_curve, resample_curve_uniform, thin_curve_rdp, CurveInterpolation, CurvePoint,
};
pub use error::{
    canonicalize_f64, checked_alloc_bytes, validate_bpm, validate_channel, validate_data7,
    validate_finite_range, validate_positive_finite, validate_ppqn, validate_sample_rate,
    validate_tick, MidiEditError, DEFAULT_MPE_BEND_RANGE_SEMITONES, MAX_ALLOC_BYTES,
    MAX_AUDIO_SAMPLES, MAX_CHORD_VOICES, MAX_CURVE_POINTS, MAX_CURVE_VALUE, MAX_EVENTS,
    MAX_GRID_TICKS, MAX_GROOVE_OFFSET_TICKS, MAX_GROOVE_STEPS, MAX_HUMANIZE_DURATION_TICKS,
    MAX_HUMANIZE_TIMING_TICKS, MAX_HUMANIZE_VELOCITY, MAX_INTERP_POINTS,
    MAX_MPE_BEND_RANGE_SEMITONES, MAX_PITCH_BEND_CENTS, MAX_PPQN, MAX_SAMPLE_RATE_HZ,
    MAX_SWING_MILLI, MAX_SWING_RATIO, MAX_TICK, MAX_TRACKS, MAX_WORK_BUDGET, MIN_BPM, MIN_PPQN,
    MIN_SAMPLE_RATE_HZ, SUBNORMAL_THRESHOLD, MAX_BPM,
};
pub use humanize::{humanize_notes, HumanizeConfig};
pub use note::{midi_track_to_notes, notes_to_midi_file, PianoRollNote};
pub use quantize::{
    grid_ticks_checked, quantize_and_apply_groove, quantize_tick_swung_checked, GridDivision,
    GrooveStep, GrooveTemplate, TupletRatio,
};
pub use rng::SplitMix64;
pub use scale_snap::{
    snap_notes_to_scale, RagaDirection, ScaleSnapMode, TuningOutputMode, WesternScale,
};
pub use transcribe::{
    transcribe_audio_to_notes, transcribe_frames_to_notes, AnalysisFrame,
    AudioTranscriptionConfig, FrameTranscriptionConfig, TranscriptionResult,
};
pub use warrant_ops::{
    charge_work_and_alloc_nat, compute_tuplet_grid_ticks_nat, mpe_bend_14_signed_nat,
    quantize_tick_swung_nat, rdp_step_budget_nat, validate_event_budget_nat,
    validate_midi_note_nat, validate_ppqn_nat,
};

#[cfg(test)]
mod tests {
    use super::*;
    use indian_music_theory::{RagaId, Thaat};

    #[test]
    fn roundtrip_notes_to_midi_file_and_back() {
        let mut budget = WorkBudget::default_max();
        let notes = vec![
            PianoRollNote::with_mpe(0, 480, 1, 60, 100, 12.5, 80, 40).unwrap(),
            PianoRollNote::with_mpe(480, 240, 2, 64, 90, -25.0, 50, 10).unwrap(),
        ];
        let smf = notes_to_midi_file(&notes, 480, 120.0, Some(48), &mut budget).unwrap();
        let recovered = midi_track_to_notes(&smf.tracks[0], 48, &mut budget).unwrap();
        assert_eq!(recovered.len(), 2);
        assert_eq!(recovered[0].note, 60);
        assert_eq!(recovered[0].duration_ticks, 480);
        assert_eq!(recovered[0].pressure, 40);
        assert_eq!(recovered[0].timbre_cc74, 80);
        assert!((recovered[0].pitch_bend_cents - 12.5).abs() < 0.7);
        assert_eq!(recovered[1].note, 64);
        assert_eq!(recovered[1].pressure, 10);
        assert_eq!(recovered[1].timbre_cc74, 50);
        assert!((recovered[1].pitch_bend_cents + 25.0).abs() < 0.7);
    }

    #[test]
    fn quantize_tuplet_and_groove_work() {
        let mut budget = WorkBudget::default_max();
        let triplet_step =
            grid_ticks_checked(480, GridDivision::Eighth, Some(TupletRatio::triplet())).unwrap();
        assert_eq!(triplet_step, 160);

        let groove = GrooveTemplate::mpc_swing(120, 0.5, 1.0).unwrap();
        let notes = vec![PianoRollNote::new(175, 120, 0, 60, 100).unwrap()];
        let out = quantize_and_apply_groove(&notes, 120, &groove, false, &mut budget).unwrap();
        assert_eq!(out[0].start_tick, 180);
    }

    #[test]
    fn chord_and_arp_respect_direction_and_cap() {
        let mut budget = WorkBudget::default_max();
        let chord = generate_chord(60, &ChordQuality::Major7, 1, 0, 480, 0, 96, 10, &mut budget)
            .unwrap();
        assert_eq!(chord.len(), 4);
        assert_eq!(chord[0].note, 64);
        assert_eq!(chord[3].note, 72);

        let cfg = ArpConfig::new(ArpDirection::UpDown, 2, 120, 0.75, 8, 0, None).unwrap();
        let arp = arpeggiate(&chord, &cfg, &mut budget).unwrap();
        assert_eq!(arp.len(), 8);
        assert_eq!(arp[0].duration_ticks, 90);
    }

    #[test]
    fn scale_snap_western_and_raga_shruti() {
        let mut budget = WorkBudget::default_max();
        let notes = vec![PianoRollNote::new(0, 240, 1, 61, 100).unwrap()];
        let snapped_c_maj = snap_notes_to_scale(
            &notes,
            &ScaleSnapMode::Western {
                root_pitch_class: 0,
                scale: WesternScale::Major,
            },
            TuningOutputMode::TwelveTetMidi,
            &mut budget,
        )
        .unwrap();
        assert_eq!(snapped_c_maj[0].note, 60);

        let snapped_yaman = snap_notes_to_scale(
            &[PianoRollNote::new(0, 240, 1, 64, 100).unwrap()],
            &ScaleSnapMode::Raga {
                tonic_sa_midi: 60,
                raga_id: RagaId::Yaman,
                direction: RagaDirection::Ascending,
            },
            TuningOutputMode::MpeShrutiMicrotonal {
                sa_hz: 261.625_565_300_598_6,
                bend_range_semitones: 48,
            },
            &mut budget,
        )
        .unwrap();
        // Shuddha Ga = 5/4 = 386.3137c => MIDI 64 (400c) - 13.686c
        assert_eq!(snapped_yaman[0].note, 64);
        assert!((snapped_yaman[0].pitch_bend_cents - (-13.68628613516516)).abs() < 1e-6);

        let snapped_thaat = snap_notes_to_scale(
            &[PianoRollNote::new(0, 240, 1, 65, 100).unwrap()],
            &ScaleSnapMode::Thaat {
                tonic_sa_midi: 60,
                thaat: Thaat::Kalyan,
            },
            TuningOutputMode::TwelveTetMidi,
            &mut budget,
        )
        .unwrap();
        assert_eq!(snapped_thaat[0].note, 64);
    }

    #[test]
    fn rdp_and_interpolation_and_transcription_work() {
        let mut budget = WorkBudget::default_max();
        let line = vec![
            CurvePoint::new(0, 0.0).unwrap(),
            CurvePoint::new(100, 50.0).unwrap(),
            CurvePoint::new(200, 100.0).unwrap(),
        ];
        let thinned = thin_curve_rdp(&line, 1e-6, &mut budget).unwrap();
        assert_eq!(thinned.len(), 2);

        let resampled =
            resample_curve_uniform(&thinned, 50, CurveInterpolation::Smoothstep, &mut budget)
                .unwrap();
        assert_eq!(resampled.len(), 5);
        assert!((resampled[2].value - 50.0).abs() < 1e-9);

        // Synthesize 0.5s of A4 (440 Hz) at 16 kHz and transcribe to MIDI 69.
        let sr = 16_000.0;
        let len = 8_000;
        let samples: Vec<f64> = (0..len)
            .map(|i| {
                let t = (i as f64) / sr;
                0.5 * (2.0 * std::f64::consts::PI * 440.0 * t).sin()
            })
            .collect();
        let res = transcribe_audio_to_notes(
            &samples,
            sr,
            &AudioTranscriptionConfig::default(),
            &mut budget,
        )
        .unwrap();
        assert!(!res.notes.is_empty());
        assert_eq!(res.notes[0].note, 69);
    }
}
