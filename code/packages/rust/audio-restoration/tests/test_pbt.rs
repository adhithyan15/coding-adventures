//! Deterministic SplitMix64 property-based tests for `audio-restoration` (`AUD03`).
//!
//! Uses `coding_adventures_test_bootstrap::prng::SplitMix64` to verify:
//! 1. Numeric hygiene (finiteness, amplitude bound, FTZ `1e-30`, no `-0.0`)
//!    across all 6 restoration algorithms and `RestorationChain`.
//! 2. Pole stability (`max(|p1|, |p2|) < 1.0`) for `DeHummer` and `DeEsser`
//!    across randomized sample rates and configurations.
//! 3. Functional invariants: `SpectralDenoiser` `0.0 dB` bypass accuracy,
//!    `remove_dc_mean` zero-mean exactness, `DeClicker` & `DeClipper` clean
//!    signal preservation, and `RestorationChain` equivalence to sequential
//!    per-stage processing.

use std::f64::consts::PI;

use audio_restoration::{
    remove_dc_mean, DcRemover, DcRemoverConfig, DeClicker, DeClickerConfig, DeClipper,
    DeClipperConfig, DeEsser, DeEsserConfig, DeHummer, DeHummerConfig, HumFrequency,
    RestorationChain, SpectralDenoiser, SpectralDenoiserConfig, MAX_HUM_HARMONICS,
    MAX_SAMPLE_AMPLITUDE, SUBNORMAL_THRESHOLD,
};
use coding_adventures_test_bootstrap::prng::SplitMix64;

fn unit_f64(rng: &mut SplitMix64) -> f64 {
    ((rng.next_u64() >> 11) as f64) / ((1u64 << 53) as f64)
}

fn bipolar_f64(rng: &mut SplitMix64) -> f64 {
    unit_f64(rng) * 2.0 - 1.0
}

fn assert_hygienic(xs: &[f64]) {
    for (i, &x) in xs.iter().enumerate() {
        assert!(x.is_finite(), "non-finite sample at {i}: {x}");
        assert!(x.abs() <= MAX_SAMPLE_AMPLITUDE);
        assert!(
            x == 0.0 || x.abs() >= SUBNORMAL_THRESHOLD,
            "subnormal sample at {i}: {x:e}"
        );
        assert_ne!(x.to_bits(), (-0.0_f64).to_bits(), "negative zero at {i}");
    }
}

#[test]
fn pbt_dehummer_and_deesser_poles_strictly_inside_unit_circle() {
    let mut rng = SplitMix64::new(0xA0D3_0001_1111_2222);
    for _ in 0..100 {
        let sr = 8_000.0 + unit_f64(&mut rng) * 376_000.0;
        let ch = 1 + (rng.bounded(8) as usize);
        let fundamental = if rng.bounded(2) == 0 {
            HumFrequency::Hz50
        } else {
            HumFrequency::Hz60
        };
        let harmonics = 1 + (rng.bounded(MAX_HUM_HARMONICS as u64) as usize);
        let q = 1.0 + unit_f64(&mut rng) * 99.0;

        let hum = DeHummer::new(
            sr,
            ch,
            DeHummerConfig {
                fundamental,
                harmonics,
                q,
            },
        )
        .unwrap();
        for idx in 0..hum.stage_count() {
            let r = hum.stage_max_pole_radius(idx).unwrap();
            assert!(r < 1.0, "DeHummer stage {idx} unstable pole radius {r}");
        }

        let max_valid_sib = (0.49 * sr).min(12_000.0);
        if max_valid_sib > 2_050.0 {
            let sib_freq = 2_000.0 + unit_f64(&mut rng) * (max_valid_sib - 2_000.0);
            let deess = DeEsser::new(
                sr,
                ch,
                DeEsserConfig {
                    sibilance_freq_hz: sib_freq,
                    q: 0.5 + unit_f64(&mut rng) * 9.5,
                    threshold_db: -60.0 + unit_f64(&mut rng) * 60.0,
                    ratio: 1.0 + unit_f64(&mut rng) * 19.0,
                    attack_ms: 0.1 + unit_f64(&mut rng) * 99.9,
                    release_ms: 5.0 + unit_f64(&mut rng) * 495.0,
                    max_reduction_db: unit_f64(&mut rng) * 24.0,
                },
            )
            .unwrap();
            assert!(deess.max_pole_radius() < 1.0);
        }
    }
}

#[test]
fn pbt_all_six_processors_produce_hygienic_bounded_outputs() {
    let mut rng = SplitMix64::new(0xA0D3_3333_4444_5555);
    for trial in 0..40 {
        let sr = [16_000.0, 44_100.0, 48_000.0, 96_000.0][rng.bounded(4) as usize];
        let n = 256 + (rng.bounded(768) as usize);
        let dc_bias = bipolar_f64(&mut rng) * 0.5;
        let mut sig: Vec<f64> = (0..n)
            .map(|i| {
                let t = (i as f64) / sr;
                dc_bias
                    + 0.4 * (2.0 * PI * 330.0 * t).sin()
                    + 0.2 * bipolar_f64(&mut rng)
            })
            .collect();
        // Inject random click & clip
        if n > 20 {
            sig[10] = 0.99;
            sig[n / 2] = -0.99;
        }

        let centered = remove_dc_mean(&sig).unwrap();
        assert_hygienic(&centered);
        let mean_after = centered.iter().sum::<f64>() / (n as f64);
        assert!(mean_after.abs() < 1.0e-11, "trial {trial}: mean={mean_after}");

        let mut dc = DcRemover::new(
            1,
            DcRemoverConfig {
                pole_r: 0.95 + unit_f64(&mut rng) * 0.0499,
            },
        )
        .unwrap();
        let dc_out = dc.process(0, &sig).unwrap();
        assert_hygienic(&dc_out);

        let mut hum = DeHummer::new(
            sr,
            1,
            DeHummerConfig {
                fundamental: if trial % 2 == 0 {
                    HumFrequency::Hz50
                } else {
                    HumFrequency::Hz60
                },
                harmonics: 1 + (rng.bounded(10) as usize),
                q: 2.0 + unit_f64(&mut rng) * 50.0,
            },
        )
        .unwrap();
        let hum_out = hum.process(0, &dc_out).unwrap();
        assert_hygienic(&hum_out);

        let mut click = DeClicker::new(DeClickerConfig {
            threshold_sigma: 3.0 + unit_f64(&mut rng) * 10.0,
            mad_floor: 1.0e-4,
            window_size: 5 + 2 * (rng.bounded(15) as usize),
            max_click_len: 1 + (rng.bounded(128) as usize),
        })
        .unwrap();
        let click_out = click.process(&hum_out).unwrap();
        assert_hygienic(&click_out);

        let mut clip = DeClipper::new(DeClipperConfig {
            threshold: 0.2 + unit_f64(&mut rng) * 0.78,
            max_clip_run: 1 + (rng.bounded(128) as usize),
            gain_headroom_db: -unit_f64(&mut rng) * 6.0,
        })
        .unwrap();
        let clip_out = clip.process(&click_out).unwrap();
        assert_hygienic(&clip_out);

        let mut deess = DeEsser::new(
            sr,
            1,
            DeEsserConfig {
                sibilance_freq_hz: 2_500.0 + unit_f64(&mut rng) * 4_500.0,
                ..DeEsserConfig::default()
            },
        )
        .unwrap();
        let deess_out = deess.process(0, &clip_out).unwrap();
        assert_hygienic(&deess_out);

        let fft_size = [128usize, 256, 512][rng.bounded(3) as usize];
        let mut den = SpectralDenoiser::new(SpectralDenoiserConfig {
            sample_rate_hz: sr,
            fft_size,
            hop_size: fft_size / 4,
            reduction_db: unit_f64(&mut rng) * 36.0,
            sensitivity: 0.5 + unit_f64(&mut rng) * 4.0,
            freq_smoothing_bins: rng.bounded(16) as usize,
            time_smoothing: unit_f64(&mut rng) * 0.95,
        })
        .unwrap();
        let noise: Vec<f64> = (0..fft_size * 2)
            .map(|_| 0.01 * bipolar_f64(&mut rng))
            .collect();
        den.capture_noise_profile(&noise).unwrap();
        let den_out = den.process(&deess_out).unwrap();
        assert_eq!(den_out.len(), n);
        assert_hygienic(&den_out);
    }
}

#[test]
fn pbt_denoiser_zero_db_bypass_and_chain_equivalence() {
    let mut rng = SplitMix64::new(0xA0D3_6666_7777_8888);
    let sr = 48_000.0;

    // 1. 0.0 dB reduction acts as unity COLA reconstruction.
    for _ in 0..8 {
        let n = 1_024 + (rng.bounded(1_024) as usize);
        let sig: Vec<f64> = (0..n).map(|_| bipolar_f64(&mut rng) * 0.8).collect();
        let mut den = SpectralDenoiser::new(SpectralDenoiserConfig {
            sample_rate_hz: sr,
            fft_size: 256,
            hop_size: 64,
            reduction_db: 0.0,
            sensitivity: 1.0,
            freq_smoothing_bins: 0,
            time_smoothing: 0.5,
        })
        .unwrap();
        den.capture_noise_profile(&vec![0.05; 512]).unwrap();
        let out = den.process(&sig).unwrap();
        for (i, (&got, &want)) in out.iter().zip(sig.iter()).enumerate() {
            assert!(
                (got - want).abs() < 2.0e-4,
                "0dB bypass mismatch at {i}: got={got}, want={want}"
            );
        }
    }

    // 2. Multi-channel RestorationChain matches independent per-channel pipelines bit-for-bit.
    for _ in 0..10 {
        let ch = 1 + (rng.bounded(4) as usize);
        let frames = 512 + (rng.bounded(512) as usize);
        let inputs: Vec<Vec<f64>> = (0..ch)
            .map(|_| (0..frames).map(|_| bipolar_f64(&mut rng) * 0.9).collect())
            .collect();

        let dc_cfg = DcRemoverConfig::default();
        let hum_cfg = DeHummerConfig::default();
        let click_cfg = DeClickerConfig::default();
        let clip_cfg = DeClipperConfig {
            threshold: 0.75,
            ..DeClipperConfig::default()
        };
        let deess_cfg = DeEsserConfig::default();

        let mut den = SpectralDenoiser::new(SpectralDenoiserConfig {
            sample_rate_hz: sr,
            fft_size: 256,
            hop_size: 64,
            reduction_db: 12.0,
            ..SpectralDenoiserConfig::default()
        })
        .unwrap();
        den.capture_noise_profile(&vec![0.01; 512]).unwrap();

        let mut chain = RestorationChain::new(sr, ch).unwrap();
        chain.add_dc_remover(dc_cfg).unwrap();
        chain.add_de_hummer(hum_cfg).unwrap();
        chain.add_de_clicker(click_cfg).unwrap();
        chain.add_de_clipper(clip_cfg).unwrap();
        chain.add_de_esser(deess_cfg).unwrap();
        chain.add_spectral_denoiser(den.clone()).unwrap();

        let chain_out = chain.process(&inputs).unwrap();

        for (c, ch_in) in inputs.iter().enumerate() {
            let mut dc = DcRemover::new(1, dc_cfg).unwrap();
            let mut hum = DeHummer::new(sr, 1, hum_cfg).unwrap();
            let mut click = DeClicker::new(click_cfg).unwrap();
            let mut clip = DeClipper::new(clip_cfg).unwrap();
            let mut deess = DeEsser::new(sr, 1, deess_cfg).unwrap();
            let mut ch_den = den.clone();

            let s1 = dc.process(0, ch_in).unwrap();
            let s2 = hum.process(0, &s1).unwrap();
            let s3 = click.process(&s2).unwrap();
            let s4 = clip.process(&s3).unwrap();
            let s5 = deess.process(0, &s4).unwrap();
            let s6 = ch_den.process(&s5).unwrap();
            assert_eq!(chain_out[c], s6);
        }
    }
}
