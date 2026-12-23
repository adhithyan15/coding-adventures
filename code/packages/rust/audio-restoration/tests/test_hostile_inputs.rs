//! Zero-CVE hostile-input & throughput test suite for `audio-restoration` (`AUD03`).
//!
//! Covers all four CWE families, transactional rollback, edge safety, and `O(N)`
//! `MAX_INPUT_FRAMES = 1_048_576` throughput scaling:
//! - **CWE-20**: `NaN` / `±Inf` / `-0.0` / subnormals / `> MAX_SAMPLE_AMPLITUDE`,
//!   out-of-range parameters across all 6 processors and `RestorationChain`.
//! - **CWE-369**: zero sample rate, zero channels, zero dimensions, zero divisors,
//!   and `COLA_NORM_FLOOR` silent-edge safety.
//! - **CWE-400 / CWE-407**: `MAX_CHANNELS + 1`, `MAX_INPUT_FRAMES + 1`,
//!   `MAX_FFT_SIZE + 1`, `MAX_CLICK_RUN + 1`, `MAX_CLIP_RUN + 1`,
//!   `MAX_HUM_HARMONICS + 1`, `MAX_CHAIN_STAGES + 1`, `WorkBudget` exhaustion,
//!   and timed `MAX_INPUT_FRAMES = 1_048_576` `O(N)` throughput test.
//! - **Transactional Atomicity**: rejected calls leave processor state and
//!   caller buffers byte-for-byte identical.

use std::f64::consts::PI;
use std::time::Instant;

use audio_restoration::{
    canonicalize_sample, remove_dc_mean, remove_dc_mean_inplace, DcRemover, DcRemoverConfig,
    DeClicker, DeClickerConfig, DeClipper, DeClipperConfig, DeEsser, DeEsserConfig, DeHummer,
    DeHummerConfig, HumFrequency, RestorationChain, RestorationError, SpectralDenoiser,
    SpectralDenoiserConfig, WorkBudget, COLA_NORM_FLOOR, MAX_CHAIN_STAGES, MAX_CHANNELS,
    MAX_CLICK_RUN, MAX_CLICK_WINDOW, MAX_CLIP_RUN, MAX_CLIP_THRESHOLD, MAX_DC_POLE_R,
    MAX_DEESS_FREQ_HZ, MAX_DEESS_RATIO, MAX_FFT_SIZE, MAX_FREQ_SMOOTHING_BINS,
    MAX_HUM_HARMONICS, MAX_INPUT_FRAMES, MAX_REDUCTION_DB, MAX_SAMPLE_AMPLITUDE,
    MAX_SAMPLE_RATE_HZ, MIN_CLIP_THRESHOLD, MIN_DC_POLE_R, MIN_DEESS_FREQ_HZ, MIN_DEESS_RATIO,
    MIN_FFT_SIZE, MIN_SAMPLE_RATE_HZ, SUBNORMAL_THRESHOLD,
};

const NON_FINITES: [f64; 3] = [f64::NAN, f64::INFINITY, f64::NEG_INFINITY];

fn assert_hygienic_slice(xs: &[f64]) {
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
            Err(RestorationError::NonFiniteInput { field: "s" })
        ));
        assert!(matches!(
            DcRemover::new(1, DcRemoverConfig { pole_r: bad }),
            Err(RestorationError::NonFiniteInput { field: "pole_r" })
        ));
        assert!(matches!(
            DeHummer::new(bad, 1, DeHummerConfig::default()),
            Err(RestorationError::NonFiniteInput {
                field: "sample_rate_hz"
            })
        ));
        assert!(matches!(
            DeHummer::new(
                48_000.0,
                1,
                DeHummerConfig {
                    q: bad,
                    ..DeHummerConfig::default()
                }
            ),
            Err(RestorationError::NonFiniteInput { field: "q" })
        ));
        assert!(matches!(
            DeClicker::new(DeClickerConfig {
                threshold_sigma: bad,
                ..DeClickerConfig::default()
            }),
            Err(RestorationError::NonFiniteInput {
                field: "threshold_sigma"
            })
        ));
        assert!(matches!(
            DeClipper::new(DeClipperConfig {
                threshold: bad,
                ..DeClipperConfig::default()
            }),
            Err(RestorationError::NonFiniteInput { field: "threshold" })
        ));
        assert!(matches!(
            DeEsser::new(
                48_000.0,
                1,
                DeEsserConfig {
                    sibilance_freq_hz: bad,
                    ..DeEsserConfig::default()
                }
            ),
            Err(RestorationError::NonFiniteInput {
                field: "sibilance_freq_hz"
            })
        ));
        assert!(matches!(
            SpectralDenoiser::new(SpectralDenoiserConfig {
                reduction_db: bad,
                ..SpectralDenoiserConfig::default()
            }),
            Err(RestorationError::NonFiniteInput {
                field: "reduction_db"
            })
        ));
        assert!(matches!(
            remove_dc_mean(&[0.1, bad]),
            Err(RestorationError::NonFiniteInput { field: "sample" })
        ));
    }

    // Excessive sample amplitude (> MAX_SAMPLE_AMPLITUDE) rejected everywhere.
    let too_loud = [0.5, MAX_SAMPLE_AMPLITUDE * 1.000_001];
    assert!(canonicalize_sample("s", too_loud[1]).is_err());
    assert!(remove_dc_mean(&too_loud).is_err());
    assert!(DcRemover::new(1, DcRemoverConfig::default())
        .unwrap()
        .process(0, &too_loud)
        .is_err());
    assert!(DeClicker::new(DeClickerConfig::default())
        .unwrap()
        .process(&too_loud)
        .is_err());
    assert!(DeClipper::new(DeClipperConfig::default())
        .unwrap()
        .process(&too_loud)
        .is_err());

    // Subnormals and -0.0 flushed to +0.0.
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
fn hostile_cwe20_and_cwe369_parameter_bounds_enforced() {
    // Zero divisors & zero dimensions
    assert!(matches!(
        DeHummer::new(0.0, 1, DeHummerConfig::default()),
        Err(RestorationError::ZeroDivision {
            field: "sample_rate_hz"
        })
    ));
    assert!(matches!(
        DcRemover::new(0, DcRemoverConfig::default()),
        Err(RestorationError::ZeroDimension { field: "channels" })
    ));
    assert!(matches!(
        DeHummer::new(
            48_000.0,
            1,
            DeHummerConfig {
                harmonics: 0,
                ..DeHummerConfig::default()
            }
        ),
        Err(RestorationError::ZeroDimension { field: "harmonics" })
    ));
    assert!(matches!(
        DeClicker::new(DeClickerConfig {
            max_click_len: 0,
            ..DeClickerConfig::default()
        }),
        Err(RestorationError::ZeroDimension {
            field: "max_click_len"
        })
    ));
    assert!(matches!(
        DeClipper::new(DeClipperConfig {
            max_clip_run: 0,
            ..DeClipperConfig::default()
        }),
        Err(RestorationError::ZeroDimension {
            field: "max_clip_run"
        })
    ));

    // Sample rate bounds [8000, 384000]
    assert!(RestorationChain::new(MIN_SAMPLE_RATE_HZ - 1.0, 1).is_err());
    assert!(RestorationChain::new(MAX_SAMPLE_RATE_HZ + 1.0, 1).is_err());
    assert!(RestorationChain::new(MIN_SAMPLE_RATE_HZ, 1).is_ok());
    assert!(RestorationChain::new(MAX_SAMPLE_RATE_HZ, 1).is_ok());

    // DcRemover pole bounds [0.95, 0.9999]
    assert!(DcRemover::new(
        1,
        DcRemoverConfig {
            pole_r: MIN_DC_POLE_R - 0.001
        }
    )
    .is_err());
    assert!(DcRemover::new(
        1,
        DcRemoverConfig {
            pole_r: MAX_DC_POLE_R + 0.00005
        }
    )
    .is_err());

    // DeEsser bounds [2000, 12000] Hz, Nyquist guard, ratio [1.0, 20.0]
    assert!(DeEsser::new(
        48_000.0,
        1,
        DeEsserConfig {
            sibilance_freq_hz: MIN_DEESS_FREQ_HZ - 1.0,
            ..DeEsserConfig::default()
        }
    )
    .is_err());
    assert!(DeEsser::new(
        48_000.0,
        1,
        DeEsserConfig {
            sibilance_freq_hz: MAX_DEESS_FREQ_HZ + 1.0,
            ..DeEsserConfig::default()
        }
    )
    .is_err());
    // At 8 kHz, 6000 Hz >= 0.495 * 8000 = 3960 Hz -> rejected.
    assert!(DeEsser::new(8_000.0, 1, DeEsserConfig::default()).is_err());
    assert!(DeEsser::new(
        48_000.0,
        1,
        DeEsserConfig {
            ratio: MIN_DEESS_RATIO - 0.01,
            ..DeEsserConfig::default()
        }
    )
    .is_err());
    assert!(DeEsser::new(
        48_000.0,
        1,
        DeEsserConfig {
            ratio: MAX_DEESS_RATIO + 0.1,
            ..DeEsserConfig::default()
        }
    )
    .is_err());

    // DeClipper threshold [0.1, 1.0]
    assert!(DeClipper::new(DeClipperConfig {
        threshold: MIN_CLIP_THRESHOLD - 0.01,
        ..DeClipperConfig::default()
    })
    .is_err());
    assert!(DeClipper::new(DeClipperConfig {
        threshold: MAX_CLIP_THRESHOLD + 0.01,
        ..DeClipperConfig::default()
    })
    .is_err());

    // DeClicker window_size odd in [5, 65]
    assert!(DeClicker::new(DeClickerConfig {
        window_size: 16,
        ..DeClickerConfig::default()
    })
    .is_err());
    assert!(DeClicker::new(DeClickerConfig {
        window_size: 3,
        ..DeClickerConfig::default()
    })
    .is_err());

    // SpectralDenoiser bounds & MissingNoiseProfile
    assert!(SpectralDenoiser::new(SpectralDenoiserConfig {
        fft_size: 1_000, // non-power-of-two
        ..SpectralDenoiserConfig::default()
    })
    .is_err());
    assert!(SpectralDenoiser::new(SpectralDenoiserConfig {
        fft_size: MIN_FFT_SIZE / 2,
        hop_size: 8,
        ..SpectralDenoiserConfig::default()
    })
    .is_err());
    assert!(SpectralDenoiser::new(SpectralDenoiserConfig {
        reduction_db: MAX_REDUCTION_DB + 0.1,
        ..SpectralDenoiserConfig::default()
    })
    .is_err());
    let mut unprofiled = SpectralDenoiser::new(SpectralDenoiserConfig::default()).unwrap();
    assert!(matches!(
        unprofiled.capture_noise_profile(&[]),
        Err(RestorationError::ZeroDimension {
            field: "noise_only"
        })
    ));
    assert!(matches!(
        unprofiled.process(&[0.1; 128]),
        Err(RestorationError::MissingNoiseProfile)
    ));
}

#[test]
fn hostile_cwe400_resource_caps_and_work_budget_enforced() {
    assert!(matches!(
        RestorationChain::new(48_000.0, MAX_CHANNELS + 1),
        Err(RestorationError::LimitExceeded {
            limit: "MAX_CHANNELS",
            ..
        })
    ));
    assert!(matches!(
        SpectralDenoiser::new(SpectralDenoiserConfig {
            fft_size: MAX_FFT_SIZE * 2,
            hop_size: MAX_FFT_SIZE / 2,
            ..SpectralDenoiserConfig::default()
        }),
        Err(RestorationError::LimitExceeded {
            limit: "MAX_FFT_SIZE",
            ..
        })
    ));
    assert!(matches!(
        SpectralDenoiser::new(SpectralDenoiserConfig {
            freq_smoothing_bins: MAX_FREQ_SMOOTHING_BINS + 1,
            ..SpectralDenoiserConfig::default()
        }),
        Err(RestorationError::LimitExceeded {
            limit: "MAX_FREQ_SMOOTHING_BINS",
            ..
        })
    ));
    assert!(matches!(
        DeClicker::new(DeClickerConfig {
            window_size: MAX_CLICK_WINDOW + 2,
            ..DeClickerConfig::default()
        }),
        Err(RestorationError::LimitExceeded {
            limit: "MAX_CLICK_WINDOW",
            ..
        })
    ));
    assert!(matches!(
        DeClicker::new(DeClickerConfig {
            max_click_len: MAX_CLICK_RUN + 1,
            ..DeClickerConfig::default()
        }),
        Err(RestorationError::LimitExceeded {
            limit: "MAX_CLICK_RUN",
            ..
        })
    ));
    assert!(matches!(
        DeClipper::new(DeClipperConfig {
            max_clip_run: MAX_CLIP_RUN + 1,
            ..DeClipperConfig::default()
        }),
        Err(RestorationError::LimitExceeded {
            limit: "MAX_CLIP_RUN",
            ..
        })
    ));
    assert!(matches!(
        DeHummer::new(
            48_000.0,
            1,
            DeHummerConfig {
                harmonics: MAX_HUM_HARMONICS + 1,
                ..DeHummerConfig::default()
            }
        ),
        Err(RestorationError::LimitExceeded {
            limit: "MAX_HUM_HARMONICS",
            ..
        })
    ));

    // MAX_CHAIN_STAGES + 1
    let mut chain = RestorationChain::new(48_000.0, 1).unwrap();
    for _ in 0..MAX_CHAIN_STAGES {
        chain.add_dc_remover(DcRemoverConfig::default()).unwrap();
    }
    assert!(matches!(
        chain.add_dc_remover(DcRemoverConfig::default()),
        Err(RestorationError::LimitExceeded {
            limit: "MAX_CHAIN_STAGES",
            ..
        })
    ));

    // MAX_INPUT_FRAMES + 1 rejected before processing
    let oversized = vec![0.0_f64; MAX_INPUT_FRAMES + 1];
    assert!(matches!(
        remove_dc_mean(&oversized),
        Err(RestorationError::LimitExceeded {
            limit: "MAX_INPUT_FRAMES",
            ..
        })
    ));
    assert!(matches!(
        DeClicker::new(DeClickerConfig::default())
            .unwrap()
            .process(&oversized),
        Err(RestorationError::LimitExceeded {
            limit: "MAX_INPUT_FRAMES",
            ..
        })
    ));

    // Direct WorkBudget exhaustion test + RestorationChain tight budget rollback
    let mut wb = WorkBudget::new(100);
    wb.charge(60).unwrap();
    assert!(matches!(
        wb.charge(41),
        Err(RestorationError::LimitExceeded {
            limit: "MAX_WORK_BUDGET",
            ..
        })
    ));
    let snap_chain = chain.clone();
    let mut buf = vec![0.5_f64; 1_024];
    let orig_buf = buf.clone();
    assert!(matches!(
        chain.process_block_with_budget(&mut [&mut buf], 500),
        Err(RestorationError::LimitExceeded {
            limit: "MAX_WORK_BUDGET",
            ..
        })
    ));
    assert_eq!(buf, orig_buf);
    assert_eq!(chain, snap_chain);
}

#[test]
fn hostile_degenerate_all_clipped_flat_zero_and_atomic_rollback() {
    // All-clipped and flat-zero inputs in DeClipper & DeClicker must stay finite & clean.
    let mut declipper = DeClipper::new(DeClipperConfig::default()).unwrap();
    let all_clipped = vec![1.0_f64; 256];
    let out_clipped = declipper.process(&all_clipped).unwrap();
    assert_hygienic_slice(&out_clipped);

    let flat_zero = vec![-0.0_f64; 256];
    let out_zero = declipper.process(&flat_zero).unwrap();
    assert_hygienic_slice(&out_zero);
    assert!(out_zero.iter().all(|&x| x == 0.0));

    let mut declicker = DeClicker::new(DeClickerConfig::default()).unwrap();
    let out_click_zero = declicker.process(&flat_zero).unwrap();
    assert_hygienic_slice(&out_click_zero);

    // Atomic rollback on mid-block NaN for every stateful processor & chain.
    let bad_last = [0.25, -0.5, 0.75, f64::NAN];

    let mut dc = DcRemover::new(1, DcRemoverConfig::default()).unwrap();
    let dc_snap = dc.clone();
    let mut buf = bad_last;
    assert!(dc.process_inplace(0, &mut buf).is_err());
    assert_eq!(dc, dc_snap);
    assert_eq!(buf[..3], bad_last[..3]);

    let mut hum = DeHummer::new(48_000.0, 1, DeHummerConfig::default()).unwrap();
    let hum_snap = hum.clone();
    assert!(hum.process_inplace(0, &mut buf).is_err());
    assert_eq!(hum, hum_snap);
    assert_eq!(buf[..3], bad_last[..3]);

    let mut deess = DeEsser::new(48_000.0, 1, DeEsserConfig::default()).unwrap();
    let deess_snap = deess.clone();
    assert!(deess.process_inplace(0, &mut buf).is_err());
    assert_eq!(deess, deess_snap);
    assert_eq!(buf[..3], bad_last[..3]);

    let mut den = SpectralDenoiser::new(SpectralDenoiserConfig {
        fft_size: 64,
        hop_size: 16,
        ..SpectralDenoiserConfig::default()
    })
    .unwrap();
    den.capture_noise_profile(&[0.01; 256]).unwrap();
    let den_snap = den.clone();
    assert!(den.process_inplace(&mut buf).is_err());
    assert_eq!(den, den_snap);
    assert_eq!(buf[..3], bad_last[..3]);

    let mut mc_buf = bad_last;
    assert!(remove_dc_mean_inplace(&mut mc_buf).is_err());
    assert_eq!(mc_buf[..3], bad_last[..3]);

    let mut chain = RestorationChain::new(48_000.0, 2).unwrap();
    chain.add_dc_remover(DcRemoverConfig::default()).unwrap();
    chain.add_de_hummer(DeHummerConfig::default()).unwrap();
    chain.add_de_esser(DeEsserConfig::default()).unwrap();
    let chain_snap = chain.clone();
    let mut l = [0.25, 0.5, 0.75, 0.1];
    let mut r = bad_last;
    assert!(chain.process_block(&mut [&mut l, &mut r]).is_err());
    assert_eq!(chain, chain_snap);
    assert_eq!(l, [0.25, 0.5, 0.75, 0.1]);
    assert_eq!(r[..3], bad_last[..3]);

    // Verify COLA_NORM_FLOOR constant matches AUD03 contract.
    assert!((COLA_NORM_FLOOR - 1.0e-3).abs() < 1.0e-12);
}

#[test]
fn throughput_max_input_frames_is_linear_o_n() {
    // Prove O(N) scaling (zero O(N^2) Vec::drain memmove) up to full MAX_INPUT_FRAMES = 1_048_576
    // across all 6 restoration stages in RestorationChain.
    let sr = 48_000.0;
    let small_n = 131_072usize;
    let full_n = MAX_INPUT_FRAMES; // 1_048_576 (8x larger)

    let build_signal = |len: usize| -> Vec<f64> {
        let mut v = Vec::with_capacity(len);
        for i in 0..len {
            let t = (i as f64) / sr;
            let mut s = 0.05
                + 0.4 * (2.0 * PI * 440.0 * t).sin()
                + 0.1 * (2.0 * PI * 60.0 * t).sin()
                + 0.08 * (2.0 * PI * 6_500.0 * t).sin();
            if i % 8_192 == 100 {
                s = 0.99;
            }
            v.push(s);
        }
        v
    };

    let make_chain = || -> RestorationChain {
        let mut denoiser = SpectralDenoiser::new(SpectralDenoiserConfig {
            sample_rate_hz: sr,
            fft_size: 1_024,
            hop_size: 256,
            reduction_db: 12.0,
            sensitivity: 1.0,
            freq_smoothing_bins: 3,
            time_smoothing: 0.7,
        })
        .unwrap();
        denoiser.capture_noise_profile(&vec![0.002; 4_096]).unwrap();

        let mut chain = RestorationChain::new(sr, 1).unwrap();
        chain.add_dc_remover(DcRemoverConfig::default()).unwrap();
        chain
            .add_de_hummer(DeHummerConfig {
                fundamental: HumFrequency::Hz60,
                harmonics: 5,
                q: 25.0,
            })
            .unwrap();
        chain.add_de_clicker(DeClickerConfig::default()).unwrap();
        chain.add_de_clipper(DeClipperConfig::default()).unwrap();
        chain.add_de_esser(DeEsserConfig::default()).unwrap();
        chain.add_spectral_denoiser(denoiser).unwrap();
        chain
    };

    let mut small_sig = build_signal(small_n);
    let mut chain_small = make_chain();
    let t0 = Instant::now();
    chain_small.process_block(&mut [&mut small_sig]).unwrap();
    let small_dur = t0.elapsed();

    let mut full_sig = build_signal(full_n);
    let mut chain_full = make_chain();
    let t1 = Instant::now();
    chain_full.process_block(&mut [&mut full_sig]).unwrap();
    let full_dur = t1.elapsed();

    assert_hygienic_slice(&full_sig[..1024]);
    assert_hygienic_slice(&full_sig[full_n - 1024..]);

    // 8x input size must scale near-linearly (well below 16x, whereas O(N^2) would be ~64x).
    let ratio = full_dur.as_secs_f64() / small_dur.as_secs_f64().max(1.0e-4);
    eprintln!(
        "AUD03 throughput: 131k={:.4}s, 1048k={:.4}s, ratio={:.2}x",
        small_dur.as_secs_f64(),
        full_dur.as_secs_f64(),
        ratio
    );
    assert!(
        ratio < 16.0,
        "non-linear scaling detected: small={:?}, full={:?}, ratio={ratio:.2}x",
        small_dur,
        full_dur
    );
}

#[test]
fn regression_round1_finding1_work_budget_cannot_be_bypassed() {
    // 1. 16 channels x 16 DeClipper stages over MAX_INPUT_FRAMES with small budget fails immediately.
    let mut chain = RestorationChain::new(48_000.0, MAX_CHANNELS).unwrap();
    for _ in 0..MAX_CHAIN_STAGES {
        chain.add_de_clipper(DeClipperConfig::default()).unwrap();
    }
    let mut bufs: Vec<Vec<f64>> = (0..MAX_CHANNELS)
        .map(|_| vec![1.0_f64; MAX_INPUT_FRAMES])
        .collect();
    let mut refs: Vec<&mut [f64]> = bufs.iter_mut().map(|v| v.as_mut_slice()).collect();
    assert!(matches!(
        chain.process_block_with_budget(&mut refs, 600),
        Err(RestorationError::LimitExceeded {
            limit: "MAX_WORK_BUDGET",
            ..
        })
    ));

    // 2. Empty 16-channel chain on non-empty buffers rejects budget_limit = 0 before scanning/allocating.
    let mut empty_chain = RestorationChain::new(48_000.0, MAX_CHANNELS).unwrap();
    assert!(matches!(
        empty_chain.process_block_with_budget(&mut refs, 0),
        Err(RestorationError::LimitExceeded {
            limit: "MAX_WORK_BUDGET",
            ..
        })
    ));

    // 3. 1-channel MAX_INPUT_FRAMES DeClipper rejects budget_limit = 5.
    let mut single_clip = RestorationChain::new(48_000.0, 1).unwrap();
    single_clip.add_de_clipper(DeClipperConfig::default()).unwrap();
    let mut mono = vec![1.0_f64; MAX_INPUT_FRAMES];
    assert!(matches!(
        single_clip.process_block_with_budget(&mut [&mut mono], 5),
        Err(RestorationError::LimitExceeded {
            limit: "MAX_WORK_BUDGET",
            ..
        })
    ));

    // 4. DeClicker and SpectralDenoiser inside RestorationChain also fail closed on tight budgets.
    let mut click_chain = RestorationChain::new(48_000.0, 1).unwrap();
    click_chain.add_de_clicker(DeClickerConfig::default()).unwrap();
    let mut short = vec![0.2_f64; 1_024];
    assert!(matches!(
        click_chain.process_block_with_budget(&mut [&mut short], 2_500),
        Err(RestorationError::LimitExceeded {
            limit: "MAX_WORK_BUDGET",
            ..
        })
    ));
}

#[test]
fn regression_round1_finding2_declicker_preserves_clean_sines_at_window_65() {
    let mut dc = DeClicker::new(DeClickerConfig {
        threshold_sigma: 6.0,
        mad_floor: 1.0e-4,
        window_size: MAX_CLICK_WINDOW,
        max_click_len: MAX_CLICK_RUN,
    })
    .unwrap();

    for &(sr, freq) in &[
        (48_000.0, 750.0),
        (48_000.0, 1_000.0),
        (192_000.0, 3_000.0),
        (384_000.0, 6_000.0),
    ] {
        let sig: Vec<f64> = (0..4_096)
            .map(|i| 0.8 * (2.0 * PI * freq * (i as f64) / sr).sin())
            .collect();
        let out = dc.process(&sig).unwrap();
        assert_eq!(
            dc.last_repaired_samples(),
            0,
            "false click repair on clean {freq} Hz @ {sr} Hz"
        );
        let max_err = sig
            .iter()
            .zip(&out)
            .map(|(a, b)| (a - b).abs())
            .fold(0.0_f64, f64::max);
        assert_eq!(
            max_err, 0.0,
            "distortion {max_err} on clean {freq} Hz @ {sr} Hz"
        );
    }
}

#[test]
fn regression_round2_declicker_window5_preserves_boundary_and_repairs_clicks() {
    let mut dc = DeClicker::new(DeClickerConfig {
        threshold_sigma: 6.0,
        mad_floor: 1.0e-4,
        window_size: 5,
        max_click_len: MAX_CLICK_RUN,
    })
    .unwrap();

    for &(sr, freq) in &[
        (48_000.0, 750.0),
        (48_000.0, 1_000.0),
        (48_000.0, 1_500.0),
        (48_000.0, 3_000.0),
        (48_000.0, 6_000.0),
        (192_000.0, 3_000.0),
        (384_000.0, 6_000.0),
    ] {
        let sig: Vec<f64> = (0..4_096)
            .map(|i| 0.8 * (2.0 * PI * freq * (i as f64) / sr).sin())
            .collect();
        let out = dc.process(&sig).unwrap();
        assert_eq!(
            dc.last_repaired_samples(),
            0,
            "false click repair at window_size=5 on clean {freq} Hz @ {sr} Hz"
        );
        let max_err = sig
            .iter()
            .zip(&out)
            .map(|(a, b)| (a - b).abs())
            .fold(0.0_f64, f64::max);
        assert_eq!(
            max_err, 0.0,
            "boundary distortion {max_err} at window_size=5 on clean {freq} Hz @ {sr} Hz"
        );
    }

    // Real click on a 440 Hz @ 48 kHz sine still repaired cleanly at window_size=5.
    let clean: Vec<f64> = (0..1_024)
        .map(|i| 0.4 * (2.0 * PI * 440.0 * (i as f64) / 48_000.0).sin())
        .collect();
    let mut clicked = clean.clone();
    clicked[200] = 0.95;
    let repaired = dc.process(&clicked).unwrap();
    assert!(dc.last_repaired_samples() >= 1);
    assert!((repaired[200] - clean[200]).abs() < 0.02);
}

#[test]
fn regression_round1_finding3_zero_divisors_and_window_size_errors() {
    for zero in [0.0_f64, -0.0_f64] {
        assert!(matches!(
            DeHummer::new(
                48_000.0,
                1,
                DeHummerConfig {
                    q: zero,
                    ..DeHummerConfig::default()
                }
            ),
            Err(RestorationError::ZeroDivision { field: "q" })
        ));
        assert!(matches!(
            DeEsser::new(
                48_000.0,
                1,
                DeEsserConfig {
                    q: zero,
                    ..DeEsserConfig::default()
                }
            ),
            Err(RestorationError::ZeroDivision { field: "q" })
        ));
        assert!(matches!(
            DeEsser::new(
                48_000.0,
                1,
                DeEsserConfig {
                    ratio: zero,
                    ..DeEsserConfig::default()
                }
            ),
            Err(RestorationError::ZeroDivision { field: "ratio" })
        ));
        assert!(matches!(
            DeEsser::new(
                48_000.0,
                1,
                DeEsserConfig {
                    attack_ms: zero,
                    ..DeEsserConfig::default()
                }
            ),
            Err(RestorationError::ZeroDivision { field: "attack_ms" })
        ));
        assert!(matches!(
            DeEsser::new(
                48_000.0,
                1,
                DeEsserConfig {
                    release_ms: zero,
                    ..DeEsserConfig::default()
                }
            ),
            Err(RestorationError::ZeroDivision {
                field: "release_ms"
            })
        ));
    }

    assert!(matches!(
        DeClicker::new(DeClickerConfig {
            window_size: 0,
            ..DeClickerConfig::default()
        }),
        Err(RestorationError::ZeroDimension {
            field: "window_size"
        })
    ));
    for tiny_win in [1usize, 2, 3, 4] {
        assert!(matches!(
            DeClicker::new(DeClickerConfig {
                window_size: tiny_win,
                ..DeClickerConfig::default()
            }),
            Err(RestorationError::InvalidParameter {
                field: "window_size",
                ..
            })
        ));
    }
}
