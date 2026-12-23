//! Hostile input tests proving CWE-20, CWE-190, CWE-369, CWE-400, CWE-674,
//! CWE-681 resilience, upfront/inner-loop WorkBudget enforcement, and atomic
//! error rollback in `audio-mastering-fx` (`AUD05`).

use audio_mastering_fx::{
    decode_mid_side, encode_mid_side, AutoDuck, AutoDuckConfig, BandCompressorConfig,
    ConvolutionConfig, ConvolutionReverb, GraphicEq, MasteringError, MatchEq, MidSideImager,
    MidSideImagerConfig, MultibandCompressor, MultibandConfig, SpectralProfile, WorkBudget,
    MAX_CHANNELS, MAX_INPUT_FRAMES, MAX_IR_SAMPLES, MAX_PARTITIONS, MAX_SAMPLE_AMPLITUDE,
    MAX_SAMPLE_RATE_HZ, MAX_WORK_BUDGET, MIN_SAMPLE_RATE_HZ, NUM_GRAPHIC_BANDS,
    SUBNORMAL_THRESHOLD,
};
use daw_mixer::AudioBlock;

const NON_FINITES: [f64; 3] = [f64::NAN, f64::INFINITY, f64::NEG_INFINITY];

#[test]
fn hostile_cwe_20_non_finite_rejected_everywhere() {
    for bad in NON_FINITES {
        assert!(matches!(
            MultibandCompressor::new(bad, 2, MultibandConfig::default()),
            Err(MasteringError::NonFiniteInput {
                field: "sample_rate_hz"
            })
        ));
        assert!(matches!(
            MultibandCompressor::new(
                48_000.0,
                2,
                MultibandConfig {
                    crossover_hz: [120.0, bad, 6_000.0],
                    ..MultibandConfig::default()
                }
            ),
            Err(MasteringError::NonFiniteInput {
                field: "crossover_hz"
            })
        ));
        let mut bad_band = MultibandConfig::default();
        bad_band.bands[2].ratio = bad;
        assert!(matches!(
            MultibandCompressor::new(48_000.0, 2, bad_band),
            Err(MasteringError::NonFiniteInput { field: "ratio" })
        ));

        assert!(matches!(
            GraphicEq::with_gains_and_q(48_000.0, 2, &[bad; NUM_GRAPHIC_BANDS], 4.3),
            Err(MasteringError::NonFiniteInput { field: "gain_db" })
        ));
        assert!(matches!(
            GraphicEq::with_gains_and_q(48_000.0, 2, &[0.0; NUM_GRAPHIC_BANDS], bad),
            Err(MasteringError::NonFiniteInput { field: "q" })
        ));

        assert!(matches!(
            MidSideImager::new(
                48_000.0,
                MidSideImagerConfig {
                    width: bad,
                    mono_below_hz: None
                }
            ),
            Err(MasteringError::NonFiniteInput { field: "width" })
        ));
        assert!(matches!(
            MidSideImager::new(
                48_000.0,
                MidSideImagerConfig {
                    width: 1.0,
                    mono_below_hz: Some(bad)
                }
            ),
            Err(MasteringError::NonFiniteInput {
                field: "mono_below_hz"
            })
        ));
        assert!(encode_mid_side(bad, 0.0).is_err());
        assert!(decode_mid_side(0.0, bad).is_err());

        assert!(matches!(
            AutoDuck::new(
                48_000.0,
                2,
                AutoDuckConfig {
                    duck_db: bad,
                    ..AutoDuckConfig::default()
                }
            ),
            Err(MasteringError::NonFiniteInput { field: "duck_db" })
        ));

        assert!(matches!(
            ConvolutionReverb::new(
                48_000.0,
                1,
                &[&[bad, 0.0]],
                ConvolutionConfig::default()
            ),
            Err(MasteringError::NonFiniteInput { field: "sample" })
        ));
        assert!(matches!(
            ConvolutionReverb::new(
                48_000.0,
                1,
                &[&[1.0]],
                ConvolutionConfig {
                    wet_dry: bad,
                    ..ConvolutionConfig::default()
                }
            ),
            Err(MasteringError::NonFiniteInput { field: "wet_dry" })
        ));

        let mut prof = SpectralProfile::default();
        prof.band_db[10] = bad;
        assert!(matches!(
            MatchEq::compute_match_curve(&prof, &SpectralProfile::default(), 1, 1.0),
            Err(MasteringError::NonFiniteInput {
                field: "source.band_db"
            })
        ));
    }
}

#[test]
fn hostile_cwe_369_zero_divisors_and_zero_dimensions_rejected() {
    for zero in [0.0, -0.0] {
        assert!(matches!(
            MultibandCompressor::new(zero, 2, MultibandConfig::default()),
            Err(MasteringError::ZeroDivision {
                field: "sample_rate_hz"
            })
        ));
        let mut cfg = MultibandConfig::default();
        cfg.bands[0].ratio = zero;
        assert!(matches!(
            MultibandCompressor::new(48_000.0, 2, cfg),
            Err(MasteringError::ZeroDivision { field: "ratio" })
        ));
        let mut cfg_atk = MultibandConfig::default();
        cfg_atk.bands[1].attack_ms = zero;
        assert!(matches!(
            MultibandCompressor::new(48_000.0, 2, cfg_atk),
            Err(MasteringError::ZeroDivision { field: "attack_ms" })
        ));
        let mut cfg_rel = MultibandConfig::default();
        cfg_rel.bands[3].release_ms = zero;
        assert!(matches!(
            MultibandCompressor::new(48_000.0, 2, cfg_rel),
            Err(MasteringError::ZeroDivision { field: "release_ms" })
        ));
        let cfg_lim = MultibandConfig {
            limiter_release_ms: zero,
            ..MultibandConfig::default()
        };
        assert!(matches!(
            MultibandCompressor::new(48_000.0, 2, cfg_lim),
            Err(MasteringError::ZeroDivision {
                field: "limiter_release_ms"
            })
        ));

        assert!(matches!(
            GraphicEq::with_gains_and_q(48_000.0, 2, &[0.0; NUM_GRAPHIC_BANDS], zero),
            Err(MasteringError::ZeroDivision { field: "q" })
        ));

        assert!(matches!(
            AutoDuck::new(
                48_000.0,
                2,
                AutoDuckConfig {
                    attack_ms: zero,
                    ..AutoDuckConfig::default()
                }
            ),
            Err(MasteringError::ZeroDivision { field: "attack_ms" })
        ));
        assert!(matches!(
            AutoDuck::new(
                48_000.0,
                2,
                AutoDuckConfig {
                    release_ms: zero,
                    ..AutoDuckConfig::default()
                }
            ),
            Err(MasteringError::ZeroDivision {
                field: "release_ms"
            })
        ));
    }

    assert!(matches!(
        MultibandCompressor::new(48_000.0, 0, MultibandConfig::default()),
        Err(MasteringError::ZeroDimension { field: "channels" })
    ));
    assert!(matches!(
        GraphicEq::new(48_000.0, 0),
        Err(MasteringError::ZeroDimension { field: "channels" })
    ));
    assert!(matches!(
        AutoDuck::new(48_000.0, 0, AutoDuckConfig::default()),
        Err(MasteringError::ZeroDimension { field: "channels" })
    ));
    assert!(matches!(
        ConvolutionReverb::new(48_000.0, 1, &[], ConvolutionConfig::default()),
        Err(MasteringError::ZeroDimension {
            field: "impulse_response"
        })
    ));
    assert!(matches!(
        ConvolutionReverb::new(48_000.0, 1, &[&[]], ConvolutionConfig::default()),
        Err(MasteringError::ZeroDimension { field: "ir_len" })
    ));
}

#[test]
fn hostile_cwe_400_limits_and_work_budget_fail_closed() {
    assert!(matches!(
        MultibandCompressor::new(48_000.0, MAX_CHANNELS + 1, MultibandConfig::default()),
        Err(MasteringError::LimitExceeded {
            limit: "MAX_CHANNELS",
            ..
        })
    ));
    assert!(matches!(
        GraphicEq::new(48_000.0, MAX_CHANNELS + 1),
        Err(MasteringError::LimitExceeded {
            limit: "MAX_CHANNELS",
            ..
        })
    ));
    assert!(matches!(
        MultibandCompressor::new(MIN_SAMPLE_RATE_HZ - 1.0, 2, MultibandConfig::default()),
        Err(MasteringError::OutOfRange {
            field: "sample_rate_hz",
            ..
        })
    ));
    assert!(matches!(
        MultibandCompressor::new(MAX_SAMPLE_RATE_HZ + 1.0, 2, MultibandConfig::default()),
        Err(MasteringError::OutOfRange {
            field: "sample_rate_hz",
            ..
        })
    ));

    // Oversized input block (> MAX_INPUT_FRAMES).
    let mut mb = MultibandCompressor::new(48_000.0, 1, MultibandConfig::default()).unwrap();
    let mut oversized = vec![0.0_f64; MAX_INPUT_FRAMES + 1];
    assert!(matches!(
        mb.process_block(&mut [&mut oversized]),
        Err(MasteringError::LimitExceeded {
            limit: "MAX_INPUT_FRAMES",
            ..
        })
    ));

    // Oversized sample amplitude (> MAX_SAMPLE_AMPLITUDE).
    let mut hot = vec![MAX_SAMPLE_AMPLITUDE + 1.0; 16];
    assert!(matches!(
        mb.process_block(&mut [&mut hot]),
        Err(MasteringError::OutOfRange {
            field: "sample",
            ..
        })
    ));

    // Oversized IR (> MAX_IR_SAMPLES) and oversized partition count (> MAX_PARTITIONS).
    let oversized_ir = vec![0.0_f64; MAX_IR_SAMPLES + 1];
    assert!(matches!(
        ConvolutionReverb::new(
            48_000.0,
            1,
            &[&oversized_ir],
            ConvolutionConfig {
                block_size: 4_096,
                ..ConvolutionConfig::default()
            }
        ),
        Err(MasteringError::LimitExceeded {
            limit: "MAX_IR_SAMPLES",
            ..
        })
    ));
    let too_many_parts_ir = vec![0.1_f64; (MAX_PARTITIONS + 1) * 64];
    assert!(matches!(
        ConvolutionReverb::new(
            48_000.0,
            1,
            &[&too_many_parts_ir],
            ConvolutionConfig {
                block_size: 64,
                ..ConvolutionConfig::default()
            }
        ),
        Err(MasteringError::LimitExceeded {
            limit: "MAX_PARTITIONS",
            ..
        })
    ));

    // Upfront MAX_WORK_BUDGET exhaustion: 16 channels * 1_048_576 frames * 31 EQ bands > 268_435_456.
    let mut geq16 = GraphicEq::new(48_000.0, MAX_CHANNELS).unwrap();
    let mut chs: Vec<Vec<f64>> = (0..MAX_CHANNELS)
        .map(|_| vec![0.0_f64; MAX_INPUT_FRAMES])
        .collect();
    let mut refs: Vec<&mut [f64]> = chs.iter_mut().map(|v| v.as_mut_slice()).collect();
    assert!(matches!(
        geq16.process_block(&mut refs),
        Err(MasteringError::WorkBudgetExceeded {
            limit: MAX_WORK_BUDGET,
            ..
        })
    ));

    // Explicit tight WorkBudget rejection on inner loop.
    let mut tight = WorkBudget::new(100);
    let mut b0 = vec![0.1_f64; 64];
    let mut b1 = vec![0.1_f64; 64];
    assert!(matches!(
        mb.process_block_with_budget(&mut [&mut b0], &mut tight),
        Err(MasteringError::WorkBudgetExceeded { .. })
    ));
    assert_eq!(tight.remaining(), 100);
    let mut eq2 = GraphicEq::new(48_000.0, 2).unwrap();
    let mut tight2 = WorkBudget::new(100);
    assert!(matches!(
        eq2.process_block_with_budget(&mut [&mut b0, &mut b1], &mut tight2),
        Err(MasteringError::WorkBudgetExceeded { .. })
    ));
}

#[test]
fn hostile_domain_bounds_and_shape_mismatches_rejected() {
    // Non-ascending or out-of-range crossovers.
    assert!(MultibandCompressor::new(
        48_000.0,
        2,
        MultibandConfig {
            crossover_hz: [500.0, 500.0, 2_000.0],
            ..MultibandConfig::default()
        }
    )
    .is_err());
    assert!(MultibandCompressor::new(
        48_000.0,
        2,
        MultibandConfig {
            crossover_hz: [19.9, 500.0, 2_000.0],
            ..MultibandConfig::default()
        }
    )
    .is_err());
    assert!(MultibandCompressor::new(
        48_000.0,
        2,
        MultibandConfig {
            crossover_hz: [100.0, 500.0, 0.46 * 48_000.0],
            ..MultibandConfig::default()
        }
    )
    .is_err());

    // Ratio > 20.0 or < 1.0 rejected.
    let mut bad_ratio = MultibandConfig::default();
    bad_ratio.bands[0] = BandCompressorConfig {
        ratio: 20.5,
        ..BandCompressorConfig::default()
    };
    assert!(MultibandCompressor::new(48_000.0, 2, bad_ratio).is_err());
    bad_ratio.bands[0].ratio = 0.5;
    assert!(MultibandCompressor::new(48_000.0, 2, bad_ratio).is_err());

    // Graphic EQ gain > 18.0 or < -18.0 rejected.
    let mut g_over = [0.0; NUM_GRAPHIC_BANDS];
    g_over[5] = 18.1;
    assert!(GraphicEq::with_gains_and_q(48_000.0, 2, &g_over, 4.3).is_err());
    g_over[5] = -18.1;
    assert!(GraphicEq::with_gains_and_q(48_000.0, 2, &g_over, 4.3).is_err());

    // MidSideImager width outside [0.0, 2.0] and non-stereo block rejected.
    assert!(MidSideImager::new(
        48_000.0,
        MidSideImagerConfig {
            width: 2.01,
            mono_below_hz: None
        }
    )
    .is_err());
    let mut ms = MidSideImager::new(48_000.0, MidSideImagerConfig::default()).unwrap();
    let mut mono = vec![0.1; 16];
    assert!(matches!(
        ms.process_block(&mut [&mut mono]),
        Err(MasteringError::ShapeMismatch { .. })
    ));

    // AutoDuck duck_db > 48.0 and mismatched sidechain length rejected.
    assert!(AutoDuck::new(
        48_000.0,
        2,
        AutoDuckConfig {
            duck_db: 48.1,
            ..AutoDuckConfig::default()
        }
    )
    .is_err());
    let mut duck = AutoDuck::new(48_000.0, 2, AutoDuckConfig::default()).unwrap();
    let mut t0 = vec![0.2; 32];
    let mut t1 = vec![0.2; 32];
    let sc_bad = vec![0.5; 16];
    assert!(matches!(
        duck.process_block(&mut [&mut t0, &mut t1], &[&sc_bad]),
        Err(MasteringError::ShapeMismatch { .. })
    ));

    // Convolver block_size non-pow2 or outside [64, 4096], wet_dry > 1.0.
    assert!(ConvolutionReverb::new(
        48_000.0,
        1,
        &[&[1.0]],
        ConvolutionConfig {
            block_size: 100,
            ..ConvolutionConfig::default()
        }
    )
    .is_err());
    assert!(ConvolutionReverb::new(
        48_000.0,
        1,
        &[&[1.0]],
        ConvolutionConfig {
            block_size: 32,
            ..ConvolutionConfig::default()
        }
    )
    .is_err());
    assert!(ConvolutionReverb::new(
        48_000.0,
        1,
        &[&[1.0]],
        ConvolutionConfig {
            block_size: 8_192,
            ..ConvolutionConfig::default()
        }
    )
    .is_err());
    assert!(ConvolutionReverb::new(
        48_000.0,
        1,
        &[&[1.0]],
        ConvolutionConfig {
            wet_dry: 1.01,
            ..ConvolutionConfig::default()
        }
    )
    .is_err());
}

#[test]
fn hostile_ftz_canonicalization_and_atomic_error_rollback() {
    let tiny = SUBNORMAL_THRESHOLD * 0.1;
    let neg_zero = -0.0_f64;

    // 1. Multiband FTZ + rollback.
    let mut mb = MultibandCompressor::new(48_000.0, 2, MultibandConfig::default()).unwrap();
    let mut mb_clean = mb.clone();
    let mut l_tiny = vec![tiny, neg_zero, 1.0e-310, tiny];
    let mut r_tiny = vec![-tiny, neg_zero, -1.0e-310, tiny];
    mb_clean
        .process_block(&mut [&mut l_tiny, &mut r_tiny])
        .unwrap();
    for &s in l_tiny.iter().chain(r_tiny.iter()) {
        assert_eq!(s.to_bits(), 0.0_f64.to_bits());
    }

    let snapshot_mb = mb.clone();
    let mut l_bad = vec![0.25; 64];
    let mut r_bad = vec![0.25; 64];
    r_bad[63] = f64::NAN;
    let orig_l = l_bad.clone();
    assert!(mb.process_block(&mut [&mut l_bad, &mut r_bad]).is_err());
    assert_eq!(mb, snapshot_mb);
    assert_eq!(l_bad, orig_l);
    assert!(r_bad[63].is_nan());

    // 2. GraphicEq FTZ + rollback.
    let mut geq = GraphicEq::new(48_000.0, 2).unwrap();
    geq.set_band_gain_db(17, 6.0).unwrap();
    let snapshot_geq = geq.clone();
    assert!(geq.set_band_gain_db(18, 99.0).is_err());
    assert_eq!(geq, snapshot_geq);
    assert!(geq.process_block(&mut [&mut l_bad, &mut r_bad]).is_err());
    assert_eq!(geq, snapshot_geq);
    assert_eq!(l_bad, orig_l);

    // 3. MidSideImager FTZ + rollback.
    let mut ms = MidSideImager::new(
        48_000.0,
        MidSideImagerConfig {
            width: 1.5,
            mono_below_hz: Some(120.0),
        },
    )
    .unwrap();
    let snapshot_ms = ms.clone();
    assert!(ms.process_block(&mut [&mut l_bad, &mut r_bad]).is_err());
    assert_eq!(ms, snapshot_ms);
    assert_eq!(l_bad, orig_l);

    // 4. AutoDuck FTZ + rollback.
    let mut duck = AutoDuck::new(48_000.0, 2, AutoDuckConfig::default()).unwrap();
    let snapshot_duck = duck.clone();
    let sc_ok = vec![0.5; 64];
    assert!(duck
        .process_block(&mut [&mut l_bad, &mut r_bad], &[&sc_ok])
        .is_err());
    assert_eq!(duck, snapshot_duck);
    assert_eq!(l_bad, orig_l);

    // 5. ConvolutionReverb FTZ + rollback.
    let mut conv = ConvolutionReverb::new(
        48_000.0,
        2,
        &[&[0.5, -0.25, 0.125]],
        ConvolutionConfig {
            block_size: 64,
            wet_dry: 0.8,
            ir_gain_norm: true,
        },
    )
    .unwrap();
    let snapshot_conv = conv.clone();
    assert!(conv.process_block(&mut [&mut l_bad, &mut r_bad]).is_err());
    assert_eq!(conv, snapshot_conv);
    assert_eq!(l_bad, orig_l);
}

#[test]
fn hostile_regression_convolver_work_budget_init_streaming_and_fill_pos_boundary() {
    // 16ch x 960k IR init fails closed in O(1) before scanning/allocating.
    let ir_960k = vec![0.0_f64; MAX_IR_SAMPLES];
    let ir_16: Vec<&[f64]> = vec![ir_960k.as_slice(); MAX_CHANNELS];
    assert!(matches!(
        ConvolutionReverb::new(
            48_000.0,
            MAX_CHANNELS,
            &ir_16,
            ConvolutionConfig {
                block_size: 2_048,
                wet_dry: 0.5,
                ir_gain_norm: true,
            }
        ),
        Err(MasteringError::WorkBudgetExceeded { .. })
    ));

    // Tight budget on new_with_budget leaves budget untouched.
    let mut tiny_budget = WorkBudget::new(100);
    assert!(matches!(
        ConvolutionReverb::new_with_budget(
            48_000.0,
            1,
            &[&ir_960k],
            ConvolutionConfig {
                block_size: 2_048,
                wet_dry: 0.5,
                ir_gain_norm: true,
            },
            &mut tiny_budget,
        ),
        Err(MasteringError::WorkBudgetExceeded { .. })
    ));
    assert_eq!(tiny_budget.remaining(), 100);

    // 1ch x 960k IR + mono broadcast to 16ch fails closed on 16ch x 1M process_block in O(1).
    let mut conv16 = ConvolutionReverb::new(
        48_000.0,
        MAX_CHANNELS,
        &[&ir_960k],
        ConvolutionConfig {
            block_size: 2_048,
            wet_dry: 0.5,
            ir_gain_norm: true,
        },
    )
    .unwrap();
    let mut bufs16: Vec<Vec<f64>> = (0..MAX_CHANNELS)
        .map(|_| vec![0.1_f64; MAX_INPUT_FRAMES])
        .collect();
    let mut refs16: Vec<&mut [f64]> = bufs16.iter_mut().map(|v| v.as_mut_slice()).collect();
    assert!(matches!(
        conv16.process_block(&mut refs16),
        Err(MasteringError::WorkBudgetExceeded { .. })
    ));

    // Streaming 1-frame 16ch calls on a shared WorkBudget::default_max() cap out at <= 15 calls.
    let mut shared = WorkBudget::default_max();
    let mut one_frame: Vec<Vec<f64>> = vec![vec![0.1_f64; 1]; MAX_CHANNELS];
    let mut calls = 0_usize;
    loop {
        let mut refs: Vec<&mut [f64]> = one_frame.iter_mut().map(|v| v.as_mut_slice()).collect();
        match conv16.process_block_with_budget(&mut refs, &mut shared) {
            Ok(()) => calls += 1,
            Err(MasteringError::WorkBudgetExceeded { .. }) => break,
            Err(other) => panic!("unexpected error: {other:?}"),
        }
        assert!(calls <= 16, "1-frame DoS amplification not bounded: {calls}");
    }
    assert!((1..=15).contains(&calls), "calls={calls}");

    // Cross-boundary fill_pos=63 + frames=2 (block_size=64, 10 partitions) executes 2 passes.
    let ir_10parts = vec![0.1_f64; 64 * 10];
    let mut conv1 = ConvolutionReverb::new(
        48_000.0,
        1,
        &[&ir_10parts],
        ConvolutionConfig {
            block_size: 64,
            wet_dry: 1.0,
            ir_gain_norm: false,
        },
    )
    .unwrap();
    let mut fill63 = vec![0.0_f64; 63];
    conv1.process_block(&mut [&mut fill63]).unwrap();
    // 1 pass costs 2*128*7 + 10*65 = 2442. Budget covering 1 pass + 2 frames (2444) must reject 2-pass call!
    let mut one_pass_budget = WorkBudget::new(2_444);
    let mut two_frames = vec![0.2_f64; 2];
    let snap = conv1.clone();
    assert!(matches!(
        conv1.process_block_with_budget(&mut [&mut two_frames], &mut one_pass_budget),
        Err(MasteringError::WorkBudgetExceeded { .. })
    ));
    assert_eq!(one_pass_budget.remaining(), 2_444);
    assert_eq!(conv1, snap);
}

#[test]
fn hostile_regression_pre_budget_check_precedes_sample_scan() {
    // WorkBudget::new(0) on a buffer containing NaN MUST fail with WorkBudgetExceeded
    // in O(C) before scanning samples across every processor.
    let mut mb = MultibandCompressor::new(48_000.0, 2, MultibandConfig::default()).unwrap();
    let mut geq = GraphicEq::new(48_000.0, 2).unwrap();
    let mut ms = MidSideImager::new(48_000.0, MidSideImagerConfig::default()).unwrap();
    let mut duck = AutoDuck::new(48_000.0, 2, AutoDuckConfig::default()).unwrap();
    let mut meq = MatchEq::new(48_000.0, 2).unwrap();
    let mut conv =
        ConvolutionReverb::new(48_000.0, 2, &[&[1.0]], ConvolutionConfig::default()).unwrap();

    let mut l = vec![f64::NAN; 1_024];
    let mut r = vec![f64::NAN; 1_024];
    let sc = vec![f64::NAN; 1_024];
    let mut zero_budget = WorkBudget::new(0);

    assert!(matches!(
        mb.process_block_with_budget(&mut [&mut l, &mut r], &mut zero_budget),
        Err(MasteringError::WorkBudgetExceeded { .. })
    ));
    assert!(matches!(
        geq.process_block_with_budget(&mut [&mut l, &mut r], &mut zero_budget),
        Err(MasteringError::WorkBudgetExceeded { .. })
    ));
    assert!(matches!(
        ms.process_block_with_budget(&mut [&mut l, &mut r], &mut zero_budget),
        Err(MasteringError::WorkBudgetExceeded { .. })
    ));
    assert!(matches!(
        duck.process_block_with_budget(&mut [&mut l, &mut r], &[&sc], &mut zero_budget),
        Err(MasteringError::WorkBudgetExceeded { .. })
    ));
    assert!(matches!(
        conv.process_block_with_budget(&mut [&mut l, &mut r], &mut zero_budget),
        Err(MasteringError::WorkBudgetExceeded { .. })
    ));
    assert!(matches!(
        MatchEq::measure_profile_with_budget(48_000.0, &[&sc], &mut zero_budget),
        Err(MasteringError::WorkBudgetExceeded { .. })
    ));
    assert!(matches!(
        meq.fit_audio_with_budget(&[&sc], &[&sc], 1, 1.0, &mut zero_budget),
        Err(MasteringError::WorkBudgetExceeded { .. })
    ));
}

#[test]
fn hostile_regression_output_amplitude_cap_subnormal_divisors_and_audioblock_sr() {
    // 1. Output samples > MAX_SAMPLE_AMPLITUDE fail closed with atomic rollback.
    let mut geq = GraphicEq::with_gains_and_q(48_000.0, 1, &[18.0; NUM_GRAPHIC_BANDS], 4.3).unwrap();
    let mut eq_buf = vec![500_000.0_f64; 128];
    let eq_snap = geq.clone();
    let eq_orig = eq_buf.clone();
    assert!(matches!(
        geq.process_block(&mut [&mut eq_buf]),
        Err(MasteringError::OutOfRange {
            field: "output_sample",
            ..
        })
    ));
    assert_eq!(geq, eq_snap);
    assert_eq!(eq_buf, eq_orig);

    let mut ms = MidSideImager::new(
        48_000.0,
        MidSideImagerConfig {
            width: 2.0,
            mono_below_hz: None,
        },
    )
    .unwrap();
    let mut msl = vec![MAX_SAMPLE_AMPLITUDE; 4];
    let mut msr = vec![-MAX_SAMPLE_AMPLITUDE; 4];
    assert!(matches!(
        ms.process_block(&mut [&mut msl, &mut msr]),
        Err(MasteringError::OutOfRange {
            field: "output_sample",
            ..
        })
    ));
    assert!(matches!(
        decode_mid_side(MAX_SAMPLE_AMPLITUDE, MAX_SAMPLE_AMPLITUDE),
        Err(MasteringError::OutOfRange {
            field: "output_sample",
            ..
        })
    ));

    let mut conv = ConvolutionReverb::new(
        48_000.0,
        1,
        &[&[MAX_SAMPLE_AMPLITUDE, MAX_SAMPLE_AMPLITUDE]],
        ConvolutionConfig {
            block_size: 64,
            wet_dry: 1.0,
            ir_gain_norm: false,
        },
    )
    .unwrap();
    let mut cbuf = vec![10.0_f64; 64];
    let csnap = conv.clone();
    let corig = cbuf.clone();
    assert!(matches!(
        conv.process_block(&mut [&mut cbuf]),
        Err(MasteringError::OutOfRange {
            field: "output_sample",
            ..
        })
    ));
    assert_eq!(conv, csnap);
    assert_eq!(cbuf, corig);

    // 2. Subnormal divisors (< 1e-30) flush to 0.0 and return ZeroDivision.
    for sub in [f64::MIN_POSITIVE, SUBNORMAL_THRESHOLD * 0.5, -1.0e-31] {
        let mut cfg = MultibandConfig::default();
        cfg.bands[0].attack_ms = sub;
        assert!(matches!(
            MultibandCompressor::new(48_000.0, 2, cfg),
            Err(MasteringError::ZeroDivision { field: "attack_ms" })
        ));
        assert!(matches!(
            AutoDuck::new(
                48_000.0,
                2,
                AutoDuckConfig {
                    release_ms: sub,
                    ..AutoDuckConfig::default()
                }
            ),
            Err(MasteringError::ZeroDivision {
                field: "release_ms"
            })
        ));
        assert!(matches!(
            GraphicEq::with_gains_and_q(48_000.0, 2, &[0.0; NUM_GRAPHIC_BANDS], sub),
            Err(MasteringError::ZeroDivision { field: "q" })
        ));
    }

    // 3. AudioBlock sample-rate mismatch rejected.
    let mut block_8k = AudioBlock::new(2, 64, 8_000.0).unwrap();
    let mut mb_48k = MultibandCompressor::new(48_000.0, 2, MultibandConfig::default()).unwrap();
    let mut geq_48k = GraphicEq::new(48_000.0, 2).unwrap();
    assert!(matches!(
        mb_48k.process_audio_block(&mut block_8k),
        Err(MasteringError::ShapeMismatch { .. })
    ));
    assert!(matches!(
        geq_48k.process_audio_block(&mut block_8k),
        Err(MasteringError::ShapeMismatch { .. })
    ));
}
