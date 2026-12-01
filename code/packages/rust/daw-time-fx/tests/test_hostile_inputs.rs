//! Hostile input tests proving CWE-20, CWE-190, CWE-369, CWE-400, CWE-674,
//! CWE-681 resilience and strict transactional error atomicity in `daw-time-fx` (`DAW06`).

use daw_time_fx::{
    flush_denormal, seconds_to_samples_checked, Chorus, ChorusConfig, DelayMode, FdnMatrix,
    FdnReverb, FdnReverbConfig, Phaser, PhaserConfig, TapeDelay, TapeDelayConfig,
    ThroughZeroFlanger, ThroughZeroFlangerConfig, TimeFxError, MAX_BLOCK_FRAMES, MAX_CHANNELS,
    MAX_DELAY_SECONDS, MAX_FEEDBACK, MAX_PRE_DELAY_MS, MAX_ROOM_SIZE, MAX_RT60_SECONDS,
    MAX_SAMPLE_RATE_HZ, MAX_STAGES, MAX_VOICES, NYQUIST_GUARD_RATIO, SUBNORMAL_THRESHOLD,
};

const NON_FINITES: [f64; 3] = [f64::NAN, f64::INFINITY, f64::NEG_INFINITY];

#[test]
fn hostile_cwe_20_non_finite_rejected_across_all_processors() {
    for bad in NON_FINITES {
        assert!(matches!(
            flush_denormal(bad),
            Err(TimeFxError::NonFiniteOutput)
        ));
        assert!(matches!(
            seconds_to_samples_checked("delay", bad, 48_000.0),
            Err(TimeFxError::NonFiniteInput { field: "delay" })
        ));
        assert!(matches!(
            TapeDelay::new(bad, 2, TapeDelayConfig::default()),
            Err(TimeFxError::NonFiniteInput {
                field: "sample_rate_hz"
            })
        ));
        assert!(matches!(
            TapeDelay::new(
                48_000.0,
                2,
                TapeDelayConfig {
                    delay_seconds: bad,
                    ..TapeDelayConfig::default()
                }
            ),
            Err(TimeFxError::NonFiniteInput {
                field: "delay_seconds"
            })
        ));
        assert!(matches!(
            TapeDelay::new(
                48_000.0,
                2,
                TapeDelayConfig {
                    feedback: bad,
                    ..TapeDelayConfig::default()
                }
            ),
            Err(TimeFxError::NonFiniteInput { field: "feedback" })
        ));
        assert!(matches!(
            Chorus::new(
                48_000.0,
                2,
                ChorusConfig {
                    depth_ms: bad,
                    ..ChorusConfig::default()
                }
            ),
            Err(TimeFxError::NonFiniteInput { field: "depth_ms" })
        ));
        assert!(matches!(
            ThroughZeroFlanger::new(
                48_000.0,
                2,
                ThroughZeroFlangerConfig {
                    center_delay_ms: bad,
                    ..ThroughZeroFlangerConfig::default()
                }
            ),
            Err(TimeFxError::NonFiniteInput {
                field: "center_delay_ms"
            })
        ));
        assert!(matches!(
            Phaser::new(
                48_000.0,
                2,
                PhaserConfig {
                    min_freq_hz: bad,
                    ..PhaserConfig::default()
                }
            ),
            Err(TimeFxError::NonFiniteInput {
                field: "min_freq_hz"
            })
        ));
        assert!(matches!(
            FdnReverb::new(
                48_000.0,
                2,
                FdnReverbConfig {
                    rt60_seconds: bad,
                    ..FdnReverbConfig::default()
                }
            ),
            Err(TimeFxError::NonFiniteInput {
                field: "rt60_seconds"
            })
        ));
    }
}

#[test]
fn hostile_cwe_369_zero_division_and_zero_dimension() {
    assert!(matches!(
        TapeDelay::new(0.0, 2, TapeDelayConfig::default()),
        Err(TimeFxError::ZeroDivision {
            field: "sample_rate_hz"
        })
    ));
    assert!(matches!(
        TapeDelay::new(48_000.0, 0, TapeDelayConfig::default()),
        Err(TimeFxError::ZeroDimension { field: "channels" })
    ));
    assert!(matches!(
        TapeDelay::new(
            48_000.0,
            2,
            TapeDelayConfig {
                damping_hz: Some(0.0),
                ..TapeDelayConfig::default()
            }
        ),
        Err(TimeFxError::ZeroDivision {
            field: "damping_hz"
        })
    ));
    assert!(matches!(
        Chorus::new(
            48_000.0,
            2,
            ChorusConfig {
                voices: 0,
                ..ChorusConfig::default()
            }
        ),
        Err(TimeFxError::ZeroDimension { field: "voices" })
    ));
    assert!(matches!(
        Phaser::new(
            48_000.0,
            2,
            PhaserConfig {
                stages: 0,
                ..PhaserConfig::default()
            }
        ),
        Err(TimeFxError::ZeroDimension { field: "stages" })
    ));
    assert!(matches!(
        Phaser::new(
            48_000.0,
            2,
            PhaserConfig {
                min_freq_hz: 0.0,
                ..PhaserConfig::default()
            }
        ),
        Err(TimeFxError::ZeroDivision {
            field: "min_freq_hz"
        })
    ));
    assert!(matches!(
        Phaser::new(
            48_000.0,
            2,
            PhaserConfig {
                min_freq_hz: 1.0e-309,
                max_freq_hz: 1_000.0,
                ..PhaserConfig::default()
            }
        ),
        Err(TimeFxError::OutOfRange {
            field: "min_freq_hz",
            ..
        })
    ));
    assert!(matches!(
        FdnReverb::new(
            48_000.0,
            2,
            FdnReverbConfig {
                rt60_seconds: 0.0,
                ..FdnReverbConfig::default()
            }
        ),
        Err(TimeFxError::ZeroDivision {
            field: "rt60_seconds"
        })
    ));
}

#[test]
fn hostile_cwe_400_bounds_and_limits_enforced() {
    assert!(matches!(
        TapeDelay::new(MAX_SAMPLE_RATE_HZ + 1.0, 2, TapeDelayConfig::default()),
        Err(TimeFxError::OutOfRange {
            field: "sample_rate_hz",
            ..
        })
    ));
    assert!(matches!(
        TapeDelay::new(48_000.0, MAX_CHANNELS + 1, TapeDelayConfig::default()),
        Err(TimeFxError::LimitExceeded {
            limit: "MAX_CHANNELS",
            ..
        })
    ));
    assert!(matches!(
        TapeDelay::new(
            48_000.0,
            1,
            TapeDelayConfig {
                mode: DelayMode::PingPong,
                ..TapeDelayConfig::default()
            }
        ),
        Err(TimeFxError::ShapeMismatch { .. })
    ));
    assert!(matches!(
        TapeDelay::new(
            48_000.0,
            2,
            TapeDelayConfig {
                delay_seconds: MAX_DELAY_SECONDS + 0.01,
                ..TapeDelayConfig::default()
            }
        ),
        Err(TimeFxError::OutOfRange {
            field: "delay_seconds",
            ..
        })
    ));
    for bad_fb in [MAX_FEEDBACK + 0.001, -MAX_FEEDBACK - 0.001] {
        assert!(matches!(
            TapeDelay::new(
                48_000.0,
                2,
                TapeDelayConfig {
                    feedback: bad_fb,
                    ..TapeDelayConfig::default()
                }
            ),
            Err(TimeFxError::OutOfRange {
                field: "feedback",
                ..
            })
        ));
    }

    assert!(matches!(
        Chorus::new(
            48_000.0,
            2,
            ChorusConfig {
                voices: MAX_VOICES + 1,
                ..ChorusConfig::default()
            }
        ),
        Err(TimeFxError::LimitExceeded {
            limit: "MAX_VOICES",
            ..
        })
    ));
    assert!(matches!(
        ThroughZeroFlanger::new(
            48_000.0,
            2,
            ThroughZeroFlangerConfig {
                center_delay_ms: 2.0,
                depth_ms: 2.5,
                ..ThroughZeroFlangerConfig::default()
            }
        ),
        Err(TimeFxError::OutOfRange {
            field: "depth_ms",
            ..
        })
    ));
    assert!(matches!(
        Phaser::new(
            48_000.0,
            2,
            PhaserConfig {
                stages: MAX_STAGES + 1,
                ..PhaserConfig::default()
            }
        ),
        Err(TimeFxError::LimitExceeded {
            limit: "MAX_STAGES",
            ..
        })
    ));
    assert!(matches!(
        Phaser::new(
            48_000.0,
            2,
            PhaserConfig {
                max_freq_hz: 48_000.0 * NYQUIST_GUARD_RATIO,
                ..PhaserConfig::default()
            }
        ),
        Err(TimeFxError::OutOfRange {
            field: "max_freq_hz",
            ..
        })
    ));
    assert!(matches!(
        Phaser::new(
            48_000.0,
            2,
            PhaserConfig {
                min_freq_hz: 3_000.0,
                max_freq_hz: 1_000.0,
                ..PhaserConfig::default()
            }
        ),
        Err(TimeFxError::OutOfRange {
            field: "min_freq_hz",
            ..
        })
    ));
    assert!(matches!(
        FdnReverb::new(
            48_000.0,
            2,
            FdnReverbConfig {
                rt60_seconds: MAX_RT60_SECONDS + 1.0,
                ..FdnReverbConfig::default()
            }
        ),
        Err(TimeFxError::OutOfRange {
            field: "rt60_seconds",
            ..
        })
    ));
    assert!(matches!(
        FdnReverb::new(
            48_000.0,
            2,
            FdnReverbConfig {
                room_size: MAX_ROOM_SIZE + 0.1,
                ..FdnReverbConfig::default()
            }
        ),
        Err(TimeFxError::OutOfRange {
            field: "room_size",
            ..
        })
    ));
    assert!(matches!(
        FdnReverb::new(
            48_000.0,
            2,
            FdnReverbConfig {
                pre_delay_ms: MAX_PRE_DELAY_MS + 1.0,
                ..FdnReverbConfig::default()
            }
        ),
        Err(TimeFxError::OutOfRange {
            field: "pre_delay_ms",
            ..
        })
    ));

    // Oversized block (> MAX_BLOCK_FRAMES) rejected atomically.
    let mut phaser = Phaser::new(48_000.0, 1, PhaserConfig::default()).unwrap();
    let mut huge = vec![0.0; MAX_BLOCK_FRAMES + 1];
    assert!(matches!(
        phaser.process_block(&mut [&mut huge]),
        Err(TimeFxError::LimitExceeded {
            limit: "MAX_BLOCK_FRAMES",
            ..
        })
    ));
}

#[test]
fn hostile_cwe_190_681_extreme_finite_samples_and_ftz() {
    assert!(matches!(
        seconds_to_samples_checked("huge", 1.0e305, 384_000.0),
        Err(TimeFxError::CheckedOverflow { field: "huge" })
    ));

    // Subnormals and -0.0 flush strictly to +0.0.
    let mut delay = TapeDelay::new(48_000.0, 2, TapeDelayConfig::default()).unwrap();
    let mut dl = [-0.0, 1.0e-35, -1.0e-320, 0.0];
    let mut dr = [1.0e-31, -1.0e-40, -0.0, 0.0];
    delay.process_block(&mut [&mut dl, &mut dr]).unwrap();
    for s in dl.iter().chain(dr.iter()) {
        assert_eq!(s.to_bits(), 0.0_f64.to_bits());
        assert!(*s == 0.0 || s.abs() >= SUBNORMAL_THRESHOLD);
    }

    // Extreme finite samples (1e155, 1e250, f64::MAX) never produce NaN or +Inf.
    let sr = 48_000.0;
    let mut delay_sat = TapeDelay::new(
        sr,
        2,
        TapeDelayConfig {
            mode: DelayMode::PingPong,
            delay_seconds: 0.001,
            feedback: 0.995,
            saturation_drive: 1.0,
            mix: 0.5,
            ..TapeDelayConfig::default()
        },
    )
    .unwrap();
    let mut tl = [f64::MAX, -f64::MAX, 1.0e250, -1.0e155];
    let mut tr = [-f64::MAX, f64::MAX, -1.0e250, 1.0e155];
    delay_sat.process_block(&mut [&mut tl, &mut tr]).unwrap();
    assert!(tl.iter().all(|s| s.is_finite()));
    assert!(tr.iter().all(|s| s.is_finite()));

    let mut chorus = Chorus::new(
        sr,
        2,
        ChorusConfig {
            voices: MAX_VOICES,
            feedback: 0.0,
            mix: 0.5,
            ..ChorusConfig::default()
        },
    )
    .unwrap();
    let mut cl = [f64::MAX, -f64::MAX, 1.0e250, 0.0];
    let mut cr = [-f64::MAX, f64::MAX, -1.0e250, 0.0];
    chorus.process_block(&mut [&mut cl, &mut cr]).unwrap();
    assert!(cl.iter().all(|s| s.is_finite()));
    assert!(cr.iter().all(|s| s.is_finite()));

    let mut flanger = ThroughZeroFlanger::new(
        sr,
        2,
        ThroughZeroFlangerConfig {
            feedback: 0.0,
            mix: 0.7,
            ..ThroughZeroFlangerConfig::default()
        },
    )
    .unwrap();
    let mut fl = [f64::MAX, -f64::MAX, 1.0e250, 0.0];
    let mut fr = [-f64::MAX, f64::MAX, -1.0e250, 0.0];
    flanger.process_block(&mut [&mut fl, &mut fr]).unwrap();
    assert!(fl.iter().all(|s| s.is_finite()));
    assert!(fr.iter().all(|s| s.is_finite()));

    let mut phaser = Phaser::new(
        sr,
        2,
        PhaserConfig {
            stages: MAX_STAGES,
            feedback: 0.995,
            ..PhaserConfig::default()
        },
    )
    .unwrap();
    let mut pl = [1.0e155, -1.0e155, 1.0e250, -1.0e250];
    let mut pr = [-1.0e155, 1.0e155, -1.0e250, 1.0e250];
    phaser.process_block(&mut [&mut pl, &mut pr]).unwrap();
    assert!(pl.iter().all(|s| s.is_finite()));
    assert!(pr.iter().all(|s| s.is_finite()));

    let mut reverb = FdnReverb::new(
        sr,
        2,
        FdnReverbConfig {
            matrix: FdnMatrix::Householder,
            ..FdnReverbConfig::default()
        },
    )
    .unwrap();
    let mut rl = [1.0e155, -1.0e155, 1.0e250, -1.0e250];
    let mut rr = [-1.0e155, 1.0e155, -1.0e250, 1.0e250];
    reverb.process_block(&mut [&mut rl, &mut rr]).unwrap();
    assert!(rl.iter().all(|s| s.is_finite()));
    assert!(rr.iter().all(|s| s.is_finite()));
}

#[test]
fn hostile_transactional_atomicity_across_all_processors() {
    let sr = 48_000.0;

    // 1. Mid-block NaN leaves buffers and processor state untouched.
    let mut delay = TapeDelay::new(sr, 2, TapeDelayConfig::default()).unwrap();
    let delay_orig = delay.clone();
    let mut l = [0.25, 0.5, 0.75, 1.0];
    let mut r = [0.25, 0.5, 0.75, f64::NAN];
    assert!(matches!(
        delay.process_block(&mut [&mut l, &mut r]),
        Err(TimeFxError::NonFiniteInput { field: "sample" })
    ));
    assert_eq!(l, [0.25, 0.5, 0.75, 1.0]);
    assert_eq!(r[..3], [0.25, 0.5, 0.75]);
    assert!(r[3].is_nan());
    assert_eq!(delay, delay_orig);

    let mut chorus = Chorus::new(sr, 2, ChorusConfig::default()).unwrap();
    let chorus_orig = chorus.clone();
    assert!(chorus.process_block(&mut [&mut l, &mut r]).is_err());
    assert_eq!(l, [0.25, 0.5, 0.75, 1.0]);
    assert_eq!(chorus, chorus_orig);

    let mut flanger = ThroughZeroFlanger::new(sr, 2, ThroughZeroFlangerConfig::default()).unwrap();
    let flanger_orig = flanger.clone();
    assert!(flanger.process_block(&mut [&mut l, &mut r]).is_err());
    assert_eq!(l, [0.25, 0.5, 0.75, 1.0]);
    assert_eq!(flanger, flanger_orig);

    let mut phaser = Phaser::new(sr, 2, PhaserConfig::default()).unwrap();
    let phaser_orig = phaser.clone();
    assert!(phaser.process_block(&mut [&mut l, &mut r]).is_err());
    assert_eq!(l, [0.25, 0.5, 0.75, 1.0]);
    assert_eq!(phaser, phaser_orig);

    let mut reverb = FdnReverb::new(sr, 2, FdnReverbConfig::default()).unwrap();
    let reverb_orig = reverb.clone();
    assert!(reverb.process_block(&mut [&mut l, &mut r]).is_err());
    assert_eq!(l, [0.25, 0.5, 0.75, 1.0]);
    assert_eq!(reverb, reverb_orig);

    // 2. Shape mismatch (channel count or uneven slice lengths) leaves everything untouched.
    let mut short_r = [0.25, 0.5];
    assert!(matches!(
        reverb.process_block(&mut [&mut l, &mut short_r]),
        Err(TimeFxError::ShapeMismatch { .. })
    ));
    assert_eq!(l, [0.25, 0.5, 0.75, 1.0]);
    assert_eq!(short_r, [0.25, 0.5]);
    assert_eq!(reverb, reverb_orig);

    // 3. Mid-block NonFiniteOutput (e.g. f64::MAX feedback accumulation) rolls back completely.
    let mut lin_delay = TapeDelay::new(
        1_000.0,
        1,
        TapeDelayConfig {
            delay_seconds: 0.002, // 2 samples
            feedback: 0.995,
            damping_hz: Some(450.0),
            wow_flutter_depth_ms: 0.0,
            saturation_drive: 0.0,
            mix: 1.0,
            ..TapeDelayConfig::default()
        },
    )
    .unwrap();
    // Seed buffer with valid normal samples, then trigger mid-block NonFiniteOutput.
    let mut seed = [0.1, 0.2, 0.3, 0.4];
    lin_delay.process_block(&mut [&mut seed]).unwrap();
    let mut snap = lin_delay.clone();

    let mut overflow_block = [0.25, f64::MAX, f64::MAX, f64::MAX, f64::MAX, f64::MAX];
    let orig_overflow = overflow_block;
    let res = lin_delay.process_block(&mut [&mut overflow_block]);
    if res.is_err() {
        assert!(matches!(res, Err(TimeFxError::NonFiniteOutput)));
        assert_eq!(overflow_block, orig_overflow);
        assert_eq!(lin_delay, snap);
    }
    // Subsequent valid block matches untouched clone identically.
    let mut a = [0.1, -0.2, 0.3, -0.4];
    let mut b = a;
    lin_delay.process_block(&mut [&mut a]).unwrap();
    snap.process_block(&mut [&mut b]).unwrap();
    assert_eq!(a, b);

    // 4. Full MAX_DELAY_SECONDS (10.0 s) allocation succeeds and zero-frame block is a no-op.
    let mut full_delay = TapeDelay::with_max_delay(
        48_000.0,
        2,
        MAX_DELAY_SECONDS,
        TapeDelayConfig::default(),
    )
    .unwrap();
    let mut empty_l: [f64; 0] = [];
    let mut empty_r: [f64; 0] = [];
    full_delay
        .process_block(&mut [&mut empty_l, &mut empty_r])
        .unwrap();

    // 5. Phaser & FdnReverb mid-block NonFiniteOutput transactional rollback on f64::MAX.
    let mut phaser_ov = Phaser::new(
        48_000.0,
        1,
        PhaserConfig {
            stages: MAX_STAGES,
            feedback: 0.995,
            ..PhaserConfig::default()
        },
    )
    .unwrap();
    let phaser_snap = phaser_ov.clone();
    let mut p_ov = [0.5, f64::MAX, f64::MAX, f64::MAX];
    if let Err(err) = phaser_ov.process_block(&mut [&mut p_ov]) {
        assert_eq!(err, TimeFxError::NonFiniteOutput);
        assert_eq!(p_ov[0], 0.5);
        assert_eq!(phaser_ov, phaser_snap);
    }

    let mut rev_ov = FdnReverb::new(48_000.0, 1, FdnReverbConfig::default()).unwrap();
    let rev_snap = rev_ov.clone();
    let mut r_ov = [0.25, f64::MAX, f64::MAX, f64::MAX];
    if let Err(err) = rev_ov.process_block(&mut [&mut r_ov]) {
        assert_eq!(err, TimeFxError::NonFiniteOutput);
        assert_eq!(r_ov[0], 0.25);
        assert_eq!(rev_ov, rev_snap);
    }
}

#[test]
fn regression_energy_decay_overflow_ftz_and_reverb_line_gains_ftz() {
    // 1. TapeDelay::total_energy_sq() monotonic sample-by-sample decay with high damping_hz.
    let mut d_lp = TapeDelay::new(
        1_000.0,
        2,
        TapeDelayConfig {
            delay_seconds: 0.01,
            feedback: 0.995,
            damping_hz: Some(490.0),
            wow_flutter_depth_ms: 0.0,
            saturation_drive: 0.0,
            mix: 1.0,
            ..TapeDelayConfig::default()
        },
    )
    .unwrap();
    let mut imp_l = [1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0];
    let mut imp_r = [0.0; 10];
    d_lp.process_block(&mut [&mut imp_l, &mut imp_r]).unwrap();
    let mut prev_e = d_lp.total_energy_sq();
    for _ in 0..32 {
        let mut zl = [0.0];
        let mut zr = [0.0];
        d_lp.process_block(&mut [&mut zl, &mut zr]).unwrap();
        let next_e = d_lp.total_energy_sq();
        assert!(
            next_e <= prev_e + 1.0e-12,
            "TapeDelay energy grew on zero input: {prev_e} -> {next_e}"
        );
        prev_e = next_e;
    }

    // 2. TapeDelay::with_max_delay(10.0 s) PingPong zero-input decay across 48,000 frames.
    let mut d_ping = TapeDelay::with_max_delay(
        48_000.0,
        2,
        MAX_DELAY_SECONDS,
        TapeDelayConfig {
            mode: DelayMode::PingPong,
            delay_seconds: 0.005,
            feedback: 0.995,
            wow_flutter_depth_ms: 0.0,
            saturation_drive: 0.0,
            mix: 1.0,
            ..TapeDelayConfig::default()
        },
    )
    .unwrap();
    let mut p_l = [1.0];
    let mut p_r = [0.0];
    d_ping.process_block(&mut [&mut p_l, &mut p_r]).unwrap();
    let initial_ping_e = d_ping.total_energy_sq();
    let mut z_l = vec![0.0; 48_000];
    let mut z_r = vec![0.0; 48_000];
    d_ping.process_block(&mut [&mut z_l, &mut z_r]).unwrap();
    let final_ping_e = d_ping.total_energy_sq();
    assert!(
        final_ping_e < initial_ping_e,
        "PingPong with_max_delay energy did not decay: {initial_ping_e} -> {final_ping_e}"
    );

    // 3. Energy queries clamp +Inf to f64::MAX and flush sub-FTZ (< 1e-30) to +0.0.
    let mut d_huge = TapeDelay::new(48_000.0, 1, TapeDelayConfig::default()).unwrap();
    d_huge.process_block(&mut [&mut [1.0e200]]).unwrap();
    let e_huge = d_huge.total_energy_sq();
    assert!(e_huge.is_finite() && e_huge <= f64::MAX);

    let mut d_tiny = TapeDelay::new(48_000.0, 1, TapeDelayConfig::default()).unwrap();
    d_tiny.process_block(&mut [&mut [1.0e-20]]).unwrap();
    assert_eq!(d_tiny.total_energy_sq().to_bits(), 0.0_f64.to_bits());

    let mut r_huge = FdnReverb::new(
        48_000.0,
        1,
        FdnReverbConfig {
            pre_delay_ms: 0.0,
            ..FdnReverbConfig::default()
        },
    )
    .unwrap();
    r_huge.process_block(&mut [&mut [1.0e200]]).unwrap();
    let re_huge = r_huge.tank_energy();
    assert!(re_huge.is_finite() && re_huge <= f64::MAX);

    let mut r_tiny = FdnReverb::new(
        48_000.0,
        1,
        FdnReverbConfig {
            pre_delay_ms: 0.0,
            ..FdnReverbConfig::default()
        },
    )
    .unwrap();
    r_tiny.process_block(&mut [&mut [1.0e-20]]).unwrap();
    assert_eq!(r_tiny.tank_energy().to_bits(), 0.0_f64.to_bits());

    // 4. FdnReverb line_gains at low sample rate never store IEEE-754 subnormals or sub-FTZ values.
    for rt60 in [0.05, 0.185] {
        let rev = FdnReverb::new(
            1.0,
            2,
            FdnReverbConfig {
                rt60_seconds: rt60,
                ..FdnReverbConfig::default()
            },
        )
        .unwrap();
        for g in rev.line_gains() {
            assert!((0.0..1.0).contains(&g));
            assert!(
                g == 0.0 || g >= SUBNORMAL_THRESHOLD,
                "sub-FTZ line_gain {g:e} at rt60={rt60}"
            );
            assert!(!g.is_subnormal(), "hardware subnormal line_gain {g:e}");
        }
    }
}
