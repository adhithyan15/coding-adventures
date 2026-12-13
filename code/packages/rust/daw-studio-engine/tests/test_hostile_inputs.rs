//! Hostile input tests proving CWE-20, CWE-22, CWE-190, CWE-369, CWE-400,
//! CWE-674, CWE-835, and CWE-1321 resilience plus transactional atomicity in
//! `daw-studio-engine` (`DAW07`).

use daw_studio_engine::{
    from_json, to_json, validate_block_frames_u64, validate_bounce_budget_u64,
    validate_clip_count_u64, validate_ident_byte_u8, validate_identifier, validate_json_depth_u64,
    validate_midi_note_u8, validate_project_bytes_u64, validate_sample_rate_u64,
    validate_track_count_u64, InstrumentKind, StudioClip, StudioError, StudioNote, StudioProject,
    StudioSession, TrackFxConfig, TrackSpec, MAX_BLOCK_FRAMES, MAX_BOLS_LEN, MAX_BOUNCE_SECONDS,
    MAX_CLIPS, MAX_ID_LEN, MAX_JSON_DEPTH, MAX_JSON_TOKENS, MAX_NOTES_PER_CLIP, MAX_PROJECT_BYTES,
    MAX_TRACKS,
};

const NON_FINITES: [f64; 3] = [f64::NAN, f64::INFINITY, f64::NEG_INFINITY];

fn base_note() -> StudioNote {
    StudioNote {
        start_tick: 0,
        duration_ticks: 240,
        note: 60,
        velocity: 100,
        pitch_bend_cents: 0.0,
    }
}

fn base_track(id: &str) -> TrackSpec {
    TrackSpec {
        id: id.to_string(),
        name: format!("Track {id}"),
        instrument: InstrumentKind::Subtractive,
        midi_channel: 0,
        gain_db: 0.0,
        pan: 0.0,
        mute: false,
        solo: false,
        fx: TrackFxConfig::default(),
        clips: vec![StudioClip {
            id: format!("clip-{id}"),
            start_tick: 0,
            duration_ticks: 480,
            notes: vec![base_note()],
            bols: None,
        }],
    }
}

#[test]
fn hostile_cwe_20_non_finite_and_out_of_range_parameters_fail_closed() {
    for bad in NON_FINITES {
        assert!(matches!(
            StudioSession::new(bad, 120.0, 480),
            Err(StudioError::NonFinite(_))
        ));
        assert!(matches!(
            StudioSession::new(48_000.0, bad, 480),
            Err(StudioError::NonFinite(_))
        ));
        assert!(matches!(
            StudioProject::new("p1", "P1", bad, 120.0, 480),
            Err(StudioError::NonFinite(_))
        ));

        let mut tr = base_track("t1");
        tr.gain_db = bad;
        assert!(matches!(tr.validate(), Err(StudioError::NonFinite(_))));

        let mut tr2 = base_track("t2");
        tr2.pan = bad;
        assert!(matches!(tr2.validate(), Err(StudioError::NonFinite(_))));

        let fx = TrackFxConfig {
            eq_low_gain_db: bad,
            ..TrackFxConfig::default()
        };
        assert!(matches!(fx.validate(), Err(StudioError::NonFinite(_))));
        let fx2 = TrackFxConfig {
            delay_seconds: bad,
            ..TrackFxConfig::default()
        };
        assert!(matches!(fx2.validate(), Err(StudioError::NonFinite(_))));
        let fx3 = TrackFxConfig {
            reverb_rt60: bad,
            ..TrackFxConfig::default()
        };
        assert!(matches!(fx3.validate(), Err(StudioError::NonFinite(_))));

        let mut note = base_note();
        note.pitch_bend_cents = bad;
        assert!(matches!(note.validate(), Err(StudioError::NonFinite(_))));
    }

    // Out-of-range sample rates, tempo, ppqn, channel, velocity, note, gain, pan
    assert!(matches!(
        StudioSession::new(7_999.0, 120.0, 480),
        Err(StudioError::InvalidParameter(_))
    ));
    assert!(matches!(
        StudioSession::new(384_001.0, 120.0, 480),
        Err(StudioError::InvalidParameter(_))
    ));
    assert!(matches!(
        StudioSession::new(48_000.0, 19.9, 480),
        Err(StudioError::InvalidParameter(_))
    ));
    assert!(matches!(
        StudioSession::new(48_000.0, 400.1, 480),
        Err(StudioError::InvalidParameter(_))
    ));
    assert!(matches!(
        StudioSession::new(48_000.0, 120.0, 0),
        Err(StudioError::InvalidParameter(_))
    ));

    let mut bad_ch = base_track("t-ch");
    bad_ch.midi_channel = 16;
    assert!(matches!(bad_ch.validate(), Err(StudioError::InvalidParameter(_))));

    let mut bad_vel = base_note();
    bad_vel.velocity = 0;
    assert!(matches!(bad_vel.validate(), Err(StudioError::InvalidParameter(_))));
    bad_vel.velocity = 128;
    assert!(matches!(bad_vel.validate(), Err(StudioError::InvalidParameter(_))));

    let mut bad_note = base_note();
    bad_note.note = 128;
    assert!(matches!(bad_note.validate(), Err(StudioError::InvalidParameter(_))));
}

#[test]
fn hostile_cwe_22_and_1321_identifiers_and_prototype_keys_rejected() {
    let bad_ids = [
        "",
        "..",
        "a/../b",
        "foo/bar",
        "foo\\bar",
        "bad\0id",
        "bad\nid",
        "bad\tid",
        "bad\x7fid",
    ];
    for id in bad_ids {
        assert!(
            matches!(
                validate_identifier("id", id),
                Err(StudioError::InvalidParameter(_))
            ),
            "expected InvalidParameter for '{id:?}'"
        );
    }

    for proto in ["__proto__", "constructor", "prototype"] {
        assert!(matches!(
            validate_identifier("id", proto),
            Err(StudioError::JsonPrototypeKey(_))
        ));

        let payload = format!(
            "{{\"sample_rate_hz\":48000,\"tempo_bpm\":120,\"ppqn\":480,\"tracks\":[],\"{proto}\":1}}"
        );
        assert!(
            matches!(from_json(&payload), Err(StudioError::JsonPrototypeKey(_))),
            "expected JsonPrototypeKey for object key '{proto}'"
        );
    }

    let oversized = "a".repeat(MAX_ID_LEN + 1);
    assert!(matches!(
        validate_identifier("id", &oversized),
        Err(StudioError::LimitExceeded(_))
    ));
}

#[test]
fn hostile_cwe_400_674_835_json_depth_size_tokens_duplicates_and_syntax() {
    // Empty and 1-byte payloads
    assert!(matches!(from_json(""), Err(StudioError::LimitExceeded(_))));
    assert!(matches!(from_json("{"), Err(StudioError::LimitExceeded(_))));

    // > MAX_PROJECT_BYTES (4 MiB)
    let mut huge = String::with_capacity(MAX_PROJECT_BYTES + 16);
    huge.push_str("{\"id\":\"");
    for _ in 0..MAX_PROJECT_BYTES {
        huge.push('a');
    }
    huge.push_str("\"}");
    assert!(matches!(from_json(&huge), Err(StudioError::LimitExceeded(_))));

    // Depth > MAX_JSON_DEPTH (32): 33 nested objects
    let mut deep = String::new();
    for _ in 0..=MAX_JSON_DEPTH {
        deep.push_str("{\"a\":");
    }
    deep.push('1');
    for _ in 0..=MAX_JSON_DEPTH {
        deep.push('}');
    }
    assert!(matches!(from_json(&deep), Err(StudioError::JsonDepth(_))));

    // Depth > MAX_JSON_DEPTH (32): 33 nested arrays
    let deep_arr = format!(
        "{{\"sample_rate_hz\":48000,\"tempo_bpm\":120,\"ppqn\":480,\"tracks\":{}1{}}}",
        "[".repeat(MAX_JSON_DEPTH),
        "]".repeat(MAX_JSON_DEPTH)
    );
    assert!(matches!(from_json(&deep_arr), Err(StudioError::JsonDepth(_))));

    // Token count > MAX_JSON_TOKENS (262_144)
    let mut many_tokens = String::from("{\"a\":[");
    for i in 0..=(MAX_JSON_TOKENS / 2) {
        if i > 0 {
            many_tokens.push(',');
        }
        many_tokens.push('1');
    }
    many_tokens.push_str("]}");
    assert!(matches!(
        from_json(&many_tokens),
        Err(StudioError::LimitExceeded(_))
    ));

    // Duplicate object keys
    let dup = "{\"sample_rate_hz\":48000,\"sample_rate_hz\":44100,\"tempo_bpm\":120,\"ppqn\":480,\"tracks\":[]}";
    assert!(matches!(from_json(dup), Err(StudioError::JsonSyntax(_))));

    // Trailing garbage
    let trailing = "{\"sample_rate_hz\":48000,\"tempo_bpm\":120,\"ppqn\":480,\"tracks\":[]} trailing";
    assert!(matches!(from_json(trailing), Err(StudioError::JsonSyntax(_))));

    // Leading zero, overflow to Inf, NaN literal, unescaped control byte, control escape, lone surrogate
    for bad_json in [
        "{\"sample_rate_hz\":048000,\"tempo_bpm\":120,\"ppqn\":480,\"tracks\":[]}",
        "{\"sample_rate_hz\":NaN,\"tempo_bpm\":120,\"ppqn\":480,\"tracks\":[]}",
        "{\"sample_rate_hz\":Infinity,\"tempo_bpm\":120,\"ppqn\":480,\"tracks\":[]}",
        "{\"id\":\"bad\\nid\",\"sample_rate_hz\":48000,\"tempo_bpm\":120,\"ppqn\":480,\"tracks\":[]}",
        "{\"id\":\"bad\\u0000id\",\"sample_rate_hz\":48000,\"tempo_bpm\":120,\"ppqn\":480,\"tracks\":[]}",
        "{\"id\":\"\\uD800\",\"sample_rate_hz\":48000,\"tempo_bpm\":120,\"ppqn\":480,\"tracks\":[]}",
        "{\"id\":\"bad\nid\",\"sample_rate_hz\":48000,\"tempo_bpm\":120,\"ppqn\":480,\"tracks\":[]}",
    ] {
        assert!(
            from_json(bad_json).is_err(),
            "expected hostile JSON rejection for {bad_json}"
        );
    }

    let overflow_num = "{\"sample_rate_hz\":1e999,\"tempo_bpm\":120,\"ppqn\":480,\"tracks\":[]}";
    assert!(matches!(
        from_json(overflow_num),
        Err(StudioError::NonFinite(_))
    ));
}

#[test]
fn hostile_cwe_400_track_clip_note_bol_and_render_caps() {
    // 65 tracks > MAX_TRACKS
    let mut proj = StudioProject::default();
    for i in 0..=MAX_TRACKS {
        proj.tracks.push(base_track(&format!("t-{i}")));
    }
    assert!(matches!(proj.validate(), Err(StudioError::LimitExceeded(_))));

    // 4097 clips > MAX_CLIPS
    let mut proj_clips = StudioProject::default();
    let mut tr = base_track("t0");
    tr.clips.clear();
    for i in 0..=MAX_CLIPS {
        tr.clips.push(StudioClip {
            id: format!("c-{i}"),
            start_tick: 0,
            duration_ticks: 480,
            notes: vec![],
            bols: None,
        });
    }
    proj_clips.tracks.push(tr);
    assert!(matches!(
        proj_clips.validate(),
        Err(StudioError::LimitExceeded(_))
    ));

    // 4097 notes > MAX_NOTES_PER_CLIP
    let clip_too_many_notes = StudioClip {
        id: "c-big".to_string(),
        start_tick: 0,
        duration_ticks: 480,
        notes: vec![base_note(); MAX_NOTES_PER_CLIP + 1],
        bols: None,
    };
    assert!(matches!(
        clip_too_many_notes.validate(),
        Err(StudioError::LimitExceeded(_))
    ));

    // Oversized / invalid bols
    let clip_big_bols = StudioClip {
        id: "c-bol".to_string(),
        start_tick: 0,
        duration_ticks: 480,
        notes: vec![],
        bols: Some("Dha ".repeat(MAX_BOLS_LEN)),
    };
    assert!(matches!(
        clip_big_bols.validate(),
        Err(StudioError::LimitExceeded(_))
    ));

    let clip_bad_bols = StudioClip {
        id: "c-badbol".to_string(),
        start_tick: 0,
        duration_ticks: 480,
        notes: vec![],
        bols: Some("Dha InvalidStroke".to_string()),
    };
    assert!(matches!(
        clip_bad_bols.validate(),
        Err(StudioError::InvalidParameter(_))
    ));

    // Render bounds & bounce atomicity
    let mut session = StudioSession::new(48_000.0, 120.0, 480).unwrap();
    let mut empty_l = [];
    let mut empty_r = [];
    assert!(matches!(
        session.render_block(&mut empty_l, &mut empty_r),
        Err(StudioError::LimitExceeded(_))
    ));

    let mut l_too_big = vec![0.0; MAX_BLOCK_FRAMES + 1];
    let mut r_too_big = vec![0.0; MAX_BLOCK_FRAMES + 1];
    assert!(matches!(
        session.render_block(&mut l_too_big, &mut r_too_big),
        Err(StudioError::LimitExceeded(_))
    ));

    let mut l = vec![0.0; 128];
    let mut r = vec![0.0; 64];
    assert!(matches!(
        session.render_block(&mut l, &mut r),
        Err(StudioError::InvalidParameter(_))
    ));

    // Transactional load_project_json keeps existing session untouched on failure
    let snapshot_json = to_json(session.project()).unwrap();
    assert!(session.load_project_json("{\"__proto__\":true}").is_err());
    assert_eq!(to_json(session.project()).unwrap(), snapshot_json);

    // Hostile bounce durations & 384 kHz WAV rejection leave sample_cursor untouched
    let mut l_ok = vec![0.0; 256];
    let mut r_ok = vec![0.0; 256];
    session.render_block(&mut l_ok, &mut r_ok).unwrap();
    let cursor_before = session.sample_cursor();

    assert!(matches!(
        session.bounce_wav_bytes(f64::NAN),
        Err(StudioError::NonFinite(_))
    ));
    assert!(matches!(
        session.bounce_wav_bytes(0.0),
        Err(StudioError::InvalidParameter(_))
    ));
    assert!(matches!(
        session.bounce_wav_bytes((MAX_BOUNCE_SECONDS + 1) as f64),
        Err(StudioError::LimitExceeded(_))
    ));
    assert_eq!(session.sample_cursor(), cursor_before);

    let mut s_384k = StudioSession::new(384_000.0, 120.0, 480).unwrap();
    assert!(matches!(
        s_384k.bounce_wav_bytes(0.1),
        Err(StudioError::PcmFailure(_))
    ));
}

#[test]
fn hostile_warrant_helpers_reject_all_boundary_violations() {
    assert!(validate_sample_rate_u64(0).is_err());
    assert!(validate_sample_rate_u64(7_999).is_err());
    assert!(validate_sample_rate_u64(384_001).is_err());
    assert!(validate_track_count_u64(65).is_err());
    assert!(validate_clip_count_u64(4_097).is_err());
    assert!(validate_block_frames_u64(0).is_err());
    assert!(validate_block_frames_u64(65_537).is_err());
    assert!(validate_bounce_budget_u64(48_000, 0).is_err());
    assert!(validate_bounce_budget_u64(48_000, 601).is_err());
    assert!(validate_project_bytes_u64(0).is_err());
    assert!(validate_project_bytes_u64(1).is_err());
    assert!(validate_project_bytes_u64(MAX_PROJECT_BYTES as u64 + 1).is_err());
    assert!(validate_json_depth_u64(0).is_err());
    assert!(validate_json_depth_u64(33).is_err());
    assert!(validate_midi_note_u8(128).is_err());
    assert!(validate_ident_byte_u8(b'.').is_err());
    assert!(validate_ident_byte_u8(b'/').is_err());
    assert!(validate_ident_byte_u8(0).is_err());
}
