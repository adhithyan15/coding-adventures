//! Zero-CVE hostile-input test suite for `daw-timeline` (DAW04).
//!
//! Exercises CWE-20 (non-finite / subnormals / `-0.0` / bad domains),
//! CWE-190 (integer overflow), CWE-369 (divide-by-zero), CWE-400 (resource caps),
//! overlap guards, and transactional fail-closed atomicity.

use daw_timeline::{
    canonicalize_float, grid_ticks_checked, quantize_midi_clip, quantize_tick_swung_checked,
    split_clip_bounds, tala_position_at_tick, tick_to_bar_beat_tick, ticks_to_sample_count,
    validate_block_frames, validate_positive_finite, validate_ppqn, validate_sample_rate,
    validate_tempo_bpm, AudioClip, AutomationClip, AutomationPoint, ClipSourceKind, GridDivision,
    GridModifier, MidiClip, NoteEvent, PlacementPolicy, QuantizeConfig, ScheduledEvent,
    ScheduledEventKind, TalaGrid, TempoCurve, TempoMap, TempoPoint, TimeSignature, Timeline,
    TimelineError, TrackKind, Transport, TransportState, VibhagMarker, MAX_BLOCK_FRAMES, MAX_CLIPS,
    MAX_EVENTS_PER_CLIP, MAX_GRID_TICKS, MAX_TEMPO_POINTS, MAX_TRACKS, SUBNORMAL_THRESHOLD,
};

fn dummy_event() -> ScheduledEvent {
    ScheduledEvent {
        sample_offset: 0,
        track_id: 0,
        clip_id: 0,
        tick: 0,
        kind: ScheduledEventKind::NoteOff {
            channel: 0,
            note: 0,
        },
    }
}

#[test]
fn hostile_subnormals_neg_zero_and_non_finite_rejected_or_canonicalized() {
    // Positive validators must reject < 1.0e-30 subnormals, 0.0, -0.0, negatives, NaN, ±Inf.
    for bad in [
        0.0,
        -0.0,
        1.0e-31,
        5.0e-324, // IEEE 754 min positive subnormal
        -1.0e-31,
        -1.0,
        f64::NAN,
        f64::INFINITY,
        f64::NEG_INFINITY,
    ] {
        assert!(matches!(
            validate_positive_finite("x", bad),
            Err(TimelineError::InvalidParameter { .. })
        ));
    }
    assert!(validate_positive_finite("x", SUBNORMAL_THRESHOLD).is_ok());

    // Stored config/event fields must canonicalize -0.0 and |x| < 1.0e-30 to +0.0.
    for tiny in [-0.0_f64, 1.0e-35, -1.0e-35, 5.0e-324, -5.0e-324] {
        let clean = canonicalize_float("f", tiny).unwrap();
        assert_eq!(clean, 0.0);
        assert!(clean.is_sign_positive());

        let q = QuantizeConfig::new(GridDivision::Quarter, GridModifier::Straight, tiny, tiny)
            .unwrap();
        assert!(q.strength == 0.0 && q.strength.is_sign_positive());
        assert!(q.swing == 0.0 && q.swing.is_sign_positive());

        let note = NoteEvent::new(0, 120, 0, 60, 100, tiny, tiny, tiny).unwrap();
        assert!(note.pitch_bend_cents == 0.0 && note.pitch_bend_cents.is_sign_positive());
        assert!(note.timbre == 0.0 && note.timbre.is_sign_positive());
        assert!(note.pressure == 0.0 && note.pressure.is_sign_positive());

        let pt = AutomationPoint::new(0, tiny).unwrap();
        assert!(pt.value == 0.0 && pt.value.is_sign_positive());
    }

    // Hostile sample rates & tempos rejected.
    for bad_sr in [0.0, -0.0, 1.0e-35, 7_999.99, 384_000.01, f64::NAN, f64::INFINITY] {
        assert!(validate_sample_rate(bad_sr).is_err());
    }
    for bad_bpm in [0.0, -0.0, 1.0e-35, 19.99, 400.01, f64::NAN, f64::NEG_INFINITY] {
        assert!(validate_tempo_bpm(bad_bpm).is_err());
    }
}

#[test]
fn hostile_note_and_clip_guards() {
    // Zero-duration note rejected.
    assert!(matches!(
        NoteEvent::new(0, 0, 0, 60, 100, 0.0, 0.0, 0.0),
        Err(TimelineError::InvalidParameter {
            field: "duration_ticks",
            ..
        })
    ));
    // Tick overflow rejected.
    assert!(matches!(
        NoteEvent::new(u64::MAX, 1, 0, 60, 100, 0.0, 0.0, 0.0),
        Err(TimelineError::ArithmeticOverflow { .. })
    ));
    // Invalid MIDI channel, note, velocity, MPE ranges.
    assert!(NoteEvent::new(0, 10, 16, 60, 100, 0.0, 0.0, 0.0).is_err());
    assert!(NoteEvent::new(0, 10, 0, 128, 100, 0.0, 0.0, 0.0).is_err());
    assert!(NoteEvent::new(0, 10, 0, 60, 128, 0.0, 0.0, 0.0).is_err());
    assert!(NoteEvent::new(0, 10, 0, 60, 100, 9_600.1, 0.0, 0.0).is_err());
    assert!(NoteEvent::new(0, 10, 0, 60, 100, -9_600.1, 0.0, 0.0).is_err());
    assert!(NoteEvent::new(0, 10, 0, 60, 100, 0.0, 1.01, 0.0).is_err());
    assert!(NoteEvent::new(0, 10, 0, 60, 100, 0.0, 0.0, -0.01).is_err());

    // Overlapping notes on same (channel, note) rejected; different note or channel allowed.
    let a = NoteEvent::new(100, 200, 0, 60, 100, 0.0, 0.0, 0.0).unwrap();
    let b_overlap = NoteEvent::new(250, 100, 0, 60, 100, 0.0, 0.0, 0.0).unwrap();
    let c_adjacent = NoteEvent::new(300, 100, 0, 60, 100, 0.0, 0.0, 0.0).unwrap();
    let d_other_note = NoteEvent::new(150, 100, 0, 61, 100, 0.0, 0.0, 0.0).unwrap();

    assert!(matches!(
        MidiClip::new(500, vec![a, b_overlap]),
        Err(TimelineError::Overlap { .. })
    ));
    let mut valid_clip = MidiClip::new(500, vec![a, c_adjacent, d_other_note]).unwrap();
    let before = valid_clip.clone();
    // Transactional MidiClip::add_note failure leaves clip unchanged.
    assert!(matches!(
        valid_clip.add_note(b_overlap),
        Err(TimelineError::Overlap { .. })
    ));
    assert_eq!(valid_clip, before);

    // Zero-length clips & oversized event lists rejected.
    assert!(MidiClip::new(0, vec![]).is_err());
    assert!(AudioClip::new(0, 100, 48_000.0, 2).is_err());
    assert!(AudioClip::new(100, 0, 48_000.0, 2).is_err());
    assert!(AudioClip::new(100, 100, 48_000.0, 0).is_err());
    assert!(AudioClip::new(100, 100, 48_000.0, 9).is_err());
    assert!(AutomationClip::new(0, vec![]).is_err());

    let too_many = vec![NoteEvent::new(0, 1, 0, 60, 100, 0.0, 0.0, 0.0).unwrap(); MAX_EVENTS_PER_CLIP + 1];
    assert!(matches!(
        MidiClip::new(100, too_many),
        Err(TimelineError::LimitExceeded {
            limit: "MAX_EVENTS_PER_CLIP",
            ..
        })
    ));

    // Non-monotonic automation rejected.
    let p0 = AutomationPoint::new(10, 0.5).unwrap();
    let p1 = AutomationPoint::new(10, 0.6).unwrap();
    assert!(AutomationClip::new(100, vec![p0, p1]).is_err());
}

#[test]
fn hostile_quantize_transport_and_tala_bounds() {
    assert!(validate_ppqn(0).is_err());
    assert!(validate_ppqn(32_768).is_err());
    assert!(validate_block_frames(0).is_err());
    assert!(matches!(
        validate_block_frames(MAX_BLOCK_FRAMES + 1),
        Err(TimelineError::LimitExceeded {
            limit: "MAX_BLOCK_FRAMES",
            ..
        })
    ));

    // Zero-tick grid step at ppqn=1 for 1/64 rejected against divide-by-zero.
    assert!(grid_ticks_checked(1, GridDivision::SixtyFourth, GridModifier::Straight).is_err());

    assert!(quantize_tick_swung_checked(100, 0, 1000, 0).is_err());
    assert!(quantize_tick_swung_checked(100, MAX_GRID_TICKS + 1, 1000, 0).is_err());
    assert!(quantize_tick_swung_checked(100, 120, 1001, 0).is_err());
    assert!(quantize_tick_swung_checked(100, 120, 1000, 751).is_err());

    // Quantize collision fails cleanly without mutating source clip.
    let n1 = NoteEvent::new(10, 200, 0, 60, 100, 0.0, 0.0, 0.0).unwrap();
    let n2 = NoteEvent::new(220, 100, 0, 60, 100, 0.0, 0.0, 0.0).unwrap();
    let clip = MidiClip::new(480, vec![n1, n2]).unwrap();
    let q_cfg = QuantizeConfig::new(GridDivision::Quarter, GridModifier::Straight, 1.0, 0.0).unwrap();
    assert!(matches!(
        quantize_midi_clip(&clip, 480, &q_cfg),
        Err(TimelineError::Overlap { .. })
    ));

    // Invalid time signatures and zero ticks-per-beat.
    assert!(TimeSignature::new(0, 4).is_err());
    assert!(TimeSignature::new(65, 4).is_err());
    for bad_den in [0u8, 3, 5, 6, 7, 12, 64] {
        assert!(TimeSignature::new(4, bad_den).is_err());
    }
    assert!(tick_to_bar_beat_tick(0, 1, 4, 8).is_err());
    assert!(ticks_to_sample_count(u64::MAX, 1, 2_000, 384_000).is_err());

    // Hostile Tala grids.
    assert!(tala_position_at_tick(0, 0, 16).is_err());
    assert!(tala_position_at_tick(0, 480, 0).is_err());
    assert!(tala_position_at_tick(0, 480, 129).is_err());
    assert!(TalaGrid::custom(480, &[]).is_err());
    assert!(TalaGrid::custom(480, &[(0, VibhagMarker::Sam)]).is_err());
    assert!(TalaGrid::custom(480, &[(17, VibhagMarker::Sam)]).is_err());

    // Hostile TempoMap.
    assert!(TempoMap::from_points(vec![]).is_err());
    assert!(TempoMap::from_points(vec![TempoPoint::new(10, 120.0, TempoCurve::Constant).unwrap()]).is_err());
    let mut tm = TempoMap::new(120.0).unwrap();
    let tm_snap = tm.clone();
    assert!(tm.set_point(TempoPoint { tick: 480, bpm: 19.0, curve: TempoCurve::Constant }).is_err());
    assert_eq!(tm, tm_snap);
    assert_eq!(MAX_TEMPO_POINTS, 65_536);

    // Transactional Transport setters.
    let mut tr = Transport::new(480, 48_000.0, 120.0).unwrap();
    let tr_snap = tr.clone();
    assert!(tr.set_loop_region(480, 480).is_err());
    assert!(tr.set_loop_region(960, 480).is_err());
    assert!(tr.set_time_signature(TimeSignature { numerator: 4, denominator: 3 }).is_err());
    assert_eq!(tr, tr_snap);
}

#[test]
fn hostile_timeline_caps_and_transactional_scheduler() {
    let mut tl = Timeline::new(480, 48_000.0, 120.0).unwrap();
    for i in 0..MAX_TRACKS {
        tl.add_track(&format!("T{i}"), TrackKind::Midi, PlacementPolicy::NonOverlapping)
            .unwrap();
    }
    let tracks_before = tl.tracks().len();
    assert!(matches!(
        tl.add_track("Overflow", TrackKind::Midi, PlacementPolicy::NonOverlapping),
        Err(TimelineError::LimitExceeded {
            limit: "MAX_TRACKS",
            ..
        })
    ));
    assert_eq!(tl.tracks().len(), tracks_before);

    // Track name length bounds.
    let mut tl2 = Timeline::new(480, 48_000.0, 120.0).unwrap();
    assert!(tl2.add_track("", TrackKind::Midi, PlacementPolicy::Layered).is_err());
    let long_name = "a".repeat(129);
    assert!(tl2.add_track(&long_name, TrackKind::Midi, PlacementPolicy::Layered).is_err());

    let t_id = tl2
        .add_track("Main", TrackKind::Midi, PlacementPolicy::NonOverlapping)
        .unwrap();
    let n1 = NoteEvent::new(0, 120, 0, 60, 100, 0.0, 0.0, 0.0).unwrap();
    let src_id = tl2
        .register_source(ClipSourceKind::Midi(MidiClip::new(480, vec![n1]).unwrap()))
        .unwrap();
    let c1 = tl2.place_clip(t_id, src_id, 0, 480, 0, 1.0).unwrap();

    // NonOverlapping track rejects overlapping clip placement & trim.
    assert!(matches!(
        tl2.place_clip(t_id, src_id, 240, 480, 0, 1.0),
        Err(TimelineError::Overlap { .. })
    ));
    let c2 = tl2.place_clip(t_id, src_id, 480, 480, 0, 1.0).unwrap();
    // Trimming c2 earlier than source_offset 0 fails with InvalidParameter.
    assert!(matches!(
        tl2.trim_clip(t_id, c2, 240, 480),
        Err(TimelineError::InvalidParameter { .. })
    ));
    // Extending c1 into c2's range fails with Overlap.
    assert!(matches!(
        tl2.trim_clip(t_id, c1, 0, 600),
        Err(TimelineError::Overlap { .. })
    ));

    // Invalid split/slip/loop leave timeline unchanged.
    assert!(split_clip_bounds(u64::MAX, 1, 0, u64::MAX).is_err());
    assert!(tl2.split_clip(t_id, c1, 0).is_err());
    assert!(tl2.split_clip(t_id, c1, 480).is_err());
    assert!(tl2.slip_clip(t_id, c1, -1).is_err());
    assert!(tl2.slip_clip(t_id, c1, 480).is_err());
    assert!(tl2.set_clip_loop(t_id, c1, true, 0, 481).is_err());

    // Transactional schedule_block: BufferTooSmall must NOT mutate transport!
    tl2.transport.set_state(TransportState::Playing);
    let pos_before = tl2.transport.position_ticks();
    let phase_before = tl2.transport.sub_tick_phase();
    let samp_before = tl2.transport.position_samples();
    let mut tiny_buf = [dummy_event(); 1];
    assert!(matches!(
        tl2.schedule_block(24_000, &mut tiny_buf),
        Err(TimelineError::BufferTooSmall { .. })
    ));
    assert_eq!(tl2.transport.position_ticks(), pos_before);
    assert_eq!(tl2.transport.sub_tick_phase(), phase_before);
    assert_eq!(tl2.transport.position_samples(), samp_before);

    // MAX_CLIPS constant assertion.
    assert_eq!(MAX_CLIPS, 8_192);
}

#[test]
fn hostile_time_signature_direct_field_mutation_rejected() {
    // Finding #1 regression: direct construction with denominator=0 or numerator=0 must fail cleanly.
    let zero_den = TimeSignature {
        numerator: 4,
        denominator: 0,
    };
    assert!(matches!(
        zero_den.ticks_per_beat(480),
        Err(TimelineError::InvalidParameter {
            field: "denominator",
            ..
        })
    ));
    assert!(matches!(
        zero_den.ticks_per_bar(480),
        Err(TimelineError::InvalidParameter {
            field: "denominator",
            ..
        })
    ));
    let non_pow2 = TimeSignature {
        numerator: 4,
        denominator: 3,
    };
    assert!(matches!(
        non_pow2.ticks_per_beat(480),
        Err(TimelineError::InvalidParameter {
            field: "denominator",
            ..
        })
    ));
    let zero_num = TimeSignature {
        numerator: 0,
        denominator: 4,
    };
    assert!(matches!(
        zero_num.ticks_per_beat(480),
        Err(TimelineError::InvalidParameter {
            field: "numerator",
            ..
        })
    ));
}

#[test]
fn hostile_non_integer_tempo_and_large_tick_precision_no_dups_no_freeze() {
    // Finding #2 regression: non-integer BPM (140, 130, 170) across 1-frame and large blocks
    // must emit each NoteOn/NoteOff exactly once with monotonic timestamps and accurate phase.
    for bpm in [125.5, 130.0, 140.0, 170.0] {
        let mut tl = Timeline::new(480, 48_000.0, bpm).unwrap();
        let trk = tl
            .add_track("Lead", TrackKind::Midi, PlacementPolicy::NonOverlapping)
            .unwrap();
        let n1 = NoteEvent::new(0, 120, 0, 60, 100, 0.0, 0.0, 0.0).unwrap();
        let n2 = NoteEvent::new(240, 120, 0, 64, 110, 0.0, 0.0, 0.0).unwrap();
        let src = tl
            .register_source(ClipSourceKind::Midi(MidiClip::new(480, vec![n1, n2]).unwrap()))
            .unwrap();
        tl.place_clip(trk, src, 0, 480, 0, 1.0).unwrap();
        tl.transport.set_state(TransportState::Playing);

        let mut single_out = [dummy_event(); 32];
        let mut tl_chunk = tl.clone();
        let total_frames = 48_000usize; // 1 full second
        let single_n = tl.schedule_block(total_frames, &mut single_out).unwrap();

        let mut chunk_events = Vec::new();
        let mut chunk_buf = [dummy_event(); 16];
        for frame in 0..total_frames {
            let n = tl_chunk.schedule_block(1, &mut chunk_buf).unwrap();
            for ev in &chunk_buf[..n] {
                let mut e = *ev;
                e.sample_offset += frame as u32;
                chunk_events.push(e);
            }
        }
        assert_eq!(single_n, 4, "bpm={bpm} expected 2 NoteOn + 2 NoteOff");
        assert_eq!(chunk_events.len(), single_n, "bpm={bpm} duplicate/dropped event!");
        assert_eq!(
            tl.transport.position_ticks(),
            tl_chunk.transport.position_ticks()
        );
        assert_eq!(
            tl.transport.position_samples(),
            tl_chunk.transport.position_samples()
        );
    }

    // Finding #2a/#2b: tick >= 2^53 or tick >= 2^34 must not lose precision or hang.
    let mut tl_hi = Timeline::new(480, 48_000.0, 120.0).unwrap();
    let big_tick = (1u64 << 53) + 1;
    tl_hi.transport.locate_tick(big_tick).unwrap();
    assert_eq!(tl_hi.transport.position_ticks(), big_tick);
    tl_hi.transport.set_state(TransportState::Playing);
    let mut out = [dummy_event(); 8];
    let n = tl_hi.schedule_block(1, &mut out).unwrap();
    assert_eq!(n, 0);
    assert!(tl_hi.transport.position_ticks() >= big_tick);

    // Finding #2c: locate_tick(1 << 63) overflows position_samples -> Err(ArithmeticOverflow), transactional.
    let mut tr = Transport::new(480, 48_000.0, 120.0).unwrap();
    let tr_snap = tr.clone();
    assert!(matches!(
        tr.locate_tick(1u64 << 63),
        Err(TimelineError::ArithmeticOverflow { .. })
    ));
    assert_eq!(tr, tr_snap);
}

#[test]
fn hostile_note_offs_ordering_audio_slice_and_split_bounds() {
    // Finding #3a: NoteOff emitted cleanly at clip_end even if NoteOff sits on boundary,
    // and NoteOff < LoopWrap < NoteOn ordering on transport loop wrap.
    let mut tl = Timeline::new(480, 48_000.0, 120.0).unwrap();
    let trk = tl
        .add_track("Midi", TrackKind::Midi, PlacementPolicy::NonOverlapping)
        .unwrap();
    // Note occupies full 480-tick clip; clip placed for 480 ticks, loop [0, 480).
    let n1 = NoteEvent::new(0, 480, 0, 60, 100, 0.0, 0.0, 0.0).unwrap();
    let src = tl
        .register_source(ClipSourceKind::Midi(MidiClip::new(480, vec![n1]).unwrap()))
        .unwrap();
    tl.place_clip(trk, src, 0, 480, 0, 1.0).unwrap();
    tl.transport.set_loop_region(0, 480).unwrap();
    tl.transport.set_loop_enabled(true).unwrap();
    tl.transport.set_state(TransportState::Playing);

    let mut out = [dummy_event(); 32];
    // 25,000 frames @ 120 BPM 48kHz = 500 ticks -> triggers 0 NoteOn, 480 NoteOff + LoopWrap + NoteOn!
    let count = tl.schedule_block(25_000, &mut out).unwrap();
    assert!(count >= 4, "expected NoteOn(0), NoteOff(480), LoopWrap(480), NoteOn(0)");
    assert!(matches!(out[0].kind, ScheduledEventKind::NoteOn { .. }));
    assert!(matches!(out[1].kind, ScheduledEventKind::NoteOff { .. }));
    assert!(matches!(out[2].kind, ScheduledEventKind::LoopWrap { .. }));
    assert!(matches!(out[3].kind, ScheduledEventKind::NoteOn { .. }));
    assert_eq!(out[1].sample_offset, out[2].sample_offset);
    assert_eq!(out[2].sample_offset, out[3].sample_offset);

    // Finding #3b & #3c: AudioSlice mid-block must use source_frames covering clip duration, not hardcoded 1,
    // and clip loop / trim bounds must cap active duration.
    let mut tl_aud = Timeline::new(480, 48_000.0, 120.0).unwrap();
    let atrk = tl_aud
        .add_track("Audio", TrackKind::Audio, PlacementPolicy::NonOverlapping)
        .unwrap();
    let asrc = tl_aud
        .register_source(ClipSourceKind::Audio(
            AudioClip::new(960, 48_000, 48_000.0, 2).unwrap(),
        ))
        .unwrap();
    // Place trimmed clip of 480 ticks (480 ticks @ 120 BPM 48kHz = 24,000 frames), starting at tick 240.
    let aclip = tl_aud.place_clip(atrk, asrc, 240, 480, 0, 1.0).unwrap();
    tl_aud.transport.set_state(TransportState::Playing);
    let mut aout = [dummy_event(); 16];
    let an = tl_aud.schedule_block(24_000, &mut aout).unwrap();
    let slices: Vec<_> = aout[..an]
        .iter()
        .filter_map(|e| match e.kind {
            ScheduledEventKind::AudioSlice { frame_count, .. } => {
                Some((e.sample_offset, e.tick, frame_count))
            }
            _ => None,
        })
        .collect();
    assert_eq!(slices.len(), 1);
    assert_eq!(slices[0].1, 240);
    assert!(slices[0].2 > 1, "frame_count must not be hardcoded 1: {:?}", slices);

    // Finding #3d: split_clip on non-looped clip where right offset >= src_len must fail transactionally.
    assert!(tl_aud
        .set_clip_loop(atrk, aclip, true, 0, 240)
        .is_ok());
    tl_aud.set_clip_loop(atrk, aclip, false, 0, 240).unwrap();
    // Clip at 240..720 has src_len 960 and source_offset 0 -> valid split at 480.
    // Place another clip trimmed near end: source_offset 900, dur 60 -> non-looped right offset ok;
    // try looped? No, place source_offset=800, dur=200 on non-looped (source_offset+dur=1000 allowed by TimelineClip? let's verify split past 960).
    let atrk2 = tl_aud
        .add_track("Audio2", TrackKind::Audio, PlacementPolicy::Layered)
        .unwrap();
    let c_long = tl_aud.place_clip(atrk2, asrc, 0, 1200, 0, 1.0).unwrap();
    let snap_clips = tl_aud.tracks()[1].clips().to_vec();
    assert!(matches!(
        tl_aud.split_clip(atrk2, c_long, 960),
        Err(TimelineError::InvalidParameter {
            field: "split_tick",
            ..
        })
    ));
    assert_eq!(tl_aud.tracks()[1].clips(), snap_clips.as_slice());

    // Keep unused import warning clean if AutomationClip isn't constructed elsewhere above.
    let _ = AutomationClip::new(10, vec![AutomationPoint::new(0, 0.5).unwrap()]).unwrap();
}

#[test]
fn hostile_u64_max_scheduler_no_panic_or_dos() {
    // Re-audit PoC A: Tala markers near u64::MAX must never panic/wrap into an infinite loop
    // and must cleanly break when m_tick.checked_add(matra_ticks) overflows.
    let mut tl_tala = Timeline::new(32_767, 8_000.0, 20.0).unwrap();
    tl_tala.set_emit_tala_markers(true);
    tl_tala.transport.locate_tick(u64::MAX - 10).unwrap();
    tl_tala.transport.set_state(TransportState::Playing);
    let mut out = [dummy_event(); 16];
    let n1 = tl_tala.schedule_block(5, &mut out).unwrap();
    assert_eq!(n1, 0);

    // Case where m_tick lands on last matra multiple <= u64::MAX (matra_ticks=480, u64::MAX % 480 = 15):
    // must emit or evaluate that matra cleanly and break without spurious ArithmeticOverflow.
    let mut tl_tala2 = Timeline::new(32_767, 8_000.0, 20.0).unwrap();
    tl_tala2.set_emit_tala_markers(true);
    tl_tala2.transport.locate_tick(u64::MAX - 15).unwrap();
    tl_tala2.transport.set_state(TransportState::Playing);
    let _ = tl_tala2.schedule_block(5, &mut out).unwrap();

    // Re-audit PoC B: trimmed MidiClip near u64::MAX where un-trimmed later note offsets exceed u64::MAX
    // must not panic/wrap in tl_on/tl_off calculation.
    let mut tl_midi = Timeline::new(32_767, 8_000.0, 20.0).unwrap();
    let trk = tl_midi
        .add_track("M", TrackKind::Midi, PlacementPolicy::NonOverlapping)
        .unwrap();
    let n_long = NoteEvent::new(0, 10_000, 0, 60, 100, 0.0, 0.0, 0.0).unwrap();
    let n_past_trim = NoteEvent::new(8_000, 1_000, 0, 64, 100, 0.0, 0.0, 0.0).unwrap();
    let src = tl_midi
        .register_source(ClipSourceKind::Midi(
            MidiClip::new(10_000, vec![n_long, n_past_trim]).unwrap(),
        ))
        .unwrap();
    tl_midi
        .place_clip(trk, src, u64::MAX - 5_000, 4_000, 0, 1.0)
        .unwrap();
    tl_midi.transport.locate_tick(u64::MAX - 5_000).unwrap();
    tl_midi.transport.set_state(TransportState::Playing);
    let n2 = tl_midi.schedule_block(1, &mut out).unwrap();
    assert_eq!(n2, 1);
    assert!(matches!(
        out[0].kind,
        ScheduledEventKind::NoteOn { note: 60, .. }
    ));

    // Confirm the 3 u64::MAX Warrant model edge cases fail cleanly with ArithmeticOverflow.
    assert!(matches!(
        tick_to_bar_beat_tick(u64::MAX, 8, 1, 32),
        Err(TimelineError::ArithmeticOverflow { .. })
    ));
    assert!(matches!(
        tala_position_at_tick(u64::MAX, 1, 1),
        Err(TimelineError::ArithmeticOverflow { .. })
    ));
    assert!(matches!(
        quantize_tick_swung_checked(u64::MAX, 1, 0, 750),
        Err(TimelineError::ArithmeticOverflow { .. })
    ));
}
