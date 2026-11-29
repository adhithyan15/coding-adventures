//! Dedicated hostile-input security test suite for `synth-subtractive` (`SYN01`).
//! Covers CWE-20, CWE-190, CWE-369, CWE-400, CWE-674, and CWE-681, plus
//! strict transactional error atomicity and FTZ coefficient/state hygiene.

use synth_subtractive::{
    flush_denormal, AdsrConfig, AdsrEnvelope, AdsrStage, FilterMode, LadderFilter,
    LadderFilterConfig, Lfo, LfoConfig, LfoWaveform, OscWaveform, PolyBlepOscConfig,
    PolyBlepOscillator, StealPolicy, SubtractiveSynth, SubtractiveSynthConfig, SynthError,
    VoiceAllocator, ZdfSvfConfig, ZdfSvfFilter, MAX_BLOCK_FRAMES, MAX_UNISON, MAX_VOICES,
    SUBNORMAL_THRESHOLD,
};

#[test]
fn hostile_cwe_20_369_400_sample_rate_and_block_limits() {
    for bad_sr in [
        0.0,
        -0.0,
        -48_000.0,
        0.5,
        384_000.01,
        f64::NAN,
        f64::INFINITY,
        f64::NEG_INFINITY,
    ] {
        assert!(PolyBlepOscillator::new(bad_sr, PolyBlepOscConfig::default()).is_err());
        assert!(ZdfSvfFilter::new(bad_sr, ZdfSvfConfig::default()).is_err());
        assert!(LadderFilter::new(bad_sr, LadderFilterConfig::default()).is_err());
        assert!(AdsrEnvelope::new(bad_sr, AdsrConfig::default()).is_err());
        assert!(Lfo::new(bad_sr, LfoConfig::default()).is_err());
        assert!(SubtractiveSynth::new(bad_sr, SubtractiveSynthConfig::default()).is_err());
    }

    assert!(matches!(
        PolyBlepOscillator::new(0.0, PolyBlepOscConfig::default()),
        Err(SynthError::ZeroDivision {
            field: "sample_rate_hz"
        })
    ));

    // CWE-400: block frames > MAX_BLOCK_FRAMES rejected fail-closed.
    let mut osc = PolyBlepOscillator::new(48_000.0, PolyBlepOscConfig::default()).unwrap();
    let mut too_long = vec![99.0; MAX_BLOCK_FRAMES + 1];
    assert!(matches!(
        osc.process_block(&mut too_long),
        Err(SynthError::LimitExceeded {
            limit: "MAX_BLOCK_FRAMES",
            ..
        })
    ));
    assert!(too_long.iter().all(|&v| v == 99.0));

    // Zero frames is safe and non-mutating.
    let mut empty: [f64; 0] = [];
    osc.process_block(&mut empty).unwrap();
    let mut empty_l: [f64; 0] = [];
    let mut empty_r: [f64; 0] = [];
    osc.render_stereo_block(&mut empty_l, &mut empty_r).unwrap();

    // Shape mismatch on stereo render.
    let mut l = [1.0; 16];
    let mut r = [2.0; 15];
    assert!(matches!(
        osc.render_stereo_block(&mut l, &mut r),
        Err(SynthError::ShapeMismatch { .. })
    ));
}

#[test]
fn hostile_cwe_20_oscillator_pwm_unison_and_nyquist() {
    let sr = 48_000.0;
    for bad_duty in [0.0499, 0.9501, -0.5, 1.5, f64::NAN, f64::INFINITY] {
        assert!(PolyBlepOscillator::new(
            sr,
            PolyBlepOscConfig {
                duty_cycle: bad_duty,
                ..PolyBlepOscConfig::default()
            }
        )
        .is_err());
    }
    for ok_duty in [0.05, 0.5, 0.95] {
        assert!(PolyBlepOscillator::new(
            sr,
            PolyBlepOscConfig {
                waveform: OscWaveform::Square,
                duty_cycle: ok_duty,
                ..PolyBlepOscConfig::default()
            }
        )
        .is_ok());
    }

    assert!(matches!(
        PolyBlepOscillator::new(
            sr,
            PolyBlepOscConfig {
                unison_voices: 0,
                ..PolyBlepOscConfig::default()
            }
        ),
        Err(SynthError::ZeroDimension { field: "unison" })
    ));
    assert!(matches!(
        PolyBlepOscillator::new(
            sr,
            PolyBlepOscConfig {
                unison_voices: MAX_UNISON + 1,
                ..PolyBlepOscConfig::default()
            }
        ),
        Err(SynthError::LimitExceeded {
            limit: "MAX_UNISON",
            ..
        })
    ));

    for bad_freq in [0.0, -100.0, 0.005, 0.496 * sr, f64::NAN, f64::INFINITY] {
        assert!(PolyBlepOscillator::new(
            sr,
            PolyBlepOscConfig {
                freq_hz: bad_freq,
                ..PolyBlepOscConfig::default()
            }
        )
        .is_err());
    }
    for bad_detune in [-1.0, 1200.1, f64::NAN, f64::INFINITY] {
        assert!(PolyBlepOscillator::new(
            sr,
            PolyBlepOscConfig {
                detune_cents: bad_detune,
                ..PolyBlepOscConfig::default()
            }
        )
        .is_err());
    }
    for bad_spread in [-0.01, 1.01, f64::NAN, f64::NEG_INFINITY] {
        assert!(PolyBlepOscillator::new(
            sr,
            PolyBlepOscConfig {
                stereo_spread: bad_spread,
                ..PolyBlepOscConfig::default()
            }
        )
        .is_err());
    }
}

#[test]
fn hostile_cwe_20_filter_cutoff_resonance_drive_and_non_subnormal_coeffs() {
    let sr = 48_000.0;
    for bad_fc in [0.0, -20.0, 19.999, 0.4501 * sr, f64::NAN, f64::INFINITY] {
        assert!(ZdfSvfFilter::new(
            sr,
            ZdfSvfConfig {
                cutoff_hz: bad_fc,
                ..ZdfSvfConfig::default()
            }
        )
        .is_err());
        assert!(LadderFilter::new(
            sr,
            LadderFilterConfig {
                cutoff_hz: bad_fc,
                ..LadderFilterConfig::default()
            }
        )
        .is_err());
    }

    // Sample rate too low to support >= 20 Hz <= 0.45 * sr must reject cleanly.
    assert!(ZdfSvfFilter::new(
        40.0,
        ZdfSvfConfig {
            cutoff_hz: 20.0,
            ..ZdfSvfConfig::default()
        }
    )
    .is_err());

    for bad_res in [-0.01, 0.996, 1.0, f64::NAN, f64::INFINITY] {
        assert!(ZdfSvfFilter::new(
            sr,
            ZdfSvfConfig {
                resonance: bad_res,
                ..ZdfSvfConfig::default()
            }
        )
        .is_err());
    }
    for bad_res in [-0.01, 0.991, 1.0, f64::NAN, f64::INFINITY] {
        assert!(LadderFilter::new(
            sr,
            LadderFilterConfig {
                resonance: bad_res,
                ..LadderFilterConfig::default()
            }
        )
        .is_err());
    }
    for bad_drv in [0.0, 0.09, -1.0, 10.01, f64::NAN, f64::INFINITY] {
        assert!(ZdfSvfFilter::new(
            sr,
            ZdfSvfConfig {
                drive: bad_drv,
                ..ZdfSvfConfig::default()
            }
        )
        .is_err());
        assert!(LadderFilter::new(
            sr,
            LadderFilterConfig {
                drive: bad_drv,
                ..LadderFilterConfig::default()
            }
        )
        .is_err());
    }

    // Stored filter coefficients must never be hardware IEEE-754 subnormals.
    for test_sr in [45.0, 1000.0, 48_000.0, 384_000.0] {
        for fc in [20.0, 0.45 * test_sr] {
            let svf = ZdfSvfFilter::new(
                test_sr,
                ZdfSvfConfig {
                    cutoff_hz: fc,
                    resonance: 0.995,
                    drive: 10.0,
                    mode: FilterMode::Lowpass,
                },
            )
            .unwrap();
            let g = svf.g_coeff();
            assert!(g == 0.0 || g >= SUBNORMAL_THRESHOLD);

            let lad = LadderFilter::new(
                test_sr,
                LadderFilterConfig {
                    cutoff_hz: fc,
                    resonance: 0.99,
                    drive: 10.0,
                    mode: FilterMode::Lowpass,
                },
            )
            .unwrap();
            let lg = lad.g_coeff();
            assert!(lg == 0.0 || lg >= SUBNORMAL_THRESHOLD);
        }
    }
}

#[test]
fn hostile_cwe_190_681_extreme_finite_samples_and_ftz() {
    let extreme_inputs = [
        f64::MAX,
        -f64::MAX,
        1.0e250,
        -1.0e250,
        1.0e-310,
        -1.0e-310,
        5.0e-324,
        -0.0,
        0.0,
        1.0,
        -1.0,
    ];

    for mode in [
        FilterMode::Lowpass,
        FilterMode::Highpass,
        FilterMode::Bandpass,
        FilterMode::Notch,
    ] {
        let mut svf = ZdfSvfFilter::new(
            48_000.0,
            ZdfSvfConfig {
                mode,
                cutoff_hz: 0.45 * 48_000.0,
                resonance: 0.995,
                drive: 10.0,
            },
        )
        .unwrap();
        let mut ladder = LadderFilter::new(
            48_000.0,
            LadderFilterConfig {
                mode,
                cutoff_hz: 0.45 * 48_000.0,
                resonance: 0.99,
                drive: 10.0,
            },
        )
        .unwrap();

        let mut out_svf = vec![0.0; extreme_inputs.len()];
        let mut out_lad = vec![0.0; extreme_inputs.len()];
        svf.process_block(&extreme_inputs, &mut out_svf).unwrap();
        ladder.process_block(&extreme_inputs, &mut out_lad).unwrap();

        for &y in out_svf.iter().chain(&out_lad) {
            assert!(y.is_finite());
            assert!(y == 0.0 || y.abs() >= SUBNORMAL_THRESHOLD);
            if y == 0.0 {
                assert!(!y.is_sign_negative());
            }
        }
        let e_svf = svf.total_energy_sq();
        let e_lad = ladder.total_energy_sq();
        assert!(e_svf.is_finite() && (e_svf == 0.0 || e_svf >= SUBNORMAL_THRESHOLD));
        assert!(e_lad.is_finite() && (e_lad == 0.0 || e_lad >= SUBNORMAL_THRESHOLD));
    }

    // Direct FTZ verification on subnormals and negative zero.
    assert_eq!(flush_denormal(5.0e-324).unwrap().to_bits(), 0.0_f64.to_bits());
    assert_eq!(flush_denormal(-0.0).unwrap().to_bits(), 0.0_f64.to_bits());
    assert_eq!(flush_denormal(1.0e-31).unwrap().to_bits(), 0.0_f64.to_bits());
    assert!(matches!(
        flush_denormal(f64::NAN),
        Err(SynthError::NonFiniteOutput)
    ));
}

#[test]
fn hostile_transactional_atomicity_on_mid_block_error() {
    let mut svf = ZdfSvfFilter::new(48_000.0, ZdfSvfConfig::default()).unwrap();
    let _ = svf.process_sample(0.75).unwrap();
    let svf_before = svf.clone();

    let bad_input = [0.5, -0.5, f64::NAN, 0.25];
    let mut sentinel_out = [42.5; 4];
    assert!(matches!(
        svf.process_block(&bad_input, &mut sentinel_out),
        Err(SynthError::NonFiniteInput { field: "sample" })
    ));
    assert_eq!(sentinel_out, [42.5; 4]);
    assert_eq!(svf.total_energy_sq(), svf_before.total_energy_sq());

    let mut lad = LadderFilter::new(48_000.0, LadderFilterConfig::default()).unwrap();
    let _ = lad.process_sample(0.75).unwrap();
    let lad_before = lad.clone();
    let mut in_place_sentinel = [0.5, -0.5, f64::INFINITY, 0.25];
    assert!(matches!(
        lad.process_block_in_place(&mut in_place_sentinel),
        Err(SynthError::NonFiniteInput { field: "sample" })
    ));
    assert_eq!(in_place_sentinel[0], 0.5);
    assert_eq!(in_place_sentinel[1], -0.5);
    assert!(in_place_sentinel[2].is_infinite());
    assert_eq!(in_place_sentinel[3], 0.25);
    assert_eq!(lad.total_energy_sq(), lad_before.total_energy_sq());

    // SubtractiveSynth transactional guard on length mismatch & oversized block.
    let mut synth = SubtractiveSynth::new(48_000.0, SubtractiveSynthConfig::default()).unwrap();
    synth.note_on(0, 60, 0.8).unwrap();
    let mut l = vec![-7.25; 64];
    let mut r = vec![-7.25; 63];
    assert!(matches!(
        synth.render_block(&mut l, &mut r),
        Err(SynthError::ShapeMismatch { .. })
    ));
    assert!(l.iter().all(|&x| x == -7.25));
    assert!(r.iter().all(|&x| x == -7.25));
    assert_eq!(synth.active_voices(), 1);
}

#[test]
fn hostile_cwe_20_400_voice_allocator_and_mpe_bounds() {
    assert!(matches!(
        VoiceAllocator::new(0, StealPolicy::Oldest),
        Err(SynthError::ZeroDimension {
            field: "max_voices"
        })
    ));
    assert!(matches!(
        VoiceAllocator::new(MAX_VOICES + 1, StealPolicy::Oldest),
        Err(SynthError::LimitExceeded {
            limit: "MAX_VOICES",
            ..
        })
    ));

    let mut synth = SubtractiveSynth::new(
        48_000.0,
        SubtractiveSynthConfig {
            max_voices: MAX_VOICES,
            ..SubtractiveSynthConfig::default()
        },
    )
    .unwrap();

    assert!(synth.note_on(16, 60, 0.8).is_err());
    assert!(synth.note_on(0, 128, 0.8).is_err());
    assert!(synth.note_on(0, 60, -0.1).is_err());
    assert!(synth.note_on(0, 60, 1.1).is_err());
    assert!(synth.note_on(0, 60, f64::NAN).is_err());

    assert!(synth.set_pitch_bend(0, 96.01).is_err());
    assert!(synth.set_pitch_bend(0, -96.01).is_err());
    assert!(synth.set_pitch_bend(0, f64::NAN).is_err());
    assert!(synth.set_aftertouch(0, 1.01).is_err());
    assert!(synth.set_cc74(0, -0.01).is_err());

    // Extreme MIDI notes (0 and 127) with ±96 semitone MPE pitch bend stay finite & bounded.
    synth.note_on(0, 0, 1.0).unwrap();
    synth.set_pitch_bend(0, -96.0).unwrap();
    synth.note_on(1, 127, 1.0).unwrap();
    synth.set_pitch_bend(1, 96.0).unwrap();
    let (mut l, mut r) = (vec![0.0; 256], vec![0.0; 256]);
    synth.render_block(&mut l, &mut r).unwrap();
    assert!(l.iter().chain(&r).all(|x| x.is_finite()));

    // Velocity 0.0 triggers note_off per MIDI spec.
    synth.note_on(0, 0, 0.0).unwrap();
    assert!(!synth.voice_slots()[0].held);
}

#[test]
fn hostile_cwe_674_adsr_lfo_bounds_and_zero_duration_guards() {
    let sr = 48_000.0;
    for bad_t in [-0.01, 60.01, f64::NAN, f64::INFINITY] {
        assert!(AdsrEnvelope::new(
            sr,
            AdsrConfig {
                attack_seconds: bad_t,
                ..AdsrConfig::default()
            }
        )
        .is_err());
        assert!(AdsrEnvelope::new(
            sr,
            AdsrConfig {
                decay_seconds: bad_t,
                ..AdsrConfig::default()
            }
        )
        .is_err());
        assert!(AdsrEnvelope::new(
            sr,
            AdsrConfig {
                release_seconds: bad_t,
                ..AdsrConfig::default()
            }
        )
        .is_err());
    }
    for bad_sus in [-0.01, 1.01, f64::NAN] {
        assert!(AdsrEnvelope::new(
            sr,
            AdsrConfig {
                sustain_level: bad_sus,
                ..AdsrConfig::default()
            }
        )
        .is_err());
    }
    for bad_rate in [-0.01, 100.01, f64::NAN, f64::INFINITY] {
        assert!(Lfo::new(
            sr,
            LfoConfig {
                rate_hz: bad_rate,
                ..LfoConfig::default()
            }
        )
        .is_err());
    }

    // Zero-duration ADSR transitions cleanly without division by zero.
    let mut env = AdsrEnvelope::new(
        sr,
        AdsrConfig {
            attack_seconds: 0.0,
            decay_seconds: 0.0,
            sustain_level: 0.6,
            release_seconds: 0.0,
        },
    )
    .unwrap();
    env.trigger(true);
    assert_eq!(env.stage(), AdsrStage::Sustain);
    assert_eq!(env.next_sample(), 0.6);
    env.release();
    assert_eq!(env.stage(), AdsrStage::Idle);
    assert_eq!(env.next_sample(), 0.0);

    let mut lfo = Lfo::new(
        sr,
        LfoConfig {
            waveform: LfoWaveform::SampleAndHold,
            rate_hz: 10.0,
            bipolar: false,
            seed: 7,
        },
    )
    .unwrap();
    for _ in 0..10_000 {
        let v = lfo.next_sample();
        assert!((0.0..=1.0).contains(&v));
    }
}

#[test]
fn regression_adsr_ultra_short_attack_mpe_isolation_and_set_amp_level_validation() {
    // 1. Ultra-short non-zero attack_seconds must not overflow 1/(t*sr) -> +Inf -> 0.0.
    let mut env = AdsrEnvelope::new(
        1.0,
        AdsrConfig {
            attack_seconds: 1.0e-309,
            decay_seconds: 0.0,
            sustain_level: 0.75,
            release_seconds: 0.0,
        },
    )
    .unwrap();
    env.trigger(true);
    assert_eq!(env.stage(), AdsrStage::Sustain);
    assert_eq!(env.next_sample(), 0.75);

    let mut synth = SubtractiveSynth::new(
        48_000.0,
        SubtractiveSynthConfig {
            amp_adsr: AdsrConfig {
                attack_seconds: 1.0e-314,
                decay_seconds: 0.05,
                sustain_level: 0.8,
                release_seconds: 0.1,
            },
            ..SubtractiveSynthConfig::default()
        },
    )
    .unwrap();
    synth.note_on(0, 69, 1.0).unwrap();
    let (mut l, mut r) = (vec![0.0; 128], vec![0.0; 128]);
    synth.render_block(&mut l, &mut r).unwrap();
    assert!(l.iter().any(|&s| s.abs() > 1.0e-3));

    // 2. Cross-channel MPE isolation in VoiceAllocator.
    let mut alloc = VoiceAllocator::new(2, StealPolicy::Oldest).unwrap();
    let (s0, _) = alloc.allocate(1, 60, 0.8).unwrap();
    alloc.set_channel_pitch_bend(1, 48.0).unwrap();
    alloc.set_channel_aftertouch(1, 0.95).unwrap();
    alloc.set_channel_cc74(1, 0.88).unwrap();
    alloc.release(1, 60).unwrap();
    alloc.mark_idle(s0);

    let (s_new, _) = alloc.allocate(2, 64, 0.8).unwrap();
    assert_eq!(alloc.slots()[s_new].pitch_bend_semitones, 0.0);
    assert_eq!(alloc.slots()[s_new].aftertouch, 0.0);
    assert_eq!(alloc.slots()[s_new].cc74, 0.0);

    // 3. Polyphonic key aftertouch preserved across subsequent note_on on same channel.
    let mut mpe_synth =
        SubtractiveSynth::new(48_000.0, SubtractiveSynthConfig::default()).unwrap();
    mpe_synth.note_on(0, 60, 0.8).unwrap();
    mpe_synth.set_note_aftertouch(0, 60, 0.92).unwrap();
    mpe_synth.note_on(0, 64, 0.8).unwrap();
    assert_eq!(mpe_synth.voice_slots()[0].aftertouch, 0.92);
    assert_eq!(mpe_synth.voice_slots()[1].aftertouch, 0.0);

    // 4. VoiceAllocator::set_amp_level validates slot, range, finiteness, and FTZ.
    let mut q_alloc = VoiceAllocator::new(2, StealPolicy::Quietest).unwrap();
    q_alloc.allocate(0, 60, 0.8).unwrap();
    q_alloc.allocate(0, 64, 0.8).unwrap();
    q_alloc.set_amp_level(0, 0.95).unwrap();
    q_alloc.set_amp_level(1, 0.25).unwrap();
    assert!(q_alloc.set_amp_level(1, f64::NAN).is_err());
    assert!(q_alloc.set_amp_level(1, -0.01).is_err());
    assert!(q_alloc.set_amp_level(1, 1.01).is_err());
    assert!(q_alloc.set_amp_level(2, 0.5).is_err());
    q_alloc.set_amp_level(1, 1.0e-31).unwrap();
    assert_eq!(q_alloc.slots()[1].amp_level, 0.0);
    assert_eq!(q_alloc.allocate(0, 67, 0.8).unwrap(), (1, true));
}
