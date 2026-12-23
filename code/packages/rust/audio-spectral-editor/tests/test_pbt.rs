//! Deterministic SplitMix64 property-based tests for `audio-spectral-editor` (`AUD04`).

use std::f64::consts::PI;

use audio_spectral_editor::{
    apply_spectral_masks, apply_spot_heal, find_clipping_mono, find_silence_mono,
    find_sound_mono, measure_loudness, normalize_lufs, phase_correlation, truncate_silence_mono,
    ChannelWeights, KWeightingFilter, LoudnessConfig, SpectralConfig, SpectralMask,
    SpectralRegion, SpectralSpotHeal, TruncateSilenceConfig, MAX_OUTPUT_FRAMES,
    MAX_SAMPLE_AMPLITUDE, SUBNORMAL_THRESHOLD,
};
use coding_adventures_test_bootstrap::prng::SplitMix64;

fn unit_f64(rng: &mut SplitMix64) -> f64 {
    ((rng.next_u64() >> 11) as f64) / ((1u64 << 53) as f64)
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
fn pbt_k_weighting_poles_strictly_inside_unit_circle_across_rates() {
    let mut rng = SplitMix64::new(0xA0D4_0001_2222_3333);
    for _ in 0..200 {
        let sr = 8_000.0 + unit_f64(&mut rng) * 376_000.0;
        let ch = 1 + (rng.bounded(16) as usize);
        let kf = KWeightingFilter::new(sr, ch).unwrap();
        assert!(
            kf.stage1_coeffs().max_pole_radius < 1.0,
            "Stage 1 unstable at sr={sr}"
        );
        assert!(
            kf.stage2_coeffs().max_pole_radius < 1.0,
            "Stage 2 unstable at sr={sr}"
        );
    }
    // Also test exact 48 kHz Table 1 branch.
    let kf48 = KWeightingFilter::new(48_000.0, 6).unwrap();
    assert!(kf48.stage1_coeffs().max_pole_radius < 1.0);
    assert!(kf48.stage2_coeffs().max_pole_radius < 1.0);
}

#[test]
fn pbt_phase_correlation_bounded_and_symmetric() {
    let mut rng = SplitMix64::new(0xA0D4_1111_4444_5555);
    for _ in 0..100 {
        let n = 32 + (rng.bounded(512) as usize);
        let mut l = Vec::with_capacity(n);
        let mut r = Vec::with_capacity(n);
        for _ in 0..n {
            l.push((unit_f64(&mut rng) * 2.0 - 1.0) * 0.9);
            r.push((unit_f64(&mut rng) * 2.0 - 1.0) * 0.9);
        }
        let c_lr = phase_correlation(&l, &r).unwrap();
        let c_rl = phase_correlation(&r, &l).unwrap();
        assert!(c_lr.is_finite() && (-1.0..=1.0).contains(&c_lr));
        assert!((c_lr - c_rl).abs() < 1.0e-12);

        let inv_l: Vec<f64> = l.iter().map(|&x| -x).collect();
        let c_inv = phase_correlation(&l, &inv_l).unwrap();
        assert!(c_inv <= -0.999_999, "expected -1.0 for inverted signal, got {c_inv}");
    }
}

#[test]
fn pbt_spectral_edit_finders_truncate_and_loudness_hygienic_invariants() {
    let mut rng = SplitMix64::new(0xA0D4_7777_8888_9999);
    for trial in 0..30 {
        let sr = [16_000.0, 44_100.0, 48_000.0, 96_000.0][rng.bounded(4) as usize];
        let n = 4_096 + (rng.bounded(4_096) as usize);
        let amp = 0.05 + unit_f64(&mut rng) * 0.6;
        let freq = 200.0 + unit_f64(&mut rng) * 2_000.0;

        let mut sig = Vec::with_capacity(n);
        for i in 0..n {
            let gap = i >= n / 3 && i < n / 3 + (sr * 0.05) as usize;
            if gap {
                sig.push(0.0);
            } else {
                sig.push(amp * (2.0 * PI * freq * (i as f64) / sr).sin());
            }
        }

        let cfg = SpectralConfig {
            sample_rate_hz: sr,
            fft_size: 512,
            hop_size: 128,
            ..SpectralConfig::default()
        };
        let reg = SpectralRegion::new(
            0,
            n / 2,
            100.0,
            (sr * 0.4).min(4_000.0),
            (rng.bounded(8)) as usize,
            (rng.bounded(4)) as usize,
            sr,
        )
        .unwrap();

        // 0.0 dB mask is near-identity roundtrip.
        let unity = apply_spectral_masks(&sig, cfg, &[SpectralMask::new(reg, 0.0).unwrap()]).unwrap();
        assert_eq!(unity.len(), n);
        assert_hygienic(&unity);
        let max_err = sig
            .iter()
            .zip(unity.iter())
            .map(|(a, b)| (a - b).abs())
            .fold(0.0_f64, f64::max);
        assert!(
            max_err < 1.0e-4,
            "trial {trial}: 0 dB mask roundtrip error {max_err}"
        );

        let healed = apply_spot_heal(
            &sig,
            cfg,
            &[SpectralSpotHeal::new(reg, 1 + (rng.bounded(4) as usize), 0.75).unwrap()],
        )
        .unwrap();
        assert_eq!(healed.len(), n);
        assert_hygienic(&healed);

        let sil = find_silence_mono(&sig, sr, -40.0, 20.0).unwrap();
        let snd = find_sound_mono(&sig, sr, -40.0, 10.0).unwrap();
        assert!(!sil.is_empty());
        assert!(!snd.is_empty());
        let clips = find_clipping_mono(&sig, 0.5, 1).unwrap();
        for c in &clips {
            assert!(c.start_frame < c.end_frame && c.end_frame <= n);
        }

        let trunc = truncate_silence_mono(
            &sig,
            TruncateSilenceConfig {
                sample_rate_hz: sr,
                threshold_db: -40.0,
                min_silence_ms: 20.0,
                max_retained_silence_ms: 5.0,
                compression_ratio: None,
                crossfade_ms: 2.0,
            },
        )
        .unwrap();
        assert!(trunc.len() <= MAX_OUTPUT_FRAMES && trunc.len() <= n);
        assert_hygienic(&trunc);

        let ceiling_dbtp = -1.5;
        let norm = normalize_lufs(
            &[&sig],
            LoudnessConfig {
                sample_rate_hz: sr,
                channel_weights: ChannelWeights::Auto,
            },
            -14.0,
            ceiling_dbtp,
        )
        .unwrap();
        assert_hygienic(&norm[0]);
        let post = measure_loudness(
            &[&norm[0]],
            LoudnessConfig {
                sample_rate_hz: sr,
                channel_weights: ChannelWeights::Auto,
            },
        )
        .unwrap();
        if let Some(tp_db) = post.true_peak_dbtp {
            assert!(
                tp_db <= ceiling_dbtp + 1.0e-6,
                "trial {trial}: true peak {tp_db} exceeded ceiling {ceiling_dbtp}"
            );
        }
    }
}
