//! Property-based tests using inline SplitMix64 PRNG (zero external crate deps)
//! plus timed `MAX_IR_SAMPLES = 960_000` `O(N log N)` throughput verification (`AUD05`).

use audio_mastering_fx::{
    decode_mid_side, encode_mid_side, AutoDuck, AutoDuckConfig, BandCompressorConfig,
    ConvolutionConfig, ConvolutionReverb, GraphicEq, MatchEq, MidSideImager, MidSideImagerConfig,
    MultibandCompressor, MultibandConfig, SpectralProfile, MAX_GRAPHIC_GAIN_DB, MAX_IR_SAMPLES,
    MIN_GRAPHIC_GAIN_DB, NUM_GRAPHIC_BANDS, SUBNORMAL_THRESHOLD,
};
use dsp_fft::rfft_scalar;
use std::f64::consts::PI;
use std::time::Instant;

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
fn pbt_lr4_crossover_flat_allpass_sum_and_pole_stability() {
    let mut rng = SplitMix64::new(0xA0D5_0001_0002_0003);
    for _ in 0..40 {
        let sr = 32_000.0 + rng.unit() * 160_000.0;
        let max_hz = 0.44 * sr;
        let f0 = 30.0 + rng.unit() * 200.0;
        let f1 = f0 * (2.0 + rng.unit() * 3.0);
        let f2 = (f1 * (2.0 + rng.unit() * 3.0)).min(max_hz);
        if !(f0 < f1 && f1 < f2 && f2 <= max_hz) {
            continue;
        }
        let mut cfg = MultibandConfig {
            crossover_hz: [f0, f1, f2],
            ..MultibandConfig::default()
        };
        for b in &mut cfg.bands {
            b.bypass = true;
        }
        let mut mb = MultibandCompressor::new(sr, 1, cfg).unwrap();
        assert!(mb.max_crossover_pole_radius() < 1.0);

        let n = 32_768_usize;
        let mut impulse = vec![0.0_f64; n];
        impulse[0] = 0.5;
        mb.process_block(&mut [&mut impulse]).unwrap();
        for &s in &impulse {
            assert_hygienic(s);
        }

        let imp_f32: Vec<f32> = impulse.iter().map(|&x| x as f32).collect();
        let spec = rfft_scalar(&imp_f32).unwrap();
        let bin_hz = sr / (n as f64);
        for k in 2..=(n / 2) {
            let freq = (k as f64) * bin_hz;
            if freq >= 30.0 && freq <= 0.44 * sr {
                let re = f64::from(spec[2 * k]);
                let im = f64::from(spec[2 * k + 1]);
                let mag = (re * re + im * im).sqrt();
                assert!(
                    (mag - 0.5).abs() < 2.0e-4,
                    "flat LR4 sum drift at {freq:.1} Hz (sr={sr:.1}, xover=[{f0:.1},{f1:.1},{f2:.1}]): {mag}"
                );
            }
        }
    }
}

#[test]
fn pbt_multiband_compressor_respects_ceiling_and_hygiene() {
    let mut rng = SplitMix64::new(0xA0D5_1111_2222_3333);
    for _ in 0..50 {
        let sr = 16_000.0 + rng.unit() * 80_000.0;
        let ch = 1 + (rng.bounded(4) as usize);
        let max_hz = 0.42 * sr;
        let f0 = 25.0 + rng.unit() * 150.0;
        let f1 = (f0 + 100.0 + rng.unit() * 1_000.0).min(max_hz * 0.5);
        let f2 = (f1 + 100.0 + rng.unit() * 3_000.0).min(max_hz);
        let mut bands = [BandCompressorConfig::default(); 4];
        for b in &mut bands {
            *b = BandCompressorConfig {
                threshold_db: -48.0 + rng.unit() * 48.0,
                ratio: 1.0 + rng.unit() * 19.0,
                attack_ms: 0.5 + rng.unit() * 30.0,
                release_ms: 5.0 + rng.unit() * 200.0,
                makeup_db: -6.0 + rng.unit() * 18.0,
                knee_db: rng.unit() * 12.0,
                solo: rng.bounded(8) == 0,
                bypass: rng.bounded(4) == 0,
            };
        }
        let ceiling_db = -12.0 + rng.unit() * 12.0;
        let mut mb = MultibandCompressor::new(
            sr,
            ch,
            MultibandConfig {
                crossover_hz: [f0, f1, f2],
                bands,
                ceiling_db,
                limiter_lookahead_ms: rng.unit() * 5.0,
                limiter_release_ms: 10.0 + rng.unit() * 100.0,
            },
        )
        .unwrap();

        let frames = 256;
        let mut bufs: Vec<Vec<f64>> = (0..ch)
            .map(|_| (0..frames).map(|_| rng.bipolar() * 2.0).collect())
            .collect();
        let mut refs: Vec<&mut [f64]> = bufs.iter_mut().map(|v| v.as_mut_slice()).collect();
        let tel = mb.process_block(&mut refs).unwrap();
        let ceil_lin = mb.ceiling_linear();
        assert!(tel.output_peak <= ceil_lin + 1.0e-9);
        for ch_buf in &bufs {
            for &s in ch_buf {
                assert_hygienic(s);
                assert!(s.abs() <= ceil_lin + 1.0e-9);
            }
        }
    }
}

#[test]
fn pbt_graphic_eq_and_match_eq_pole_stable_and_bounded() {
    let mut rng = SplitMix64::new(0xA0D5_2222_3333_4444);
    for _ in 0..60 {
        let sr = 8_000.0 + rng.unit() * 184_000.0;
        let ch = 1 + (rng.bounded(4) as usize);
        let mut gains = [0.0_f64; NUM_GRAPHIC_BANDS];
        for g in &mut gains {
            *g = MIN_GRAPHIC_GAIN_DB + rng.unit() * (MAX_GRAPHIC_GAIN_DB - MIN_GRAPHIC_GAIN_DB);
        }
        let q = 0.5 + rng.unit() * 10.0;
        let mut geq = GraphicEq::with_gains_and_q(sr, ch, &gains, q).unwrap();
        for idx in 0..NUM_GRAPHIC_BANDS {
            if geq.is_band_in_nyquist(idx).unwrap() {
                let r = geq.band_max_pole_radius(idx).unwrap();
                assert!(r < 1.0, "unstable pole radius {r}");
            } else {
                assert_eq!(geq.band_max_pole_radius(idx), None);
            }
        }

        let frames = 128;
        let mut bufs: Vec<Vec<f64>> = (0..ch)
            .map(|_| (0..frames).map(|_| rng.bipolar()).collect())
            .collect();
        let mut refs: Vec<&mut [f64]> = bufs.iter_mut().map(|v| v.as_mut_slice()).collect();
        geq.process_block(&mut refs).unwrap();
        for ch_buf in &bufs {
            for &s in ch_buf {
                assert_hygienic(s);
            }
        }

        let mut src = SpectralProfile::default();
        let mut ref_p = SpectralProfile::default();
        for i in 0..NUM_GRAPHIC_BANDS {
            src.band_db[i] = -60.0 + rng.unit() * 60.0;
            ref_p.band_db[i] = -60.0 + rng.unit() * 60.0;
        }
        let smooth = rng.bounded(8) as usize;
        let amt = rng.unit();
        let curve = MatchEq::compute_match_curve(&src, &ref_p, smooth, amt).unwrap();
        for &g in &curve {
            assert_hygienic(g);
            assert!((MIN_GRAPHIC_GAIN_DB..=MAX_GRAPHIC_GAIN_DB).contains(&g));
        }
    }
}

#[test]
fn pbt_mid_side_and_auto_duck_invariants() {
    let mut rng = SplitMix64::new(0xA0D5_3333_4444_5555);
    for _ in 0..80 {
        let l_in = rng.bipolar() * 100.0;
        let r_in = rng.bipolar() * 100.0;
        let (m, s) = encode_mid_side(l_in, r_in).unwrap();
        assert!((m - (l_in + r_in) * 0.5).abs() < 1.0e-12);
        assert!((s - (l_in - r_in) * 0.5).abs() < 1.0e-12);
        let (l_rec, r_rec) = decode_mid_side(m, s).unwrap();
        assert!((l_rec - l_in).abs() < 1.0e-11);
        assert!((r_rec - r_in).abs() < 1.0e-11);

        let sr = 16_000.0 + rng.unit() * 80_000.0;
        let mut zero_width = MidSideImager::new(
            sr,
            MidSideImagerConfig {
                width: 0.0,
                mono_below_hz: None,
            },
        )
        .unwrap();
        let mut l = (0..64).map(|_| rng.bipolar()).collect::<Vec<_>>();
        let mut r = (0..64).map(|_| rng.bipolar()).collect::<Vec<_>>();
        zero_width.process_block(&mut [&mut l, &mut r]).unwrap();
        for (&a, &b) in l.iter().zip(r.iter()) {
            assert_hygienic(a);
            assert_eq!(a, b);
        }

        let duck_db = rng.unit() * 48.0;
        let mut duck = AutoDuck::new(
            sr,
            2,
            AutoDuckConfig {
                threshold_db: -40.0 + rng.unit() * 30.0,
                duck_db,
                attack_ms: 0.5 + rng.unit() * 20.0,
                release_ms: 5.0 + rng.unit() * 100.0,
                hold_ms: rng.unit() * 20.0,
            },
        )
        .unwrap();
        let mut t0 = (0..128).map(|_| rng.bipolar()).collect::<Vec<_>>();
        let mut t1 = (0..128).map(|_| rng.bipolar()).collect::<Vec<_>>();
        let sc = (0..128).map(|_| rng.bipolar()).collect::<Vec<_>>();
        let tel = duck.process_block(&mut [&mut t0, &mut t1], &[&sc]).unwrap();
        assert!(tel.max_attenuation_db <= 0.0);
        assert!(tel.max_attenuation_db >= -duck_db - 1.0e-12);
        for &s in t0.iter().chain(t1.iter()) {
            assert_hygienic(s);
        }
    }
}

#[test]
fn pbt_convolver_matches_direct_time_domain_across_random_chunks() {
    let mut rng = SplitMix64::new(0xA0D5_4444_5555_6666);
    let block_sizes = [64_usize, 128, 256, 512];

    for _ in 0..40 {
        let block_size = block_sizes[rng.bounded(block_sizes.len() as u64) as usize];
        let ir_len = 1 + (rng.bounded(180) as usize);
        let sig_len = 1 + (rng.bounded(600) as usize);
        let ir: Vec<f64> = (0..ir_len).map(|_| rng.bipolar() * 0.25).collect();
        let sig: Vec<f64> = (0..sig_len).map(|_| rng.bipolar()).collect();

        // Direct time-domain convolution oracle.
        let mut direct = vec![0.0_f64; sig_len];
        for n in 0..sig_len {
            let mut acc = 0.0_f64;
            for k in 0..ir_len {
                if n >= k {
                    acc += ir[k] * sig[n - k];
                }
            }
            direct[n] = acc;
        }

        let mut conv = ConvolutionReverb::new(
            48_000.0,
            1,
            &[&ir],
            ConvolutionConfig {
                block_size,
                wet_dry: 1.0,
                ir_gain_norm: false,
            },
        )
        .unwrap();

        // Process in random variable-length chunks to verify seamless overlap-save streaming.
        let mut actual = sig.clone();
        let mut pos = 0_usize;
        while pos < sig_len {
            let step = (1 + (rng.bounded(150) as usize)).min(sig_len - pos);
            conv.process_block(&mut [&mut actual[pos..pos + step]])
                .unwrap();
            pos += step;
        }

        let mut max_err = 0.0_f64;
        for (&a, &d) in actual.iter().zip(direct.iter()) {
            assert_hygienic(a);
            max_err = max_err.max((a - d).abs());
        }
        assert!(
            max_err < 1.0e-4,
            "convolver vs direct error {max_err} (block_size={block_size}, ir_len={ir_len}, sig_len={sig_len})"
        );
    }
}

#[test]
fn convolver_max_ir_samples_960_000_o_n_log_n_throughput() {
    let mut ir = vec![0.0_f64; MAX_IR_SAMPLES];
    for (i, slot) in ir.iter_mut().enumerate() {
        let decay = (-(i as f64) / 120_000.0).exp();
        let tone = (2.0 * PI * 317.0 * (i as f64) / 48_000.0).sin();
        *slot = decay * tone * 0.25;
    }

    let mut conv = ConvolutionReverb::new(
        48_000.0,
        1,
        &[&ir],
        ConvolutionConfig {
            block_size: 2_048,
            wet_dry: 0.5,
            ir_gain_norm: true,
        },
    )
    .unwrap();
    assert_eq!(conv.ir_len(), MAX_IR_SAMPLES);
    assert_eq!(conv.num_partitions(), 469);

    let frames = 262_144_usize;
    let mut buf: Vec<f64> = (0..frames)
        .map(|i| 0.5 * (2.0 * PI * 440.0 * (i as f64) / 48_000.0).sin())
        .collect();
    let t0 = Instant::now();
    conv.process_block(&mut [&mut buf]).unwrap();
    let elapsed = t0.elapsed();
    eprintln!(
        "AUD05 convolver MAX_IR_SAMPLES={} partitions={} frames={} elapsed={:.3}s",
        MAX_IR_SAMPLES,
        conv.num_partitions(),
        frames,
        elapsed.as_secs_f64()
    );
    for &s in &buf {
        assert_hygienic(s);
    }
    #[cfg(not(debug_assertions))]
    assert!(
        elapsed.as_secs_f64() < 5.0,
        "release O(N log N) convolver took too long: {:.3}s",
        elapsed.as_secs_f64()
    );
}

#[test]
fn match_eq_parseval_consistent_across_clip_lengths() {
    let sr = 48_000.0;
    let sine_8192: Vec<f64> = (0..8_192)
        .map(|i| 0.5 * (2.0 * PI * 1_000.0 * (i as f64) / sr).sin())
        .collect();
    let sine_1024: Vec<f64> = (0..1_024)
        .map(|i| 0.5 * (2.0 * PI * 1_000.0 * (i as f64) / sr).sin())
        .collect();
    let sine_256: Vec<f64> = (0..256)
        .map(|i| 0.5 * (2.0 * PI * 1_000.0 * (i as f64) / sr).sin())
        .collect();

    // Verify 1 kHz band energy (band 17) matches across 8192, 1024, and 256 frames.
    let prof_8192 = MatchEq::measure_profile(sr, &[&sine_8192]).unwrap();
    let prof_1024 = MatchEq::measure_profile(sr, &[&sine_1024]).unwrap();
    let prof_256 = MatchEq::measure_profile(sr, &[&sine_256]).unwrap();
    assert!(
        (prof_8192.band_db[17] - prof_1024.band_db[17]).abs() < 0.5,
        "1 kHz profile drift (8192 vs 1024): {} vs {}",
        prof_8192.band_db[17],
        prof_1024.band_db[17]
    );
    assert!(
        (prof_8192.band_db[17] - prof_256.band_db[17]).abs() < 2.5,
        "1 kHz profile drift (8192 vs 256): {} vs {}",
        prof_8192.band_db[17],
        prof_256.band_db[17]
    );

    let mut meq = MatchEq::new(sr, 1).unwrap();
    let curve_sine = meq
        .fit_audio(&[&sine_8192], &[&sine_1024], 0, 1.0)
        .unwrap();
    assert!(
        curve_sine[17].abs() < 0.5,
        "1 kHz exact band match drift (8192 vs 1024): {}",
        curve_sine[17]
    );

    // Multi-tone chord [250 Hz, 1 kHz, 4 kHz] across lengths 8192 vs 1024 fits ~0.0 dB at those bands.
    let chord = |len: usize| -> Vec<f64> {
        (0..len)
            .map(|i| {
                let t = (i as f64) / sr;
                0.3 * (2.0 * PI * 250.0 * t).sin()
                    + 0.3 * (2.0 * PI * 1_000.0 * t).sin()
                    + 0.3 * (2.0 * PI * 4_000.0 * t).sin()
            })
            .collect()
    };
    let chord_8192 = chord(8_192);
    let chord_1024 = chord(1_024);
    let curve_chord = meq
        .fit_audio(&[&chord_8192], &[&chord_1024], 0, 1.0)
        .unwrap();
    // Bands: 11 = 250 Hz (58 Hz wide vs 187.5 Hz 1024-pt Hann lobe -> ~1.8 dB spill),
    // 17 = 1000 Hz, 23 = 4000 Hz (< 0.5 dB).
    assert!(
        curve_chord[11].abs() < 2.5,
        "chord match drift at band 11 (250 Hz): {}",
        curve_chord[11]
    );
    for idx in [17_usize, 23] {
        assert!(
            curve_chord[idx].abs() < 0.5,
            "chord match drift at band {idx}: {}",
            curve_chord[idx]
        );
    }
}
