//! VER08b runtime capability conformance for `audio-midi-editing`.
//!
//! `required_capabilities.json` declares `"capabilities": []` (pure
//! computation). This test proves it at run time: the full public API is
//! exercised inside a process sandboxed to the minimal armed baseline.
//!
//! On non-Linux hosts (including Windows) the gate reports `NOT-LIVE` (RCG010);
//! set `RCG_STRICT=1` on Linux to turn not-live into failure.

use audio_midi_editing::{
    arpeggiate, charge_work_and_alloc_nat, compute_tuplet_grid_ticks_nat, generate_chord,
    grid_ticks_checked, humanize_notes, interpolate_curve, midi_track_to_notes,
    mpe_bend_14_signed_nat, notes_to_midi_file, quantize_and_apply_groove,
    quantize_tick_swung_checked, quantize_tick_swung_nat, rdp_step_budget_nat,
    resample_curve_uniform, snap_notes_to_scale, thin_curve_rdp, transcribe_audio_to_notes,
    transcribe_frames_to_notes, validate_event_budget_nat, validate_midi_note_nat,
    validate_ppqn_nat, AnalysisFrame, ArpConfig, ArpDirection, AudioTranscriptionConfig,
    ChordQuality, CurveInterpolation, CurvePoint, FrameTranscriptionConfig, GridDivision,
    GrooveTemplate, HumanizeConfig, PianoRollNote, RagaDirection, ScaleSnapMode, TupletRatio,
    TuningOutputMode, WesternScale, WorkBudget,
};
use capability_runtime_conformance::{
    run_package_gate, Check, Exercise, GateConfig, PolicyOptions, Rings,
};
use indian_music_theory::{RagaId, Thaat};
use std::path::PathBuf;

fn check(name: &str, ok: bool) -> Check {
    Check {
        name: name.to_string(),
        ok,
    }
}

fn prepare() -> Exercise {
    let sr = 16_000.0;
    let samples: Vec<f64> = (0..4_000)
        .map(|i| 0.5 * (2.0 * std::f64::consts::PI * 440.0 * (i as f64) / sr).sin())
        .collect();

    Box::new(move || {
        let mut checks = Vec::new();

        checks.push(check(
            "warrant exact-domain ops valid & hostile",
            validate_midi_note_nat(60, 100, 0) == Ok(60)
                && validate_midi_note_nat(128, 100, 0).is_err()
                && validate_ppqn_nat(480) == Ok(480)
                && validate_ppqn_nat(0).is_err()
                && validate_event_budget_nat(100, 50) == Ok(150)
                && compute_tuplet_grid_ticks_nat(480, 1, 2, 2, 3) == Ok(160)
                && quantize_tick_swung_nat(175, 120, 1000, 500) == Ok(180)
                && mpe_bend_14_signed_nat(0, 0, 48) == Ok(8192)
                && rdp_step_budget_nat(100, 10, 4) == Ok(11)
                && charge_work_and_alloc_nat(1000, 250, 0, 64) == Ok((750, 64)),
        ));

        let mut budget = WorkBudget::default_max();
        let grid = grid_ticks_checked(480, GridDivision::Sixteenth, Some(TupletRatio::straight()))
            .unwrap();
        let groove = GrooveTemplate::mpc_swing(grid, 0.5, 1.0).unwrap();
        let chord = generate_chord(60, &ChordQuality::Major7, 0, 0, 240, 1, 100, 0, &mut budget)
            .unwrap();
        let quantized =
            quantize_and_apply_groove(&chord, grid, &groove, true, &mut budget).unwrap();
        let humanized = humanize_notes(
            &quantized,
            &HumanizeConfig::new(42, 10, 8, 12, true).unwrap(),
            &mut budget,
        )
        .unwrap();
        let arped = arpeggiate(
            &humanized,
            &ArpConfig::new(ArpDirection::UpDown, 2, 120, 0.5, 8, 0, None).unwrap(),
            &mut budget,
        )
        .unwrap();
        let snapped_w = snap_notes_to_scale(
            &arped,
            &ScaleSnapMode::Western {
                root_pitch_class: 0,
                scale: WesternScale::Major,
            },
            TuningOutputMode::TwelveTetMidi,
            &mut budget,
        )
        .unwrap();
        let snapped_r = snap_notes_to_scale(
            &snapped_w,
            &ScaleSnapMode::Raga {
                tonic_sa_midi: 60,
                raga_id: RagaId::Yaman,
                direction: RagaDirection::Both,
            },
            TuningOutputMode::MpeShrutiMicrotonal {
                sa_hz: 261.625_565_300_598_6,
                bend_range_semitones: 48,
            },
            &mut budget,
        )
        .unwrap();
        let _snapped_t = snap_notes_to_scale(
            &snapped_r,
            &ScaleSnapMode::Thaat {
                tonic_sa_midi: 60,
                thaat: Thaat::Bilawal,
            },
            TuningOutputMode::TwelveTetMidi,
            &mut budget,
        )
        .unwrap();

        let smf = notes_to_midi_file(&snapped_r, 480, 120.0, Some(48), &mut budget).unwrap();
        let roundtrip = midi_track_to_notes(&smf.tracks[0], 48, &mut budget).unwrap();

        let curve = vec![
            CurvePoint::new(0, 0.0).unwrap(),
            CurvePoint::new(120, 64.0).unwrap(),
            CurvePoint::new(240, 127.0).unwrap(),
        ];
        let thinned = thin_curve_rdp(&curve, 0.5, &mut budget).unwrap();
        let interp =
            interpolate_curve(&thinned, &[0, 60, 120, 240], CurveInterpolation::Linear, &mut budget)
                .unwrap();
        let resampled =
            resample_curve_uniform(&thinned, 60, CurveInterpolation::CubicCatmullRom, &mut budget)
                .unwrap();

        let q_single = quantize_tick_swung_checked(175, 120, 1000, 500).unwrap();
        let frames = vec![AnalysisFrame {
            time_seconds: 0.0,
            is_onset: true,
            pitch_hz: 440.0,
            rms_amplitude: 0.5,
        }];
        let frame_notes =
            transcribe_frames_to_notes(&frames, &FrameTranscriptionConfig::default(), &mut budget)
                .unwrap();
        let audio_res = transcribe_audio_to_notes(
            &samples,
            sr,
            &AudioTranscriptionConfig::default(),
            &mut budget,
        )
        .unwrap();

        checks.push(check(
            "full editing, curve, and transcription pipeline",
            !roundtrip.is_empty()
                && interp.len() == 4
                && resampled.len() == 5
                && q_single == 180
                && frame_notes == vec![PianoRollNote::with_mpe(0, 96, 0, 69, 64, 0.0, 64, 0).unwrap()]
                && !audio_res.notes.is_empty(),
        ));

        checks
    })
}

fn main() {
    let evidence_dir = option_env!("CARGO_TARGET_TMPDIR")
        .map(PathBuf::from)
        .map(|dir| dir.join("capability-runtime"));
    let config = GateConfig {
        package: "rust/audio-midi-editing",
        manifest_json: include_str!("../required_capabilities.json"),
        evidence_dir,
        prepare,
        options: PolicyOptions::default(),
        rings: Rings::ALL,
    };
    std::process::exit(run_package_gate(&config));
}
