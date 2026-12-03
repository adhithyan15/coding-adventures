//! Property-based tests using inline SplitMix64 PRNG (zero external crate deps).

use daw_eq_dynamics::{
    measure_true_peak, Compressor, CompressorConfig, DetectionMode, EqBand, EqBandType,
    EqTopology, LookaheadLimiter, LookaheadLimiterConfig, LoudnessMeter, NoiseGate,
    NoiseGateConfig, ParametricEq, MAX_EQ_BANDS, SUBNORMAL_THRESHOLD,
};
use std::f64::consts::PI;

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
fn pbt_parametric_eq_all_bands_stable_and_hygienic() {
    let mut rng = SplitMix64::new(0xDA05_0001_0002_0003);
    let types = [
        EqBandType::Hpf,
        EqBandType::Lpf,
        EqBandType::Bandpass,
        EqBandType::Notch,
        EqBandType::Peaking,
        EqBandType::LowShelf,
        EqBandType::HighShelf,
    ];
    let topos = [EqTopology::ZdfSvf, EqTopology::BiquadDf2t];

    for _ in 0..80 {
        let sr = 8_000.0 + rng.unit() * 184_000.0;
        let ch = 1 + (rng.bounded(4) as usize);
        let n_bands = 1 + (rng.bounded(MAX_EQ_BANDS as u64) as usize);
        let mut bands = Vec::with_capacity(n_bands);
        for _ in 0..n_bands {
            bands.push(EqBand {
                enabled: true,
                band_type: types[rng.bounded(types.len() as u64) as usize],
                topology: topos[rng.bounded(2) as usize],
                freq_hz: 20.0 + rng.unit() * (0.48 * sr - 20.0),
                q: 0.2 + rng.unit() * 12.0,
                gain_db: -24.0 + rng.unit() * 48.0,
            });
        }
        let mut eq = ParametricEq::new(sr, ch, &bands).unwrap();
        for idx in 0..n_bands {
            let r = eq.band_max_pole_radius(idx).unwrap();
            assert!(r < 1.0, "unstable pole radius {r}");
        }

        let frames = 128;
        let mut bufs: Vec<Vec<f64>> = (0..ch)
            .map(|_| (0..frames).map(|_| rng.bipolar()).collect())
            .collect();
        let mut refs: Vec<&mut [f64]> = bufs.iter_mut().map(|v| v.as_mut_slice()).collect();
        eq.process_block(&mut refs).unwrap();
        for ch_buf in &bufs {
            for &s in ch_buf {
                assert_hygienic(s);
            }
        }
    }
}

#[test]
fn pbt_compressor_invariants_and_identity_bypass() {
    let mut rng = SplitMix64::new(0xDA05_1111_2222_3333);
    for _ in 0..80 {
        let sr = 16_000.0 + rng.unit() * 80_000.0;
        let ch = 1 + (rng.bounded(4) as usize);
        let mode = if rng.bounded(2) == 0 {
            DetectionMode::Peak
        } else {
            DetectionMode::Rms
        };
        let cfg = CompressorConfig {
            mode,
            threshold_db: -48.0 + rng.unit() * 48.0,
            ratio: 1.0 + rng.unit() * 30.0,
            knee_db: rng.unit() * 24.0,
            attack_ms: rng.unit() * 25.0,
            release_ms: 5.0 + rng.unit() * 150.0,
            makeup_db: -6.0 + rng.unit() * 12.0,
            lookahead_ms: rng.unit() * 10.0,
            rms_window_ms: 1.0 + rng.unit() * 30.0,
            link_channels: rng.bounded(2) == 0,
        };
        let mut comp = Compressor::new(sr, ch, cfg).unwrap();
        let frames = 256;
        let mut bufs: Vec<Vec<f64>> = (0..ch)
            .map(|_| (0..frames).map(|_| rng.bipolar() * 2.0).collect())
            .collect();
        let mut refs: Vec<&mut [f64]> = bufs.iter_mut().map(|v| v.as_mut_slice()).collect();
        let tel = comp.process_block(&mut refs, None).unwrap();
        assert!(tel.max_gain_reduction_db <= 0.0);
        for ch_buf in &bufs {
            for &s in ch_buf {
                assert_hygienic(s);
            }
        }
    }
}

#[test]
fn pbt_limiter_never_escapes_true_peak_ceiling() {
    let mut rng = SplitMix64::new(0xDA05_4444_5555_6666);
    for trial in 0..120 {
        let sr = 16_000.0 + rng.unit() * 80_000.0;
        let ch = 1 + (rng.bounded(4) as usize);
        let cfg = LookaheadLimiterConfig {
            ceiling_db: -24.0 + rng.unit() * 24.0,
            lookahead_ms: rng.unit() * 50.0,
            release_ms: 1.0 + rng.unit() * 100.0,
            link_channels: rng.bounded(2) == 0,
        };
        let mut lim = LookaheadLimiter::new(sr, ch, cfg).unwrap();
        let ceiling = lim.ceiling_linear();

        let frames = 256;
        let mut bufs: Vec<Vec<f64>> = (0..ch)
            .map(|_| {
                (0..frames)
                    .map(|i| {
                        // Mix harsh step bursts, dense inter-sample peaks, and sines.
                        if trial % 3 == 0 && (i % 4 < 2) {
                            3.0 * rng.unit()
                        } else {
                            2.5 * rng.bipolar()
                        }
                    })
                    .collect()
            })
            .collect();
        {
            let mut refs: Vec<&mut [f64]> = bufs.iter_mut().map(|v| v.as_mut_slice()).collect();
            lim.process_block(&mut refs).unwrap();
        }
        for ch_buf in &bufs {
            for &s in ch_buf {
                assert_hygienic(s);
                assert!(
                    s.abs() <= ceiling + 1.0e-12,
                    "sample peak {} > ceiling {}",
                    s.abs(),
                    ceiling
                );
            }
        }
        let slice_refs: Vec<&[f64]> = bufs.iter().map(|v| v.as_slice()).collect();
        let post_tp = measure_true_peak(&slice_refs).unwrap();
        assert!(
            post_tp <= ceiling + 1.0e-9,
            "trial {trial}: post true_peak {post_tp} > ceiling {ceiling}"
        );
    }
}

#[test]
fn pbt_noise_gate_never_amplifies_and_respects_floor() {
    let mut rng = SplitMix64::new(0xDA05_7777_8888_9999);
    for _ in 0..80 {
        let sr = 8_000.0 + rng.unit() * 88_000.0;
        let ch = 1 + (rng.bounded(4) as usize);
        let cfg = NoiseGateConfig {
            threshold_db: -60.0 + rng.unit() * 50.0,
            ratio: 1.0 + rng.unit() * 99.0,
            hysteresis_db: rng.unit() * 12.0,
            attack_ms: rng.unit() * 20.0,
            hold_ms: rng.unit() * 50.0,
            release_ms: rng.unit() * 100.0,
            floor_db: -100.0 + rng.unit() * 90.0,
            link_channels: rng.bounded(2) == 0,
        };
        let mut gate = NoiseGate::new(sr, ch, cfg).unwrap();
        let frames = 256;
        let input: Vec<Vec<f64>> = (0..ch)
            .map(|_| (0..frames).map(|_| rng.bipolar()).collect())
            .collect();
        let mut out = input.clone();
        let mut refs: Vec<&mut [f64]> = out.iter_mut().map(|v| v.as_mut_slice()).collect();
        let tel = gate.process_block(&mut refs).unwrap();
        assert!(tel.min_gain_db >= cfg.floor_db - 1e-9 && tel.min_gain_db <= 1e-9);
        for c in 0..ch {
            for f in 0..frames {
                assert_hygienic(out[c][f]);
                assert!(
                    out[c][f].abs() <= input[c][f].abs() + 1.0e-12,
                    "gate amplified sample"
                );
            }
        }
    }
}

#[test]
fn pbt_loudness_meter_chunk_invariant_and_true_peak_ge_sample_peak() {
    let mut rng = SplitMix64::new(0xDA05_AAAA_BBBB_CCCC);
    for _ in 0..24 {
        let sr = [44_100.0, 48_000.0, 96_000.0][rng.bounded(3) as usize];
        let total = (sr * 0.6) as usize; // >= 600 ms so gating blocks exist
        let freq = 200.0 + rng.unit() * 3_000.0;
        let amp = 0.05 + rng.unit() * 0.9;
        let left: Vec<f64> = (0..total)
            .map(|n| amp * (2.0 * PI * freq * (n as f64) / sr).sin())
            .collect();
        let right: Vec<f64> = (0..total)
            .map(|n| 0.8 * amp * (2.0 * PI * (freq * 1.1) * (n as f64) / sr).cos())
            .collect();

        let mut whole = LoudnessMeter::new(sr, 2).unwrap();
        let s_whole = whole.process_block(&[&left, &right]).unwrap();

        let mut chunked = LoudnessMeter::new(sr, 2).unwrap();
        let mut pos = 0;
        let mut s_chunked = chunked.snapshot().unwrap();
        while pos < total {
            let step = (1 + rng.bounded(512) as usize).min(total - pos);
            s_chunked = chunked
                .process_block(&[&left[pos..pos + step], &right[pos..pos + step]])
                .unwrap();
            pos += step;
        }

        assert!(s_whole.true_peak >= s_whole.sample_peak);
        assert!((s_whole.momentary_lufs - s_chunked.momentary_lufs).abs() < 1.0e-9);
        assert!((s_whole.short_term_lufs - s_chunked.short_term_lufs).abs() < 1.0e-9);
        assert!((s_whole.integrated_lufs - s_chunked.integrated_lufs).abs() < 1.0e-9);
        assert!((s_whole.rms_linear - s_chunked.rms_linear).abs() < 1.0e-12);
        assert!((s_whole.true_peak - s_chunked.true_peak).abs() < 1.0e-12);
    }
}
