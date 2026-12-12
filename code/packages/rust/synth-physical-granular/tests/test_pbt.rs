//! Property-based tests using inline SplitMix64 PRNG (zero external crate deps).

#![forbid(unsafe_code)]

use synth_physical_granular::{
    BidirectionalWaveguide, BidirectionalWaveguideConfig, FractionalDelayMode, GrainInterpolation,
    GrainWindow, GranularConfig, GranularSynth, KarplusStrongConfig, KarplusStrongString,
    ModalMode, ModalResonator, SynthError, MAX_GRAINS, MAX_MODES, SUBNORMAL_THRESHOLD,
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

    fn bipolar(&mut self) -> f64 {
        self.unit() * 2.0 - 1.0
    }
}

fn assert_hygienic(v: f64) {
    assert!(v.is_finite(), "non-finite sample {v}");
    assert!(
        v == 0.0 || v.abs() >= SUBNORMAL_THRESHOLD,
        "subnormal sample {v:e}"
    );
    assert_ne!(v.to_bits(), (-0.0_f64).to_bits(), "negative zero emitted");
}

#[test]
fn pbt_karplus_strong_thiran_passive_energy_and_hygiene() {
    let mut rng = SplitMix64::new(0x5E03_0001_0002_0003);
    for _ in 0..40 {
        let sr = 8_000.0 + rng.unit() * 88_000.0;
        let freq = 50.0 + rng.unit() * (0.20 * sr);
        let damping = (rng.bipolar() * 0.998).clamp(-0.998, 0.998);
        let brightness = rng.unit();
        let pick_pos = rng.unit();

        let mut ks = KarplusStrongString::new(
            sr,
            KarplusStrongConfig {
                frequency_hz: freq,
                damping_gain: damping,
                brightness,
                pick_position: pick_pos,
                fractional_mode: FractionalDelayMode::ThiranAllpass,
                ..KarplusStrongConfig::default()
            },
        )
        .unwrap();
        assert!(ks.thiran_coeff().abs() < 1.0);
        assert!(ks.bridge_gain().abs() < 1.0);
        ks.pluck(0.8, rng.next_u64()).unwrap();

        let mut prev_e = ks.total_energy_sq();
        assert_hygienic(prev_e);
        for _ in 0..24 {
            let mut out = [0.0; 1];
            ks.process_block(None, &mut out).unwrap();
            assert_hygienic(out[0]);
            let next_e = ks.total_energy_sq();
            assert_hygienic(next_e);
            assert!(
                next_e <= prev_e + 1e-12,
                "KS Lyapunov energy grew: {prev_e} -> {next_e}"
            );
            prev_e = next_e;
        }
    }
}

#[test]
fn pbt_bidirectional_waveguide_passive_energy_and_meend_glides() {
    let mut rng = SplitMix64::new(0x5E03_1111_2222_3333);
    for _ in 0..32 {
        let sr = 16_000.0 + rng.unit() * 80_000.0;
        let f0 = 80.0 + rng.unit() * 800.0;
        let f1 = 80.0 + rng.unit() * 800.0;
        let mut wg = BidirectionalWaveguide::new(
            sr,
            BidirectionalWaveguideConfig {
                frequency_hz: f0,
                bridge_damping_gain: 0.9 + rng.unit() * 0.095,
                nut_reflection_gain: -(0.8 + rng.unit() * 0.2),
                brightness: rng.unit(),
                pick_position: rng.unit(),
                pickup_position: rng.unit(),
                fractional_mode: FractionalDelayMode::ThiranAllpass,
                ..BidirectionalWaveguideConfig::default()
            },
        )
        .unwrap();
        wg.pluck(0.9, rng.next_u64()).unwrap();

        let mut prev_e = wg.total_energy_sq();
        for _ in 0..16 {
            let mut out = [0.0; 1];
            wg.process_block(None, &mut out).unwrap();
            assert_hygienic(out[0]);
            let next_e = wg.total_energy_sq();
            assert!(
                next_e <= prev_e + 1e-12,
                "WG energy grew: {prev_e} -> {next_e}"
            );
            prev_e = next_e;
        }

        // Continuous meend glide with LagrangeCubic
        let mut wg_lag = BidirectionalWaveguide::new(
            sr,
            BidirectionalWaveguideConfig {
                frequency_hz: f0,
                fractional_mode: FractionalDelayMode::LagrangeCubic,
                ..BidirectionalWaveguideConfig::default()
            },
        )
        .unwrap();
        wg_lag.pluck(0.75, rng.next_u64()).unwrap();
        let frames = 64 + (rng.bounded(128) as usize);
        let curve: Vec<f64> = (0..frames)
            .map(|i| f0 + (f1 - f0) * ((i as f64) / (frames as f64)))
            .collect();
        let mut out = vec![0.0; frames];
        wg_lag.process_block_with_freq(&curve, None, &mut out).unwrap();
        for s in out {
            assert_hygienic(s);
        }
    }
}

#[test]
fn pbt_modal_resonator_strict_decay_and_pole_bounds() {
    let mut rng = SplitMix64::new(0x5E03_4444_5555_6666);
    for _ in 0..32 {
        let sr = 1.0 + rng.unit() * 191_999.0;
        let count = 1 + (rng.bounded(MAX_MODES as u64) as usize);
        let min_hz = (1.0e-6 * sr).max(1.0e-4);
        let max_hz = 0.49 * sr;
        let modes: Vec<ModalMode> = (0..count)
            .map(|_| ModalMode {
                freq_hz: min_hz + rng.unit() * (max_hz - min_hz),
                decay_seconds: 0.005 + rng.unit() * 5.0,
                amplitude: rng.bipolar() * 2.0,
            })
            .collect();

        let mut modal = ModalResonator::new(sr, &modes).unwrap();
        for r in modal.pole_radii() {
            assert!(r < 1.0);
            assert!(r == 0.0 || r >= SUBNORMAL_THRESHOLD);
        }

        let frames = 16 + (rng.bounded(64) as usize);
        let input: Vec<f64> = (0..frames).map(|_| rng.bipolar()).collect();
        let mut out = vec![0.0; frames];
        modal.process_block(&input, &mut out).unwrap();
        for s in out {
            assert_hygienic(s);
        }

        let mut prev_e = modal.total_energy_sq();
        assert_hygienic(prev_e);
        for _ in 0..12 {
            let mut zout = [0.0; 1];
            modal.process_block(&[0.0], &mut zout).unwrap();
            assert_hygienic(zout[0]);
            let next_e = modal.total_energy_sq();
            assert_hygienic(next_e);
            assert!(
                next_e <= prev_e + 1e-12,
                "modal energy grew: {prev_e} -> {next_e}"
            );
            prev_e = next_e;
        }
    }
}

#[test]
fn pbt_granular_synth_determinism_bounded_grains_and_hygiene() {
    let mut rng = SplitMix64::new(0x5E03_7777_8888_9999);
    for _ in 0..24 {
        let sr = 8_000.0 + rng.unit() * 88_000.0;
        let src_len = 32 + (rng.bounded(1024) as usize);
        let source: Vec<f64> = (0..src_len).map(|_| rng.bipolar()).collect();
        let window = match rng.bounded(3) {
            0 => GrainWindow::Hann,
            1 => GrainWindow::Tukey { alpha: rng.unit() },
            _ => GrainWindow::Gaussian {
                sigma: 0.05 + rng.unit() * 0.95,
            },
        };
        let interp = if rng.bounded(2) == 0 {
            GrainInterpolation::Linear
        } else {
            GrainInterpolation::CubicHermite
        };
        let max_grains = 1 + (rng.bounded(MAX_GRAINS as u64) as usize);
        let cfg = GranularConfig {
            window,
            interpolation: interp,
            position: rng.unit(),
            grain_duration_ms: 1.0 + rng.unit() * 80.0,
            density_hz: rng.unit() * 800.0,
            pitch_ratio: 0.25 + rng.unit() * 3.75,
            position_spray: rng.unit(),
            pitch_spray_semitones: rng.unit() * 12.0,
            pan: rng.bipolar(),
            pan_spray: rng.unit(),
            gain: rng.unit() * 2.0,
            max_grains,
            seed: rng.next_u64(),
        };

        let mut g1 = GranularSynth::new(sr, &source, cfg).unwrap();
        let mut g2 = GranularSynth::new(sr, &source, cfg).unwrap();
        let frames = 32 + (rng.bounded(256) as usize);
        let mut l1 = vec![0.0; frames];
        let mut r1 = vec![0.0; frames];
        let mut l2 = vec![0.0; frames];
        let mut r2 = vec![0.0; frames];

        g1.render_block(&mut l1, &mut r1).unwrap();
        g2.render_block(&mut l2, &mut r2).unwrap();
        assert_eq!(l1, l2);
        assert_eq!(r1, r2);
        assert!(g1.active_grain_count() <= max_grains);
        assert!(g1.active_grain_count() <= MAX_GRAINS);

        for (&sl, &sr_sample) in l1.iter().zip(r1.iter()) {
            assert_hygienic(sl);
            assert_hygienic(sr_sample);
        }
    }
}

#[test]
fn pbt_transactional_rollback_equivalence() {
    let mut rng = SplitMix64::new(0x5E03_AAAA_BBBB_CCCC);
    for _ in 0..20 {
        let mut ks = KarplusStrongString::new(48_000.0, KarplusStrongConfig::default()).unwrap();
        ks.pluck(0.7, rng.next_u64()).unwrap();
        let warm = 1 + (rng.bounded(64) as usize);
        let mut warm_buf = vec![0.0; warm];
        ks.process_block(None, &mut warm_buf).unwrap();

        let ks_expected = ks.clone();
        let bad_idx = rng.bounded(8) as usize;
        let mut bad_exc = vec![0.1; 8];
        bad_exc[bad_idx] = f64::NAN;
        let mut out = vec![123.456; 8];
        assert!(matches!(
            ks.process_block(Some(&bad_exc), &mut out),
            Err(SynthError::NonFiniteInput { field: "excitation" })
        ));
        assert!(out.iter().all(|&x| x == 123.456));

        let mut a = [0.0; 32];
        let mut b = [0.0; 32];
        let mut ks_clone = ks_expected;
        ks.process_block(None, &mut a).unwrap();
        ks_clone.process_block(None, &mut b).unwrap();
        assert_eq!(a, b);
    }
}
