//! Hostile-input & security regression suite for `audio-midi-editing` (`AUD09`).
//!
//! Exercises CWE-20 (NaN/Inf/subnormals/bad params), CWE-190/369 (overflow &
//! zero division), CWE-400/407/789 (MAX_EVENTS, MAX_ALLOC_BYTES, WorkBudget
//! exhaustion & non-rollback), and CWE-674/835 (degenerate/adversarial RDP).

use audio_midi_editing::{
    arpeggiate, generate_chord, grid_ticks_checked, humanize_notes, interpolate_curve,
    midi_track_to_notes, notes_to_midi_file, quantize_and_apply_groove,
    quantize_tick_swung_checked, resample_curve_uniform, snap_notes_to_scale, thin_curve_rdp,
    transcribe_audio_to_notes, transcribe_frames_to_notes, AnalysisFrame, ArpConfig, ArpDirection,
    AudioTranscriptionConfig, ChordQuality, CurveInterpolation, CurvePoint,
    FrameTranscriptionConfig, GridDivision, GrooveStep, GrooveTemplate, HumanizeConfig,
    MidiEditError, PianoRollNote, RagaDirection, ScaleSnapMode, SplitMix64, TupletRatio,
    TuningOutputMode, WesternScale, WorkBudget, MAX_ALLOC_BYTES, MAX_AUDIO_SAMPLES,
    MAX_CURVE_POINTS, MAX_CURVE_VALUE, MAX_EVENTS, MAX_INTERP_POINTS, MAX_PPQN, MAX_TICK,
    MAX_WORK_BUDGET,
};
use indian_music_theory::RagaId;
use midi_core::{mpe_pitch_bend_semitones, MidiEventKind, MpeConfiguration, MpeProcessor};

#[test]
fn rejects_exceeding_max_events_and_caps() {
    let mut budget = WorkBudget::default_max();

    // > MAX_EVENTS piano-roll notes
    let base_note = PianoRollNote::new(0, 120, 0, 60, 100).unwrap();
    let too_many_notes = vec![base_note; MAX_EVENTS + 1];
    let groove = GrooveTemplate::straight(120).unwrap();
    let err = quantize_and_apply_groove(&too_many_notes, 120, &groove, false, &mut budget)
        .expect_err("must reject > MAX_EVENTS");
    assert!(matches!(err, MidiEditError::LimitExceeded { limit: "MAX_EVENTS", .. }));

    // ArpConfig total_steps > MAX_EVENTS
    let err = ArpConfig::new(ArpDirection::Up, 1, 120, 0.5, MAX_EVENTS + 1, 0, None)
        .expect_err("must reject arp total_steps > MAX_EVENTS");
    assert!(matches!(err, MidiEditError::LimitExceeded { limit: "MAX_EVENTS", .. }));

    // > MAX_CURVE_POINTS
    let curve = vec![CurvePoint::new(0, 1.0).unwrap(); MAX_CURVE_POINTS + 1];
    let err = thin_curve_rdp(&curve, 0.1, &mut budget)
        .expect_err("must reject > MAX_CURVE_POINTS");
    assert!(matches!(
        err,
        MidiEditError::LimitExceeded {
            limit: "MAX_CURVE_POINTS",
            ..
        }
    ));

    // > MAX_INTERP_POINTS
    let small_curve = vec![
        CurvePoint::new(0, 0.0).unwrap(),
        CurvePoint::new(100, 100.0).unwrap(),
    ];
    let too_many_ticks = vec![10u64; MAX_INTERP_POINTS + 1];
    let err = interpolate_curve(&small_curve, &too_many_ticks, CurveInterpolation::Linear, &mut budget)
        .expect_err("must reject > MAX_INTERP_POINTS");
    assert!(matches!(
        err,
        MidiEditError::LimitExceeded {
            limit: "MAX_INTERP_POINTS",
            ..
        }
    ));

    // > MAX_AUDIO_SAMPLES
    let huge_audio = vec![0.0_f64; MAX_AUDIO_SAMPLES + 1];
    let err = transcribe_audio_to_notes(
        &huge_audio,
        16_000.0,
        &AudioTranscriptionConfig::default(),
        &mut budget,
    )
    .expect_err("must reject > MAX_AUDIO_SAMPLES");
    assert!(matches!(
        err,
        MidiEditError::LimitExceeded {
            limit: "MAX_AUDIO_SAMPLES",
            ..
        }
    ));
}

#[test]
fn enforces_max_alloc_bytes_and_cumulative_cap() {
    // Budget with 1,024-byte allocation cap rejects larger Vec allocation upfront
    let mut small_alloc_budget = WorkBudget::with_limits(1_000_000, 1_024).unwrap();
    let notes = vec![PianoRollNote::new(0, 120, 0, 60, 100).unwrap(); 100];
    let err = humanize_notes(
        &notes,
        &HumanizeConfig::new(1, 5, 5, 5, true).unwrap(),
        &mut small_alloc_budget,
    )
    .expect_err("must reject allocation exceeding MAX_ALLOC_BYTES limit");
    assert!(matches!(
        err,
        MidiEditError::LimitExceeded {
            limit: "MAX_ALLOC_BYTES",
            ..
        }
    ));
    // Validation scan already spent 100 work units and must NOT be rolled back!
    assert_eq!(small_alloc_budget.spent(), 100);

    // Cumulative allocation cap across repeated calls
    let mut cum_budget = WorkBudget::with_limits(MAX_WORK_BUDGET, 8_192).unwrap();
    let curve: Vec<CurvePoint> = (0..100)
        .map(|i| CurvePoint::new(i * 10, (i as f64) * 0.5).unwrap())
        .collect();
    let _ = thin_curve_rdp(&curve, 0.1, &mut cum_budget).unwrap();
    assert!(cum_budget.alloc_used() > 0);
    // Repeatedly exhaust cumulative alloc cap
    let mut hit_cap = false;
    for _ in 0..32 {
        match thin_curve_rdp(&curve, 0.1, &mut cum_budget) {
            Ok(_) => {}
            Err(MidiEditError::LimitExceeded {
                limit: "MAX_ALLOC_BYTES",
                ..
            }) => {
                hit_cap = true;
                break;
            }
            Err(other) => panic!("unexpected error: {other}"),
        }
    }
    assert!(hit_cap, "cumulative allocation cap must eventually trip");

    // Constructor rejects > MAX_ALLOC_BYTES
    assert!(matches!(
        WorkBudget::with_limits(100, MAX_ALLOC_BYTES + 1),
        Err(MidiEditError::LimitExceeded {
            limit: "MAX_ALLOC_BYTES",
            ..
        })
    ));
}

#[test]
fn work_budget_exhaustion_and_non_rollback_on_err() {
    // 1. Mid-validation failure must NOT roll back already charged work
    let mut budget = WorkBudget::new(500).unwrap();
    let mut notes = vec![PianoRollNote::new(0, 120, 0, 60, 100).unwrap(); 10];
    // Corrupt element 5 directly
    notes[5].note = 200;
    let err = humanize_notes(
        &notes,
        &HumanizeConfig::new(7, 2, 2, 2, true).unwrap(),
        &mut budget,
    )
    .expect_err("corrupt note must fail");
    assert!(matches!(err, MidiEditError::InvalidParameter { field: "note", .. }));
    assert!(
        budget.spent() >= 6,
        "spent work must NOT be rolled back on Err; spent={}",
        budget.spent()
    );

    // 2. Direct exhaustion during RDP inner loop must NOT roll back spent work
    let pts: Vec<CurvePoint> = (0..100)
        .map(|i| {
            let x = i as u64 * 10;
            let y = ((i % 7) as f64) * 15.0;
            CurvePoint::new(x, y).unwrap()
        })
        .collect();
    let mut tight = WorkBudget::new(250).unwrap();
    let err = thin_curve_rdp(&pts, 0.01, &mut tight).expect_err("tight budget must exhaust");
    assert!(matches!(err, MidiEditError::WorkBudgetExhausted { .. }));
    assert!(tight.spent() > 0 && tight.remaining() < 250);
    let rem_after = tight.remaining();
    assert_eq!(
        tight.charge(rem_after + 1),
        Err(MidiEditError::WorkBudgetExhausted {
            requested: rem_after + 1,
            remaining: rem_after
        })
    );
    assert_eq!(tight.remaining(), rem_after);
}

#[test]
fn degenerate_and_adversarial_rdp_curves() {
    let mut budget = WorkBudget::default_max();

    // Collinear 5,000-point chain collapses cleanly to 2 endpoints
    let collinear: Vec<CurvePoint> = (0..5_000)
        .map(|i| CurvePoint::new(i as u64 * 10, (i as f64) * 0.25).unwrap())
        .collect();
    let thinned = thin_curve_rdp(&collinear, 1.0e-9, &mut budget).unwrap();
    assert_eq!(thinned.len(), 2);
    assert_eq!(thinned[0], collinear[0]);
    assert_eq!(thinned[1], collinear[4_999]);

    // Coincident / vertical tick segment (dx == 0) must not divide by zero
    let vertical = vec![
        CurvePoint::new(100, 0.0).unwrap(),
        CurvePoint::new(100, 50.0).unwrap(),
        CurvePoint::new(100, 100.0).unwrap(),
    ];
    let thinned_v = thin_curve_rdp(&vertical, 10.0, &mut budget).unwrap();
    assert_eq!(thinned_v.len(), 2);

    // Out-of-order ticks rejected cleanly
    let bad_order = vec![
        CurvePoint::new(100, 0.0).unwrap(),
        CurvePoint::new(50, 10.0).unwrap(),
    ];
    assert!(thin_curve_rdp(&bad_order, 1.0, &mut budget).is_err());

    // Duplicate ticks rejected for interpolation
    assert!(interpolate_curve(&vertical, &[100], CurveInterpolation::Linear, &mut budget).is_err());

    // Adversarial O(N^2) parabolic/convex curve with tight budget fails closed without hang or stack overflow
    let convex: Vec<CurvePoint> = (0..2_000)
        .map(|i| {
            let x = i as f64;
            CurvePoint::new(i as u64 * 10, x * x * 0.01).unwrap()
        })
        .collect();
    let mut bounded = WorkBudget::new(15_000).unwrap();
    let res = thin_curve_rdp(&convex, 1.0e-12, &mut bounded);
    assert!(matches!(res, Err(MidiEditError::WorkBudgetExhausted { .. })));
}

#[test]
fn rejects_nan_inf_and_canonicalizes_subnormals() {
    let mut budget = WorkBudget::default_max();

    for bad in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        assert!(matches!(
            PianoRollNote::with_mpe(0, 120, 0, 60, 100, bad, 64, 0),
            Err(MidiEditError::NonFiniteInput { .. })
        ));
        assert!(matches!(
            CurvePoint::new(0, bad),
            Err(MidiEditError::NonFiniteInput { .. })
        ));
        assert!(matches!(
            GrooveStep::new(0, bad, 1.0),
            Err(MidiEditError::NonFiniteInput { .. })
        ));
        assert!(matches!(
            GrooveTemplate::mpc_swing(120, bad, 1.0),
            Err(MidiEditError::NonFiniteInput { .. })
        ));
        assert!(matches!(
            ArpConfig::new(ArpDirection::Up, 1, 120, bad, 4, 0, None),
            Err(MidiEditError::NonFiniteInput { .. })
        ));
        let cfg = AudioTranscriptionConfig {
            bpm: bad,
            ..Default::default()
        };
        assert!(matches!(
            transcribe_audio_to_notes(&[0.0; 128], 16_000.0, &cfg, &mut budget),
            Err(MidiEditError::NonFiniteInput { .. })
        ));
        assert!(matches!(
            transcribe_audio_to_notes(
                &[bad; 128],
                16_000.0,
                &AudioTranscriptionConfig::default(),
                &mut budget
            ),
            Err(MidiEditError::NonFiniteInput { .. })
        ));
    }

    // Subnormals & -0.0 are flushed to +0.0 (FTZ 1e-30)
    let sub = f64::MIN_POSITIVE / 2.0;
    let pt_sub = CurvePoint::new(0, sub).unwrap();
    assert_eq!(pt_sub.value.to_bits(), 0.0_f64.to_bits());
    let pt_neg_zero = CurvePoint::new(0, -0.0).unwrap();
    assert_eq!(pt_neg_zero.value.to_bits(), 0.0_f64.to_bits());
    let n_sub = PianoRollNote::with_mpe(0, 120, 0, 60, 100, -1.0e-35, 64, 0).unwrap();
    assert_eq!(n_sub.pitch_bend_cents.to_bits(), 0.0_f64.to_bits());

    // Strictly positive parameters flush subnormal -> 0.0 and fail closed with ZeroDivision
    assert!(matches!(
        ArpConfig::new(ArpDirection::Up, 1, 120, 1.0e-32, 4, 0, None),
        Err(MidiEditError::ZeroDivision { field: "gate" })
    ));
}

#[test]
fn rejects_invalid_groove_tempo_ppqn_raga_scale_and_overflows() {
    let mut budget = WorkBudget::default_max();

    // PPQN bounds & zero division
    assert!(matches!(
        grid_ticks_checked(0, GridDivision::Quarter, None),
        Err(MidiEditError::ZeroDivision { field: "ppqn" })
    ));
    assert!(matches!(
        grid_ticks_checked(MAX_PPQN + 1, GridDivision::Quarter, None),
        Err(MidiEditError::LimitExceeded {
            limit: "MAX_PPQN",
            ..
        })
    ));
    assert!(matches!(
        grid_ticks_checked(
            480,
            GridDivision::Quarter,
            Some(TupletRatio {
                actual_notes: 0,
                normal_notes: 2
            })
        ),
        Err(MidiEditError::ZeroDivision { .. })
    ));

    // Swing & strength bounds
    assert!(GrooveTemplate::mpc_swing(120, 0.76, 1.0).is_err());
    assert!(GrooveTemplate::mpc_swing(120, -0.01, 1.0).is_err());
    assert!(GrooveTemplate::mpc_swing(120, 0.5, 1.01).is_err());
    assert!(quantize_tick_swung_checked(100, 0, 1000, 0).is_err());
    assert!(quantize_tick_swung_checked(100, 120, 1001, 0).is_err());
    assert!(quantize_tick_swung_checked(100, 120, 1000, 751).is_err());

    // Scale & Raga/Melakarta/Shruti validation
    let valid_note = vec![PianoRollNote::new(0, 120, 0, 60, 100).unwrap()];
    assert!(snap_notes_to_scale(
        &valid_note,
        &ScaleSnapMode::Western {
            root_pitch_class: 12,
            scale: WesternScale::Major
        },
        TuningOutputMode::TwelveTetMidi,
        &mut budget
    )
    .is_err());
    assert!(snap_notes_to_scale(
        &valid_note,
        &ScaleSnapMode::Melakarta {
            tonic_sa_midi: 60,
            melakarta_number: 0
        },
        TuningOutputMode::TwelveTetMidi,
        &mut budget
    )
    .is_err());
    assert!(snap_notes_to_scale(
        &valid_note,
        &ScaleSnapMode::Melakarta {
            tonic_sa_midi: 60,
            melakarta_number: 73
        },
        TuningOutputMode::TwelveTetMidi,
        &mut budget
    )
    .is_err());
    assert!(snap_notes_to_scale(
        &valid_note,
        &ScaleSnapMode::CustomShrutis {
            tonic_sa_midi: 60,
            shruti_indices: vec![22]
        },
        TuningOutputMode::TwelveTetMidi,
        &mut budget
    )
    .is_err());
    assert!(snap_notes_to_scale(
        &valid_note,
        &ScaleSnapMode::CustomShrutis {
            tonic_sa_midi: 60,
            shruti_indices: vec![]
        },
        TuningOutputMode::TwelveTetMidi,
        &mut budget
    )
    .is_err());

    // Tick overflows & MIDI note overflows
    assert!(PianoRollNote::new(MAX_TICK, 1, 0, 60, 100).is_err());
    assert!(PianoRollNote::new(MAX_TICK - 5, 10, 0, 60, 100).is_err());
    assert!(PianoRollNote::new(0, 0, 0, 60, 100).is_err());
    assert!(PianoRollNote::new(0, 120, 16, 60, 100).is_err());
    assert!(PianoRollNote::new(0, 120, 0, 128, 100).is_err());
    assert!(PianoRollNote::new(0, 120, 0, 60, 128).is_err());

    assert!(generate_chord(125, &ChordQuality::Major, 0, 0, 120, 0, 100, 0, &mut budget).is_err());
    assert!(
        generate_chord(60, &ChordQuality::Major, 0, MAX_TICK - 10, 20, 0, 100, 0, &mut budget)
            .is_err()
    );
    let arp_cfg = ArpConfig::new(ArpDirection::Up, 1, 100, 1.0, 10, MAX_TICK - 500, None).unwrap();
    assert!(arpeggiate(&valid_note, &arp_cfg, &mut budget).is_err());

    assert!(resample_curve_uniform(
        &[
            CurvePoint::new(0, 0.0).unwrap(),
            CurvePoint::new(100, 1.0).unwrap()
        ],
        0,
        CurveInterpolation::Linear,
        &mut budget
    )
    .is_err());

    // Frame transcription non-monotonic timestamps rejected
    assert!(transcribe_frames_to_notes(
        &[
            AnalysisFrame {
                time_seconds: 1.0,
                is_onset: true,
                pitch_hz: 440.0,
                rms_amplitude: 0.5
            },
            AnalysisFrame {
                time_seconds: 0.5,
                is_onset: true,
                pitch_hz: 440.0,
                rms_amplitude: 0.5
            },
        ],
        &FrameTranscriptionConfig::default(),
        &mut budget
    )
    .is_err());
}

#[test]
fn round1_finding1_transcription_stft_alloc_and_yin_cap_enforced() {
    // 1. 6M samples (48 MB clean buffer) under 49 MB alloc cap must fail closed
    // before detect_onsets runs transient ~144 MiB STFT/DWT allocations.
    let samples = vec![0.25_f64; 6_000_000];
    let mut alloc_budget = WorkBudget::with_limits(MAX_WORK_BUDGET, 49_000_000).unwrap();
    let err = transcribe_audio_to_notes(
        &samples,
        48_000.0,
        &AudioTranscriptionConfig::default(),
        &mut alloc_budget,
    )
    .expect_err("6M samples with 49 MB alloc cap must fail closed on STFT transient alloc");
    assert!(matches!(
        err,
        MidiEditError::LimitExceeded {
            limit: "MAX_ALLOC_BYTES",
            ..
        }
    ));
    // Non-rollback: clean buffer work + alloc were already permanently charged
    assert!(alloc_budget.spent() >= 6_000_000);
    assert!(alloc_budget.alloc_used() >= 48_000_000);

    // 2. Sustained 192 kHz tone caps YIN window to <= 16_384 and charges STFT/YIN work
    let sr = 192_000.0;
    let tone: Vec<f64> = (0..192_000)
        .map(|i| 0.5 * (2.0 * std::f64::consts::PI * 440.0 * (i as f64) / sr).sin())
        .collect();
    let mut budget = WorkBudget::default_max();
    let res = transcribe_audio_to_notes(
        &tone,
        sr,
        &AudioTranscriptionConfig::default(),
        &mut budget,
    )
    .unwrap();
    assert!(!res.notes.is_empty());
    assert_eq!(res.notes[0].note, 69);
    assert!(budget.spent() > (tone.len() as u64) * 5);
}

#[test]
fn round1_finding2_mpe_scale_snap_extreme_bends_succeed() {
    let mut budget = WorkBudget::default_max();
    let extreme_notes = vec![
        PianoRollNote::with_mpe(0, 240, 1, 12, 100, -3600.0, 64, 0).unwrap(),
        PianoRollNote::with_mpe(240, 240, 1, 115, 100, 3600.0, 64, 0).unwrap(),
    ];
    let tuning = TuningOutputMode::MpeShrutiMicrotonal {
        sa_hz: 261.625_565_300_598_6,
        bend_range_semitones: 48,
    };
    for mode in [
        ScaleSnapMode::Raga {
            tonic_sa_midi: 60,
            raga_id: RagaId::Yaman,
            direction: RagaDirection::Both,
        },
        ScaleSnapMode::Western {
            root_pitch_class: 0,
            scale: WesternScale::Major,
        },
    ] {
        let once = snap_notes_to_scale(&extreme_notes, &mode, tuning, &mut budget).unwrap();
        let twice = snap_notes_to_scale(&once, &mode, tuning, &mut budget).unwrap();
        assert_eq!(once, twice);
    }
}

#[test]
fn round1_finding3_midi_roundtrip_pressure_bleed_and_mpe_rpn() {
    let mut budget = WorkBudget::default_max();

    // 3a: Sequential notes on channel 1 with pressure [90, 0] preserve exact pressure
    let seq_press = vec![
        PianoRollNote::with_mpe(0, 240, 1, 60, 100, 0.0, 64, 90).unwrap(),
        PianoRollNote::with_mpe(240, 240, 1, 62, 100, 0.0, 64, 0).unwrap(),
    ];
    let smf_p = notes_to_midi_file(&seq_press, 480, 120.0, Some(48), &mut budget).unwrap();
    let rec_p = midi_track_to_notes(&smf_p.tracks[0], 48, &mut budget).unwrap();
    assert_eq!(rec_p.len(), 2);
    assert_eq!(rec_p[0].pressure, 90);
    assert_eq!(rec_p[1].pressure, 0);

    // 3b: Non-MPE (None) does not bleed bend/CC74 onto subsequent default notes
    let non_mpe = vec![
        PianoRollNote::with_mpe(0, 240, 0, 60, 100, 50.0, 110, 42).unwrap(),
        PianoRollNote::with_mpe(240, 240, 0, 64, 100, 0.0, 64, 0).unwrap(),
    ];
    let smf_nm = notes_to_midi_file(&non_mpe, 480, 120.0, None, &mut budget).unwrap();
    let rec_nm = midi_track_to_notes(&smf_nm.tracks[0], 48, &mut budget).unwrap();
    assert_eq!(rec_nm.len(), 2);
    assert!((rec_nm[0].pitch_bend_cents - 50.0).abs() < 0.7);
    assert_eq!(rec_nm[0].timbre_cc74, 110);
    assert_eq!(rec_nm[0].pressure, 42);
    assert_eq!(rec_nm[1].pitch_bend_cents, 0.0);
    assert_eq!(rec_nm[1].timbre_cc74, 64);
    assert_eq!(rec_nm[1].pressure, 0);

    // 3c: Custom MPE bend range Some(24) emits RPN 0x0000 so MpeProcessor decodes +1200c as +12.0 semitones
    let custom_mpe = vec![
        PianoRollNote::with_mpe(0, 240, 1, 60, 100, 1200.0, 64, 0).unwrap(),
    ];
    let smf_24 = notes_to_midi_file(&custom_mpe, 480, 120.0, Some(24), &mut budget).unwrap();
    let mut proc = MpeProcessor::new(MpeConfiguration::default_lower_15());
    for ev in &smf_24.tracks[0].events {
        if let MidiEventKind::Channel(msg) = ev.kind {
            proc.process_message(msg).unwrap();
        }
    }
    let ch1 = proc.channel_state(1).unwrap();
    let semis = mpe_pitch_bend_semitones(ch1.pitch_bend_14, proc.config().bend_range_for_channel(1).unwrap()).unwrap();
    assert!((semis - 12.0).abs() < 0.01, "expected +12.0 semitones, got {semis}");
}

#[test]
fn round1_finding4_cubic_catmull_rom_clamped_and_single_validation() {
    let mut budget = WorkBudget::default_max();
    let knots = vec![
        CurvePoint::new(0, -MAX_CURVE_VALUE).unwrap(),
        CurvePoint::new(100, MAX_CURVE_VALUE).unwrap(),
        CurvePoint::new(200, MAX_CURVE_VALUE).unwrap(),
        CurvePoint::new(300, -MAX_CURVE_VALUE).unwrap(),
    ];
    let interp = interpolate_curve(&knots, &[150], CurveInterpolation::CubicCatmullRom, &mut budget).unwrap();
    assert!(interp[0].value.abs() <= MAX_CURVE_VALUE);
    let _ = thin_curve_rdp(&interp, 0.1, &mut budget).unwrap();

    // Check single validation charge on resample_curve_uniform (5 knots = 80B + 2 ticks = 16B + 2 out = 32B -> 128B)
    let mut b_resamp = WorkBudget::default_max();
    let five_knots: Vec<CurvePoint> = (0..5)
        .map(|i| CurvePoint::new(i * 100, (i as f64) * 10.0).unwrap())
        .collect();
    let out = resample_curve_uniform(&five_knots, 200, CurveInterpolation::Linear, &mut b_resamp).unwrap();
    assert_eq!(out.len(), 3);
    // 5*16 (valid) + 3*8 (ticks) + 3*16 (out) = 152 bytes (no duplicate 5*16=80B validation)
    assert_eq!(b_resamp.alloc_used(), 5 * 16 + 3 * 8 + 3 * 16);
}

#[test]
fn round1_finding5_signed_range_large_max_abs_unbiased() {
    let mut rng = SplitMix64::new(0x000A_0D09_0006);
    let mut neg_count = 0usize;
    let mut pos_count = 0usize;
    for _ in 0..2_000 {
        let v = rng.signed_range(u64::MAX);
        assert!(v >= -i64::MAX);
        if v < 0 {
            neg_count += 1;
        } else if v > 0 {
            pos_count += 1;
        }
    }
    assert!(neg_count > 800 && pos_count > 800, "neg={neg_count}, pos={pos_count}");
}
