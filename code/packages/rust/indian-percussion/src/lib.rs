//! # `indian-percussion` — IND04 Indian Percussion & Deterministic Bol/Tala Engine
//!
//! Pure, deterministic, `#![forbid(unsafe_code)]`, zero-dependency (`std` only)
//! physical modal-membrane and coupled Helmholtz air-cavity synthesizers for
//! classical and folk Indian percussion instruments, paired with a bounded
//! zero-regex *Bol* parser and tempo-locked *Tala* renderer:
//!
//! ```text
//! Bol notation ("Dha Dhin Dhin Dha | Dha Tin Tin Ta")
//!   -> iterative zero-regex parser (MAX_BOL_BYTES=16384, MAX_BOL_TOKENS=2048)
//!   -> tempo-locked Tala schedule (20..=400 BPM)
//!   -> StrikeExcitation (pulse + SplitMix64 noise + pitch contour)
//!   -> coupled-form ModalBank (|p| < 1) <-> HelmholtzCavity (|k| < 1)
//!   -> safe_soft_clip + FTZ subnormal flush -> finite PCM f64 samples
//! ```
//!
//! ## Supported Instruments
//!
//! - **Tabla** ([`Tabla`], [`Dayan`], [`Bayan`]):
//!   - *Dayan*: *syahi*-loaded harmonic modal membrane (`Na`/`Ta`, `Tin`, `Tun`, `Te`/`Ti`, `Re`)
//!   - *Bayan*: kettle membrane + Helmholtz cavity + heel-pressure *meend* (`Ge`/`Ghe`, `Ke`/`Ka`, `Kat`)
//!   - Compound strokes: `Dha`, `Dhin`, `Tit`, `Tirakit`
//! - **Mridangam** ([`Mridangam`]) & **Pakhawaj** ([`Pakhawaj`]):
//!   - Double-headed barrel drums combining *soru*/*syahi* treble harmonics and
//!     flour/*atta*-loaded deep pitch-drop bass + *chapu* / *gumki* / *thom* / *tha* / *nam* / *dhin*
//! - **Ghatam** ([`Ghatam`]):
//!   - Clay pot with coupled Helmholtz air cavity + bright ceramic shell modal partials & *gumki*
//! - **Kanjira** ([`Kanjira`]):
//!   - Lizard-skin frame drum with continuous pitch-bend + metallic *ghungroo* burst resonator
//! - **Dholak** ([`Dholak`]):
//!   - Folk barrel drum with crisp *chaati* treble membrane + *dugga* bass pitch-bend
//!
//! ## Zero-CVE Security & Real-Time Guarantees
//!
//! - `#![forbid(unsafe_code)]`, zero external crates, zero regexes (**CWE-1333**),
//!   zero recursion (**CWE-674**), zero heap allocation on `process_sample` / `render_block`.
//! - Positive validators reject `< SUBNORMAL_THRESHOLD` (`1.0e-30`), and `validate`
//!   canonicalizes `-0.0` and subnormals on all stored fields (**CWE-20**).
//! - Transactional fail-closed atomicity: all inputs are validated into locals before
//!   mutating `self`.
//! - Derived frequencies are clamped to `[MIN_FREQ_HZ, (sr * 0.45).min(MAX_FREQ_HZ)]`,
//!   and all modal poles satisfy `|p| <= MAX_POLE_RADIUS < 1.0`.

#![forbid(unsafe_code)]
#![warn(rust_2018_idioms)]

pub mod bol;
pub mod drums;
pub mod error;
pub mod modal;
pub mod tabla;

pub use bol::{parse_bols, Bol, BolEvent, BolSequence, PercussionInstrument, TalaRenderer};
pub use drums::{
    Dholak, DholakConfig, DholakStroke, Ghatam, GhatamConfig, GhatamStroke, Kanjira,
    KanjiraConfig, KanjiraStroke, Mridangam, MridangamConfig, MridangamStroke, Pakhawaj,
    PakhawajConfig, PakhawajStroke,
};
pub use error::{
    cents_to_ratio, clamp_derived_freq_hz, flush_denormal, max_derived_freq_hz, safe_soft_clip,
    validate_block_len, validate_coupling, validate_finite, validate_frequency_hz,
    validate_mode_count, validate_pole_radius, validate_positive_range_finite,
    validate_range_finite, validate_sample_rate, validate_tempo_bpm, validate_unit, MAX_BEND_CENTS,
    MAX_BLOCK_SAMPLES, MAX_BOL_BYTES, MAX_BOL_TOKENS, MAX_COUPLING, MAX_DECAY_SECONDS,
    MAX_FREQ_HZ, MAX_GROUP_DEPTH, MAX_MODES, MAX_POLE_RADIUS, MAX_SAMPLE_RATE_HZ, MAX_SUBDIV,
    MAX_TEMPO_BPM, MIN_FREQ_HZ, MIN_SAMPLE_RATE_HZ, MIN_TEMPO_BPM, PercussionError,
    SUBNORMAL_THRESHOLD,
};
pub use modal::{HelmholtzCavity, ModalBank, ModalResonator, ModeSpec, SplitMix64, StrikeExcitation};
pub use tabla::{Bayan, BayanConfig, BayanStroke, Dayan, DayanConfig, DayanStroke, Tabla, TablaConfig, TablaStroke};

#[cfg(test)]
mod tests {
    use super::*;

    fn energy(samples: &[f64]) -> f64 {
        samples.iter().map(|s| s * s).sum()
    }

    #[test]
    fn tabla_dayan_strokes_produce_distinct_finite_responses() {
        let sr = 48_000.0;
        let mut na_drum = Dayan::new(sr, DayanConfig::default()).unwrap();
        let mut te_drum = Dayan::new(sr, DayanConfig::default()).unwrap();
        let mut tun_drum = Dayan::new(sr, DayanConfig::default()).unwrap();

        na_drum.trigger(DayanStroke::Na, 0.9).unwrap();
        te_drum.trigger(DayanStroke::Te, 0.9).unwrap();
        tun_drum.trigger(DayanStroke::Tun, 0.9).unwrap();

        let mut na_buf = vec![0.0; 2_400];
        let mut te_buf = vec![0.0; 2_400];
        let mut tun_buf = vec![0.0; 2_400];
        na_drum.render_block(&mut na_buf).unwrap();
        te_drum.render_block(&mut te_buf).unwrap();
        tun_drum.render_block(&mut tun_buf).unwrap();

        assert!(na_buf.iter().all(|s| s.is_finite()));
        assert!(te_buf.iter().all(|s| s.is_finite()));
        assert!(tun_buf.iter().all(|s| s.is_finite()));

        // Open Tun rings significantly longer in the tail than heavily damped Te.
        let tail_te = energy(&te_buf[1_200..]);
        let tail_tun = energy(&tun_buf[1_200..]);
        assert!(tail_tun > tail_te * 4.0);
        assert!(energy(&na_buf) > 1.0);
        assert!(na_drum.max_pole_radius() < 1.0);
    }

    #[test]
    fn tabla_bayan_heel_pressure_and_compound_strokes() {
        let sr = 48_000.0;
        let mut bayan_lo = Bayan::new(
            sr,
            BayanConfig {
                heel_pressure: 0.0,
                ..BayanConfig::default()
            },
        )
        .unwrap();
        let mut bayan_hi = Bayan::new(
            sr,
            BayanConfig {
                heel_pressure: 0.95,
                ..BayanConfig::default()
            },
        )
        .unwrap();

        bayan_lo.trigger(BayanStroke::Ge, 0.9).unwrap();
        bayan_hi.trigger(BayanStroke::Ge, 0.9).unwrap();

        let mut lo_buf = vec![0.0; 2_048];
        let mut hi_buf = vec![0.0; 2_048];
        bayan_lo.render_block(&mut lo_buf).unwrap();
        bayan_hi.render_block(&mut hi_buf).unwrap();

        assert!(lo_buf.iter().all(|s| s.is_finite()));
        assert!(hi_buf.iter().all(|s| s.is_finite()));
        // Heel pressure shifts the resonant pitch and waveform trajectory.
        let diff: f64 = lo_buf.iter().zip(hi_buf.iter()).map(|(a, b)| (a - b).abs()).sum();
        assert!(diff > 5.0);

        let mut tabla = Tabla::new(sr, TablaConfig::default()).unwrap();
        for stroke in [
            TablaStroke::Dha,
            TablaStroke::Dhin,
            TablaStroke::Tit,
            TablaStroke::Tirakit,
            TablaStroke::Dayan(DayanStroke::Tin),
            TablaStroke::Bayan(BayanStroke::Kat),
        ] {
            tabla.trigger(stroke, 0.85).unwrap();
            let mut block = vec![0.0; 2_048];
            tabla.render_block(&mut block).unwrap();
            assert!(energy(&block) > 0.1);
            assert!(block.iter().all(|s| s.is_finite() && s.abs() <= 1.0));
        }
        assert!(tabla.max_pole_radius() < 1.0);
    }

    #[test]
    fn all_barrel_pot_frame_drums_synthesize_cleanly() {
        let sr = 44_100.0;

        let mut mridangam = Mridangam::new(sr, MridangamConfig::default()).unwrap();
        for s in [
            MridangamStroke::Tha,
            MridangamStroke::Thom,
            MridangamStroke::Nam,
            MridangamStroke::Dhin,
            MridangamStroke::Chapu,
            MridangamStroke::Gumki,
            MridangamStroke::Ki,
            MridangamStroke::Ta,
        ] {
            mridangam.trigger(s, 0.85).unwrap();
            let mut buf = [0.0; 1_024];
            mridangam.render_block(&mut buf).unwrap();
            assert!(energy(&buf) > 0.05);
        }
        assert!(mridangam.max_pole_radius() < 1.0);

        let mut pakhawaj = Pakhawaj::new(sr, PakhawajConfig::default()).unwrap();
        for s in [
            PakhawajStroke::Ta,
            PakhawajStroke::Na,
            PakhawajStroke::Dhin,
            PakhawajStroke::Dha,
            PakhawajStroke::Kat,
            PakhawajStroke::Thom,
            PakhawajStroke::Ge,
            PakhawajStroke::Ti,
            PakhawajStroke::Ra,
            PakhawajStroke::Ki,
        ] {
            pakhawaj.trigger(s, 0.85).unwrap();
            let mut buf = [0.0; 1_024];
            pakhawaj.render_block(&mut buf).unwrap();
            assert!(energy(&buf) > 0.05);
        }

        let mut ghatam = Ghatam::new(sr, GhatamConfig::default()).unwrap();
        for s in [
            GhatamStroke::Tha,
            GhatamStroke::Ki,
            GhatamStroke::Ta,
            GhatamStroke::Nam,
            GhatamStroke::Gumki,
        ] {
            ghatam.trigger(s, 0.85).unwrap();
            let mut buf = [0.0; 1_024];
            ghatam.render_block(&mut buf).unwrap();
            assert!(energy(&buf) > 0.05);
        }

        let mut kanjira = Kanjira::new(sr, KanjiraConfig::default()).unwrap();
        for s in [
            KanjiraStroke::Ta,
            KanjiraStroke::Tha,
            KanjiraStroke::Ki,
            KanjiraStroke::Nam,
            KanjiraStroke::Gumki,
        ] {
            kanjira.trigger(s, 0.85).unwrap();
            let mut buf = [0.0; 1_024];
            kanjira.render_block(&mut buf).unwrap();
            assert!(energy(&buf) > 0.05);
        }

        let mut dholak = Dholak::new(sr, DholakConfig::default()).unwrap();
        for s in [
            DholakStroke::Na,
            DholakStroke::Ta,
            DholakStroke::Tin,
            DholakStroke::Ge,
            DholakStroke::Dha,
            DholakStroke::Dhin,
            DholakStroke::Ke,
        ] {
            dholak.trigger(s, 0.85).unwrap();
            let mut buf = [0.0; 1_024];
            dholak.render_block(&mut buf).unwrap();
            assert!(energy(&buf) > 0.05);
        }
    }

    #[test]
    fn bol_parser_and_tala_renderer_teental_and_subdivisions() {
        let seq = parse_bols("Dha Dhin Dhin Dha | Dha Tin Tin Ta | [Ti Ra Ki Ta] - Ta Ki Ta").unwrap();
        assert_eq!(seq.total_beats, 13.0);
        // 8 + 4 (in group) + 1 (rest) + 3 = 16 events
        assert_eq!(seq.events.len(), 16);
        assert!(seq.events[4].vibhag_start);
        assert!((seq.events[8].beat_duration - 0.25).abs() < 1e-12);
        assert!((seq.events[9].beat_offset - 8.25).abs() < 1e-12);
        assert_eq!(seq.events[12].bol, Bol::Rest);

        let sr = 48_000.0;
        let inst1 = PercussionInstrument::tabla_default(sr).unwrap();
        let inst2 = PercussionInstrument::tabla_default(sr).unwrap();
        let mut r1 = TalaRenderer::new(sr, 120.0, "Dha Dhin Dhin Dha | Dha Tin Tin Ta", true, inst1).unwrap();
        let mut r2 = TalaRenderer::new(sr, 120.0, "Dha Dhin Dhin Dha | Dha Tin Tin Ta", true, inst2).unwrap();

        let mut out1 = vec![0.0; 4_096];
        let mut out2 = vec![0.0; 4_096];
        r1.render_block(&mut out1).unwrap();
        r2.render_block(&mut out2).unwrap();
        assert_eq!(out1, out2);
        assert!(energy(&out1) > 1.0);

        // Render across multiple cycles to confirm looping stability and zero NaNs.
        for _ in 0..80 {
            r1.render_block(&mut out1).unwrap();
            assert!(out1.iter().all(|s| s.is_finite() && s.abs() <= 1.0));
        }
    }

    #[test]
    fn empty_bol_sequence_renders_clean_silence() {
        let seq = parse_bols("   |   ").unwrap();
        assert_eq!(seq.total_beats, 0.0);
        assert!(seq.events.is_empty());

        let inst = PercussionInstrument::ghatam_default(48_000.0).unwrap();
        let mut renderer = TalaRenderer::new(48_000.0, 100.0, "", true, inst).unwrap();
        let mut buf = vec![1.0; 512];
        renderer.render_block(&mut buf).unwrap();
        assert!(buf.iter().all(|&s| s == 0.0));
    }
}
