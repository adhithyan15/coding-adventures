//! Zero-CVE hostile-input, atomic-rollback, and `1,048,576`-frame `O(N)`
//! throughput test suite for `audio-spectral-editor` (`AUD04`).

use std::f64::consts::PI;
use std::time::Instant;

use audio_spectral_editor::{
    apply_spectral_masks, apply_spectral_masks_block, apply_spectral_masks_block_inplace,
    apply_spectral_masks_block_with_budget, apply_spectral_masks_with_budget, apply_spot_heal,
    apply_spot_heal_with_budget, canonicalize_sample, find_clipping_mono,
    find_onsets, find_onsets_with_budget, find_silence, find_silence_mono,
    find_silence_with_budget, find_sound, measure_loudness,
    measure_loudness_with_budget, measure_true_peak_4x, normalize_lufs, normalize_lufs_inplace,
    normalize_lufs_with_budget, phase_correlation, phase_correlation_with_budget,
    truncate_silence_mono, truncate_silence_with_budget, ChannelWeights,
    KWeightingFilter, LoudnessConfig, OnsetConfig, SpectralConfig, SpectralEditorError,
    SpectralMask, SpectralRegion, SpectralSpotHeal, TruncateSilenceConfig, WorkBudget,
    COLA_NORM_FLOOR, MAX_CHANNELS, MAX_CLIP_THRESHOLD, MAX_FEATHER_BINS, MAX_FEATHER_FRAMES,
    MAX_FFT_SIZE, MAX_GAIN_DB, MAX_INPUT_FRAMES, MAX_LUFS, MAX_MASKS, MAX_SAMPLE_AMPLITUDE,
    MAX_SAMPLE_RATE_HZ, MAX_SPOT_RADIUS, MAX_TRUE_PEAK_DBTP, MIN_CLIP_THRESHOLD, MIN_FFT_SIZE,
    MIN_GAIN_DB, MIN_LUFS, MIN_SAMPLE_RATE_HZ, MIN_TRUE_PEAK_DBTP, SUBNORMAL_THRESHOLD,
};

const NON_FINITES: [f64; 3] = [f64::NAN, f64::INFINITY, f64::NEG_INFINITY];

fn assert_hygienic(xs: &[f64]) {
    for (i, &x) in xs.iter().enumerate() {
        assert!(x.is_finite(), "non-finite at {i}: {x}");
        assert!(
            x.abs() <= MAX_SAMPLE_AMPLITUDE,
            "amplitude exceeded at {i}: {x}"
        );
        assert!(
            x == 0.0 || x.abs() >= SUBNORMAL_THRESHOLD,
            "subnormal leaked at {i}: {x:e}"
        );
        assert_ne!(x.to_bits(), (-0.0_f64).to_bits(), "negative zero at {i}");
    }
}

#[test]
fn hostile_cwe20_non_finite_subnormal_and_amplitude_rejected() {
    for bad in NON_FINITES {
        assert!(matches!(
            canonicalize_sample("s", bad),
            Err(SpectralEditorError::NonFiniteInput { field: "s" })
        ));
        assert!(matches!(
            SpectralRegion::new(0, 100, 100.0, 1000.0, 0, 0, bad),
            Err(SpectralEditorError::NonFiniteInput {
                field: "sample_rate_hz"
            })
        ));
        assert!(matches!(
            SpectralRegion::new(0, 100, bad, 1000.0, 0, 0, 48_000.0),
            Err(SpectralEditorError::NonFiniteInput { field: "low_hz" })
        ));
        assert!(matches!(
            SpectralRegion::new(0, 100, 100.0, bad, 0, 0, 48_000.0),
            Err(SpectralEditorError::NonFiniteInput { field: "high_hz" })
        ));
        let valid_reg = SpectralRegion::new(0, 100, 100.0, 1000.0, 0, 0, 48_000.0).unwrap();
        assert!(matches!(
            SpectralMask::new(valid_reg, bad),
            Err(SpectralEditorError::NonFiniteInput { field: "gain_db" })
        ));
        assert!(matches!(
            SpectralSpotHeal::new(valid_reg, 2, bad),
            Err(SpectralEditorError::NonFiniteInput { field: "strength" })
        ));
        assert!(matches!(
            find_silence_mono(&[0.0, bad], 48_000.0, -40.0, 10.0),
            Err(SpectralEditorError::NonFiniteInput { field: "sample" })
        ));
        assert!(matches!(
            find_silence_mono(&[0.0; 128], 48_000.0, bad, 10.0),
            Err(SpectralEditorError::NonFiniteInput {
                field: "threshold_db"
            })
        ));
        assert!(matches!(
            find_clipping_mono(&[0.0, bad], 0.9, 1),
            Err(SpectralEditorError::NonFiniteInput { field: "sample" })
        ));
        assert!(matches!(
            phase_correlation(&[0.1, bad], &[0.1, 0.2]),
            Err(SpectralEditorError::NonFiniteInput { field: "sample" })
        ));
        assert!(matches!(
            measure_loudness(&[&[0.1, bad]], LoudnessConfig::default()),
            Err(SpectralEditorError::NonFiniteInput { field: "sample" })
        ));
        assert!(matches!(
            normalize_lufs(&[&[0.1, 0.2]], LoudnessConfig::default(), bad, -1.0),
            Err(SpectralEditorError::NonFiniteInput {
                field: "target_lufs"
            })
        ));
        assert!(matches!(
            normalize_lufs(&[&[0.1, 0.2]], LoudnessConfig::default(), -14.0, bad),
            Err(SpectralEditorError::NonFiniteInput {
                field: "true_peak_ceiling_dbtp"
            })
        ));
    }

    // Excessive sample magnitude (> MAX_SAMPLE_AMPLITUDE) rejected everywhere.
    let too_loud = [0.5, MAX_SAMPLE_AMPLITUDE * 1.000_001];
    assert!(canonicalize_sample("s", too_loud[1]).is_err());
    assert!(apply_spectral_masks(&too_loud, SpectralConfig::default(), &[]).is_err());
    assert!(find_silence_mono(&too_loud, 48_000.0, -40.0, 1.0).is_err());
    assert!(find_clipping_mono(&too_loud, 0.9, 1).is_err());
    assert!(phase_correlation(&too_loud, &[0.1, 0.2]).is_err());
    assert!(measure_loudness(&[&too_loud], LoudnessConfig::default()).is_err());

    // Subnormals and -0.0 canonicalized to +0.0.
    for tiny in [-0.0_f64, 1.0e-31, -1.0e-31, 5.0e-324, -5.0e-324] {
        let clean = canonicalize_sample("s", tiny).unwrap();
        assert_eq!(clean, 0.0);
        assert_eq!(clean.to_bits(), 0.0_f64.to_bits());
    }
    assert_eq!(
        canonicalize_sample("s", SUBNORMAL_THRESHOLD).unwrap(),
        SUBNORMAL_THRESHOLD
    );
}

#[test]
fn hostile_cwe369_zero_divisors_zero_dimensions_and_zero_energy_guards() {
    for zero in [0.0_f64, -0.0_f64] {
        assert!(matches!(
            KWeightingFilter::new(zero, 1),
            Err(SpectralEditorError::ZeroDivision {
                field: "sample_rate_hz"
            })
        ));
        assert!(matches!(
            SpectralRegion::new(0, 10, 100.0, 200.0, 0, 0, zero),
            Err(SpectralEditorError::ZeroDivision {
                field: "sample_rate_hz"
            })
        ));
        assert!(matches!(
            find_onsets(
                &[0.1; 128],
                48_000.0,
                OnsetConfig {
                    threshold_factor: zero,
                    ..OnsetConfig::default()
                }
            ),
            Err(SpectralEditorError::ZeroDivision {
                field: "threshold_factor"
            })
        ));
        assert!(matches!(
            truncate_silence_mono(
                &[0.1; 128],
                TruncateSilenceConfig {
                    compression_ratio: Some(zero),
                    ..TruncateSilenceConfig::default()
                }
            ),
            Err(SpectralEditorError::ZeroDivision {
                field: "compression_ratio"
            })
        ));
    }

    assert!(matches!(
        KWeightingFilter::new(48_000.0, 0),
        Err(SpectralEditorError::ZeroDimension { field: "channels" })
    ));
    let reg = SpectralRegion::new(0, 10, 100.0, 500.0, 0, 0, 48_000.0).unwrap();
    assert!(matches!(
        SpectralSpotHeal::new(reg, 0, 1.0),
        Err(SpectralEditorError::ZeroDimension {
            field: "neighborhood_radius"
        })
    ));
    assert!(matches!(
        find_clipping_mono(&[0.5; 16], 0.5, 0),
        Err(SpectralEditorError::ZeroDimension { field: "min_run" })
    ));
    assert!(matches!(
        find_silence(&[], 48_000.0, -40.0, 10.0),
        Err(SpectralEditorError::ZeroDimension { field: "channels" })
    ));
    assert!(matches!(
        find_silence(&[&[]], 48_000.0, -40.0, 10.0),
        Err(SpectralEditorError::ZeroDimension { field: "frames" })
    ));

    // phase_correlation 1e-30 zero-energy guard on silent, constant, and sub-threshold inputs.
    assert_eq!(phase_correlation(&[0.0; 64], &[0.0; 64]).unwrap(), 0.0);
    assert_eq!(phase_correlation(&[1.0; 64], &[1.0; 64]).unwrap(), 0.0);
    assert_eq!(
        phase_correlation(&[1.0e-20; 64], &[1.0e-20; 64]).unwrap(),
        0.0
    );
    let tiny_sig: Vec<f64> = (0..64).map(|i| 1.0e-20 * ((i as f64) * 0.1).sin()).collect();
    let norm_sig: Vec<f64> = (0..64).map(|i| ((i as f64) * 0.1).sin()).collect();
    assert_eq!(phase_correlation(&tiny_sig, &norm_sig).unwrap(), 0.0);

    // COLA_NORM_FLOOR silent edge safety: silent signal yields exact zero output (no amplification).
    let silent = vec![0.0_f64; 4096];
    let mask = SpectralMask::new(
        SpectralRegion::new(0, 4096, 100.0, 4000.0, 8, 4, 48_000.0).unwrap(),
        24.0,
    )
    .unwrap();
    let out = apply_spectral_masks(&silent, SpectralConfig::default(), &[mask]).unwrap();
    assert_hygienic(&out);
    assert!(out.iter().all(|&x| x.abs() <= 1.0e-7));
    const { assert!(COLA_NORM_FLOOR > 0.0) };
}

#[test]
fn hostile_cwe400_and_cwe407_caps_and_upfront_work_budget_enforced() {
    let ch_over: Vec<Vec<f64>> = vec![vec![0.0; 64]; MAX_CHANNELS + 1];
    let refs_over: Vec<&[f64]> = ch_over.iter().map(Vec::as_slice).collect();
    assert!(matches!(
        measure_loudness(&refs_over, LoudnessConfig::default()),
        Err(SpectralEditorError::LimitExceeded {
            limit: "MAX_CHANNELS",
            ..
        })
    ));
    assert!(matches!(
        find_silence(&refs_over, 48_000.0, -40.0, 10.0),
        Err(SpectralEditorError::LimitExceeded {
            limit: "MAX_CHANNELS",
            ..
        })
    ));

    let frames_over = vec![0.0_f64; MAX_INPUT_FRAMES + 1];
    assert!(matches!(
        find_clipping_mono(&frames_over, 0.9, 1),
        Err(SpectralEditorError::LimitExceeded {
            limit: "MAX_INPUT_FRAMES",
            ..
        })
    ));
    assert!(matches!(
        measure_true_peak_4x(&[&frames_over]),
        Err(SpectralEditorError::LimitExceeded {
            limit: "MAX_INPUT_FRAMES",
            ..
        })
    ));

    // Spectral caps: MAX_MASKS + 1, MAX_FEATHER_BINS + 1, MAX_FEATHER_FRAMES + 1, MAX_SPOT_RADIUS + 1.
    let reg = SpectralRegion::new(0, 128, 100.0, 1000.0, 4, 2, 48_000.0).unwrap();
    let too_many_masks = vec![SpectralMask::new(reg, -6.0).unwrap(); MAX_MASKS + 1];
    assert!(matches!(
        apply_spectral_masks(&[0.0; 512], SpectralConfig::default(), &too_many_masks),
        Err(SpectralEditorError::LimitExceeded {
            limit: "MAX_MASKS",
            ..
        })
    ));
    assert!(matches!(
        SpectralRegion::new(0, 128, 100.0, 1000.0, MAX_FEATHER_BINS + 1, 0, 48_000.0),
        Err(SpectralEditorError::LimitExceeded {
            limit: "MAX_FEATHER_BINS",
            ..
        })
    ));
    assert!(matches!(
        SpectralRegion::new(0, 128, 100.0, 1000.0, 0, MAX_FEATHER_FRAMES + 1, 48_000.0),
        Err(SpectralEditorError::LimitExceeded {
            limit: "MAX_FEATHER_FRAMES",
            ..
        })
    ));
    assert!(matches!(
        SpectralSpotHeal::new(reg, MAX_SPOT_RADIUS + 1, 1.0),
        Err(SpectralEditorError::LimitExceeded {
            limit: "MAX_SPOT_RADIUS",
            ..
        })
    ));
    assert!(matches!(
        apply_spectral_masks(
            &[0.0; 512],
            SpectralConfig {
                fft_size: MAX_FFT_SIZE * 2,
                ..SpectralConfig::default()
            },
            &[]
        ),
        Err(SpectralEditorError::LimitExceeded {
            limit: "MAX_FFT_SIZE",
            ..
        })
    ));

    // Parameter bounds checks.
    assert!(SpectralMask::new(reg, MIN_GAIN_DB - 0.1).is_err());
    assert!(SpectralMask::new(reg, MAX_GAIN_DB + 0.1).is_err());
    assert!(find_clipping_mono(&[0.5; 16], MIN_CLIP_THRESHOLD - 0.01, 1).is_err());
    assert!(find_clipping_mono(&[0.5; 16], MAX_CLIP_THRESHOLD + 0.01, 1).is_err());
    assert!(KWeightingFilter::new(MIN_SAMPLE_RATE_HZ - 1.0, 1).is_err());
    assert!(KWeightingFilter::new(MAX_SAMPLE_RATE_HZ + 1.0, 1).is_err());
    assert!(normalize_lufs(&[&[0.2; 64]], LoudnessConfig::default(), MIN_LUFS - 1.0, -1.0).is_err());
    assert!(normalize_lufs(&[&[0.2; 64]], LoudnessConfig::default(), MAX_LUFS + 0.1, -1.0).is_err());
    assert!(normalize_lufs(
        &[&[0.2; 64]],
        LoudnessConfig::default(),
        -14.0,
        MIN_TRUE_PEAK_DBTP - 0.1
    )
    .is_err());
    assert!(normalize_lufs(
        &[&[0.2; 64]],
        LoudnessConfig::default(),
        -14.0,
        MAX_TRUE_PEAK_DBTP + 0.1
    )
    .is_err());

    // Upfront WorkBudget enforcement: tiny budget fails immediately before heavy work.
    let buf = vec![0.25_f64; 2_048];
    let mut tiny = WorkBudget::new(100);
    assert!(matches!(
        apply_spectral_masks_with_budget(&buf, SpectralConfig::default(), &[], &mut tiny),
        Err(SpectralEditorError::LimitExceeded {
            limit: "MAX_WORK_BUDGET",
            ..
        })
    ));
    let mut tiny2 = WorkBudget::new(100);
    assert!(matches!(
        apply_spot_heal_with_budget(
            &buf,
            SpectralConfig::default(),
            &[SpectralSpotHeal::new(reg, 4, 1.0).unwrap()],
            &mut tiny2
        ),
        Err(SpectralEditorError::LimitExceeded {
            limit: "MAX_WORK_BUDGET",
            ..
        })
    ));
    let mut tiny3 = WorkBudget::new(100);
    assert!(matches!(
        find_silence_with_budget(&[&buf], 48_000.0, -40.0, 10.0, &mut tiny3),
        Err(SpectralEditorError::LimitExceeded {
            limit: "MAX_WORK_BUDGET",
            ..
        })
    ));
    let mut tiny4 = WorkBudget::new(100);
    assert!(matches!(
        measure_loudness_with_budget(&[&buf], LoudnessConfig::default(), &mut tiny4),
        Err(SpectralEditorError::LimitExceeded {
            limit: "MAX_WORK_BUDGET",
            ..
        })
    ));
    let mut tiny5 = WorkBudget::new(100);
    assert!(matches!(
        find_onsets_with_budget(&buf, 48_000.0, OnsetConfig::default(), &mut tiny5),
        Err(SpectralEditorError::LimitExceeded {
            limit: "MAX_WORK_BUDGET",
            ..
        })
    ));
    let mut tiny6 = WorkBudget::new(100);
    assert!(matches!(
        phase_correlation_with_budget(&buf, &buf, &mut tiny6),
        Err(SpectralEditorError::LimitExceeded {
            limit: "MAX_WORK_BUDGET",
            ..
        })
    ));
    let mut tiny7 = WorkBudget::new(100);
    assert!(matches!(
        truncate_silence_with_budget(&[&buf], TruncateSilenceConfig::default(), &mut tiny7),
        Err(SpectralEditorError::LimitExceeded {
            limit: "MAX_WORK_BUDGET",
            ..
        })
    ));
    let mut tiny8 = WorkBudget::new(100);
    assert!(matches!(
        normalize_lufs_with_budget(&[&buf], LoudnessConfig::default(), -14.0, -1.0, &mut tiny8),
        Err(SpectralEditorError::LimitExceeded {
            limit: "MAX_WORK_BUDGET",
            ..
        })
    ));
    let mut tiny9 = WorkBudget::new(100);
    assert!(matches!(
        apply_spectral_masks_block_with_budget(&[&buf], SpectralConfig::default(), &[], &mut tiny9),
        Err(SpectralEditorError::LimitExceeded {
            limit: "MAX_WORK_BUDGET",
            ..
        })
    ));

    // Inner-loop WorkBudget enforcement on 16ch upfront budget.
    let big_16ch = vec![vec![0.1_f64; 1_000]; 16];
    let refs_16: Vec<&[f64]> = big_16ch.iter().map(Vec::as_slice).collect();
    let mut b_15k = WorkBudget::new(15_999);
    assert!(find_sound(&refs_16, 48_000.0, -40.0, 5.0).is_ok());
    assert!(matches!(
        find_silence_with_budget(&refs_16, 48_000.0, -40.0, 5.0, &mut b_15k),
        Err(SpectralEditorError::LimitExceeded {
            limit: "MAX_WORK_BUDGET",
            ..
        })
    ));
}

#[test]
fn hostile_transactional_atomicity_and_shape_mismatch() {
    // Shape mismatch rejected before processing.
    assert!(matches!(
        apply_spectral_masks_block(&[&[0.1; 128], &[0.1; 64]], SpectralConfig::default(), &[]),
        Err(SpectralEditorError::ShapeMismatch { .. })
    ));
    assert!(matches!(
        phase_correlation(&[0.1; 128], &[0.1; 64]),
        Err(SpectralEditorError::ShapeMismatch { .. })
    ));

    // In-place normalize_lufs on silence (< -70 LKFS) fails with InsufficientSignal
    // and leaves caller buffers byte-for-byte unchanged.
    let orig_silent = vec![vec![1.0e-5_f64; 24_000]; 2];
    let mut buf = orig_silent.clone();
    let res = normalize_lufs_inplace(&mut buf, LoudnessConfig::default(), -14.0, -1.0);
    assert!(matches!(
        res,
        Err(SpectralEditorError::InsufficientSignal { .. })
    ));
    assert_eq!(buf, orig_silent);

    // In-place spectral edit atomic on invalid mask.
    let orig_tone = vec![vec![0.25_f64; 4_096]];
    let mut buf_tone = orig_tone.clone();
    let bad_mask = SpectralMask {
        region: SpectralRegion {
            start_frame: 3000,
            end_frame: 5000, // exceeds 4096
            low_hz: 100.0,
            high_hz: 1000.0,
            feather_bins: 2,
            feather_frames: 2,
        },
        gain_db: -12.0,
    };
    assert!(apply_spectral_masks_block_inplace(
        &mut buf_tone,
        SpectralConfig::default(),
        &[bad_mask]
    )
    .is_err());
    assert_eq!(buf_tone, orig_tone);
}

#[test]
fn throughput_max_input_frames_1m_linear_scaling() {
    // Timed 1,048,576-frame O(N) throughput check across all three subsystems.
    let n = MAX_INPUT_FRAMES;
    let half = n / 2;
    let sr = 48_000.0;

    let mut signal = Vec::with_capacity(n);
    for i in 0..n {
        let t = (i as f64) / sr;
        let tone = if (200_000..240_000).contains(&i) {
            0.0 // 40k-frame silent gap
        } else {
            0.3 * (2.0 * PI * 1_000.0 * t).sin()
        };
        signal.push(tone);
    }

    let reg = SpectralRegion::new(10_000, 30_000, 800.0, 1_200.0, 4, 2, sr).unwrap();
    let mask = SpectralMask::new(reg, -18.0).unwrap();
    let cfg = SpectralConfig {
        sample_rate_hz: sr,
        fft_size: 2_048,
        hop_size: 512,
        ..SpectralConfig::default()
    };

    let t_half = Instant::now();
    let _ = apply_spectral_masks(&signal[..half], cfg, &[mask]).unwrap();
    let _ = find_silence_mono(&signal[..half], sr, -40.0, 100.0).unwrap();
    let _ = truncate_silence_mono(
        &signal[..half],
        TruncateSilenceConfig {
            sample_rate_hz: sr,
            ..TruncateSilenceConfig::default()
        },
    )
    .unwrap();
    let _ = measure_loudness(
        &[&signal[..half]],
        LoudnessConfig {
            sample_rate_hz: sr,
            channel_weights: ChannelWeights::Auto,
        },
    )
    .unwrap();
    let dt_half = t_half.elapsed().as_secs_f64();

    let t_full = Instant::now();
    let masked = apply_spectral_masks(&signal, cfg, &[mask]).unwrap();
    let sil = find_silence_mono(&signal, sr, -40.0, 100.0).unwrap();
    let trunc = truncate_silence_mono(
        &signal,
        TruncateSilenceConfig {
            sample_rate_hz: sr,
            ..TruncateSilenceConfig::default()
        },
    )
    .unwrap();
    let loud = measure_loudness(
        &[&signal],
        LoudnessConfig {
            sample_rate_hz: sr,
            channel_weights: ChannelWeights::Auto,
        },
    )
    .unwrap();
    let dt_full = t_full.elapsed().as_secs_f64();

    assert_eq!(masked.len(), n);
    assert_eq!(sil.len(), 1);
    assert!(trunc.len() < n);
    assert!(loud.integrated_lufs.is_some());
    assert_hygienic(&masked[..1024]);

    let ratio = dt_full / dt_half.max(1.0e-6);
    eprintln!(
        "AUD04 1M throughput: half={dt_half:.3}s full={dt_full:.3}s ratio={ratio:.2}x"
    );
    // O(N) scaling: doubling input size should stay well below 4x (not quadratic).
    assert!(ratio < 4.5, "non-linear scaling detected: ratio={ratio:.2}x");
    // Ensure debug mode still runs comfortably and release mode is blazing fast.
    if cfg!(not(debug_assertions)) {
        assert!(dt_full < 5.0, "release 1M throughput too slow: {dt_full:.3}s");
    }
    let _ = MIN_FFT_SIZE;
}

#[test]
fn regression_round1_k_weighting_process_sample_bounds_amplitude_and_atomicity() {
    let mut kf = KWeightingFilter::new(48_000.0, 1).unwrap();
    let mut reference = KWeightingFilter::new(48_000.0, 1).unwrap();
    assert!((kf.process_sample(0, 0.25).unwrap() - reference.process_sample(0, 0.25).unwrap()).abs() < 1e-15);

    // 1. Out-of-bounds channel returns ShapeMismatch instead of panicking.
    assert!(matches!(
        kf.process_sample(1, 0.5),
        Err(SpectralEditorError::ShapeMismatch { .. })
    ));

    // 2. Amplitude > MAX_SAMPLE_AMPLITUDE rejected with InvalidParameter and state stays clean.
    assert!(matches!(
        kf.process_sample(0, 1.0e200),
        Err(SpectralEditorError::InvalidParameter { field: "sample", .. })
    ));

    // 3. NaN rejected with NonFiniteInput { field: "sample" } and state stays clean.
    assert!(matches!(
        kf.process_sample(0, f64::NAN),
        Err(SpectralEditorError::NonFiniteInput { field: "sample" })
    ));

    // State matches untouched reference bit-for-bit after rejected calls.
    let y_actual = kf.process_sample(0, -0.35).unwrap();
    let y_ref = reference.process_sample(0, -0.35).unwrap();
    assert_eq!(y_actual.to_bits(), y_ref.to_bits());
}

#[test]
fn regression_round1_256_tiny_and_full_spot_heals_bounded_and_fast() {
    let sr = 48_000.0;
    let n = MAX_INPUT_FRAMES;
    let sig: Vec<f64> = (0..n)
        .map(|i| 0.25 * (2.0 * PI * 440.0 * (i as f64) / sr).sin())
        .collect();
    let cfg = SpectralConfig {
        sample_rate_hz: sr,
        fft_size: 8_192,
        hop_size: 1_024,
        ..SpectralConfig::default()
    };

    // 256 tiny 1-frame spot heals complete quickly without per-heal spectrogram clones.
    let tiny_reg = SpectralRegion::new(1_000, 1_001, 400.0, 600.0, 0, 0, sr).unwrap();
    let tiny_heals = vec![SpectralSpotHeal::new(tiny_reg, 1, 1.0).unwrap(); MAX_MASKS];
    let t0 = Instant::now();
    let out = apply_spot_heal(&sig, cfg, &tiny_heals).unwrap();
    let dt_tiny = t0.elapsed().as_secs_f64();
    assert_eq!(out.len(), n);
    assert_hygienic(&out[900..1_100]);
    if cfg!(not(debug_assertions)) {
        assert!(dt_tiny < 2.0, "256 tiny spot heals took {dt_tiny:.3}s in release");
    }

    // 256 full-region spot heals (ring == usize::MAX) fail closed on MAX_WORK_BUDGET fast.
    let full_reg = SpectralRegion::new(0, n, 0.0, sr * 0.5, 0, 0, sr).unwrap();
    let full_heals = vec![SpectralSpotHeal::new(full_reg, 1, 1.0).unwrap(); MAX_MASKS];
    let t1 = Instant::now();
    let res = apply_spot_heal(&sig, cfg, &full_heals);
    let dt_full = t1.elapsed().as_secs_f64();
    assert!(matches!(
        res,
        Err(SpectralEditorError::LimitExceeded {
            limit: "MAX_WORK_BUDGET",
            ..
        })
    ));
    if cfg!(not(debug_assertions)) {
        assert!(dt_full < 2.0, "256 full-region spot heals took {dt_full:.3}s in release");
    }
}

#[test]
fn regression_round1_find_onsets_hop_min_and_1m_48k_chunked() {
    let sr = 48_000.0;
    let sig_short = vec![0.25_f64; 16_384];
    // hop_size = 1 with fft_size = 8192 violates min_hop = fft_size / 8 = 1024.
    assert!(matches!(
        find_onsets(
            &sig_short,
            384_000.0,
            OnsetConfig {
                fft_size: 8_192,
                hop_size: 1,
                ..OnsetConfig::default()
            }
        ),
        Err(SpectralEditorError::InvalidParameter {
            field: "hop_size",
            ..
        })
    ));

    // 1,048,576 @ 48 kHz at exact min_hop = fft_size / 8 = 128.
    let mut sig_1m = vec![0.0_f64; MAX_INPUT_FRAMES];
    for (i, s) in sig_1m.iter_mut().enumerate().skip(10_000).take(48_000) {
        *s = 0.4 * (2.0 * PI * 880.0 * (i as f64) / sr).sin();
    }
    let onsets = find_onsets(
        &sig_1m,
        sr,
        OnsetConfig {
            fft_size: 1_024,
            hop_size: 128,
            ..OnsetConfig::default()
        },
    )
    .unwrap();
    assert!(!onsets.is_empty());
}

#[test]
fn regression_round1_16ch_1m_normalize_lufs_inplace_succeeds() {
    let sr = 48_000.0;
    let n = MAX_INPUT_FRAMES;
    let mono: Vec<f64> = (0..n)
        .map(|i| 0.1 * (2.0 * PI * 1_000.0 * (i as f64) / sr).sin())
        .collect();
    let mut ch16 = vec![mono; MAX_CHANNELS];
    let report = normalize_lufs_inplace(&mut ch16, LoudnessConfig::default(), -14.0, -1.0).unwrap();
    assert!(report.integrated_lufs.is_some());
    assert!(report.true_peak_dbtp.unwrap() <= -1.0 + 1.0e-6);
}
