//! # `daw-studio-engine` — DAW07 Pure Multi-Track Studio Session Engine
//!
//! Pure, deterministic, `#![forbid(unsafe_code)]`, zero-capability multi-track
//! DAW studio engine composing all 14 sibling synthesis, Indian classical, MIDI,
//! timeline, EQ/dynamics, time FX, mixing, and PCM/WAV crates:
//!
//! ```text
//!   StudioProject <--(iterative zero-regex JSON)--> from_json / to_json
//!         |
//!         v
//!   StudioSession
//!     +- daw-timeline (TimeSignature, Transport, TempoMap)
//!     +- midi-core + indian-music-theory (MPE / Shruti frequency math)
//!     +- 18 Instruments (SYN01..03, IND02..04)
//!     +- Per-Track FX (daw-eq-dynamics EQ & Compressor, daw-time-fx Delay & Reverb)
//!     +- Master Bus (daw-mixer StudioMixer + SafetyLimiter)
//!         |
//!         +---> render_block(left, right) [chunks <= 4096, [-1.0, 1.0], FTZ]
//!         +---> bounce_wav_bytes(secs)    [pcm-audio stereo 16-bit RIFF/WAVE]
//! ```

#![forbid(unsafe_code)]
#![warn(rust_2018_idioms)]

pub mod error;
pub mod instrument;
pub mod json;
pub mod model;
pub mod session;

pub use error::{
    flush_denormal, flush_denormal_unchecked, validate_block_frames_u64,
    validate_bounce_budget_u64, validate_clip_count_u64, validate_finite_range,
    validate_ident_byte_u8, validate_json_depth_u64, validate_midi_note_u8,
    validate_project_bytes_u64, validate_sample_rate_u64, validate_track_count_u64, StudioError,
    MAX_BLOCK_FRAMES, MAX_BOLS_LEN, MAX_BOUNCE_SECONDS, MAX_CLIPS, MAX_ID_LEN, MAX_JSON_DEPTH,
    MAX_JSON_TOKENS, MAX_NOTES_PER_CLIP, MAX_PPQN, MAX_PROJECT_BYTES, MAX_SAMPLE_RATE_HZ,
    MAX_TEMPO_BPM, MAX_TRACKS, MAX_WAV_SAMPLE_RATE_HZ, MAX_WAV_TOTAL_SAMPLES, MIN_PPQN,
    MIN_SAMPLE_RATE_HZ, MIN_TEMPO_BPM, SUBNORMAL_THRESHOLD, SUB_BLOCK_FRAMES,
};
pub use json::{from_json, to_json};
pub use model::{
    is_prototype_key, validate_display_name, validate_identifier, InstrumentKind, StudioClip,
    StudioNote, StudioProject, TrackFxConfig, TrackSpec,
};
pub use session::StudioSession;

#[cfg(test)]
mod tests {
    use super::*;
    use pcm_audio::from_wav_bytes;

    fn sample_note(start_tick: u64, duration_ticks: u64, note: u8) -> StudioNote {
        StudioNote {
            start_tick,
            duration_ticks,
            note,
            velocity: 105,
            pitch_bend_cents: 0.0,
        }
    }

    fn single_instrument_project(kind: InstrumentKind) -> StudioProject {
        let mut proj = StudioProject::new("test-proj", "Test Project", 48_000.0, 120.0, 480)
            .expect("valid project");
        let bols = if kind.is_percussion() {
            Some("Dha Dhin Dhin Dha".to_string())
        } else {
            None
        };
        proj.tracks.push(TrackSpec {
            id: "track-1".to_string(),
            name: "Track 1".to_string(),
            instrument: kind,
            midi_channel: 0,
            gain_db: 0.0,
            pan: 0.0,
            mute: false,
            solo: false,
            fx: TrackFxConfig::default(),
            clips: vec![StudioClip {
                id: "clip-1".to_string(),
                start_tick: 0,
                duration_ticks: 1_920,
                notes: vec![sample_note(0, 480, 60), sample_note(480, 480, 64)],
                bols,
            }],
        });
        proj
    }

    fn assert_audio_hygienic(buf: &[f64]) {
        for &s in buf {
            assert!(s.is_finite(), "non-finite sample {s}");
            assert!((-1.0..=1.0).contains(&s), "sample out of [-1, 1]: {s}");
            assert!(
                s == 0.0 || s.abs() >= SUBNORMAL_THRESHOLD,
                "subnormal sample emitted: {s:e}"
            );
            assert_ne!(s.to_bits(), (-0.0_f64).to_bits(), "negative zero emitted");
        }
    }

    #[test]
    fn all_18_instruments_render_non_silent_finite_stereo_audio() {
        for kind in InstrumentKind::ALL {
            let proj = single_instrument_project(kind);
            let mut session = StudioSession::from_project(proj).expect("session builds");
            let mut left = vec![0.0; 8_192];
            let mut right = vec![0.0; 8_192];
            session
                .render_block(&mut left, &mut right)
                .expect("render succeeds");
            assert_audio_hygienic(&left);
            assert_audio_hygienic(&right);

            let peak_l = left.iter().fold(0.0_f64, |acc, &x| acc.max(x.abs()));
            let peak_r = right.iter().fold(0.0_f64, |acc, &x| acc.max(x.abs()));
            assert!(
                peak_l > 1.0e-4 && peak_r > 1.0e-4,
                "{kind:?} produced silent audio: peak_l={peak_l}, peak_r={peak_r}"
            );
        }
    }

    #[test]
    fn chunked_render_exceeding_4096_frames_matches_sub_block_rendering() {
        let proj = single_instrument_project(InstrumentKind::Sitar);
        let mut s_one = StudioSession::from_project(proj.clone()).unwrap();
        let mut s_chunked = StudioSession::from_project(proj).unwrap();

        let n = 10_000;
        let mut l1 = vec![0.0; n];
        let mut r1 = vec![0.0; n];
        s_one.render_block(&mut l1, &mut r1).unwrap();

        let mut l2 = vec![0.0; n];
        let mut r2 = vec![0.0; n];
        let mut pos = 0;
        for chunk in [2500, 4096, 3404] {
            s_chunked
                .render_block(&mut l2[pos..pos + chunk], &mut r2[pos..pos + chunk])
                .unwrap();
            pos += chunk;
        }
        assert_eq!(l1, l2);
        assert_eq!(r1, r2);
    }

    #[test]
    fn json_roundtrip_preserves_project_and_transactional_load() {
        let mut proj = single_instrument_project(InstrumentKind::FmWavetable);
        proj.tracks[0].fx = TrackFxConfig {
            eq_low_gain_db: 2.5,
            eq_mid_gain_db: -1.5,
            eq_high_gain_db: 3.0,
            comp_threshold_db: -16.0,
            comp_ratio: 3.0,
            delay_mix: 0.2,
            delay_seconds: 0.125,
            delay_feedback: 0.35,
            reverb_mix: 0.15,
            reverb_rt60: 1.6,
        };
        let json = to_json(&proj).expect("serialize");
        let decoded = from_json(&json).expect("deserialize");
        assert_eq!(decoded, proj);

        let mut session = StudioSession::from_project(proj.clone()).unwrap();
        assert!(session.load_project_json("{bad json").is_err());
        assert_eq!(session.project(), &proj);
        session.load_project_json(&json).expect("reload valid json");
        assert_eq!(session.project(), &proj);
    }

    #[test]
    fn wav_bounce_roundtrips_through_pcm_audio_deterministically() {
        let proj = single_instrument_project(InstrumentKind::Tabla);
        let mut session = StudioSession::from_project(proj).unwrap();
        let wav_a = session.bounce_wav_bytes(0.25).expect("bounce a");
        let wav_b = session.bounce_wav_bytes(0.25).expect("bounce b");
        assert_eq!(wav_a, wav_b);

        let parsed = from_wav_bytes(&wav_a).expect("valid RIFF/WAVE");
        assert_eq!(parsed.format().channel_count(), 2);
        assert_eq!(parsed.format().sample_rate_hz(), 48_000.0);
        assert_eq!(parsed.samples().len(), 12_000 * 2);
        assert!(parsed.samples().iter().any(|&s| s.abs() > 10));
    }

    #[test]
    fn mute_solo_and_pan_behave_accurately() {
        let mut proj = StudioProject::new("mix-test", "Mix Test", 48_000.0, 120.0, 480).unwrap();
        proj.tracks.push(TrackSpec {
            id: "left-track".to_string(),
            name: "Left Track".to_string(),
            instrument: InstrumentKind::Subtractive,
            midi_channel: 0,
            gain_db: 0.0,
            pan: -1.0,
            mute: false,
            solo: true,
            fx: TrackFxConfig::default(),
            clips: vec![StudioClip {
                id: "c1".to_string(),
                start_tick: 0,
                duration_ticks: 480,
                notes: vec![sample_note(0, 480, 60)],
                bols: None,
            }],
        });
        proj.tracks.push(TrackSpec {
            id: "right-track".to_string(),
            name: "Right Track".to_string(),
            instrument: InstrumentKind::Subtractive,
            midi_channel: 0,
            gain_db: 0.0,
            pan: 1.0,
            mute: false,
            solo: false,
            fx: TrackFxConfig::default(),
            clips: vec![StudioClip {
                id: "c2".to_string(),
                start_tick: 0,
                duration_ticks: 480,
                notes: vec![sample_note(0, 480, 67)],
                bols: None,
            }],
        });

        let mut session = StudioSession::from_project(proj).unwrap();
        let mut l = vec![0.0; 1024];
        let mut r = vec![0.0; 1024];
        session.render_block(&mut l, &mut r).unwrap();
        let peak_l = l.iter().fold(0.0_f64, |acc, &x| acc.max(x.abs()));
        let peak_r = r.iter().fold(0.0_f64, |acc, &x| acc.max(x.abs()));
        assert!(peak_l > 0.01);
        assert!(peak_r < 1.0e-9, "hard-left solo track leaked to right: {peak_r}");
    }

    #[test]
    fn warrant_examples_and_helpers_match_spec() {
        assert_eq!(validate_sample_rate_u64(48_000), Ok(48_000));
        assert!(matches!(
            validate_sample_rate_u64(7_999),
            Err(StudioError::InvalidParameter(_))
        ));
        assert!(matches!(
            validate_track_count_u64(65),
            Err(StudioError::LimitExceeded(_))
        ));
        assert!(matches!(
            validate_clip_count_u64(4_097),
            Err(StudioError::LimitExceeded(_))
        ));
        assert!(matches!(
            validate_block_frames_u64(0),
            Err(StudioError::LimitExceeded(_))
        ));
        assert!(matches!(
            validate_block_frames_u64(65_537),
            Err(StudioError::LimitExceeded(_))
        ));
        assert_eq!(validate_bounce_budget_u64(48_000, 10), Ok(960_000));
        assert!(matches!(
            validate_project_bytes_u64(1),
            Err(StudioError::LimitExceeded(_))
        ));
        assert!(matches!(
            validate_json_depth_u64(33),
            Err(StudioError::JsonDepth(_))
        ));
        assert_eq!(validate_midi_note_u8(127), Ok(true));
        assert!(matches!(
            validate_midi_note_u8(128),
            Err(StudioError::InvalidParameter(_))
        ));
        assert_eq!(validate_ident_byte_u8(97), Ok(true));
        assert!(matches!(
            validate_ident_byte_u8(46),
            Err(StudioError::InvalidParameter(_))
        ));
    }

    #[test]
    fn cross_engine_camel_case_and_snake_case_json_interop() {
        let camel_json = r#"{"sampleRateHz":48000,"tempoBpm":125,"ppqn":480,"tracks":[{"id":"t-1","name":"Lead \uD834\uDD1E","instrument":"Sitar","midiChannel":0,"gainDb":-3.5,"pan":0.25,"mute":false,"solo":false,"fx":{"delaySeconds":0.001},"clips":[{"id":"c-1","startTick":0,"durationTicks":960,"notes":[{"startTick":0,"durationTicks":1200,"note":60,"velocity":100,"pitchBendCents":-4800}]}]}]}"#;
        let proj = from_json(camel_json).expect("camelCase TS JSON must parse in Rust");
        assert_eq!(proj.sample_rate_hz, 48_000.0);
        assert_eq!(proj.tempo_bpm, 125.0);
        assert_eq!(proj.tracks[0].name, "Lead \u{1D11E}");
        assert_eq!(proj.tracks[0].fx.delay_seconds, 0.001);
        assert_eq!(proj.tracks[0].clips[0].notes[0].pitch_bend_cents, -4_800.0);

        let canonical = to_json(&proj).expect("re-serialize canonical snake_case");
        let reparsed = from_json(&canonical).expect("re-parse canonical");
        assert_eq!(reparsed, proj);

        // Conflicting camelCase + snake_case aliases in the same object must fail closed.
        let conflict = r#"{"sampleRateHz":48000,"sample_rate_hz":48000,"tempo_bpm":120,"ppqn":480,"tracks":[]}"#;
        assert!(matches!(from_json(conflict), Err(StudioError::JsonSyntax(_))));
    }
}
