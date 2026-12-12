//! Hostile input tests proving CWE-20, CWE-190, CWE-369, CWE-400, CWE-674, and CWE-835
//! resilience in `daw-envelope-lfo` (`DAW01`).

use daw_envelope_lfo::{
    flush_denormal, CurveShape, DahdsrConfig, DahdsrEnvelope, EnvelopeLfoError, LfoConfig,
    LfoEngine, LfoPolarity, LfoRate, LfoWaveform, LinearRampSmoother, ModRoute, ModulationMatrix,
    MsegConfig, MsegEnvelope, MsegPoint, OnePoleSmoother, TempoDivision, MAX_BLOCK_FRAMES, MAX_BPM,
    MAX_MOD_NODES, MAX_MOD_ROUTES, MAX_SAMPLE_RATE_HZ, MAX_STAGES, MAX_STAGE_SECONDS,
};

const NON_FINITES: [f64; 3] = [f64::NAN, f64::INFINITY, f64::NEG_INFINITY];

#[test]
fn hostile_cwe_20_non_finite_and_out_of_range_rejected() {
    for bad in NON_FINITES {
        assert!(matches!(
            flush_denormal(bad),
            Err(EnvelopeLfoError::NonFiniteOutput)
        ));
        assert!(matches!(
            DahdsrEnvelope::new(bad, DahdsrConfig::default()),
            Err(EnvelopeLfoError::NonFiniteInput {
                field: "sample_rate_hz"
            })
        ));
        assert!(matches!(
            DahdsrEnvelope::new(
                48_000.0,
                DahdsrConfig {
                    sustain_level: bad,
                    ..DahdsrConfig::default()
                }
            ),
            Err(EnvelopeLfoError::NonFiniteInput {
                field: "sustain_level"
            })
        ));
        assert!(matches!(
            DahdsrEnvelope::new(
                48_000.0,
                DahdsrConfig {
                    attack_seconds: bad,
                    ..DahdsrConfig::default()
                }
            ),
            Err(EnvelopeLfoError::NonFiniteInput {
                field: "attack_seconds"
            })
        ));
        assert!(matches!(
            LfoEngine::new(
                48_000.0,
                LfoConfig {
                    rate: LfoRate::Hz(bad),
                    ..LfoConfig::default()
                }
            ),
            Err(EnvelopeLfoError::NonFiniteInput {
                field: "frequency_hz"
            })
        ));
        assert!(matches!(
            LfoEngine::new(
                48_000.0,
                LfoConfig {
                    phase_offset: bad,
                    ..LfoConfig::default()
                }
            ),
            Err(EnvelopeLfoError::NonFiniteInput {
                field: "phase_offset"
            })
        ));
        assert!(matches!(
            OnePoleSmoother::new(48_000.0, 0.01, bad),
            Err(EnvelopeLfoError::NonFiniteInput {
                field: "initial_value"
            })
        ));
        assert!(matches!(
            LinearRampSmoother::new(48_000.0, bad, 0.0),
            Err(EnvelopeLfoError::NonFiniteInput {
                field: "time_seconds"
            })
        ));
    }

    // Out-of-range sustain, negative times, negative Hz, out-of-range BPM, non-monotonic MSEG
    for bad_sustain in [-0.01, -1.0, 1.0001, 100.0] {
        assert!(matches!(
            DahdsrEnvelope::new(
                48_000.0,
                DahdsrConfig {
                    sustain_level: bad_sustain,
                    ..DahdsrConfig::default()
                }
            ),
            Err(EnvelopeLfoError::OutOfRange {
                field: "sustain_level",
                ..
            })
        ));
    }

    assert!(matches!(
        DahdsrEnvelope::new(
            48_000.0,
            DahdsrConfig {
                release_seconds: -0.001,
                ..DahdsrConfig::default()
            }
        ),
        Err(EnvelopeLfoError::OutOfRange {
            field: "release_seconds",
            ..
        })
    ));

    assert!(matches!(
        LfoEngine::new(
            48_000.0,
            LfoConfig {
                rate: LfoRate::Hz(-1.0),
                ..LfoConfig::default()
            }
        ),
        Err(EnvelopeLfoError::OutOfRange {
            field: "frequency_hz",
            ..
        })
    ));

    // Above Nyquist rejected
    assert!(matches!(
        LfoEngine::new(
            48_000.0,
            LfoConfig {
                rate: LfoRate::Hz(24_001.0),
                ..LfoConfig::default()
            }
        ),
        Err(EnvelopeLfoError::OutOfRange {
            field: "frequency_hz",
            ..
        })
    ));

    assert!(matches!(
        LfoEngine::new(
            48_000.0,
            LfoConfig {
                rate: LfoRate::TempoSync {
                    bpm: MAX_BPM + 1.0,
                    division: TempoDivision::Quarter
                },
                ..LfoConfig::default()
            }
        ),
        Err(EnvelopeLfoError::OutOfRange { field: "bpm", .. })
    ));

    // Non-monotonic MSEG times rejected
    assert!(matches!(
        MsegEnvelope::new(
            48_000.0,
            MsegConfig {
                points: vec![
                    MsegPoint {
                        time_seconds: 0.0,
                        level: 0.0,
                        curve: CurveShape::Linear,
                    },
                    MsegPoint {
                        time_seconds: 0.5,
                        level: 1.0,
                        curve: CurveShape::Linear,
                    },
                    MsegPoint {
                        time_seconds: 0.25,
                        level: 0.0,
                        curve: CurveShape::Linear,
                    },
                ],
                sustain_index: None,
                loop_range: None,
            }
        ),
        Err(EnvelopeLfoError::NonMonotonicTime { index: 2 })
    ));

    // Matrix non-finite depth & base values rejected without mutating out_values
    let mut mat = ModulationMatrix::new(2).unwrap();
    for bad in NON_FINITES {
        assert!(matches!(
            mat.add_route(ModRoute {
                source: 0,
                target: 1,
                depth: bad,
                bipolar: true,
            }),
            Err(EnvelopeLfoError::NonFiniteInput { field: "depth" })
        ));
        let mut out = [0.25, -0.75];
        assert!(matches!(
            mat.evaluate(&[0.5, bad], &mut out),
            Err(EnvelopeLfoError::NonFiniteInput {
                field: "base_values"
            })
        ));
        assert_eq!(out, [0.25, -0.75]);
    }
}

#[test]
fn hostile_cwe_20_extreme_opposite_sign_smoothers_do_not_overflow_or_teleport() {
    let mut op = OnePoleSmoother::new(48_000.0, 0.01, -f64::MAX).unwrap();
    op.set_target(f64::MAX).unwrap();
    let s1 = op.next_sample();
    assert!(s1.is_finite());
    assert!(s1 < 0.0, "OnePoleSmoother must smooth gradually from -MAX, got {s1}");

    let mut lr = LinearRampSmoother::new(10.0, 0.4, -f64::MAX).unwrap();
    lr.set_target(f64::MAX).unwrap();
    assert!(!lr.is_settled());
    let l1 = lr.next_sample();
    let l2 = lr.next_sample();
    let l3 = lr.next_sample();
    let l4 = lr.next_sample();
    assert!(l1.is_finite() && l1 > -f64::MAX && l1 < 0.0);
    assert!(l2.is_finite() && (l2 - 0.0).abs() <= f64::MAX * 1e-12);
    assert!(l3.is_finite() && l3 > 0.0 && l3 < f64::MAX);
    assert_eq!(l4, f64::MAX);
    assert!(lr.is_settled());
}

#[test]
fn hostile_cwe_20_subnormals_and_negative_zero_flushed_to_positive_zero() {
    for tiny in [-0.0_f64, 1.0e-310, -1.0e-310, 1.0e-40, -1.0e-40] {
        let flushed = flush_denormal(tiny).unwrap();
        assert_eq!(flushed.to_bits(), 0u64, "expected +0.0 for {tiny:e}");
    }

    let mut smoother = OnePoleSmoother::new(48_000.0, 0.001, 1.0e-25).unwrap();
    smoother.set_target(0.0).unwrap();
    for _ in 0..500 {
        let v = smoother.next_sample();
        assert!(v == 0.0 || v.abs() >= 1.0e-30);
        assert_ne!(v.to_bits(), (-0.0_f64).to_bits());
    }
    assert_eq!(smoother.next_sample().to_bits(), 0u64);
}

#[test]
fn hostile_cwe_190_369_zero_divisors_and_duration_overflow_guarded() {
    assert!(matches!(
        DahdsrEnvelope::new(0.0, DahdsrConfig::default()),
        Err(EnvelopeLfoError::ZeroDivision {
            field: "sample_rate_hz"
        })
    ));
    assert!(matches!(
        MsegEnvelope::new(
            0.0,
            MsegConfig {
                points: vec![
                    MsegPoint {
                        time_seconds: 0.0,
                        level: 0.0,
                        curve: CurveShape::Linear,
                    },
                    MsegPoint {
                        time_seconds: 0.1,
                        level: 1.0,
                        curve: CurveShape::Linear,
                    },
                ],
                sustain_index: None,
                loop_range: None,
            }
        ),
        Err(EnvelopeLfoError::ZeroDivision {
            field: "sample_rate_hz"
        })
    ));
    assert!(matches!(
        LfoEngine::new(
            48_000.0,
            LfoConfig {
                rate: LfoRate::TempoSync {
                    bpm: 0.0,
                    division: TempoDivision::Quarter
                },
                ..LfoConfig::default()
            }
        ),
        Err(EnvelopeLfoError::ZeroDivision { field: "bpm" })
    ));
    // Subnormal positive sample rate rejected before 1/rate overflow
    assert!(matches!(
        OnePoleSmoother::new(1.0e-310, 0.1, 0.0),
        Err(EnvelopeLfoError::OutOfRange {
            field: "sample_rate_hz",
            ..
        })
    ));
    // Excessive stage duration rejected before u64 sample overflow
    assert!(matches!(
        DahdsrEnvelope::new(
            MAX_SAMPLE_RATE_HZ,
            DahdsrConfig {
                attack_seconds: MAX_STAGE_SECONDS + 1.0,
                ..DahdsrConfig::default()
            }
        ),
        Err(EnvelopeLfoError::OutOfRange {
            field: "attack_seconds",
            ..
        })
    ));
    // Zero-duration smoother never divides by zero
    let mut lr = LinearRampSmoother::new(48_000.0, 0.0, 0.0).unwrap();
    lr.set_target(0.75).unwrap();
    assert_eq!(lr.next_sample(), 0.75);
}

#[test]
fn hostile_cwe_400_resource_limits_enforced() {
    // Sample rate > MAX_SAMPLE_RATE_HZ
    assert!(matches!(
        DahdsrEnvelope::new(MAX_SAMPLE_RATE_HZ + 1.0, DahdsrConfig::default()),
        Err(EnvelopeLfoError::OutOfRange {
            field: "sample_rate_hz",
            ..
        })
    ));

    // MSEG > MAX_STAGES
    let too_many_points: Vec<MsegPoint> = (0..=MAX_STAGES)
        .map(|i| MsegPoint {
            time_seconds: i as f64 * 0.01,
            level: 0.5,
            curve: CurveShape::Linear,
        })
        .collect();
    assert!(matches!(
        MsegEnvelope::new(
            48_000.0,
            MsegConfig {
                points: too_many_points,
                sustain_index: None,
                loop_range: None,
            }
        ),
        Err(EnvelopeLfoError::LimitExceeded {
            limit: "MAX_STAGES",
            ..
        })
    ));

    // Matrix > MAX_MOD_NODES
    assert!(matches!(
        ModulationMatrix::new(MAX_MOD_NODES + 1),
        Err(EnvelopeLfoError::LimitExceeded {
            limit: "MAX_MOD_NODES",
            ..
        })
    ));

    // Matrix > MAX_MOD_ROUTES
    let mut mat = ModulationMatrix::new(MAX_MOD_NODES).unwrap();
    for i in 0..MAX_MOD_ROUTES {
        let src = (i / 2) as u16;
        let dst = ((i / 2) + 1 + (i % 2)) as u16;
        mat.add_route(ModRoute {
            source: src,
            target: dst.min((MAX_MOD_NODES - 1) as u16),
            depth: 0.25,
            bipolar: true,
        })
        .unwrap();
    }
    assert!(matches!(
        mat.add_route(ModRoute {
            source: 0,
            target: 100,
            depth: 0.1,
            bipolar: true,
        }),
        Err(EnvelopeLfoError::LimitExceeded {
            limit: "MAX_MOD_ROUTES",
            ..
        })
    ));

    // Block > MAX_BLOCK_FRAMES
    let mut big_block = vec![0.0_f64; MAX_BLOCK_FRAMES + 1];
    let mut env = DahdsrEnvelope::new(48_000.0, DahdsrConfig::default()).unwrap();
    assert!(matches!(
        env.process_block(&mut big_block),
        Err(EnvelopeLfoError::LimitExceeded {
            limit: "MAX_BLOCK_FRAMES",
            ..
        })
    ));
    let mut lfo = LfoEngine::new(
        48_000.0,
        LfoConfig {
            waveform: LfoWaveform::Sine,
            rate: LfoRate::Hz(1.0),
            phase_offset: 0.0,
            polarity: LfoPolarity::Bipolar,
            seed: 1,
        },
    )
    .unwrap();
    assert!(matches!(
        lfo.process_block(&mut big_block),
        Err(EnvelopeLfoError::LimitExceeded {
            limit: "MAX_BLOCK_FRAMES",
            ..
        })
    ));
}

#[test]
fn hostile_cwe_674_835_cycles_and_zero_length_loops_rejected() {
    let mut mat = ModulationMatrix::new(8).unwrap();

    // Self-loop
    assert!(matches!(
        mat.add_route(ModRoute {
            source: 2,
            target: 2,
            depth: 0.5,
            bipolar: true,
        }),
        Err(EnvelopeLfoError::CycleDetected {
            source: 2,
            target: 2
        })
    ));

    // 2-cycle and 4-cycle
    mat.add_route(ModRoute {
        source: 0,
        target: 1,
        depth: 0.5,
        bipolar: true,
    })
    .unwrap();
    mat.add_route(ModRoute {
        source: 1,
        target: 2,
        depth: 0.5,
        bipolar: true,
    })
    .unwrap();
    mat.add_route(ModRoute {
        source: 2,
        target: 3,
        depth: 0.5,
        bipolar: true,
    })
    .unwrap();

    assert!(matches!(
        mat.add_route(ModRoute {
            source: 3,
            target: 0,
            depth: 0.5,
            bipolar: true,
        }),
        Err(EnvelopeLfoError::CycleDetected {
            source: 3,
            target: 0
        })
    ));
    // Failed add_route must leave matrix clean with 3 routes
    assert_eq!(mat.routes().len(), 3);

    // Zero-sample MSEG loop rejected (CWE-835)
    assert!(matches!(
        MsegEnvelope::new(
            48_000.0,
            MsegConfig {
                points: vec![
                    MsegPoint {
                        time_seconds: 0.0,
                        level: 0.0,
                        curve: CurveShape::Linear,
                    },
                    MsegPoint {
                        time_seconds: 0.1,
                        level: 1.0,
                        curve: CurveShape::Linear,
                    },
                    MsegPoint {
                        time_seconds: 0.1,
                        level: 0.5,
                        curve: CurveShape::Linear,
                    },
                    MsegPoint {
                        time_seconds: 0.5,
                        level: 0.0,
                        curve: CurveShape::Linear,
                    },
                ],
                sustain_index: None,
                loop_range: Some((1, 2)),
            }
        ),
        Err(EnvelopeLfoError::InvalidLoopOrSustain { .. })
    ));
}
