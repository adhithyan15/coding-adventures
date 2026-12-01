//! Property-based tests using inline SplitMix64 PRNG (zero external crate deps).

use indian_wind_bowed_reed::{
    Bansuri, BansuriConfig, DroneStop, Harmonium, HarmoniumConfig, ReedBankMode, Sarangi,
    SarangiConfig, Shehnai, ShehnaiConfig, TarafStringConfig, TuningSystem, MAX_TARAF_STRINGS,
    MAX_VOICES, SUBNORMAL_THRESHOLD,
};

struct SplitMix64 {
    state: u64,
}

impl SplitMix64 {
    const fn new(seed: u64) -> Self {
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

fn assert_hygienic(buf: &[f64]) {
    for &s in buf {
        assert!(s.is_finite(), "non-finite sample {s}");
        assert!((-1.0..=1.0).contains(&s), "sample out of bounds: {s}");
        assert!(
            s == 0.0 || s.abs() >= SUBNORMAL_THRESHOLD,
            "subnormal sample {s:e}"
        );
        assert_ne!(s.to_bits(), (-0.0_f64).to_bits(), "negative zero emitted");
    }
}

#[test]
fn pbt_splitmix64_golden_vectors() {
    let mut rng0 = SplitMix64::new(0);
    assert_eq!(rng0.next_u64(), 16294208416658607535);
    assert_eq!(rng0.next_u64(), 7960286522194355700);
    assert_eq!(rng0.next_u64(), 487617019471545679);
}

#[test]
fn pbt_bansuri_and_shehnai_deterministic_and_hygienic() {
    let mut rng = SplitMix64::new(0x13D0_0001_0002_0003);
    let sample_rates: [f64; 6] = [8_000.0, 22_050.0, 44_100.0, 48_000.0, 96_000.0, 192_000.0];

    for _ in 0..40 {
        let sr = sample_rates[rng.bounded(sample_rates.len() as u64) as usize];
        let max_f = (sr * 0.35).min(2_000.0);
        let freq = 110.0 + rng.unit() * (max_f - 110.0);

        let mut b_cfg = BansuriConfig::default_for(sr).unwrap();
        b_cfg.base_freq_hz = freq;
        b_cfg.breath_pressure = 0.2 + rng.unit() * 1.1;
        b_cfg.breath_noise_level = rng.unit() * 0.25;
        b_cfg.bore_damping = rng.unit() * 0.9;
        b_cfg.meend_glide_seconds = rng.unit() * 0.25;
        b_cfg.gamaka_rate_hz = rng.unit() * 12.0;
        b_cfg.gamaka_depth_cents = rng.unit() * 60.0;
        b_cfg.seed = rng.next_u64();

        let mut b1 = Bansuri::new(b_cfg.clone()).unwrap();
        let mut b2 = Bansuri::new(b_cfg).unwrap();
        let bansuri_bend = (rng.unit() - 0.5) * 800.0;
        b1.set_meend_cents(bansuri_bend).unwrap();
        b2.set_meend_cents(bansuri_bend).unwrap();
        let mut buf1 = [0.0; 256];
        let mut buf2 = [0.0; 256];
        b1.render_block(&mut buf1).unwrap();
        b2.render_block(&mut buf2).unwrap();
        assert_eq!(buf1, buf2);
        assert_hygienic(&buf1);

        let mut s_cfg = ShehnaiConfig::default_for(sr).unwrap();
        s_cfg.base_freq_hz = freq;
        s_cfg.breath_pressure = 0.3 + rng.unit() * 1.0;
        s_cfg.reed_stiffness = 0.1 + rng.unit() * 0.8;
        s_cfg.nasal_mix = rng.unit();
        s_cfg.seed = rng.next_u64();

        let mut s1 = Shehnai::new(s_cfg.clone()).unwrap();
        let mut s2 = Shehnai::new(s_cfg).unwrap();
        let bend = (rng.unit() - 0.5) * 600.0;
        s1.set_meend_cents(bend).unwrap();
        s2.set_meend_cents(bend).unwrap();
        s1.render_block(&mut buf1).unwrap();
        s2.render_block(&mut buf2).unwrap();
        assert_eq!(buf1, buf2);
        assert_hygienic(&buf1);
    }
}

#[test]
fn pbt_harmonium_tunings_bellows_and_polyphony() {
    let mut rng = SplitMix64::new(0x13D0_4444_5555_6666);
    let modes = [ReedBankMode::Single, ReedBankMode::Dual, ReedBankMode::Triple];

    for _ in 0..35 {
        let sr = 16_000.0 + rng.unit() * 80_000.0;
        let mut cfg = HarmoniumConfig::default_for(sr).unwrap();
        cfg.tuning = if rng.bounded(2) == 0 {
            TuningSystem::Shruti22
        } else {
            TuningSystem::TwelveTet
        };
        cfg.reed_mode = modes[rng.bounded(3) as usize];
        cfg.reed_detune_cents = rng.unit() * 15.0;
        cfg.octave_coupler = rng.bounded(2) == 1;

        let mut h = Harmonium::new(cfg).unwrap();
        h.set_pump_rate(rng.unit() * 2.5).unwrap();
        h.pump_bellows(0.3 + rng.unit() * 0.9).unwrap();

        let max_deg = if h.tuning_freq_hz(21, 0).is_ok() {
            22
        } else {
            12
        };
        let notes = 1 + rng.bounded(40) as usize;
        for _ in 0..notes {
            let deg = rng.bounded(max_deg) as u8;
            let oct = (rng.bounded(3) as i8) - 1;
            let vel = 0.1 + rng.unit() * 0.9;
            h.note_on(deg, oct, vel).unwrap();
            assert!(h.active_voice_count() <= MAX_VOICES);
        }
        h.set_drone_stop(
            0,
            DroneStop {
                enabled: rng.bounded(2) == 1,
                degree: 0,
                octave_offset: -1,
                gain: rng.unit(),
            },
        )
        .unwrap();

        let mut block = [0.0; 512];
        h.render_block(&mut block).unwrap();
        assert_hygienic(&block);
        assert!(h.bellows_pressure() >= 0.0 && h.bellows_pressure() <= 1.5);
    }
}

#[test]
fn pbt_sarangi_sympathetic_taraf_and_passive_decay() {
    let mut rng = SplitMix64::new(0x13D0_7777_8888_9999);

    for _ in 0..30 {
        let sr = 16_000.0 + rng.unit() * 80_000.0;
        let mut cfg = SarangiConfig::default_for(sr).unwrap();
        let n_taraf = rng.bounded((MAX_TARAF_STRINGS + 1) as u64) as usize;
        let max_f = (sr * 0.40).min(4_000.0);
        cfg.taraf_strings = (0..n_taraf)
            .map(|_| TarafStringConfig {
                freq_hz: 80.0 + rng.unit() * (max_f - 80.0),
                damping: 0.02 + rng.unit() * 0.5,
                coupling: (rng.unit() * 2.0 - 1.0) * 0.95,
            })
            .collect();
        cfg.bow_force = 0.2 + rng.unit() * 1.4;
        cfg.bow_velocity = (rng.unit() * 2.0 - 1.0) * 1.2;
        cfg.bridge_coupling = rng.unit() * 0.95;

        let mut sarangi = Sarangi::new(cfg).unwrap();
        assert_eq!(sarangi.taraf_count(), n_taraf);

        let mut block = [0.0; 256];
        sarangi.render_block(&mut block).unwrap();
        assert_hygienic(&block);

        // Passive decay check when bow_force == 0 (measure across multiple full periods)
        sarangi.set_bow(0.0, 0.0).unwrap();
        let mut settle = [0.0; 256];
        sarangi.render_block(&mut settle).unwrap();
        let mut early = [0.0; 2048];
        let mut late = [0.0; 2048];
        sarangi.render_block(&mut early).unwrap();
        assert_hygienic(&early);
        for _ in 0..16 {
            sarangi.render_block(&mut late).unwrap();
            assert_hygienic(&late);
        }
        let e_early: f64 = early.iter().map(|x| x * x).sum();
        let e_late: f64 = late.iter().map(|x| x * x).sum();
        assert!(
            e_late <= e_early + 1e-12,
            "passive sarangi energy grew after unbowing: early={e_early}, late={e_late}"
        );
    }
}
