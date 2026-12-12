//! Hostile input tests proving CWE-20, CWE-190, CWE-369, CWE-400, CWE-674, CWE-681,
//! and CWE-835 resilience plus atomic error non-mutation in `daw-mixer` (`DAW02`).

use daw_mixer::{
    checked_sample_count, constant_power_gains, db_to_linear, f64_to_f32_audio, f64_to_f32_finite,
    f64_to_i16_pcm, flush_denormal, linear_to_db, AudioBlock, AutomationCurve, AutomationLane,
    AutomationPoint, AuxSend, ChannelStrip, MeterDetector, MixerError, SafetyLimiter,
    SafetyLimiterConfig, SoloMode, StudioMixer, MAX_AUTOMATION_POINTS, MAX_BLOCK_FRAMES, MAX_BUSES,
    MAX_CHANNELS, MAX_GAIN_DB, MAX_GAIN_LINEAR, MAX_LOOKAHEAD_SECONDS, MAX_SAMPLE_RATE_HZ,
    MAX_SENDS, MAX_STRIPS, MIN_GAIN_DB, MIN_RELEASE_SECONDS,
};

const NON_FINITES: [f64; 3] = [f64::NAN, f64::INFINITY, f64::NEG_INFINITY];

#[test]
fn hostile_cwe_20_non_finite_out_of_range_and_ftz_hygiene() {
    for bad in NON_FINITES {
        assert!(matches!(
            flush_denormal(bad),
            Err(MixerError::NonFiniteOutput)
        ));
        assert!(matches!(
            AudioBlock::new(2, 16, bad),
            Err(MixerError::NonFiniteInput {
                field: "sample_rate_hz"
            })
        ));
        assert!(matches!(
            AudioBlock::from_channels(48_000.0, &[&[0.0, bad]]),
            Err(MixerError::NonFiniteInput { field: "sample" })
        ));
        assert!(matches!(
            AudioBlock::from_interleaved_f64(1, 2, 48_000.0, &[0.1, bad]),
            Err(MixerError::NonFiniteInput { field: "sample" })
        ));
        assert!(matches!(
            db_to_linear(bad),
            Err(MixerError::NonFiniteInput { field: "gain_db" })
        ));
        assert!(matches!(
            linear_to_db(bad),
            Err(MixerError::NonFiniteInput {
                field: "gain_linear"
            })
        ));
        assert!(matches!(
            constant_power_gains(bad),
            Err(MixerError::NonFiniteInput { field: "pan" })
        ));
        assert!(matches!(
            AutomationLane::new(bad),
            Err(MixerError::NonFiniteInput {
                field: "default_value"
            })
        ));
        assert!(matches!(
            SafetyLimiter::new(
                2,
                48_000.0,
                SafetyLimiterConfig {
                    ceiling_linear: bad,
                    ..SafetyLimiterConfig::default()
                }
            ),
            Err(MixerError::NonFiniteInput {
                field: "ceiling_linear"
            })
        ));
        assert!(matches!(
            f64_to_f32_audio(bad),
            Err(MixerError::NonFiniteInput { field: "sample" })
        ));
        assert!(matches!(
            f64_to_f32_finite(bad),
            Err(MixerError::NonFiniteInput { field: "sample" })
        ));
        assert!(matches!(
            f64_to_i16_pcm(bad),
            Err(MixerError::NonFiniteInput { field: "sample" })
        ));
    }

    for bad_f32 in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
        assert!(matches!(
            AudioBlock::from_interleaved_f32(1, 2, 48_000.0, &[0.0, bad_f32]),
            Err(MixerError::NonFiniteInput { field: "sample" })
        ));
    }

    // Subnormals and -0.0 flush to canonical +0.0
    let subnormals = [-0.0_f64, 1.0e-310, -1.0e-310, 1.0e-35, -1.0e-35];
    for s in subnormals {
        let flushed = flush_denormal(s).unwrap();
        assert_eq!(flushed.to_bits(), 0.0_f64.to_bits());
    }
    let blk = AudioBlock::from_channels(48_000.0, &[&subnormals]).unwrap();
    for &v in blk.samples() {
        assert_eq!(v.to_bits(), 0.0_f64.to_bits());
    }

    // Out-of-range domain parameters
    assert!(matches!(
        db_to_linear(MIN_GAIN_DB - 0.1),
        Err(MixerError::OutOfRange {
            field: "gain_db",
            ..
        })
    ));
    assert!(matches!(
        db_to_linear(MAX_GAIN_DB + 0.1),
        Err(MixerError::OutOfRange {
            field: "gain_db",
            ..
        })
    ));
    assert!(matches!(
        constant_power_gains(-1.001),
        Err(MixerError::OutOfRange { field: "pan", .. })
    ));
    assert!(matches!(
        constant_power_gains(1.001),
        Err(MixerError::OutOfRange { field: "pan", .. })
    ));
    assert!(matches!(
        SafetyLimiter::new(
            2,
            48_000.0,
            SafetyLimiterConfig {
                ceiling_linear: 0.0,
                ..SafetyLimiterConfig::default()
            }
        ),
        Err(MixerError::OutOfRange {
            field: "ceiling_linear",
            ..
        })
    ));
    assert!(matches!(
        SafetyLimiter::new(
            2,
            48_000.0,
            SafetyLimiterConfig {
                release_seconds: MIN_RELEASE_SECONDS * 0.5,
                ..SafetyLimiterConfig::default()
            }
        ),
        Err(MixerError::OutOfRange {
            field: "release_seconds",
            ..
        })
    ));

    // Non-monotonic automation timestamps rejected
    let bad_pts = [
        AutomationPoint {
            time_seconds: 1.0,
            value: 0.0,
            curve: AutomationCurve::Linear,
        },
        AutomationPoint {
            time_seconds: 0.999,
            value: 1.0,
            curve: AutomationCurve::Linear,
        },
    ];
    assert!(matches!(
        AutomationLane::from_points(0.0, &bad_pts),
        Err(MixerError::NonMonotonicTime { index: 1 })
    ));
}

#[test]
fn hostile_cwe_369_zero_divisors_and_zero_dimensions_rejected() {
    assert!(matches!(
        AudioBlock::new(2, 16, 0.0),
        Err(MixerError::ZeroDivision {
            field: "sample_rate_hz"
        })
    ));
    assert!(matches!(
        AudioBlock::new(0, 16, 48_000.0),
        Err(MixerError::ZeroDimension { field: "channels" })
    ));
    assert!(matches!(
        AudioBlock::new(2, 0, 48_000.0),
        Err(MixerError::ZeroDimension { field: "frames" })
    ));
    assert!(matches!(
        linear_to_db(0.0),
        Err(MixerError::ZeroDivision {
            field: "gain_linear"
        })
    ));

    // Equal timestamps in AutomationLane (dt == 0.0) must not divide by zero or emit NaN
    let lane = AutomationLane::from_points(
        0.0,
        &[
            AutomationPoint {
                time_seconds: 0.5,
                value: 0.2,
                curve: AutomationCurve::Linear,
            },
            AutomationPoint {
                time_seconds: 0.5,
                value: 0.8,
                curve: AutomationCurve::Exponential,
            },
            AutomationPoint {
                time_seconds: 1.0,
                value: 1.0,
                curve: AutomationCurve::Linear,
            },
        ],
    )
    .unwrap();
    let v = lane.value_at_time(0.5).unwrap();
    assert!((v - 0.8).abs() < 1e-12);
}

#[test]
fn hostile_cwe_190_overflow_safe_sizing_automation_and_rms() {
    assert!(checked_sample_count(MAX_CHANNELS, MAX_BLOCK_FRAMES).is_ok());
    assert!(matches!(
        checked_sample_count(usize::MAX, 2),
        Err(MixerError::LimitExceeded {
            limit: "MAX_CHANNELS",
            ..
        })
    ));

    // Opposite extreme finite automation endpoints must not overflow (v1 - v0)
    let lane = AutomationLane::from_points(
        0.0,
        &[
            AutomationPoint {
                time_seconds: 0.0,
                value: -f64::MAX,
                curve: AutomationCurve::Linear,
            },
            AutomationPoint {
                time_seconds: 1.0,
                value: f64::MAX,
                curve: AutomationCurve::Linear,
            },
        ],
    )
    .unwrap();
    let mid = lane.value_at_time(0.5).unwrap();
    assert!(mid.is_finite());

    // Overflow-safe RMS on large finite samples (1e200 * 1e200 would overflow raw f64)
    let big = AudioBlock::from_channels(48_000.0, &[&[1.0e200, -1.0e200]]).unwrap();
    let snap = MeterDetector::measure_block(&big).unwrap();
    assert!(snap.rms.is_finite());
    assert!((snap.rms - 1.0e200).abs() / 1.0e200 < 1e-12);
}

#[test]
fn hostile_cwe_400_resource_limits_enforced() {
    assert!(matches!(
        AudioBlock::new(MAX_CHANNELS + 1, 16, 48_000.0),
        Err(MixerError::LimitExceeded {
            limit: "MAX_CHANNELS",
            ..
        })
    ));
    assert!(matches!(
        AudioBlock::new(2, MAX_BLOCK_FRAMES + 1, 48_000.0),
        Err(MixerError::LimitExceeded {
            limit: "MAX_BLOCK_FRAMES",
            ..
        })
    ));
    assert!(matches!(
        AudioBlock::new(2, 16, MAX_SAMPLE_RATE_HZ + 1.0),
        Err(MixerError::OutOfRange {
            field: "sample_rate_hz",
            ..
        })
    ));
    assert!(matches!(
        StudioMixer::new(2, 16, 48_000.0, MAX_BUSES + 1),
        Err(MixerError::LimitExceeded {
            limit: "MAX_BUSES",
            ..
        })
    ));
    assert!(matches!(
        SafetyLimiter::new(
            2,
            48_000.0,
            SafetyLimiterConfig {
                lookahead_seconds: MAX_LOOKAHEAD_SECONDS + 0.001,
                ..SafetyLimiterConfig::default()
            }
        ),
        Err(MixerError::OutOfRange {
            field: "lookahead_seconds",
            ..
        })
    ));

    // MAX_STRIPS + 1
    let mut mixer = StudioMixer::new(1, 4, 48_000.0, 2).unwrap();
    for _ in 0..MAX_STRIPS {
        mixer.add_strip(ChannelStrip::new(0).unwrap()).unwrap();
    }
    assert!(matches!(
        mixer.add_strip(ChannelStrip::new(0).unwrap()),
        Err(MixerError::LimitExceeded {
            limit: "MAX_STRIPS",
            ..
        })
    ));

    // MAX_SENDS + 1 across mixer
    let mut mixer2 = StudioMixer::new(1, 4, 48_000.0, 2).unwrap();
    mixer2.add_strip(ChannelStrip::new(0).unwrap()).unwrap();
    for _ in 0..MAX_SENDS {
        mixer2
            .add_strip_send(0, AuxSend::new(1, 0.1, false).unwrap())
            .unwrap();
    }
    assert!(matches!(
        mixer2.add_strip_send(0, AuxSend::new(1, 0.1, false).unwrap()),
        Err(MixerError::LimitExceeded {
            limit: "MAX_SENDS",
            ..
        })
    ));

    // MAX_AUTOMATION_POINTS + 1
    let mut pts = Vec::with_capacity(MAX_AUTOMATION_POINTS);
    for i in 0..MAX_AUTOMATION_POINTS {
        pts.push(AutomationPoint {
            time_seconds: (i as f64) * 0.001,
            value: 0.5,
            curve: AutomationCurve::Linear,
        });
    }
    let mut lane = AutomationLane::from_points(0.0, &pts).unwrap();
    assert!(matches!(
        lane.add_point(AutomationPoint {
            time_seconds: 100.0,
            value: 1.0,
            curve: AutomationCurve::Linear,
        }),
        Err(MixerError::LimitExceeded {
            limit: "MAX_AUTOMATION_POINTS",
            ..
        })
    ));
}

#[test]
fn hostile_cwe_674_835_routing_cycles_rejected_and_deep_chain_iterative() {
    let mut mixer = StudioMixer::new(2, 4, 48_000.0, MAX_BUSES).unwrap();
    // Build maximal 32-bus acyclic chain: 31 -> 30 -> ... -> 1 -> 0
    for b in 1..MAX_BUSES {
        mixer.set_bus_parent(b, Some(b - 1)).unwrap();
    }
    assert_eq!(mixer.topo_order().len(), MAX_BUSES);

    // Self-loop rejected
    assert!(matches!(
        mixer.set_bus_parent(5, Some(5)),
        Err(MixerError::CycleDetected { .. })
    ));
    assert!(matches!(
        mixer.add_bus_send(5, AuxSend::new(5, 0.5, false).unwrap()),
        Err(MixerError::CycleDetected { .. })
    ));

    // Closing 32-hop cycle 0 -> 31 must fail atomically
    let prev_buses = mixer.buses().to_vec();
    let prev_order = mixer.topo_order().to_vec();
    assert!(matches!(
        mixer.set_bus_parent(0, Some(MAX_BUSES - 1)),
        Err(MixerError::CycleDetected { .. })
    ));
    assert_eq!(mixer.buses(), prev_buses.as_slice());
    assert_eq!(mixer.topo_order(), prev_order.as_slice());

    // Bus send cycle 1 -> 10 (when 10 -> ... -> 1) must fail atomically
    assert!(matches!(
        mixer.add_bus_send(1, AuxSend::new(10, 0.5, true).unwrap()),
        Err(MixerError::CycleDetected { .. })
    ));
    assert_eq!(mixer.buses(), prev_buses.as_slice());

    // Process deep 32-bus chain iteratively with 1 strip at bus 31
    let mut strip = ChannelStrip::new(MAX_BUSES - 1).unwrap();
    strip.set_gain_linear(1.0).unwrap();
    strip.set_pan(-1.0).unwrap();
    mixer.add_strip(strip).unwrap();
    let input = AudioBlock::from_channels(48_000.0, &[&[0.5; 4], &[0.5; 4]]).unwrap();
    let mut out = AudioBlock::new(2, 4, 48_000.0).unwrap();
    mixer.process(&[input], &mut out).unwrap();
    // Each bus applies center pan (-3 dB = 1/sqrt(2)) 32 times on L channel -> positive finite
    assert!(out.channel(0).unwrap()[0] > 0.0);
    assert!(out.channel(0).unwrap()[0].is_finite());
}

#[test]
fn hostile_cwe_681_safe_narrowing_clamps_and_rejects_non_finite() {
    // Large finite f64 clamps to f32::MAX rather than becoming f32::INFINITY
    let f_pos = f64_to_f32_finite(1.0e300).unwrap();
    assert!(f_pos.is_finite());
    assert_eq!(f_pos, f32::MAX);
    let f_neg = f64_to_f32_finite(-1.0e300).unwrap();
    assert!(f_neg.is_finite());
    assert_eq!(f_neg, -f32::MAX);

    // Normalized f32 audio clamping
    assert_eq!(f64_to_f32_audio(10.0).unwrap(), 1.0_f32);
    assert_eq!(f64_to_f32_audio(-10.0).unwrap(), -1.0_f32);
    assert_eq!(f64_to_f32_audio(-0.0).unwrap().to_bits(), 0.0_f32.to_bits());

    // PCM i16 safe narrowing bounds
    assert_eq!(f64_to_i16_pcm(100.0).unwrap(), i16::MAX);
    assert_eq!(f64_to_i16_pcm(-100.0).unwrap(), i16::MIN);
    assert_eq!(f64_to_i16_pcm(1.0).unwrap(), 32_767);
    assert_eq!(f64_to_i16_pcm(-1.0).unwrap(), -32_768);
    assert_eq!(f64_to_i16_pcm(-0.0).unwrap(), 0);
}

#[test]
fn hostile_atomic_error_paths_never_partially_mutate_outputs() {
    // 1. AudioBlock::accumulate_from preserves dst on overflow / non-finite error
    let mut dst = AudioBlock::from_channels(48_000.0, &[&[1.0, 2.0]]).unwrap();
    let overflow_src = AudioBlock::from_channels(48_000.0, &[&[1.0, f64::MAX]]).unwrap();
    let err = dst.accumulate_from(&overflow_src, 2.0).unwrap_err();
    assert!(matches!(err, MixerError::NonFiniteOutput));
    assert_eq!(dst.channel(0).unwrap(), &[1.0, 2.0]);

    // 2. AudioBlock::to_interleaved_f32 and to_interleaved_i16 preserve out on length mismatch
    let blk = AudioBlock::from_channels(48_000.0, &[&[0.5, -0.5]]).unwrap();
    let mut f32_out = [0.77_f32; 3];
    assert!(blk.to_interleaved_f32(&mut f32_out).is_err());
    assert_eq!(f32_out, [0.77_f32; 3]);

    let mut i16_out = [1234_i16; 3];
    assert!(blk.to_interleaved_i16(&mut i16_out).is_err());
    assert_eq!(i16_out, [1234_i16; 3]);

    // 3. AutomationLane::render_block preserves out on error
    let lane = AutomationLane::new(0.5).unwrap();
    let mut auto_out = [99.0_f64; 4];
    assert!(lane.render_block(f64::NAN, 48_000.0, &mut auto_out).is_err());
    assert_eq!(auto_out, [99.0_f64; 4]);

    // 4. StudioMixer::process preserves out_master when a strip input has wrong geometry or overflow
    let mut mixer = StudioMixer::new(2, 4, 48_000.0, 2).unwrap();
    let mut s0 = ChannelStrip::new(0).unwrap();
    s0.set_gain_linear(MAX_GAIN_LINEAR).unwrap();
    mixer.add_strip(s0).unwrap();
    let bad_input = AudioBlock::from_channels(48_000.0, &[&[f64::MAX; 4], &[0.0; 4]]).unwrap();
    let mut master_out = AudioBlock::from_channels(48_000.0, &[&[0.42; 4], &[-0.42; 4]]).unwrap();
    let snapshot = master_out.clone();
    assert!(mixer.process(&[bad_input], &mut master_out).is_err());
    assert_eq!(master_out, snapshot);
}

#[test]
fn hostile_mixer_global_send_cap_bus_bounds_and_exclusive_solo_enforced() {
    // 128 strips x 2 sends = 256 global sends OK; 257th rejected across strips & buses
    let mut mixer = StudioMixer::new(2, 4, 48_000.0, 2).unwrap();
    for _ in 0..MAX_STRIPS {
        let mut s = ChannelStrip::new(0).unwrap();
        s.add_send(AuxSend::new(1, 0.25, false).unwrap()).unwrap();
        s.add_send(AuxSend::new(1, 0.25, true).unwrap()).unwrap();
        mixer.add_strip(s).unwrap();
    }
    assert_eq!(mixer.total_sends(), MAX_SENDS);
    assert!(matches!(
        mixer.add_strip_send(0, AuxSend::new(1, 0.1, false).unwrap()),
        Err(MixerError::LimitExceeded {
            limit: "MAX_SENDS",
            ..
        })
    ));
    assert!(matches!(
        mixer.add_bus_send(1, AuxSend::new(0, 0.1, false).unwrap()),
        Err(MixerError::LimitExceeded {
            limit: "MAX_SENDS",
            ..
        })
    ));

    // Config-time target bus validation and SoloMode::Exclusive enforcement
    let mut m2 = StudioMixer::new(2, 4, 48_000.0, 2).unwrap();
    m2.add_strip(ChannelStrip::new(0).unwrap()).unwrap();
    m2.add_strip(ChannelStrip::new(1).unwrap()).unwrap();
    assert!(matches!(
        m2.set_strip_target_bus(0, 2),
        Err(MixerError::InvalidRouting { .. })
    ));
    assert!(matches!(
        m2.add_strip_send(0, AuxSend::new(2, 0.5, false).unwrap()),
        Err(MixerError::InvalidRouting { .. })
    ));
    m2.set_strip_gain_db(0, -6.0).unwrap();
    m2.set_strip_pan(0, -0.5).unwrap();
    m2.set_strip_mute(0, false).unwrap();
    m2.set_strip_polarity_invert(0, false).unwrap();

    m2.set_strip_solo(0, true, SoloMode::Exclusive).unwrap();
    m2.set_strip_solo(1, true, SoloMode::Exclusive).unwrap();
    assert!(!m2.strip(0).unwrap().is_soloed());
    assert!(m2.strip(1).unwrap().is_soloed());
}

#[test]
fn hostile_limiter_enforces_true_peak_ceiling_across_all_lookahead_modes() {
    let patterns: [&[f64]; 2] = [&[0.0, 0.95, 0.95, 0.0], &[0.0, 0.0, 0.95, 0.95]];
    let lookaheads = [0.0, 1.0 / 48_000.0, 0.002];
    let ceilings = [1.0, db_to_linear(-1.0).unwrap()];

    for &ceiling in &ceilings {
        for &lookahead_seconds in &lookaheads {
            for pattern in patterns {
                let mut blk = AudioBlock::from_channels(48_000.0, &[pattern, pattern]).unwrap();
                let mut limiter = SafetyLimiter::new(
                    2,
                    48_000.0,
                    SafetyLimiterConfig {
                        ceiling_linear: ceiling,
                        lookahead_seconds,
                        release_seconds: 0.05,
                    },
                )
                .unwrap();
                let tel = limiter.process_block(&mut blk).unwrap();
                assert!(
                    tel.input_true_peak > 1.0,
                    "expected input_true_peak > 1.0, got {}",
                    tel.input_true_peak
                );
                assert!(tel.output_peak <= ceiling + 1e-12);

                let post = MeterDetector::measure_block(&blk).unwrap();
                assert!(
                    post.true_peak <= ceiling + 1e-9,
                    "ceiling={ceiling} lookahead={lookahead_seconds} post_tp={}",
                    post.true_peak
                );
            }
        }
    }
}
