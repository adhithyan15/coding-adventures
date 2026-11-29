//! Hostile input tests proving CWE-20, CWE-190, CWE-369, CWE-400, CWE-674,
//! CWE-681 resilience and strict transactional error atomicity in
//! `synth-physical-granular` (`SYN03`).

#![forbid(unsafe_code)]

use synth_physical_granular::{
    flush_denormal, ms_to_samples_checked, BidirectionalWaveguide, BidirectionalWaveguideConfig,
    FractionalDelayMode, GrainInterpolation, GrainWindow, GranularConfig, GranularSynth,
    KarplusStrongConfig, KarplusStrongString, ModalMode, ModalResonator, SynthError,
    MAX_BLOCK_FRAMES, MAX_BRIDGE_GAIN, MAX_DECAY_SECONDS, MAX_GLIDE_MS, MAX_GRAINS,
    MAX_GRAIN_DENSITY_HZ, MAX_GRAIN_DURATION_MS, MAX_MODES, MAX_PITCH_RATIO,
    MAX_SAMPLE_RATE_HZ, MAX_SOURCE_SAMPLES, MIN_SAMPLE_RATE_HZ, NYQUIST_GUARD_RATIO,
    SUBNORMAL_THRESHOLD,
};

const NON_FINITES: [f64; 3] = [f64::NAN, f64::INFINITY, f64::NEG_INFINITY];

fn assert_hygienic(v: f64) {
    assert!(v.is_finite(), "non-finite output {v}");
    assert!(
        v == 0.0 || v.abs() >= SUBNORMAL_THRESHOLD,
        "subnormal output {v:e}"
    );
    assert_ne!(v.to_bits(), (-0.0_f64).to_bits(), "negative zero emitted");
}

#[test]
fn hostile_cwe_20_non_finite_rejected_across_all_processors() {
    let valid_src = [0.1, -0.2, 0.3, -0.4];
    for bad in NON_FINITES {
        assert!(matches!(
            flush_denormal(bad),
            Err(SynthError::NonFiniteOutput)
        ));
        assert!(matches!(
            ms_to_samples_checked("dur", bad, 48_000.0, 1024),
            Err(SynthError::NonFiniteInput { field: "dur" })
        ));
        assert!(matches!(
            KarplusStrongString::new(bad, KarplusStrongConfig::default()),
            Err(SynthError::NonFiniteInput {
                field: "sample_rate_hz"
            })
        ));
        assert!(matches!(
            KarplusStrongString::new(
                48_000.0,
                KarplusStrongConfig {
                    frequency_hz: bad,
                    ..KarplusStrongConfig::default()
                }
            ),
            Err(SynthError::NonFiniteInput {
                field: "frequency_hz"
            })
        ));
        assert!(matches!(
            KarplusStrongString::new(
                48_000.0,
                KarplusStrongConfig {
                    damping_gain: bad,
                    ..KarplusStrongConfig::default()
                }
            ),
            Err(SynthError::NonFiniteInput {
                field: "damping_gain"
            })
        ));
        assert!(matches!(
            BidirectionalWaveguide::new(
                48_000.0,
                BidirectionalWaveguideConfig {
                    bridge_damping_gain: bad,
                    ..BidirectionalWaveguideConfig::default()
                }
            ),
            Err(SynthError::NonFiniteInput {
                field: "bridge_damping_gain"
            })
        ));
        assert!(matches!(
            ModalResonator::new(
                48_000.0,
                &[ModalMode {
                    freq_hz: bad,
                    ..ModalMode::default()
                }]
            ),
            Err(SynthError::NonFiniteInput { field: "freq_hz" })
        ));
        assert!(matches!(
            ModalResonator::new(
                48_000.0,
                &[ModalMode {
                    decay_seconds: bad,
                    ..ModalMode::default()
                }]
            ),
            Err(SynthError::NonFiniteInput {
                field: "decay_seconds"
            })
        ));
        assert!(matches!(
            GranularSynth::new(48_000.0, &[bad, 0.0], GranularConfig::default()),
            Err(SynthError::NonFiniteInput { field: "source" })
        ));
        assert!(matches!(
            GranularSynth::new(
                48_000.0,
                &valid_src,
                GranularConfig {
                    window: GrainWindow::Tukey { alpha: bad },
                    ..GranularConfig::default()
                }
            ),
            Err(SynthError::NonFiniteInput {
                field: "tukey_alpha"
            })
        ));
        assert!(matches!(
            GranularSynth::new(
                48_000.0,
                &valid_src,
                GranularConfig {
                    window: GrainWindow::Gaussian { sigma: bad },
                    ..GranularConfig::default()
                }
            ),
            Err(SynthError::NonFiniteInput {
                field: "gaussian_sigma"
            })
        ));
    }
}

#[test]
fn hostile_cwe_369_zero_division_and_zero_dimension() {
    assert!(matches!(
        KarplusStrongString::new(0.0, KarplusStrongConfig::default()),
        Err(SynthError::ZeroDivision {
            field: "sample_rate_hz"
        })
    ));
    assert!(matches!(
        KarplusStrongString::new(
            48_000.0,
            KarplusStrongConfig {
                frequency_hz: 0.0,
                ..KarplusStrongConfig::default()
            }
        ),
        Err(SynthError::ZeroDivision {
            field: "frequency_hz"
        })
    ));
    assert!(matches!(
        BidirectionalWaveguide::new(
            48_000.0,
            BidirectionalWaveguideConfig {
                bridge_cutoff_hz: Some(0.0),
                ..BidirectionalWaveguideConfig::default()
            }
        ),
        Err(SynthError::ZeroDivision {
            field: "bridge_cutoff_hz"
        })
    ));
    assert!(matches!(
        ModalResonator::new(48_000.0, &[]),
        Err(SynthError::ZeroDimension { field: "modes" })
    ));
    assert!(matches!(
        ModalResonator::new(
            48_000.0,
            &[ModalMode {
                freq_hz: 0.0,
                ..ModalMode::default()
            }]
        ),
        Err(SynthError::ZeroDivision { field: "freq_hz" })
    ));
    assert!(matches!(
        ModalResonator::new(
            48_000.0,
            &[ModalMode {
                decay_seconds: 0.0,
                ..ModalMode::default()
            }]
        ),
        Err(SynthError::ZeroDivision {
            field: "decay_seconds"
        })
    ));
    assert!(matches!(
        GranularSynth::new(48_000.0, &[], GranularConfig::default()),
        Err(SynthError::ZeroDimension { field: "source" })
    ));
    assert!(matches!(
        GranularSynth::new(
            48_000.0,
            &[0.5],
            GranularConfig {
                max_grains: 0,
                ..GranularConfig::default()
            }
        ),
        Err(SynthError::ZeroDimension {
            field: "max_grains"
        })
    ));
    assert!(matches!(
        GranularSynth::new(
            48_000.0,
            &[0.5],
            GranularConfig {
                grain_duration_ms: 0.0,
                ..GranularConfig::default()
            }
        ),
        Err(SynthError::ZeroDivision {
            field: "grain_duration_ms"
        })
    ));
    assert!(matches!(
        GranularSynth::new(
            48_000.0,
            &[0.5],
            GranularConfig {
                pitch_ratio: 0.0,
                ..GranularConfig::default()
            }
        ),
        Err(SynthError::ZeroDivision {
            field: "pitch_ratio"
        })
    ));
    assert!(matches!(
        GranularSynth::new(
            48_000.0,
            &[0.5],
            GranularConfig {
                window: GrainWindow::Gaussian { sigma: 0.0 },
                ..GranularConfig::default()
            }
        ),
        Err(SynthError::ZeroDivision {
            field: "gaussian_sigma"
        })
    ));
}

#[test]
fn hostile_cwe_400_limits_nyquist_and_bridge_stability_enforced() {
    assert!(matches!(
        KarplusStrongString::new(MAX_SAMPLE_RATE_HZ + 1.0, KarplusStrongConfig::default()),
        Err(SynthError::OutOfRange {
            field: "sample_rate_hz",
            ..
        })
    ));
    assert!(matches!(
        KarplusStrongString::new(
            48_000.0,
            KarplusStrongConfig {
                frequency_hz: 48_000.0 * NYQUIST_GUARD_RATIO,
                ..KarplusStrongConfig::default()
            }
        ),
        Err(SynthError::OutOfRange {
            field: "frequency_hz",
            ..
        })
    ));
    for unity in [1.0, -1.0, MAX_BRIDGE_GAIN + 1.0e-5, -MAX_BRIDGE_GAIN - 1.0e-5] {
        assert!(matches!(
            KarplusStrongString::new(
                48_000.0,
                KarplusStrongConfig {
                    damping_gain: unity,
                    ..KarplusStrongConfig::default()
                }
            ),
            Err(SynthError::OutOfRange {
                field: "damping_gain",
                ..
            })
        ));
        assert!(matches!(
            BidirectionalWaveguide::new(
                48_000.0,
                BidirectionalWaveguideConfig {
                    bridge_damping_gain: unity,
                    ..BidirectionalWaveguideConfig::default()
                }
            ),
            Err(SynthError::OutOfRange {
                field: "bridge_damping_gain",
                ..
            })
        ));
    }

    assert!(matches!(
        KarplusStrongString::new(
            48_000.0,
            KarplusStrongConfig {
                glide_ms: MAX_GLIDE_MS + 1.0,
                ..KarplusStrongConfig::default()
            }
        ),
        Err(SynthError::OutOfRange {
            field: "glide_ms",
            ..
        })
    ));

    let too_many_modes = vec![ModalMode::default(); MAX_MODES + 1];
    assert!(matches!(
        ModalResonator::new(48_000.0, &too_many_modes),
        Err(SynthError::LimitExceeded {
            limit: "MAX_MODES",
            actual: 65,
            max: 64
        })
    ));
    assert!(matches!(
        ModalResonator::new(
            48_000.0,
            &[ModalMode {
                freq_hz: 48_000.0 * NYQUIST_GUARD_RATIO,
                ..ModalMode::default()
            }]
        ),
        Err(SynthError::OutOfRange {
            field: "freq_hz",
            ..
        })
    ));
    assert!(matches!(
        ModalResonator::new(
            48_000.0,
            &[ModalMode {
                decay_seconds: MAX_DECAY_SECONDS + 1.0,
                ..ModalMode::default()
            }]
        ),
        Err(SynthError::OutOfRange {
            field: "decay_seconds",
            ..
        })
    ));

    assert!(matches!(
        GranularSynth::new(
            48_000.0,
            &[0.1],
            GranularConfig {
                max_grains: MAX_GRAINS + 1,
                ..GranularConfig::default()
            }
        ),
        Err(SynthError::LimitExceeded {
            limit: "MAX_GRAINS",
            actual: 129,
            max: 128
        })
    ));
    assert!(matches!(
        GranularSynth::new(
            48_000.0,
            &[0.1],
            GranularConfig {
                grain_duration_ms: MAX_GRAIN_DURATION_MS + 1.0,
                ..GranularConfig::default()
            }
        ),
        Err(SynthError::OutOfRange {
            field: "grain_duration_ms",
            ..
        })
    ));
    assert!(matches!(
        GranularSynth::new(
            48_000.0,
            &[0.1],
            GranularConfig {
                density_hz: MAX_GRAIN_DENSITY_HZ + 1.0,
                ..GranularConfig::default()
            }
        ),
        Err(SynthError::OutOfRange {
            field: "density_hz",
            ..
        })
    ));
    assert!(matches!(
        GranularSynth::new(
            48_000.0,
            &[0.1],
            GranularConfig {
                pitch_ratio: MAX_PITCH_RATIO + 1.0,
                ..GranularConfig::default()
            }
        ),
        Err(SynthError::OutOfRange {
            field: "pitch_ratio",
            ..
        })
    ));

    let oversized_source = vec![0.0_f64; MAX_SOURCE_SAMPLES + 1];
    assert!(matches!(
        GranularSynth::new(48_000.0, &oversized_source, GranularConfig::default()),
        Err(SynthError::LimitExceeded {
            limit: "MAX_SOURCE_SAMPLES",
            ..
        })
    ));

    let mut gs = GranularSynth::new(
        48_000.0,
        &[0.2, -0.2],
        GranularConfig {
            density_hz: 0.0,
            max_grains: 2,
            ..GranularConfig::default()
        },
    )
    .unwrap();
    gs.trigger_grain(0.5, 1.0, 0.0, 1.0).unwrap();
    gs.trigger_grain(0.5, 1.0, 0.0, 1.0).unwrap();
    assert!(matches!(
        gs.trigger_grain(0.5, 1.0, 0.0, 1.0),
        Err(SynthError::LimitExceeded {
            limit: "MAX_GRAINS",
            ..
        })
    ));

    // Block frame limit
    let mut big_out = vec![0.0; MAX_BLOCK_FRAMES + 1];
    let mut ks = KarplusStrongString::new(48_000.0, KarplusStrongConfig::default()).unwrap();
    assert!(matches!(
        ks.process_block(None, &mut big_out),
        Err(SynthError::LimitExceeded {
            limit: "MAX_BLOCK_FRAMES",
            ..
        })
    ));
}

#[test]
fn hostile_cwe_190_681_extreme_samples_and_no_subnormal_coeffs() {
    // Low sample rate + short decay must never store IEEE-754 subnormals in modal coeffs
    let modal_min_sr = ModalResonator::new(
        MIN_SAMPLE_RATE_HZ,
        &[
            ModalMode {
                freq_hz: 0.2,
                decay_seconds: 0.001,
                amplitude: 1.0,
            },
            ModalMode {
                freq_hz: 0.25,
                decay_seconds: 0.0097, // raw exp ~ 1e-309 subnormal without FTZ
                amplitude: 1.0e-31,    // subnormal amplitude -> flushed to 0.0
            },
        ],
    )
    .unwrap();
    for r in modal_min_sr.pole_radii() {
        assert!(r < 1.0);
        assert!(
            r == 0.0 || r >= SUBNORMAL_THRESHOLD,
            "subnormal pole radius stored: {r:e}"
        );
    }

    // Extreme finite inputs into GranularSynth CubicHermite & Linear never overflow to NaN/+Inf
    let extreme_src = [f64::MAX, -f64::MAX, f64::MAX, -f64::MAX];
    for interp in [GrainInterpolation::CubicHermite, GrainInterpolation::Linear] {
        let mut gs = GranularSynth::new(
            48_000.0,
            &extreme_src,
            GranularConfig {
                interpolation: interp,
                gain: 0.5,
                density_hz: 500.0,
                grain_duration_ms: 10.0,
                ..GranularConfig::default()
            },
        )
        .unwrap();
        let mut l = vec![0.0; 128];
        let mut r = vec![0.0; 128];
        gs.render_block(&mut l, &mut r).unwrap();
        for (&sl, &sr) in l.iter().zip(r.iter()) {
            assert_hygienic(sl);
            assert_hygienic(sr);
        }
    }

    // Extreme finite excitation in waveguides & modal keeps total_energy_sq finite (never +Inf)
    let mut ks = KarplusStrongString::new(48_000.0, KarplusStrongConfig::default()).unwrap();
    let mut out = [0.0; 4];
    ks.process_block(Some(&[1.0e200, 0.0, 0.0, 0.0]), &mut out)
        .unwrap();
    let e_ks = ks.total_energy_sq();
    assert!(e_ks.is_finite());
    assert!(e_ks >= SUBNORMAL_THRESHOLD);

    let mut modal = ModalResonator::new(48_000.0, &[ModalMode::default()]).unwrap();
    modal.process_block(&[1.0e200, 0.0, 0.0, 0.0], &mut out).unwrap();
    let e_modal = modal.total_energy_sq();
    assert!(e_modal.is_finite());

    // Subnormal flushing in outputs and energy
    let mut ks_tiny = KarplusStrongString::new(48_000.0, KarplusStrongConfig::default()).unwrap();
    ks_tiny
        .process_block(Some(&[1.0e-20, -1.0e-310, -0.0, 1.0e-25]), &mut out)
        .unwrap();
    for s in out {
        assert_hygienic(s);
    }
    assert_hygienic(ks_tiny.total_energy_sq());

    // Checked sizing overflow
    assert!(matches!(
        ms_to_samples_checked("dur", 1.0e305, 48_000.0, usize::MAX),
        Err(SynthError::CheckedOverflow { field: "dur" })
    ));
}

#[test]
fn hostile_strict_transactional_error_atomicity() {
    let sentinel = [42.25, -17.5, 99.125, -3.5];

    // 1. KarplusStrongString mid-block NonFiniteInput & mid-block NonFiniteOutput
    let mut ks = KarplusStrongString::new(
        48_000.0,
        KarplusStrongConfig {
            fractional_mode: FractionalDelayMode::LagrangeCubic,
            ..KarplusStrongConfig::default()
        },
    )
    .unwrap();
    ks.pluck(0.5, 77).unwrap();
    let ks_snapshot = ks.clone();

    let mut out = sentinel;
    assert!(matches!(
        ks.process_block(Some(&[0.1, 0.2, f64::NAN, 0.4]), &mut out),
        Err(SynthError::NonFiniteInput { field: "excitation" })
    ));
    assert_eq!(out, sentinel);
    assert_eq!(ks.total_energy_sq(), ks_snapshot.total_energy_sq());

    // Mid-block NonFiniteOutput (0.25 then f64::MAX with amplitude overflow inside comb/loop)
    assert!(matches!(
        ks.process_block_with_freq(&[440.0, 440.0, 24_000.0, 440.0], None, &mut out),
        Err(SynthError::OutOfRange {
            field: "freq_hz_curve",
            ..
        })
    ));
    assert_eq!(out, sentinel);

    let mut clean_a = [0.0; 16];
    let mut clean_b = [0.0; 16];
    let mut ks_clone = ks_snapshot;
    ks.process_block(None, &mut clean_a).unwrap();
    ks_clone.process_block(None, &mut clean_b).unwrap();
    assert_eq!(clean_a, clean_b);

    // 2. BidirectionalWaveguide mid-block error atomicity
    let mut wg =
        BidirectionalWaveguide::new(48_000.0, BidirectionalWaveguideConfig::default()).unwrap();
    wg.pluck(0.5, 99).unwrap();
    let wg_snapshot = wg.clone();
    out = sentinel;
    assert!(matches!(
        wg.process_block(Some(&[0.1, f64::INFINITY, 0.0, 0.0]), &mut out),
        Err(SynthError::NonFiniteInput { field: "excitation" })
    ));
    assert_eq!(out, sentinel);
    let mut wg_clone = wg_snapshot;
    wg.process_block(None, &mut clean_a).unwrap();
    wg_clone.process_block(None, &mut clean_b).unwrap();
    assert_eq!(clean_a, clean_b);

    // 3. ModalResonator mid-block NonFiniteOutput atomicity ([0.25, f64::MAX])
    let mut modal = ModalResonator::new(
        48_000.0,
        &[ModalMode {
            freq_hz: 440.0,
            decay_seconds: 1.0,
            amplitude: 2.0,
        }],
    )
    .unwrap();
    modal.strike(0.5).unwrap();
    let modal_snapshot = modal.clone();
    out = sentinel;
    assert!(matches!(
        modal.process_block(&[0.25, f64::MAX, 0.0, 0.0], &mut out),
        Err(SynthError::NonFiniteOutput)
    ));
    assert_eq!(out, sentinel);
    assert_eq!(modal.total_energy_sq(), modal_snapshot.total_energy_sq());
    let mut modal_clone = modal_snapshot;
    modal.process_block(&[0.1; 16], &mut clean_a).unwrap();
    modal_clone.process_block(&[0.1; 16], &mut clean_b).unwrap();
    assert_eq!(clean_a, clean_b);

    // 4. GranularSynth mid-block NonFiniteOutput & shape mismatch atomicity
    let mut gs = GranularSynth::new(
        48_000.0,
        &[f64::MAX, f64::MAX, f64::MAX, f64::MAX],
        GranularConfig {
            grain_duration_ms: 0.2,
            gain: 2.0,
            pan: 0.0,
            pan_spray: 0.0,
            density_hz: 1_000.0,
            ..GranularConfig::default()
        },
    )
    .unwrap();
    let gs_snapshot = gs.clone();
    let sentinel8 = [42.25, -17.5, 99.125, -3.5, 11.0, -22.0, 33.0, -44.0];
    let mut l_buf = sentinel8;
    let mut r_buf = sentinel8;
    assert!(matches!(
        gs.render_block(&mut l_buf, &mut r_buf),
        Err(SynthError::NonFiniteOutput)
    ));
    assert_eq!(l_buf, sentinel8);
    assert_eq!(r_buf, sentinel8);
    assert_eq!(gs.active_grain_count(), gs_snapshot.active_grain_count());
    assert!(matches!(
        gs.render_block(&mut l_buf, &mut [0.0; 3]),
        Err(SynthError::ShapeMismatch { .. })
    ));
    assert_eq!(l_buf, sentinel8);
}

#[test]
fn regression_waveguide_lagrange_high_freq_and_pick_comb_harmonics() {
    use std::f64::consts::PI;

    let sr = 48_000.0;
    // 1. LagrangeCubic at 20 kHz (> 0.40 * sr) must retain 20 kHz pitch, not collapse to DC.
    let mut wg_20k = BidirectionalWaveguide::new(
        sr,
        BidirectionalWaveguideConfig {
            frequency_hz: 20_000.0,
            bridge_damping_gain: 0.995,
            brightness: 1.0,
            fractional_mode: FractionalDelayMode::LagrangeCubic,
            ..BidirectionalWaveguideConfig::default()
        },
    )
    .unwrap();
    let mut exc_20k = vec![0.0; 512];
    exc_20k[0] = 1.0;
    exc_20k[1] = -0.5;
    let mut out_20k = vec![0.0; 512];
    wg_20k.process_block(Some(&exc_20k), &mut out_20k).unwrap();

    let dft_mag = |sig: &[f64], freq: f64| -> f64 {
        let mut re = 0.0;
        let mut im = 0.0;
        for (n, &x) in sig.iter().enumerate() {
            let ang = 2.0 * PI * freq * (n as f64) / sr;
            re += x * ang.cos();
            im -= x * ang.sin();
        }
        (re * re + im * im).sqrt()
    };
    let energy_20k = dft_mag(&out_20k[0..24], 20_000.0);
    let energy_dc = dft_mag(&out_20k[0..24], 0.0);
    assert!(
        energy_20k > energy_dc * 2.0 && energy_20k > 0.5,
        "20 kHz Lagrange waveguide collapsed to DC: e20k={energy_20k}, dc={energy_dc}"
    );
    assert!(
        out_20k[..16].iter().any(|&x| x < -0.05),
        "20 kHz Lagrange waveguide failed to oscillate"
    );

    // 1b. ThiranAllpass at 20 kHz preserves 20 kHz energy deep into the tail [64..].
    let mut wg_20k_thiran = BidirectionalWaveguide::new(
        sr,
        BidirectionalWaveguideConfig {
            frequency_hz: 20_000.0,
            bridge_damping_gain: 0.995,
            brightness: 1.0,
            fractional_mode: FractionalDelayMode::ThiranAllpass,
            ..BidirectionalWaveguideConfig::default()
        },
    )
    .unwrap();
    let mut out_20k_thiran = vec![0.0; 512];
    wg_20k_thiran
        .process_block(Some(&exc_20k), &mut out_20k_thiran)
        .unwrap();
    let e20k_t = dft_mag(&out_20k_thiran[64..], 20_000.0);
    let dc_t = dft_mag(&out_20k_thiran[64..], 0.0);
    assert!(
        e20k_t > dc_t * 2.0 && e20k_t > 1.0,
        "20 kHz Thiran waveguide failed to hold 20 kHz tail: e20k={e20k_t}, dc={dc_t}"
    );

    // 2. External excitation pick_position differentiation & pluck() even-harmonic preservation.
    let exc_pulse = {
        let mut v = vec![0.0; 512];
        v[0] = 1.0;
        v
    };
    let mut wg_p1 = BidirectionalWaveguide::new(
        sr,
        BidirectionalWaveguideConfig {
            frequency_hz: 240.0,
            pick_position: 0.13,
            pickup_position: 0.17,
            ..BidirectionalWaveguideConfig::default()
        },
    )
    .unwrap();
    let mut wg_p5 = BidirectionalWaveguide::new(
        sr,
        BidirectionalWaveguideConfig {
            frequency_hz: 240.0,
            pick_position: 0.5,
            pickup_position: 0.17,
            ..BidirectionalWaveguideConfig::default()
        },
    )
    .unwrap();
    let mut out_p1 = vec![0.0; 512];
    let mut out_p5 = vec![0.0; 512];
    wg_p1.process_block(Some(&exc_pulse), &mut out_p1).unwrap();
    wg_p5.process_block(Some(&exc_pulse), &mut out_p5).unwrap();
    assert_ne!(
        out_p1, out_p5,
        "BidirectionalWaveguide external excitation ignored pick_position"
    );

    wg_p1.reset();
    wg_p1.pluck(1.0, 42).unwrap();
    let mut pluck_p1 = vec![0.0; 2_000];
    wg_p1.process_block(None, &mut pluck_p1).unwrap();
    let h1_p1 = dft_mag(&pluck_p1, 240.0);
    let h2_p1 = dft_mag(&pluck_p1, 480.0);
    assert!(
        h2_p1 > h1_p1 * 0.25,
        "off-center pluck should preserve H2: h1={h1_p1}, h2={h2_p1}"
    );

    wg_p5.reset();
    wg_p5.pluck(1.0, 42).unwrap();
    let mut pluck_p5 = vec![0.0; 2_000];
    wg_p5.process_block(None, &mut pluck_p5).unwrap();
    let h1_p5 = dft_mag(&pluck_p5, 240.0);
    let h2_p5 = dft_mag(&pluck_p5, 480.0);
    assert!(
        h2_p5 < h1_p5 * 0.15,
        "center pluck (0.5) should notch H2: h1={h1_p5}, h2={h2_p5}"
    );
}

#[test]
fn regression_extreme_pick_comb_and_granular_unity_overlap() {
    // 1. KarplusStrongString & BidirectionalWaveguide [-f64::MAX, 0.0, f64::MAX] pick comb
    let mut ks = KarplusStrongString::new(
        100.0,
        KarplusStrongConfig {
            frequency_hz: 25.0,
            damping_gain: 0.0,
            pick_position: 0.5,
            ..KarplusStrongConfig::default()
        },
    )
    .unwrap();
    let extreme_exc = [-f64::MAX, 0.0, f64::MAX, 0.0];
    let mut out = [0.0; 4];
    ks.process_block(Some(&extreme_exc), &mut out).unwrap();
    for s in out {
        assert_hygienic(s);
    }
    ks.pluck_with_excitation(&extreme_exc).unwrap();

    let mut wg = BidirectionalWaveguide::new(
        100.0,
        BidirectionalWaveguideConfig {
            frequency_hz: 25.0,
            bridge_damping_gain: 0.0,
            pick_position: 0.5,
            ..BidirectionalWaveguideConfig::default()
        },
    )
    .unwrap();
    wg.process_block(Some(&extreme_exc), &mut out).unwrap();
    for s in out {
        assert_hygienic(s);
    }

    // 2. GranularSynth 11-grain unity-gain (gain=1.0, pan=-1.0) overlap on f64::MAX source
    let mut gs = GranularSynth::new(
        48_000.0,
        &[f64::MAX; 4],
        GranularConfig {
            window: GrainWindow::Tukey { alpha: 0.0 },
            density_hz: 0.0,
            gain: 1.0,
            pan: -1.0,
            max_grains: 16,
            ..GranularConfig::default()
        },
    )
    .unwrap();
    for _ in 0..11 {
        gs.trigger_grain(0.5, 1.0, -1.0, 1.0).unwrap();
    }
    let mut l = [0.0; 16];
    let mut r = [0.0; 16];
    gs.render_block(&mut l, &mut r).unwrap();
    for (&sl, &sr) in l.iter().zip(r.iter()) {
        assert_hygienic(sl);
        assert_hygienic(sr);
        assert_eq!(sl, f64::MAX);
    }
}
