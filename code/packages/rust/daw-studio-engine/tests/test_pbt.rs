//! Property-based tests using SplitMix64 (`coding_adventures_test_bootstrap`)
//! and deterministic SHA-256 verification (`coding_adventures_sha256`) for
//! `daw-studio-engine` (`DAW07`).

use coding_adventures_sha256::sha256_hex;
use coding_adventures_test_bootstrap::prng::SplitMix64;
use daw_studio_engine::{
    from_json, to_json, InstrumentKind, StudioClip, StudioNote, StudioProject, StudioSession,
    TrackFxConfig, TrackSpec, SUBNORMAL_THRESHOLD,
};
use pcm_audio::from_wav_bytes;

fn rng_unit(rng: &mut SplitMix64) -> f64 {
    ((rng.next_u64() >> 11) as f64) / ((1u64 << 53) as f64)
}

fn rng_range(rng: &mut SplitMix64, lo: f64, hi: f64) -> f64 {
    lo + rng_unit(rng) * (hi - lo)
}

fn assert_audio_hygienic(buf: &[f64]) {
    for &s in buf {
        assert!(s.is_finite(), "non-finite sample {s}");
        assert!((-1.0..=1.0).contains(&s), "sample out of [-1, 1]: {s}");
        assert!(
            s == 0.0 || s.abs() >= SUBNORMAL_THRESHOLD,
            "subnormal sample {s:e}"
        );
        assert_ne!(s.to_bits(), (-0.0_f64).to_bits(), "negative zero emitted");
    }
}

#[test]
fn pbt_json_roundtrip_idempotence_across_random_projects() {
    let mut rng = SplitMix64::new(0xDA07_5001_0000_0001);
    let sample_rates = [8_000.0, 22_050.0, 44_100.0, 48_000.0, 96_000.0, 192_000.0];
    let dens = [1u8, 2, 4, 8, 16, 32];

    for case in 0..64 {
        let sr = sample_rates[rng.bounded(sample_rates.len() as u64) as usize];
        let bpm = (rng_range(&mut rng, 40.0, 240.0) * 100.0).round() / 100.0;
        let ppqn = 96 + rng.bounded(864) as u16;
        let mut project = StudioProject::new(
            format!("proj-{case}"),
            format!("Studio Session {case}"),
            sr,
            bpm,
            ppqn,
        )
        .unwrap();
        project.time_sig_num = 1 + rng.bounded(12) as u8;
        project.time_sig_den = dens[rng.bounded(dens.len() as u64) as usize];

        let num_tracks = 1 + rng.bounded(6) as usize;
        for t in 0..num_tracks {
            let inst = InstrumentKind::ALL[rng.bounded(InstrumentKind::ALL.len() as u64) as usize];
            let num_clips = rng.bounded(3) as usize;
            let mut clips = Vec::with_capacity(num_clips);
            for c in 0..num_clips {
                let num_notes = rng.bounded(5) as usize;
                let mut notes = Vec::with_capacity(num_notes);
                for _ in 0..num_notes {
                    notes.push(StudioNote {
                        start_tick: rng.bounded(960),
                        duration_ticks: 1 + rng.bounded(480),
                        note: 36 + rng.bounded(48) as u8,
                        velocity: 1 + rng.bounded(127) as u8,
                        pitch_bend_cents: (rng_range(&mut rng, -700.0, 700.0) * 100.0).round()
                            / 100.0,
                    });
                }
                let bols = if inst.is_percussion() && rng.bounded(2) == 0 {
                    Some("Dha Dhin [Ti Ra] Ta".to_string())
                } else {
                    None
                };
                clips.push(StudioClip {
                    id: format!("clip-{t}-{c}"),
                    start_tick: rng.bounded(960),
                    duration_ticks: 240 + rng.bounded(1_920),
                    notes,
                    bols,
                });
            }

            project.tracks.push(TrackSpec {
                id: format!("trk-{t}"),
                name: format!("Track {t}"),
                instrument: inst,
                midi_channel: rng.bounded(16) as u8,
                gain_db: (rng_range(&mut rng, -24.0, 6.0) * 100.0).round() / 100.0,
                pan: (rng_range(&mut rng, -1.0, 1.0) * 1000.0).round() / 1000.0,
                mute: rng.bounded(4) == 0,
                solo: false,
                fx: TrackFxConfig {
                    eq_low_gain_db: (rng_range(&mut rng, -12.0, 12.0) * 100.0).round() / 100.0,
                    eq_mid_gain_db: (rng_range(&mut rng, -12.0, 12.0) * 100.0).round() / 100.0,
                    eq_high_gain_db: (rng_range(&mut rng, -12.0, 12.0) * 100.0).round() / 100.0,
                    comp_threshold_db: (rng_range(&mut rng, -36.0, -3.0) * 100.0).round() / 100.0,
                    comp_ratio: (rng_range(&mut rng, 1.0, 8.0) * 100.0).round() / 100.0,
                    delay_mix: (rng_range(&mut rng, 0.0, 0.5) * 100.0).round() / 100.0,
                    delay_seconds: (rng_range(&mut rng, 0.01, 0.5) * 1000.0).round() / 1000.0,
                    delay_feedback: (rng_range(&mut rng, 0.0, 0.7) * 100.0).round() / 100.0,
                    reverb_mix: (rng_range(&mut rng, 0.0, 0.5) * 100.0).round() / 100.0,
                    reverb_rt60: (rng_range(&mut rng, 0.2, 4.0) * 100.0).round() / 100.0,
                },
                clips,
            });
        }

        let json1 = to_json(&project).expect("serialize 1");
        let parsed = from_json(&json1).expect("parse 1");
        assert_eq!(parsed, project, "roundtrip mismatch at case {case}");
        let json2 = to_json(&parsed).expect("serialize 2");
        assert_eq!(json1, json2, "canonical JSON not idempotent at case {case}");
    }
}

#[test]
fn pbt_random_multitrack_sessions_render_bounded_and_bounce_deterministically() {
    let mut rng = SplitMix64::new(0xDA07_5002_0000_0002);
    let sample_rates = [8_000.0, 44_100.0, 48_000.0];

    for idx in 0..18 {
        let inst = InstrumentKind::ALL[idx];
        let sr = sample_rates[rng.bounded(sample_rates.len() as u64) as usize];
        let bpm = 90.0 + (rng.bounded(80) as f64);

        let mut project = StudioProject::new(
            format!("render-{idx}"),
            format!("Render {idx}"),
            sr,
            bpm,
            480,
        )
        .unwrap();
        project.tracks.push(TrackSpec {
            id: "main".to_string(),
            name: "Main".to_string(),
            instrument: inst,
            midi_channel: (idx % 16) as u8,
            gain_db: rng_range(&mut rng, -6.0, 6.0),
            pan: rng_range(&mut rng, -0.8, 0.8),
            mute: false,
            solo: false,
            fx: TrackFxConfig {
                eq_low_gain_db: rng_range(&mut rng, -6.0, 6.0),
                eq_mid_gain_db: rng_range(&mut rng, -6.0, 6.0),
                eq_high_gain_db: rng_range(&mut rng, -6.0, 6.0),
                comp_threshold_db: -14.0,
                comp_ratio: 2.5,
                delay_mix: 0.15,
                delay_seconds: 0.10,
                delay_feedback: 0.25,
                reverb_mix: 0.15,
                reverb_rt60: 1.0,
            },
            clips: vec![StudioClip {
                id: "c0".to_string(),
                start_tick: 0,
                duration_ticks: 960,
                notes: vec![StudioNote {
                    start_tick: 0,
                    duration_ticks: 480,
                    note: 54 + rng.bounded(20) as u8,
                    velocity: 85 + rng.bounded(40) as u8,
                    pitch_bend_cents: rng_range(&mut rng, -150.0, 150.0),
                }],
                bols: if inst.is_percussion() {
                    Some("Dha Dhin Na Tin".to_string())
                } else {
                    None
                },
            }],
        });

        let mut session_a = StudioSession::from_project(project.clone()).unwrap();
        let mut session_b = StudioSession::from_project(project).unwrap();

        let frames = 5_000 + rng.bounded(1_500) as usize;
        let mut l_a = vec![0.0; frames];
        let mut r_a = vec![0.0; frames];
        session_a.render_block(&mut l_a, &mut r_a).unwrap();
        assert_audio_hygienic(&l_a);
        assert_audio_hygienic(&r_a);

        let wav_a = session_a.bounce_wav_bytes(0.15).unwrap();
        let wav_b = session_b.bounce_wav_bytes(0.15).unwrap();
        assert_eq!(
            sha256_hex(&wav_a),
            sha256_hex(&wav_b),
            "WAV bounce non-deterministic for {inst:?}"
        );
        let decoded = from_wav_bytes(&wav_a).unwrap();
        assert_eq!(decoded.format().channel_count(), 2);
        assert!(decoded.samples().iter().any(|&s| s != 0));
    }
}
