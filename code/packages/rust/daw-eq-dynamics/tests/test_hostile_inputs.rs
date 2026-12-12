//! Hostile input tests proving CWE-20, CWE-190, CWE-369, CWE-400, CWE-674,
//! CWE-681 resilience and error atomicity in `daw-eq-dynamics` (`DAW05`).

use daw_eq_dynamics::{
    db_to_linear, flush_denormal, measure_true_peak, Compressor, CompressorConfig, DetectionMode,
    EqBand, EqBandType, EqDynamicsError, EqTopology, LookaheadLimiter, LookaheadLimiterConfig,
    LoudnessMeter, NoiseGate, NoiseGateConfig, ParametricEq, MAX_BLOCK_FRAMES, MAX_CHANNELS,
    MAX_EQ_BANDS, MAX_EQ_GAIN_DB, MAX_KNEE_DB, MAX_LOOKAHEAD_MS, MAX_RATIO, MAX_SAMPLE_RATE_HZ,
    MIN_LOUDNESS_SAMPLE_RATE_HZ, SUBNORMAL_THRESHOLD,
};

const NON_FINITES: [f64; 3] = [f64::NAN, f64::INFINITY, f64::NEG_INFINITY];

#[test]
fn hostile_cwe_20_non_finite_rejected_across_all_processors() {
    for bad in NON_FINITES {
        assert!(matches!(
            flush_denormal(bad),
            Err(EqDynamicsError::NonFiniteOutput)
        ));
        assert!(matches!(
            db_to_linear(bad),
            Err(EqDynamicsError::NonFiniteInput { field: "db" })
        ));
        assert!(matches!(
            ParametricEq::new(bad, 2, &[]),
            Err(EqDynamicsError::NonFiniteInput {
                field: "sample_rate_hz"
            })
        ));
        assert!(matches!(
            ParametricEq::new(
                48_000.0,
                1,
                &[EqBand {
                    freq_hz: bad,
                    ..EqBand::default()
                }]
            ),
            Err(EqDynamicsError::NonFiniteInput { field: "freq_hz" })
        ));
        assert!(matches!(
            ParametricEq::new(
                48_000.0,
                1,
                &[EqBand {
                    q: bad,
                    ..EqBand::default()
                }]
            ),
            Err(EqDynamicsError::NonFiniteInput { field: "q" })
        ));
        assert!(matches!(
            ParametricEq::new(
                48_000.0,
                1,
                &[EqBand {
                    gain_db: bad,
                    ..EqBand::default()
                }]
            ),
            Err(EqDynamicsError::NonFiniteInput { field: "gain_db" })
        ));

        assert!(matches!(
            Compressor::new(
                48_000.0,
                2,
                CompressorConfig {
                    threshold_db: bad,
                    ..CompressorConfig::default()
                }
            ),
            Err(EqDynamicsError::NonFiniteInput {
                field: "threshold_db"
            })
        ));
        assert!(matches!(
            Compressor::new(
                48_000.0,
                2,
                CompressorConfig {
                    ratio: bad,
                    ..CompressorConfig::default()
                }
            ),
            Err(EqDynamicsError::NonFiniteInput { field: "ratio" })
        ));
        assert!(matches!(
            Compressor::new(
                48_000.0,
                2,
                CompressorConfig {
                    lookahead_ms: bad,
                    ..CompressorConfig::default()
                }
            ),
            Err(EqDynamicsError::NonFiniteInput {
                field: "lookahead_ms"
            })
        ));

        assert!(matches!(
            LookaheadLimiter::new(
                48_000.0,
                2,
                LookaheadLimiterConfig {
                    ceiling_db: bad,
                    ..LookaheadLimiterConfig::default()
                }
            ),
            Err(EqDynamicsError::NonFiniteInput {
                field: "ceiling_db"
            })
        ));
        assert!(matches!(
            LookaheadLimiter::new(
                48_000.0,
                2,
                LookaheadLimiterConfig {
                    lookahead_ms: bad,
                    ..LookaheadLimiterConfig::default()
                }
            ),
            Err(EqDynamicsError::NonFiniteInput {
                field: "lookahead_ms"
            })
        ));

        assert!(matches!(
            NoiseGate::new(
                48_000.0,
                2,
                NoiseGateConfig {
                    hysteresis_db: bad,
                    ..NoiseGateConfig::default()
                }
            ),
            Err(EqDynamicsError::NonFiniteInput {
                field: "hysteresis_db"
            })
        ));
        assert!(matches!(
            NoiseGate::new(
                48_000.0,
                2,
                NoiseGateConfig {
                    floor_db: bad,
                    ..NoiseGateConfig::default()
                }
            ),
            Err(EqDynamicsError::NonFiniteInput { field: "floor_db" })
        ));

        assert!(matches!(
            LoudnessMeter::new(bad, 2),
            Err(EqDynamicsError::NonFiniteInput {
                field: "sample_rate_hz"
            })
        ));
        assert!(matches!(
            LoudnessMeter::with_channel_weights(48_000.0, &[1.0, bad]),
            Err(EqDynamicsError::NonFiniteInput {
                field: "channel_weight"
            })
        ));
    }
}

#[test]
fn hostile_cwe_369_zero_divisors_and_zero_dimensions_rejected() {
    assert!(matches!(
        ParametricEq::new(0.0, 2, &[]),
        Err(EqDynamicsError::ZeroDivision {
            field: "sample_rate_hz"
        })
    ));
    assert!(matches!(
        ParametricEq::new(48_000.0, 0, &[]),
        Err(EqDynamicsError::ZeroDimension { field: "channels" })
    ));
    assert!(matches!(
        ParametricEq::new(
            48_000.0,
            1,
            &[EqBand {
                q: 0.0,
                ..EqBand::default()
            }]
        ),
        Err(EqDynamicsError::ZeroDivision { field: "q" })
    ));
    assert!(matches!(
        Compressor::new(
            48_000.0,
            2,
            CompressorConfig {
                ratio: 0.0,
                ..CompressorConfig::default()
            }
        ),
        Err(EqDynamicsError::ZeroDivision { field: "ratio" })
    ));
    assert!(matches!(
        NoiseGate::new(
            48_000.0,
            2,
            NoiseGateConfig {
                ratio: 0.0,
                ..NoiseGateConfig::default()
            }
        ),
        Err(EqDynamicsError::ZeroDivision { field: "ratio" })
    ));
    assert!(matches!(
        LoudnessMeter::new(0.0, 2),
        Err(EqDynamicsError::ZeroDivision {
            field: "sample_rate_hz"
        })
    ));
    assert!(matches!(
        LoudnessMeter::new(48_000.0, 0),
        Err(EqDynamicsError::ZeroDimension { field: "channels" })
    ));
}

#[test]
fn hostile_cwe_20_nyquist_and_parameter_bounds_rejected() {
    // EQ Nyquist guard: 0 < freq_hz < 0.495 * sample_rate_hz
    for bad_freq in [0.0, -100.0, 0.495 * 48_000.0, 24_000.0, 48_000.0] {
        assert!(matches!(
            ParametricEq::new(
                48_000.0,
                1,
                &[EqBand {
                    freq_hz: bad_freq,
                    ..EqBand::default()
                }]
            ),
            Err(EqDynamicsError::OutOfRange { field: "freq_hz", .. })
        ));
    }
    // EQ gain bounds [-36.0, +36.0]
    for bad_gain in [MAX_EQ_GAIN_DB + 0.01, -MAX_EQ_GAIN_DB - 0.01] {
        assert!(matches!(
            ParametricEq::new(
                48_000.0,
                1,
                &[EqBand {
                    gain_db: bad_gain,
                    ..EqBand::default()
                }]
            ),
            Err(EqDynamicsError::OutOfRange { field: "gain_db", .. })
        ));
    }
    // Compressor bounds
    assert!(matches!(
        Compressor::new(
            48_000.0,
            1,
            CompressorConfig {
                ratio: 0.99,
                ..CompressorConfig::default()
            }
        ),
        Err(EqDynamicsError::OutOfRange { field: "ratio", .. })
    ));
    assert!(matches!(
        Compressor::new(
            48_000.0,
            1,
            CompressorConfig {
                ratio: MAX_RATIO + 0.1,
                ..CompressorConfig::default()
            }
        ),
        Err(EqDynamicsError::OutOfRange { field: "ratio", .. })
    ));
    assert!(matches!(
        Compressor::new(
            48_000.0,
            1,
            CompressorConfig {
                knee_db: MAX_KNEE_DB + 0.1,
                ..CompressorConfig::default()
            }
        ),
        Err(EqDynamicsError::OutOfRange { field: "knee_db", .. })
    ));
    assert!(matches!(
        Compressor::new(
            48_000.0,
            1,
            CompressorConfig {
                lookahead_ms: MAX_LOOKAHEAD_MS + 0.01,
                ..CompressorConfig::default()
            }
        ),
        Err(EqDynamicsError::OutOfRange {
            field: "lookahead_ms",
            ..
        })
    ));
    // Limiter bounds
    assert!(matches!(
        LookaheadLimiter::new(
            48_000.0,
            1,
            LookaheadLimiterConfig {
                lookahead_ms: MAX_LOOKAHEAD_MS + 0.01,
                ..LookaheadLimiterConfig::default()
            }
        ),
        Err(EqDynamicsError::OutOfRange {
            field: "lookahead_ms",
            ..
        })
    ));
    assert!(matches!(
        LookaheadLimiter::new(
            48_000.0,
            1,
            LookaheadLimiterConfig {
                ceiling_db: 0.01,
                ..LookaheadLimiterConfig::default()
            }
        ),
        Err(EqDynamicsError::OutOfRange {
            field: "ceiling_db",
            ..
        })
    ));
    // LoudnessMeter minimum sample rate (8 kHz) and sample rate upper bound
    assert!(matches!(
        LoudnessMeter::new(MIN_LOUDNESS_SAMPLE_RATE_HZ - 1.0, 2),
        Err(EqDynamicsError::OutOfRange {
            field: "sample_rate_hz",
            ..
        })
    ));
    assert!(matches!(
        ParametricEq::new(MAX_SAMPLE_RATE_HZ + 1.0, 1, &[]),
        Err(EqDynamicsError::OutOfRange {
            field: "sample_rate_hz",
            ..
        })
    ));
}

#[test]
fn hostile_cwe_400_resource_caps_enforced() {
    assert!(matches!(
        ParametricEq::new(48_000.0, MAX_CHANNELS + 1, &[]),
        Err(EqDynamicsError::LimitExceeded {
            limit: "MAX_CHANNELS",
            ..
        })
    ));
    let nine_bands = vec![EqBand::default(); MAX_EQ_BANDS + 1];
    assert!(matches!(
        ParametricEq::new(48_000.0, 1, &nine_bands),
        Err(EqDynamicsError::LimitExceeded {
            limit: "MAX_EQ_BANDS",
            ..
        })
    ));
    assert!(matches!(
        Compressor::new(48_000.0, MAX_CHANNELS + 1, CompressorConfig::default()),
        Err(EqDynamicsError::LimitExceeded {
            limit: "MAX_CHANNELS",
            ..
        })
    ));
    assert!(matches!(
        LookaheadLimiter::new(48_000.0, MAX_CHANNELS + 1, LookaheadLimiterConfig::default()),
        Err(EqDynamicsError::LimitExceeded {
            limit: "MAX_CHANNELS",
            ..
        })
    ));
    assert!(matches!(
        NoiseGate::new(48_000.0, MAX_CHANNELS + 1, NoiseGateConfig::default()),
        Err(EqDynamicsError::LimitExceeded {
            limit: "MAX_CHANNELS",
            ..
        })
    ));
    assert!(matches!(
        LoudnessMeter::new(48_000.0, MAX_CHANNELS + 1),
        Err(EqDynamicsError::LimitExceeded {
            limit: "MAX_CHANNELS",
            ..
        })
    ));

    let mut eq = ParametricEq::new(48_000.0, 1, &[EqBand::default()]).unwrap();
    let mut huge = vec![0.0; MAX_BLOCK_FRAMES + 1];
    assert!(matches!(
        eq.process_block(&mut [&mut huge]),
        Err(EqDynamicsError::LimitExceeded {
            limit: "MAX_BLOCK_FRAMES",
            ..
        })
    ));
}

#[test]
fn hostile_cwe_20_subnormals_flushed_and_atomic_error_paths() {
    // Subnormals and -0.0 flush to canonical +0.0.
    for sub in [1.0e-320_f64, -1.0e-310_f64, 5.0e-31_f64, -0.0_f64] {
        let out = flush_denormal(sub).unwrap();
        assert_eq!(out, 0.0);
        assert_eq!(out.to_bits(), 0.0_f64.to_bits());
    }
    assert!(flush_denormal(SUBNORMAL_THRESHOLD).unwrap() == SUBNORMAL_THRESHOLD);

    // Atomic error path: NaN at end of block or sidechain must NOT mutate buffers or state.
    let mut eq = ParametricEq::new(
        48_000.0,
        2,
        &[EqBand {
            enabled: true,
            band_type: EqBandType::Peaking,
            topology: EqTopology::ZdfSvf,
            freq_hz: 1_000.0,
            q: 1.0,
            gain_db: 6.0,
        }],
    )
    .unwrap();
    let mut eq_ref = eq.clone();
    let mut l = [0.25, 0.5, 0.75, 1.0];
    let mut r = [0.25, 0.5, 0.75, f64::NAN];
    let orig_l = l;
    let orig_r = r;
    assert!(matches!(
        eq.process_block(&mut [&mut l, &mut r]),
        Err(EqDynamicsError::NonFiniteInput { field: "sample" })
    ));
    assert_eq!(l, orig_l);
    assert_eq!(r[..3], orig_r[..3]);
    assert!(r[3].is_nan());
    // Subsequent valid call matches untouched clone.
    let mut v1 = [0.1, 0.2, 0.3, 0.4];
    let mut v2 = [0.1, 0.2, 0.3, 0.4];
    let mut v1_ref = v1;
    let mut v2_ref = v2;
    eq.process_block(&mut [&mut v1, &mut v2]).unwrap();
    eq_ref.process_block(&mut [&mut v1_ref, &mut v2_ref]).unwrap();
    assert_eq!(v1, v1_ref);
    assert_eq!(v2, v2_ref);

    // Compressor sidechain atomicity
    let mut comp = Compressor::new(
        48_000.0,
        2,
        CompressorConfig {
            mode: DetectionMode::Rms,
            lookahead_ms: 2.0,
            ..CompressorConfig::default()
        },
    )
    .unwrap();
    let comp_ref = comp.clone();
    let mut cl = [0.5, 0.5, 0.5, 0.5];
    let mut cr = [0.5, 0.5, 0.5, 0.5];
    let bad_sc = [0.5, 0.5, 0.5, f64::INFINITY];
    assert!(matches!(
        comp.process_block(&mut [&mut cl, &mut cr], Some(&[&bad_sc])),
        Err(EqDynamicsError::NonFiniteInput {
            field: "sidechain_sample"
        })
    ));
    assert_eq!(cl, [0.5; 4]);
    assert_eq!(cr, [0.5; 4]);
    assert_eq!(comp, comp_ref);

    // Limiter & Gate & LoudnessMeter atomicity on shape mismatch / NaN
    let mut lim = LookaheadLimiter::new(48_000.0, 2, LookaheadLimiterConfig::default()).unwrap();
    let lim_ref = lim.clone();
    let mut ll = [0.5, 0.5];
    let mut lr = [0.5, f64::NEG_INFINITY];
    assert!(lim.process_block(&mut [&mut ll, &mut lr]).is_err());
    assert_eq!(ll, [0.5, 0.5]);
    assert_eq!(lim, lim_ref);

    let mut gate = NoiseGate::new(48_000.0, 2, NoiseGateConfig::default()).unwrap();
    let gate_ref = gate.clone();
    assert!(gate.process_block(&mut [&mut ll, &mut lr]).is_err());
    assert_eq!(ll, [0.5, 0.5]);
    assert_eq!(gate, gate_ref);

    let mut meter = LoudnessMeter::new(48_000.0, 2).unwrap();
    let meter_ref = meter.clone();
    assert!(meter.process_block(&[&[0.5, 0.5], &[0.5, f64::NAN]]).is_err());
    assert_eq!(meter, meter_ref);
}

#[test]
fn hostile_cwe_190_extreme_finite_samples_no_overflow_or_nan() {
    let mut comp = Compressor::new(
        48_000.0,
        2,
        CompressorConfig {
            mode: DetectionMode::Rms,
            attack_ms: 0.0,
            rms_window_ms: 0.1,
            ..CompressorConfig::default()
        },
    )
    .unwrap();
    let mut l = [1.0e155, -1.0e155, 1.0e155, 0.0];
    let mut r = [-1.0e155, 1.0e155, 0.0, 1.0e155];
    comp.process_block(&mut [&mut l, &mut r], None).unwrap();
    assert!(l.iter().all(|s| s.is_finite()));
    assert!(r.iter().all(|s| s.is_finite()));

    // Extreme 1e250 RMS detection must not overflow, clamp, or wedge in a subnormal fixed point.
    let mut comp_huge = Compressor::new(
        48_000.0,
        1,
        CompressorConfig {
            mode: DetectionMode::Rms,
            threshold_db: -20.0,
            ratio: 4.0,
            rms_window_ms: 0.1,
            ..CompressorConfig::default()
        },
    )
    .unwrap();
    let mut huge = [1.0e250];
    let tel_huge = comp_huge.process_block(&mut [&mut huge], None).unwrap();
    assert!(
        tel_huge.peak_detector_db > 4_000.0,
        "expected > +4000 dBFS for 1e250 RMS, got {}",
        tel_huge.peak_detector_db
    );
    assert!(huge.iter().all(|s| s.is_finite()));

    // Following `[1.0e250]` with 1.06 s (51,200 samples @ 48 kHz) of 0 dBFS (1.0) must decay
    // both the RMS detector (~0 dBFS) and the 100 ms release envelope back to steady-state (~0.178).
    let mut recovery = vec![1.0; 51_200];
    let _ = comp_huge
        .process_block(&mut [&mut recovery], None)
        .unwrap();
    let mut tail = vec![1.0; 256];
    let tel_tail = comp_huge.process_block(&mut [&mut tail], None).unwrap();
    assert!(
        tel_tail.peak_detector_db.abs() < 0.1,
        "RMS detector failed to recover after 1e250 transient: {} dBFS",
        tel_tail.peak_detector_db
    );
    assert!(
        tail[255].abs() > 0.1,
        "compressor remained muted after 1e250 transient: {}",
        tail[255]
    );

    // Limiter must cleanly attenuate `[0.25, f64::MAX, f64::MAX, 0.0]` without polyphase +Inf failure.
    let mut lim = LookaheadLimiter::new(48_000.0, 2, LookaheadLimiterConfig::default()).unwrap();
    let mut ll = [0.25, f64::MAX, f64::MAX, 0.0, 0.0, 0.0];
    let mut lr = [-0.25, f64::MAX, -f64::MAX, 0.0, 0.0, 0.0];
    let tel_lim = lim.process_block(&mut [&mut ll, &mut lr]).unwrap();
    assert!(tel_lim.input_true_peak.is_finite());
    let post_tp = measure_true_peak(&[&ll, &lr]).unwrap();
    assert!(post_tp <= lim.ceiling_linear() + 1.0e-9);

    // LoudnessMeter handles 1e155 and 1e250 without squared-sample overflow.
    let mut meter = LoudnessMeter::new(48_000.0, 1).unwrap();
    let extreme = [0.5, 1.0e155, 1.0e250, -1.0e250];
    let snap = meter.process_block(&[&extreme]).unwrap();
    assert!(snap.rms_linear.is_finite() && snap.rms_linear > 1.0e240);
    assert!(snap.true_peak.is_finite());
}

#[test]
fn regression_mid_block_non_finite_output_is_strictly_transactional() {
    // 1. ParametricEq process_block & process_sample transactional rollback on f64::MAX overflow.
    let mut eq = ParametricEq::new(
        48_000.0,
        1,
        &[
            EqBand {
                enabled: true,
                band_type: EqBandType::Peaking,
                topology: EqTopology::BiquadDf2t,
                freq_hz: 1_000.0,
                q: 1.0,
                gain_db: 6.0,
            },
            EqBand {
                enabled: true,
                band_type: EqBandType::Peaking,
                topology: EqTopology::ZdfSvf,
                freq_hz: 2_000.0,
                q: 1.0,
                gain_db: 6.0,
            },
        ],
    )
    .unwrap();
    let eq_orig = eq.clone();
    let mut buf = [0.25, f64::MAX];
    assert!(matches!(
        eq.process_block(&mut [&mut buf]),
        Err(EqDynamicsError::NonFiniteOutput)
    ));
    assert_eq!(buf[0], 0.25, "buf[0] must remain untouched on mid-block error");
    assert_eq!(buf[1], f64::MAX);
    assert_eq!(eq, eq_orig, "EQ state must remain untouched on mid-block error");

    assert!(matches!(
        eq.process_sample(0, f64::MAX),
        Err(EqDynamicsError::NonFiniteOutput)
    ));
    assert_eq!(eq, eq_orig, "EQ state must remain untouched on process_sample error");

    // 2. Compressor transactional rollback when makeup gain overflows at frame 1.
    let mut comp = Compressor::new(
        48_000.0,
        1,
        CompressorConfig {
            threshold_db: 24.0,
            ratio: 1.0,
            makeup_db: 6.0,
            ..CompressorConfig::default()
        },
    )
    .unwrap();
    let comp_orig = comp.clone();
    let mut cbuf = [0.25, f64::MAX];
    assert!(matches!(
        comp.process_block(&mut [&mut cbuf], None),
        Err(EqDynamicsError::NonFiniteOutput)
    ));
    assert_eq!(cbuf[0], 0.25);
    assert_eq!(comp, comp_orig);

    // 3. LoudnessMeter transactional rollback when K-weighting stage overflows at f64::MAX.
    let mut meter = LoudnessMeter::new(48_000.0, 1).unwrap();
    let meter_orig = meter.clone();
    assert!(matches!(
        meter.process_block(&[&[0.25, f64::MAX]]),
        Err(EqDynamicsError::NonFiniteOutput)
    ));
    assert_eq!(meter, meter_orig);
}

#[test]
fn regression_loudness_meter_pure_sine_true_peak_and_high_level_gating() {
    use std::f64::consts::PI;

    // 1. Pure 0.0 dBFS 100 Hz sine @ 48 kHz: LoudnessMeter true_peak must match measure_true_peak
    // without phantom +0.59 dBTP overshoot, and be chunk-size invariant.
    let sr = 48_000.0;
    let sine: Vec<f64> = (0..4_800)
        .map(|n| (2.0 * PI * 100.0 * (n as f64) / sr).sin())
        .collect();
    let expected_tp = measure_true_peak(&[&sine]).unwrap();
    assert!((expected_tp - 1.0).abs() < 1.0e-6);

    let mut whole = LoudnessMeter::new(sr, 1).unwrap();
    let snap_whole = whole.process_block(&[&sine]).unwrap();
    assert!(
        (snap_whole.true_peak - expected_tp).abs() <= 1.0e-12,
        "LoudnessMeter true_peak {} != measure_true_peak {}",
        snap_whole.true_peak,
        expected_tp
    );

    let mut chunked = LoudnessMeter::new(sr, 1).unwrap();
    for chunk in sine.chunks(137) {
        let _ = chunked.process_block(&[chunk]).unwrap();
    }
    let snap_chunked = chunked.snapshot().unwrap();
    assert!((snap_chunked.true_peak - snap_whole.true_peak).abs() <= 1.0e-12);

    // 2. Signals > +30 LUFS (+32 dBFS, amp = 40.0) must not gate out into -144.0 silence.
    let loud: Vec<f64> = (0..48_000)
        .map(|n| 40.0 * (2.0 * PI * 997.0 * (n as f64) / sr).sin())
        .collect();
    let mut loud_meter = LoudnessMeter::new(sr, 2).unwrap();
    let loud_snap = loud_meter.process_block(&[&loud, &loud]).unwrap();
    assert!(
        (loud_snap.integrated_lufs - loud_snap.momentary_lufs).abs() < 0.1,
        "loud integrated_lufs={} should match momentary_lufs={}",
        loud_snap.integrated_lufs,
        loud_snap.momentary_lufs
    );
    assert!(loud_snap.integrated_lufs > 30.0);
}
