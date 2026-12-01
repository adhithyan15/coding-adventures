//! Property-based tests using inline SplitMix64 PRNG (zero external crate deps).

use indian_percussion::{
    parse_bols, BayanConfig, DayanConfig, Dholak, DholakConfig, DholakStroke, Ghatam,
    GhatamConfig, GhatamStroke, Kanjira, KanjiraConfig, KanjiraStroke, Mridangam,
    MridangamConfig, MridangamStroke, Pakhawaj, PakhawajConfig, PakhawajStroke,
    PercussionInstrument, Tabla, TablaConfig, TablaStroke, TalaRenderer, MAX_BOL_TOKENS,
    MAX_TEMPO_BPM, MIN_TEMPO_BPM, SUBNORMAL_THRESHOLD,
};

struct SplitMix64 {
    state: u64,
}

impl SplitMix64 {
    fn new(seed: u64) -> Self {
        Self { state: seed }
    }

    fn next_u64(&mut self) -> u64 {
        self.state = self.state.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.state;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    fn bounded(&mut self, n: u64) -> u64 {
        let threshold = n.wrapping_neg() % n;
        loop {
            let x = self.next_u64();
            if x >= threshold {
                return x % n;
            }
        }
    }

    fn unit(&mut self) -> f64 {
        ((self.next_u64() >> 11) as f64) / ((1u64 << 53) as f64)
    }
}

fn assert_audio_hygienic(buf: &[f64]) {
    for &s in buf {
        assert!(s.is_finite(), "non-finite sample {s}");
        assert!((-1.0..=1.0).contains(&s), "sample {s} out of [-1, 1]");
        assert!(
            s == 0.0 || s.abs() >= SUBNORMAL_THRESHOLD,
            "subnormal sample {s:e}"
        );
        assert_ne!(s.to_bits(), (-0.0_f64).to_bits(), "negative zero emitted");
    }
}

#[test]
fn pbt_all_instruments_passive_bounded_and_deterministic() {
    let mut rng = SplitMix64::new(0x1D04_BEEF_CAFE_0001);
    let tabla_strokes = [
        TablaStroke::Dha,
        TablaStroke::Dhin,
        TablaStroke::Tit,
        TablaStroke::Tirakit,
    ];
    let mridangam_strokes = [
        MridangamStroke::Tha,
        MridangamStroke::Thom,
        MridangamStroke::Nam,
        MridangamStroke::Dhin,
        MridangamStroke::Chapu,
        MridangamStroke::Gumki,
        MridangamStroke::Ki,
        MridangamStroke::Ta,
    ];
    let pakhawaj_strokes = [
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
    ];
    let ghatam_strokes = [
        GhatamStroke::Tha,
        GhatamStroke::Ki,
        GhatamStroke::Ta,
        GhatamStroke::Nam,
        GhatamStroke::Gumki,
    ];
    let kanjira_strokes = [
        KanjiraStroke::Ta,
        KanjiraStroke::Tha,
        KanjiraStroke::Ki,
        KanjiraStroke::Nam,
        KanjiraStroke::Gumki,
    ];
    let dholak_strokes = [
        DholakStroke::Na,
        DholakStroke::Ta,
        DholakStroke::Tin,
        DholakStroke::Ge,
        DholakStroke::Dha,
        DholakStroke::Dhin,
        DholakStroke::Ke,
    ];

    for _ in 0..40 {
        let sr = 8_000.0 + rng.unit() * 184_000.0;
        let max_f = (sr * 0.30).min(1_200.0);
        let f_treble = 120.0 + rng.unit() * (max_f - 120.0).max(40.0);
        let f_bass = 45.0 + rng.unit() * 100.0;
        let seed = rng.next_u64();

        // Tabla
        let t_cfg = TablaConfig {
            dayan: DayanConfig {
                fundamental_hz: f_treble,
                syahi_harmonics: rng.unit(),
                damping: rng.unit(),
                seed,
            },
            bayan: BayanConfig {
                fundamental_hz: f_bass,
                cavity_hz: f_bass * 1.35,
                cavity_coupling: rng.unit() * 0.85,
                heel_pressure: rng.unit(),
                damping: rng.unit(),
                seed: seed ^ 1,
            },
            dayan_level: 0.5 + rng.unit(),
            bayan_level: 0.5 + rng.unit(),
        };
        let mut t1 = Tabla::new(sr, t_cfg).unwrap();
        let mut t2 = Tabla::new(sr, t_cfg).unwrap();
        let ts = tabla_strokes[rng.bounded(tabla_strokes.len() as u64) as usize];
        let vel = 0.1 + rng.unit() * 0.9;
        t1.trigger(ts, vel).unwrap();
        t2.trigger(ts, vel).unwrap();
        let mut b1 = [0.0; 512];
        let mut b2 = [0.0; 512];
        t1.render_block(&mut b1).unwrap();
        t2.render_block(&mut b2).unwrap();
        assert_eq!(b1, b2);
        assert_audio_hygienic(&b1);
        assert!(t1.max_pole_radius() < 1.0);

        // Mridangam
        let mut m = Mridangam::new(
            sr,
            MridangamConfig {
                treble_hz: f_treble,
                bass_hz: f_bass,
                cavity_hz: f_bass * 1.3,
                cavity_coupling: rng.unit() * 0.85,
                gumki_pressure: rng.unit(),
                damping: rng.unit(),
                seed,
            },
        )
        .unwrap();
        let ms = mridangam_strokes[rng.bounded(mridangam_strokes.len() as u64) as usize];
        m.trigger(ms, vel).unwrap();
        m.render_block(&mut b1).unwrap();
        assert_audio_hygienic(&b1);
        assert!(m.max_pole_radius() < 1.0);

        // Pakhawaj
        let mut p = Pakhawaj::new(
            sr,
            PakhawajConfig {
                dayan_hz: f_treble * 0.7,
                bayan_hz: f_bass,
                cavity_hz: f_bass * 1.3,
                cavity_coupling: rng.unit() * 0.85,
                gumki_pressure: rng.unit(),
                damping: rng.unit(),
                seed,
            },
        )
        .unwrap();
        let ps = pakhawaj_strokes[rng.bounded(pakhawaj_strokes.len() as u64) as usize];
        p.trigger(ps, vel).unwrap();
        p.render_block(&mut b1).unwrap();
        assert_audio_hygienic(&b1);
        assert!(p.max_pole_radius() < 1.0);

        // Ghatam
        let mut g = Ghatam::new(
            sr,
            GhatamConfig {
                shell_hz: f_treble,
                cavity_hz: f_bass,
                cavity_coupling: rng.unit() * 0.85,
                gumki_pressure: rng.unit(),
                damping: rng.unit(),
                seed,
            },
        )
        .unwrap();
        let gs = ghatam_strokes[rng.bounded(ghatam_strokes.len() as u64) as usize];
        g.trigger(gs, vel).unwrap();
        g.render_block(&mut b1).unwrap();
        assert_audio_hygienic(&b1);
        assert!(g.max_pole_radius() < 1.0);

        // Kanjira
        let mut k = Kanjira::new(
            sr,
            KanjiraConfig {
                fundamental_hz: f_bass,
                pitch_bend: rng.unit(),
                jingle_mix: rng.unit(),
                damping: rng.unit(),
                seed,
            },
        )
        .unwrap();
        let ks = kanjira_strokes[rng.bounded(kanjira_strokes.len() as u64) as usize];
        k.trigger(ks, vel).unwrap();
        k.render_block(&mut b1).unwrap();
        assert_audio_hygienic(&b1);
        assert!(k.max_pole_radius() < 1.0);

        // Dholak
        let mut d = Dholak::new(
            sr,
            DholakConfig {
                chaati_hz: f_treble,
                dugga_hz: f_bass,
                cavity_hz: f_bass * 1.3,
                cavity_coupling: rng.unit() * 0.85,
                bass_bend: rng.unit(),
                damping: rng.unit(),
                seed,
            },
        )
        .unwrap();
        let ds = dholak_strokes[rng.bounded(dholak_strokes.len() as u64) as usize];
        d.trigger(ds, vel).unwrap();
        d.render_block(&mut b1).unwrap();
        assert_audio_hygienic(&b1);
        assert!(d.max_pole_radius() < 1.0);
    }
}

#[test]
fn pbt_bol_parser_and_tala_renderer_invariants() {
    let mut rng = SplitMix64::new(0x1D04_1234_5678_9ABC);
    let syllables = [
        "Dha", "Dhin", "Tin", "Ta", "Na", "Tun", "Te", "Ti", "Re", "Ge", "Ke", "Kat", "Tit",
        "Tirakit", "Tha", "Thom", "Nam", "Chapu", "Gumki", "Ki", "Ra", "-",
    ];

    for iter in 0..40 {
        let mut expr = String::new();
        let beats = 4 + rng.bounded(12) as usize;
        for b in 0..beats {
            if b > 0 && b.is_multiple_of(4) {
                expr.push_str(" | ");
            } else if b > 0 {
                expr.push(' ');
            }
            if rng.bounded(4) == 0 {
                let sub = 2 + rng.bounded(4) as usize;
                expr.push('[');
                for s in 0..sub {
                    if s > 0 {
                        expr.push(' ');
                    }
                    expr.push_str(syllables[rng.bounded(syllables.len() as u64) as usize]);
                }
                expr.push(']');
            } else {
                expr.push_str(syllables[rng.bounded(syllables.len() as u64) as usize]);
            }
        }

        let seq = parse_bols(&expr).unwrap();
        assert!(seq.events.len() <= MAX_BOL_TOKENS);
        assert!((seq.total_beats - beats as f64).abs() < 1e-9);
        for w in seq.events.windows(2) {
            assert!(w[1].beat_offset >= w[0].beat_offset);
        }

        let sr = 24_000.0 + rng.unit() * 24_000.0;
        let tempo = MIN_TEMPO_BPM + rng.unit() * (MAX_TEMPO_BPM - MIN_TEMPO_BPM);
        let inst = match iter % 6 {
            0 => PercussionInstrument::tabla_default(sr).unwrap(),
            1 => PercussionInstrument::mridangam_default(sr).unwrap(),
            2 => PercussionInstrument::pakhawaj_default(sr).unwrap(),
            3 => PercussionInstrument::ghatam_default(sr).unwrap(),
            4 => PercussionInstrument::kanjira_default(sr).unwrap(),
            _ => PercussionInstrument::dholak_default(sr).unwrap(),
        };
        let mut renderer = TalaRenderer::new(sr, tempo, &expr, true, inst).unwrap();
        let mut block = [0.0; 1_024];
        for _ in 0..8 {
            renderer.render_block(&mut block).unwrap();
            assert_audio_hygienic(&block);
        }
        assert!(renderer.max_pole_radius() < 1.0);
    }
}
