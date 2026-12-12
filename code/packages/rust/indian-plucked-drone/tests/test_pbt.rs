//! Property-based tests using inline SplitMix64 PRNG (zero external crate deps).

use indian_plucked_drone::{
    JawariBridge, JawariConfig, SantoorConfig, SantoorSynth, SarodConfig, SarodSynth, SitarConfig,
    SitarSynth, SplitMix64, TanpuraConfig, TanpuraSynth, TanpuraTuning, TarafBank, TarafConfig,
    VeenaConfig, VeenaSynth, VeenaVariant, MAX_BLOCK_SAMPLES, SUBNORMAL_THRESHOLD,
};

fn assert_hygienic(v: f64) {
    assert!(v.is_finite(), "non-finite sample {v}");
    assert!((-1.0..=1.0).contains(&v), "sample {v} outside [-1.0, 1.0]");
    assert!(
        v == 0.0 || v.abs() >= SUBNORMAL_THRESHOLD,
        "subnormal sample {v:e}"
    );
    assert_ne!(v.to_bits(), (-0.0_f64).to_bits(), "negative zero emitted");
}

#[test]
fn pbt_jawari_strictly_passive_and_energy_bounded() {
    let mut rng = SplitMix64::new(0x14D0_2001_0001);
    for _ in 0..100 {
        let cfg = JawariConfig {
            curvature: rng.next_unit(),
            grazing_threshold: 0.01 + rng.next_unit() * 0.99,
            jiva_thread: rng.next_unit(),
            brightness: rng.next_unit(),
            formant_sweep_depth: rng.next_unit(),
        };
        let mut bridge = JawariBridge::new(cfg).unwrap();
        let mut in_energy = 0.0;
        let mut refl_energy = 0.0;

        for step in 0..256 {
            let x = if step < 64 { rng.next_bipolar() * 0.9 } else { 0.0 };
            let gain = bridge.effective_reflection_gain(x);
            assert!((0.0..=1.0).contains(&gain), "non-passive jawari gain {gain}");
            let (refl, out) = bridge.reflect(x);
            assert!(refl.is_finite() && out.is_finite());
            assert_ne!(refl.to_bits(), (-0.0_f64).to_bits());
            assert_ne!(out.to_bits(), (-0.0_f64).to_bits());
            in_energy += x * x;
            refl_energy += refl * refl;
        }
        assert!(
            refl_energy <= in_energy + 1e-10,
            "jawari reflected energy {refl_energy} exceeded input energy {in_energy}"
        );
    }
}

#[test]
fn pbt_all_five_instruments_deterministic_bounded_and_hygienic() {
    let mut rng = SplitMix64::new(0x14D0_2002_5555);
    let rates = [8_000.0, 22_050.0, 44_100.0, 48_000.0, 96_000.0, 192_000.0, 384_000.0];

    for iter in 0..14 {
        let sr = rates[iter % rates.len()];
        let sa = 110.0 + rng.next_unit() * 180.0;
        let seed = rng.next_u64();
        let block_len = 128 + ((rng.next_u64() as usize) % (MAX_BLOCK_SAMPLES - 128));

        // 1. Tanpura
        let tuning = match iter % 4 {
            0 => TanpuraTuning::PaSaSaSa,
            1 => TanpuraTuning::MaSaSaSa,
            2 => TanpuraTuning::NiSaSaSa,
            _ => TanpuraTuning::FiveStringPaSaSaSa,
        };
        let mut t1 = TanpuraSynth::new(
            sr,
            TanpuraConfig {
                seed,
                ..TanpuraConfig::new(sa, tuning.clone())
            },
        )
        .unwrap();
        let mut t2 = TanpuraSynth::new(
            sr,
            TanpuraConfig {
                seed,
                ..TanpuraConfig::new(sa, tuning)
            },
        )
        .unwrap();
        let mut b1 = vec![0.0; block_len];
        let mut b2 = vec![0.0; block_len];
        t1.render_block(&mut b1).unwrap();
        t2.render_block(&mut b2).unwrap();
        assert_eq!(b1, b2);
        for &v in &b1 {
            assert_hygienic(v);
        }

        // 2. Sitar
        let mut sitar = SitarSynth::new(sr, SitarConfig::yaman_11(sa)).unwrap();
        sitar.pluck_baj(sa * (1.0 + rng.next_unit() * 0.5), 0.4 + rng.next_unit() * 0.6, 0.12)
            .unwrap();
        sitar.set_meend_cents(rng.next_unit() * 700.0).unwrap();
        sitar.strum_chikari(0.6).unwrap();
        sitar.render_block(&mut b1).unwrap();
        for &v in &b1 {
            assert_hygienic(v);
        }

        // 3. Sarod
        let mut sarod = SarodSynth::new(sr, SarodConfig::new(sa)).unwrap();
        sarod.pluck_baj(sa * 1.25, 0.8, 0.02).unwrap();
        sarod.set_meend_cents((rng.next_bipolar()) * 700.0).unwrap();
        sarod.render_block(&mut b1).unwrap();
        for &v in &b1 {
            assert_hygienic(v);
        }

        // 4. Veena
        let variant = if iter % 2 == 0 {
            VeenaVariant::Rudra
        } else {
            VeenaVariant::Saraswati
        };
        let mut veena = VeenaSynth::new(sr, VeenaConfig::new(variant, sa)).unwrap();
        veena.set_gamaka(rng.next_unit() * 12.0, rng.next_unit() * 300.0).unwrap();
        veena.pluck_melody(sa, 0.85).unwrap();
        veena.render_block(&mut b1).unwrap();
        for &v in &b1 {
            assert_hygienic(v);
        }

        // 5. Santoor
        let mut santoor = SantoorSynth::new(sr, SantoorConfig::standard_10_courses(sa)).unwrap();
        let course_idx = (rng.next_u64() as usize) % santoor.course_count();
        santoor.strike_course(course_idx, 0.85).unwrap();
        santoor.render_block(&mut b1).unwrap();
        for &v in &b1 {
            assert_hygienic(v);
        }
    }
}

#[test]
fn pbt_taraf_sympathetic_resonance_selective_over_random_tonics() {
    let mut rng = SplitMix64::new(0x14D0_3003_7777);
    let sr = 48_000.0;
    for _ in 0..12 {
        let sa = 180.0 + rng.next_unit() * 140.0;
        let off = sa * std::f64::consts::SQRT_2; // tritone / irrational non-harmonic ratio
        let cfg = TarafConfig {
            frequencies_hz: vec![sa, off],
            bridge_admittance: 0.08,
            decay: 0.9985,
            damping: 0.10,
            output_gain: 0.45,
        };
        let mut bank = TarafBank::new(sr, cfg, rng.next_u64()).unwrap();
        let samples = (sr * 0.25) as usize;
        for n in 0..samples {
            let t = (n as f64) / sr;
            let drive = 0.20 * (2.0 * std::f64::consts::PI * sa * t).sin();
            let out = bank.process_sample(drive);
            assert_hygienic(out);
        }
        let e_sa = bank.delay_line_energy(0).unwrap();
        let e_off = bank.delay_line_energy(1).unwrap();
        assert!(
            e_sa > e_off * 8.0,
            "expected sympathetic match energy ({e_sa}) >> mismatch ({e_off}) at Sa={sa}"
        );
    }
}
