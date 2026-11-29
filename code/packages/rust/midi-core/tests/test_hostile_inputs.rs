//! Zero-CVE hostile-input test suite for `midi-core` (DAW03).
//!
//! Exercises CWE-20, CWE-125, CWE-190, CWE-369, CWE-400, CWE-674, and CWE-835
//! boundaries across VLQ, SMF, MPE, and TempoMap APIs.

use midi_core::{
    bpm_to_us_per_quarter, decode_vlq, decode_vlq_checked, encode_meend_glide, encode_smf,
    encode_vlq, micros_to_ticks_checked, mpe_note_frequency_hz, mpe_pitch_bend_cents_x1000,
    parse_smf, samples_to_ticks_checked, semitones_to_pitch_bend_14, ticks_to_micros_checked,
    ticks_to_samples_checked, ChannelMessage, MetaEvent, MidiError, MidiEvent, MidiEventKind,
    MidiFile, MidiTrack, MpeConfiguration, MpeProcessor, MpeZoneConfig, MpeZoneKind, SmfFormat,
    TempoChange, TempoMap, TimeDivision, MAX_EVENTS, MAX_META_BYTES, MAX_MIDI_BYTES,
    MAX_SYSEX_BYTES, MAX_TEMPO_CHANGES, MAX_TRACKS, MAX_VLQ_VALUE,
};

fn build_smf(format: u16, tracks: u16, division: u16, track_chunks: &[&[u8]]) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(b"MThd");
    out.extend_from_slice(&6u32.to_be_bytes());
    out.extend_from_slice(&format.to_be_bytes());
    out.extend_from_slice(&tracks.to_be_bytes());
    out.extend_from_slice(&division.to_be_bytes());
    for chunk in track_chunks {
        out.extend_from_slice(b"MTrk");
        out.extend_from_slice(&(chunk.len() as u32).to_be_bytes());
        out.extend_from_slice(chunk);
    }
    out
}

#[test]
fn hostile_vlq_rejects_empty_truncated_overlong_and_overflow() {
    assert_eq!(
        decode_vlq(&[]),
        Err(MidiError::UnexpectedEof { context: "VLQ" })
    );
    assert_eq!(
        decode_vlq_checked(&[0x80]),
        Err(MidiError::UnexpectedEof { context: "VLQ" })
    );
    assert_eq!(
        decode_vlq_checked(&[0x81, 0x80, 0x80]),
        Err(MidiError::UnexpectedEof { context: "VLQ" })
    );
    // 4 continuation bytes in a row -> CWE-835 bounded rejection
    assert_eq!(
        decode_vlq_checked(&[0x80, 0x80, 0x80, 0x80, 0x00]),
        Err(MidiError::VlqTooLong)
    );
    assert_eq!(
        decode_vlq(&[0xFF, 0xFF, 0xFF, 0xFF]),
        Err(MidiError::VlqTooLong)
    );
    assert_eq!(
        encode_vlq(MAX_VLQ_VALUE + 1),
        Err(MidiError::VlqOverflow {
            value: MAX_VLQ_VALUE + 1
        })
    );
    assert_eq!(
        encode_vlq(u32::MAX),
        Err(MidiError::VlqOverflow { value: u32::MAX })
    );
}

#[test]
fn hostile_smf_headers_and_allocation_bombs_rejected() {
    // Truncated header
    assert!(matches!(
        parse_smf(b"MThd\x00\x00\x00\x06\x00\x00"),
        Err(MidiError::UnexpectedEof { .. })
    ));
    // Bad magic
    assert!(matches!(
        parse_smf(b"RIFF\x00\x00\x00\x06\x00\x00\x00\x01\x01\xe0"),
        Err(MidiError::InvalidHeader { .. })
    ));
    // MThd length != 6
    let mut bad_len = build_smf(0, 1, 480, &[&[0x00, 0xFF, 0x2F, 0x00]]);
    bad_len[7] = 7;
    assert!(matches!(
        parse_smf(&bad_len),
        Err(MidiError::InvalidHeader { .. })
    ));
    // Unsupported SMF format 3
    let bad_fmt = build_smf(3, 1, 480, &[&[0x00, 0xFF, 0x2F, 0x00]]);
    assert!(matches!(
        parse_smf(&bad_fmt),
        Err(MidiError::InvalidHeader { .. })
    ));
    // Format 0 with 2 tracks
    let fmt0_2trk = build_smf(
        0,
        2,
        480,
        &[&[0x00, 0xFF, 0x2F, 0x00], &[0x00, 0xFF, 0x2F, 0x00]],
    );
    assert!(matches!(
        parse_smf(&fmt0_2trk),
        Err(MidiError::InvalidHeader { .. })
    ));
    // Zero tracks
    let zero_trk = build_smf(1, 0, 480, &[]);
    assert!(matches!(
        parse_smf(&zero_trk),
        Err(MidiError::InvalidHeader { .. })
    ));
    // > MAX_TRACKS
    let too_many_trk = build_smf(1, (MAX_TRACKS + 1) as u16, 480, &[]);
    assert!(matches!(
        parse_smf(&too_many_trk),
        Err(MidiError::LimitExceeded {
            limit: "MAX_TRACKS",
            ..
        })
    ));
    // Zero PPQN (CWE-369)
    let zero_ppqn = build_smf(0, 1, 0, &[&[0x00, 0xFF, 0x2F, 0x00]]);
    assert!(matches!(
        parse_smf(&zero_ppqn),
        Err(MidiError::InvalidHeader { .. })
    ));
    // Invalid SMPTE fps & 0 subframes
    let bad_smpte_fps = build_smf(0, 1, 0x9010, &[&[0x00, 0xFF, 0x2F, 0x00]]);
    assert!(matches!(
        parse_smf(&bad_smpte_fps),
        Err(MidiError::InvalidHeader { .. })
    ));
    let bad_smpte_sub = build_smf(0, 1, 0xE800, &[&[0x00, 0xFF, 0x2F, 0x00]]);
    assert!(matches!(
        parse_smf(&bad_smpte_sub),
        Err(MidiError::InvalidHeader { .. })
    ));
    // CWE-400 Allocation bomb: declared MTrk length = 0xFFFF_FFFF on tiny buffer
    let mut bomb = Vec::new();
    bomb.extend_from_slice(b"MThd\x00\x00\x00\x06\x00\x00\x00\x01\x01\xe0");
    bomb.extend_from_slice(b"MTrk\xff\xff\xff\xff\x00\xff\x2f\x00");
    assert!(matches!(
        parse_smf(&bomb),
        Err(MidiError::TrackLengthMismatch { .. })
    ));
    // Exceeds MAX_MIDI_BYTES upfront
    let oversized = vec![0u8; MAX_MIDI_BYTES + 1];
    assert_eq!(
        parse_smf(&oversized),
        Err(MidiError::LimitExceeded {
            limit: "MAX_MIDI_BYTES",
            actual: MAX_MIDI_BYTES + 1,
            max: MAX_MIDI_BYTES,
        })
    );
}

#[test]
fn hostile_running_status_and_sysex_meta_bombs_rejected() {
    // Missing initial running status (data byte 0x3C directly after delta 0)
    let missing_rs = build_smf(0, 1, 480, &[&[0x00, 0x3C, 0x40, 0x00, 0xFF, 0x2F, 0x00]]);
    assert!(matches!(
        parse_smf(&missing_rs),
        Err(MidiError::MissingStatusByte { .. })
    ));

    // Running status MUST be cleared by Meta event (FF 03 00) per MIDI spec
    let after_meta = build_smf(
        0,
        1,
        480,
        &[&[
            0x00, 0x90, 0x3C, 0x40, // NoteOn sets running status 0x90
            0x00, 0xFF, 0x03, 0x00, // Meta clears running status
            0x00, 0x3E, 0x40, // Bare data byte -> MUST fail!
            0x00, 0xFF, 0x2F, 0x00,
        ]],
    );
    assert!(matches!(
        parse_smf(&after_meta),
        Err(MidiError::MissingStatusByte { .. })
    ));

    // Running status MUST be cleared by SysEx (F0 / F7) per MIDI spec
    for sysex_tag in [0xF0u8, 0xF7u8] {
        let after_sysex = build_smf(
            0,
            1,
            480,
            &[&[
                0x00, 0x90, 0x3C, 0x40, // sets running status
                0x00, sysex_tag, 0x01, 0x7F, // SysEx clears running status
                0x00, 0x3E, 0x40, // Bare data byte -> MUST fail!
                0x00, 0xFF, 0x2F, 0x00,
            ]],
        );
        assert!(matches!(
            parse_smf(&after_sysex),
            Err(MidiError::MissingStatusByte { .. })
        ));
    }

    // Truncated channel message under running status
    let trunc_msg = build_smf(0, 1, 480, &[&[0x00, 0x90, 0x3C]]);
    assert!(matches!(
        parse_smf(&trunc_msg),
        Err(MidiError::UnexpectedEof { .. })
    ));

    // High bit set inside MIDI data byte (0x80 instead of 7-bit)
    let bad_data = build_smf(0, 1, 480, &[&[0x00, 0x90, 0x80, 0x40, 0x00, 0xFF, 0x2F, 0x00]]);
    assert!(matches!(
        parse_smf(&bad_data),
        Err(MidiError::InvalidDataByte { byte: 0x80, .. })
    ));

    // Disallowed system realtime/common byte in SMF
    let bad_status = build_smf(0, 1, 480, &[&[0x00, 0xF8, 0x00, 0xFF, 0x2F, 0x00]]);
    assert!(matches!(
        parse_smf(&bad_status),
        Err(MidiError::InvalidStatusByte { status: 0xF8, .. })
    ));

    // SysEx bomb: declared VLQ length = MAX_SYSEX_BYTES + 1
    let mut sysex_len_vlq = encode_vlq((MAX_SYSEX_BYTES + 1) as u32).unwrap();
    let mut trk = vec![0x00, 0xF0];
    trk.append(&mut sysex_len_vlq);
    trk.extend_from_slice(&[0x00, 0xFF, 0x2F, 0x00]);
    let sysex_bomb = build_smf(0, 1, 480, &[&trk]);
    assert!(matches!(
        parse_smf(&sysex_bomb),
        Err(MidiError::LimitExceeded {
            limit: "MAX_SYSEX_BYTES",
            ..
        })
    ));

    // Meta bomb: declared VLQ length = MAX_META_BYTES + 1
    let mut meta_len_vlq = encode_vlq((MAX_META_BYTES + 1) as u32).unwrap();
    let mut mtrk = vec![0x00, 0xFF, 0x01];
    mtrk.append(&mut meta_len_vlq);
    mtrk.extend_from_slice(&[0x00, 0xFF, 0x2F, 0x00]);
    let meta_bomb = build_smf(0, 1, 480, &[&mtrk]);
    assert!(matches!(
        parse_smf(&meta_bomb),
        Err(MidiError::LimitExceeded {
            limit: "MAX_META_BYTES",
            ..
        })
    ));

    // Missing EndOfTrack
    let no_eot = build_smf(0, 1, 480, &[&[0x00, 0x90, 0x3C, 0x40]]);
    assert!(matches!(
        parse_smf(&no_eot),
        Err(MidiError::TrackLengthMismatch { .. })
    ));

    // Trailing bytes after EndOfTrack inside MTrk
    let after_eot = build_smf(
        0,
        1,
        480,
        &[&[0x00, 0xFF, 0x2F, 0x00, 0x00, 0x90, 0x3C, 0x40]],
    );
    assert!(matches!(
        parse_smf(&after_eot),
        Err(MidiError::TrackLengthMismatch { .. })
    ));

    // Trailing bytes after final MTrk
    let mut trailing_file = build_smf(0, 1, 480, &[&[0x00, 0xFF, 0x2F, 0x00]]);
    trailing_file.extend_from_slice(&[0x01, 0x02]);
    assert!(matches!(
        parse_smf(&trailing_file),
        Err(MidiError::InvalidTrackHeader { .. })
    ));
}

#[test]
fn hostile_max_events_enforced() {
    // 500,000 NoteOn events + EndOfTrack = 500,001 events -> MAX_EVENTS exceeded
    let mut trk = Vec::with_capacity(MAX_EVENTS * 4 + 8);
    for _ in 0..MAX_EVENTS {
        trk.extend_from_slice(&[0x00, 0x90, 0x3C, 0x40]);
    }
    trk.extend_from_slice(&[0x00, 0xFF, 0x2F, 0x00]);
    let smf = build_smf(0, 1, 480, &[&trk]);
    assert!(matches!(
        parse_smf(&smf),
        Err(MidiError::LimitExceeded {
            limit: "MAX_EVENTS",
            ..
        })
    ));
}

#[test]
fn hostile_tempo_and_mpe_guards() {
    // Division by zero & out-of-range guards (CWE-369 / CWE-190 / CWE-20)
    assert!(matches!(
        ticks_to_samples_checked(480, 0, 500_000, 48_000),
        Err(MidiError::InvalidParameter { field: "ppqn", .. })
    ));
    assert!(matches!(
        ticks_to_samples_checked(480, 480, 0, 48_000),
        Err(MidiError::InvalidParameter {
            field: "us_per_quarter",
            ..
        })
    ));
    assert!(matches!(
        ticks_to_samples_checked(480, 480, 500_000, 0),
        Err(MidiError::InvalidParameter {
            field: "sample_rate_hz",
            ..
        })
    ));
    assert!(matches!(
        ticks_to_samples_checked(u64::MAX, 1, 16_777_215, 384_000),
        Err(MidiError::ArithmeticOverflow { .. })
    ));
    assert!(matches!(
        ticks_to_micros_checked(u64::MAX, 1, 16_777_215),
        Err(MidiError::ArithmeticOverflow { .. })
    ));
    assert!(matches!(
        micros_to_ticks_checked(u64::MAX, 32_767, 1),
        Err(MidiError::ArithmeticOverflow { .. })
    ));
    assert!(matches!(
        samples_to_ticks_checked(u64::MAX, 32_767, 1, 1),
        Err(MidiError::ArithmeticOverflow { .. })
    ));

    // Non-finite BPM and float MPE inputs
    for bad in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY, 0.0, -120.0] {
        assert!(bpm_to_us_per_quarter(bad).is_err());
        assert!(mpe_note_frequency_hz(69, 8192, 48, bad).is_err());
    }
    for bad in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        assert!(semitones_to_pitch_bend_14(bad, 48).is_err());
        assert!(encode_meend_glide(1, bad, 0.0, 48, 8, 10).is_err());
        assert!(encode_meend_glide(1, 0.0, bad, 48, 8, 10).is_err());
    }
    assert!(semitones_to_pitch_bend_14(0.0, 0).is_err());
    assert!(mpe_pitch_bend_cents_x1000(16_384, 48).is_err());
    assert!(mpe_pitch_bend_cents_x1000(8_192, 97).is_err());

    // Overlapping MPE zones rejected
    let lower = MpeZoneConfig::new(MpeZoneKind::Lower, 8).unwrap();
    let upper = MpeZoneConfig::new(MpeZoneKind::Upper, 7).unwrap();
    assert!(MpeConfiguration::new(Some(lower), Some(upper)).is_err());

    // Non-monotonic tempo changes rejected
    assert!(TempoMap::new(
        480,
        vec![
            TempoChange {
                tick: 100,
                microseconds_per_quarter: 500_000,
            },
            TempoChange {
                tick: 50,
                microseconds_per_quarter: 400_000,
            },
        ],
    )
    .is_err());

    // Too many tempo changes rejected
    let too_many: Vec<TempoChange> = (0..=MAX_TEMPO_CHANGES)
        .map(|i| TempoChange {
            tick: i as u64,
            microseconds_per_quarter: 500_000,
        })
        .collect();
    assert!(matches!(
        TempoMap::new(480, too_many),
        Err(MidiError::LimitExceeded {
            limit: "MAX_TEMPO_CHANGES",
            ..
        })
    ));

    // Reject invalid ChannelMessage passed to encode_smf / MpeProcessor
    let mut proc = MpeProcessor::new(MpeConfiguration::default_lower_15());
    assert!(proc
        .process_message(ChannelMessage::NoteOn {
            channel: 16,
            note: 60,
            velocity: 100,
        })
        .is_err());
    let bad_file = MidiFile {
        format: SmfFormat::SingleTrack,
        division: TimeDivision::TicksPerQuarter(480),
        tracks: vec![MidiTrack {
            events: vec![
                MidiEvent {
                    delta_ticks: 0,
                    kind: MidiEventKind::Channel(ChannelMessage::NoteOn {
                        channel: 0,
                        note: 128,
                        velocity: 100,
                    }),
                },
                MidiEvent {
                    delta_ticks: 0,
                    kind: MidiEventKind::Meta {
                        meta_type: 0x2F,
                        data: vec![],
                    },
                },
            ],
        }],
    };
    assert!(encode_smf(&bad_file).is_err());
    assert!(MetaEvent::SetTempo {
        microseconds_per_quarter: 0
    }
    .to_raw()
    .is_err());
}

#[test]
fn hostile_review_regressions_meend_nrpn_and_meta() {
    // 1. encode_meend_glide steps == 0 returns InvalidParameter { field: "steps" }
    assert!(matches!(
        encode_meend_glide(1, 0.0, 2.0, 48, 0, 10),
        Err(MidiError::InvalidParameter { field: "steps", .. })
    ));

    // Extreme finite endpoints do not overflow (end - start) to NaN/Inf
    let extreme = encode_meend_glide(1, -f64::MAX, f64::MAX, 48, 3, 10)
        .expect("extreme finite meend glide must succeed");
    assert_eq!(extreme.len(), 3);
    assert_eq!(
        extreme[0].kind,
        MidiEventKind::Channel(ChannelMessage::PitchBend {
            channel: 1,
            value: 0
        })
    );
    assert_eq!(
        extreme[1].kind,
        MidiEventKind::Channel(ChannelMessage::PitchBend {
            channel: 1,
            value: 8192
        })
    );
    assert_eq!(
        extreme[2].kind,
        MidiEventKind::Channel(ChannelMessage::PitchBend {
            channel: 1,
            value: 16383
        })
    );
    assert_eq!(semitones_to_pitch_bend_14(f64::MAX, 48), Ok(16383));
    assert_eq!(semitones_to_pitch_bend_14(-f64::MAX, 48), Ok(0));

    // 2. MpeProcessor: NRPN (CC 99/98) must clear active RPN before CC 6 Data Entry
    let mut proc = MpeProcessor::new(MpeConfiguration::default());
    for (cc, val) in [(101, 0), (100, 6), (6, 15)] {
        proc.process_message(ChannelMessage::ControlChange {
            channel: 0,
            controller: cc,
            value: val,
        })
        .unwrap();
    }
    assert_eq!(proc.config().lower.unwrap().member_channels, 15);
    for (cc, val) in [(99, 1), (98, 20), (6, 0)] {
        proc.process_message(ChannelMessage::ControlChange {
            channel: 0,
            controller: cc,
            value: val,
        })
        .unwrap();
    }
    assert_eq!(
        proc.config().lower.unwrap().member_channels,
        15,
        "NRPN Data Entry must not wipe out Lower Zone"
    );

    // Zone shrink preserves custom bend ranges on opposite zone
    let upper = MpeZoneConfig::new(MpeZoneKind::Upper, 7)
        .unwrap()
        .with_bend_ranges(24, 12)
        .unwrap();
    let lower = MpeZoneConfig::new(MpeZoneKind::Lower, 5)
        .unwrap()
        .with_bend_ranges(36, 7)
        .unwrap();
    let mut dual = MpeProcessor::new(MpeConfiguration::new(Some(lower), Some(upper)).unwrap());
    // Expand Lower to 10 channels via RPN 0x0006 on ch 0 -> Upper shrinks to 4 keeping (24, 12)
    for (cc, val) in [(101, 0), (100, 6), (6, 10)] {
        dual.process_message(ChannelMessage::ControlChange {
            channel: 0,
            controller: cc,
            value: val,
        })
        .unwrap();
    }
    let shrunk_upper = dual.config().upper.expect("upper zone remains active");
    assert_eq!(shrunk_upper.member_channels, 4);
    assert_eq!(shrunk_upper.member_pitch_bend_range_semitones, 24);
    assert_eq!(shrunk_upper.master_pitch_bend_range_semitones, 12);

    // 3. SMF 1.0 Meta validation & from_raw <-> to_raw symmetry
    let bad_meta_smf = build_smf(0, 1, 480, &[&[0x00, 0xFF, 0x80, 0x00, 0x00, 0xFF, 0x2F, 0x00]]);
    assert!(parse_smf(&bad_meta_smf).is_err());
    assert!(MidiEventKind::Meta {
        meta_type: 0x80,
        data: vec![],
    }
    .validate()
    .is_err());
    assert!(MetaEvent::from_raw(0x80, &[]).is_err());
    assert!(MetaEvent::Other {
        meta_type: 0x80,
        data: vec![],
    }
    .to_raw()
    .is_err());

    assert!(MetaEvent::from_raw(0x59, &[0x10, 0x00]).is_err());
    assert!(MetaEvent::from_raw(0x59, &[0x00, 0x02]).is_err());
    assert!(MetaEvent::from_raw(0x59, &[0x00]).is_err());
    assert!(MetaEvent::from_raw(0x58, &[4, 2, 24]).is_err());

    let ks = MetaEvent::from_raw(0x59, &[0xFD, 0x01]).expect("valid KeySignature (-3, minor)");
    assert_eq!(
        ks,
        MetaEvent::KeySignature {
            sharps_flats: -3,
            is_minor: true
        }
    );
    let (ty, raw) = ks.to_raw().expect("symmetric to_raw");
    assert_eq!((ty, raw.as_slice()), (0x59, &[0xFDu8, 0x01][..]));
}
