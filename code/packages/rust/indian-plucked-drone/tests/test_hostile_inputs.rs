//! Hostile input tests proving CWE-20, CWE-190, CWE-369, CWE-400, and transactional
//! `render_block` guarantees in `indian-plucked-drone` (`IND02`).

use indian_plucked_drone::{
    flush_denormal, validate_positive_bounded, IndianInstrumentError, JawariBridge, JawariConfig,
    ModalBodyResonator, ModalSpec, PluckedString, SantoorConfig, SantoorCourse, SantoorSynth,
    SarodConfig, SarodSynth, SitarConfig, SitarSynth, StringParams, TanpuraConfig, TanpuraSynth,
    TanpuraTuning, TarafBank, TarafConfig, VeenaConfig, VeenaSynth, VeenaVariant,
    MAX_BLOCK_SAMPLES, MAX_MODES, MAX_SAMPLE_RATE_HZ, MAX_STRINGS, MAX_STRING_FREQ_HZ,
    MAX_TARAF_STRINGS, MIN_SAMPLE_RATE_HZ, MIN_STRING_FREQ_HZ,
};

const NON_FINITES: [f64; 3] = [f64::NAN, f64::INFINITY, f64::NEG_INFINITY];

#[test]
fn hostile_cwe_20_non_finite_inputs_rejected() {
    for bad in NON_FINITES {
        assert!(matches!(
            flush_denormal(bad),
            Err(IndianInstrumentError::NonFiniteOutput)
        ));
        assert!(matches!(
            PluckedString::new(bad, StringParams::melody(220.0), 1),
            Err(IndianInstrumentError::NonFiniteInput {
                field: "sample_rate_hz"
            })
        ));
        assert!(matches!(
            PluckedString::new(48_000.0, StringParams::melody(bad), 1),
            Err(IndianInstrumentError::NonFiniteInput { field: "freq_hz" })
        ));
        assert!(matches!(
            JawariBridge::new(JawariConfig {
                curvature: bad,
                ..JawariConfig::default()
            }),
            Err(IndianInstrumentError::NonFiniteInput { field: "curvature" })
        ));
        assert!(matches!(
            JawariBridge::new(JawariConfig {
                grazing_threshold: bad,
                ..JawariConfig::default()
            }),
            Err(IndianInstrumentError::NonFiniteInput {
                field: "grazing_threshold"
            })
        ));
        assert!(matches!(
            TarafBank::new(
                48_000.0,
                TarafConfig {
                    bridge_admittance: bad,
                    ..TarafConfig::sitar_yaman_11(261.63)
                },
                1
            ),
            Err(IndianInstrumentError::NonFiniteInput {
                field: "bridge_admittance"
            })
        ));
        assert!(matches!(
            TanpuraSynth::new(
                48_000.0,
                TanpuraConfig {
                    pluck_interval_seconds: bad,
                    ..TanpuraConfig::default()
                }
            ),
            Err(IndianInstrumentError::NonFiniteInput {
                field: "pluck_interval_seconds"
            })
        ));
        assert!(matches!(
            VeenaSynth::new(
                48_000.0,
                VeenaConfig {
                    gamaka_rate_hz: bad,
                    ..VeenaConfig::new(VeenaVariant::Rudra, 130.81)
                }
            ),
            Err(IndianInstrumentError::NonFiniteInput {
                field: "gamaka_rate_hz"
            })
        ));
    }
}

#[test]
fn hostile_cwe_369_zero_divisors_and_empty_inputs_rejected() {
    assert!(matches!(
        PluckedString::new(0.0, StringParams::melody(220.0), 1),
        Err(IndianInstrumentError::ZeroDivision {
            field: "sample_rate_hz"
        })
    ));
    assert!(matches!(
        PluckedString::new(48_000.0, StringParams::melody(0.0), 1),
        Err(IndianInstrumentError::ZeroDivision { field: "freq_hz" })
    ));
    assert!(matches!(
        JawariBridge::new(JawariConfig {
            grazing_threshold: 0.0,
            ..JawariConfig::default()
        }),
        Err(IndianInstrumentError::ZeroDivision {
            field: "grazing_threshold"
        })
    ));
    assert!(matches!(
        TanpuraSynth::new(
            48_000.0,
            TanpuraConfig::new(130.81, TanpuraTuning::Custom(vec![]))
        ),
        Err(IndianInstrumentError::EmptyInput {
            field: "tanpura_strings"
        })
    ));
    assert!(matches!(
        SantoorSynth::new(
            48_000.0,
            SantoorConfig {
                courses: vec![],
                ..SantoorConfig::standard_10_courses(261.63)
            }
        ),
        Err(IndianInstrumentError::EmptyInput { field: "courses" })
    ));
}

#[test]
fn hostile_cwe_20_range_bounds_enforced() {
    // Sample rate bounds [8000, 384000]
    assert!(matches!(
        PluckedString::new(MIN_SAMPLE_RATE_HZ - 1.0, StringParams::melody(220.0), 1),
        Err(IndianInstrumentError::OutOfRange {
            field: "sample_rate_hz",
            ..
        })
    ));
    assert!(matches!(
        PluckedString::new(MAX_SAMPLE_RATE_HZ + 1.0, StringParams::melody(220.0), 1),
        Err(IndianInstrumentError::OutOfRange {
            field: "sample_rate_hz",
            ..
        })
    ));

    // Passive taraf admittance requires |k| < 1.0
    for bad_k in [-1.5, -1.0, 1.0, 1.0001, 5.0] {
        assert!(matches!(
            TarafBank::new(
                48_000.0,
                TarafConfig {
                    bridge_admittance: bad_k,
                    ..TarafConfig::sitar_yaman_11(261.63)
                },
                1
            ),
            Err(IndianInstrumentError::OutOfRange {
                field: "bridge_admittance",
                ..
            })
        ));
    }

    // Sitar meend bounds [0.0, 700.0]
    let mut sitar = SitarSynth::new(48_000.0, SitarConfig::yaman_11(261.63)).unwrap();
    assert!(matches!(
        sitar.set_meend_cents(-0.01),
        Err(IndianInstrumentError::OutOfRange {
            field: "meend_cents",
            ..
        })
    ));
    assert!(matches!(
        sitar.set_meend_cents(700.01),
        Err(IndianInstrumentError::OutOfRange {
            field: "meend_cents",
            ..
        })
    ));

    // Index bounds checks
    assert!(matches!(
        sitar.pluck_chikari(99, 0.5),
        Err(IndianInstrumentError::OutOfRange {
            field: "chikari_index",
            ..
        })
    ));
    assert!(matches!(
        sitar.taraf_mut().pluck_string(99, 0.5),
        Err(IndianInstrumentError::OutOfRange {
            field: "taraf_index",
            ..
        })
    ));
    let mut santoor =
        SantoorSynth::new(48_000.0, SantoorConfig::standard_10_courses(261.63)).unwrap();
    assert!(matches!(
        santoor.strike_course(99, 0.8),
        Err(IndianInstrumentError::OutOfRange {
            field: "course_index",
            ..
        })
    ));
}

#[test]
fn hostile_cwe_400_resource_limits_enforced() {
    // MAX_TARAF_STRINGS = 16
    assert!(matches!(
        TarafBank::new(
            48_000.0,
            TarafConfig {
                frequencies_hz: vec![220.0; MAX_TARAF_STRINGS + 1],
                ..TarafConfig::sitar_yaman_11(261.63)
            },
            1
        ),
        Err(IndianInstrumentError::LimitExceeded {
            limit: "MAX_TARAF_STRINGS",
            actual: 17,
            max: 16
        })
    ));

    // MAX_STRINGS = 32 on Tanpura and Santoor
    assert!(matches!(
        TanpuraSynth::new(
            48_000.0,
            TanpuraConfig::new(130.81, TanpuraTuning::Custom(vec![220.0; MAX_STRINGS + 1]))
        ),
        Err(IndianInstrumentError::LimitExceeded {
            limit: "MAX_STRINGS",
            actual: 33,
            max: 32
        })
    ));
    assert!(matches!(
        SantoorSynth::new(
            48_000.0,
            SantoorConfig {
                courses: vec![
                    SantoorCourse {
                        freq_hz: 261.63,
                        strings_in_course: 3,
                        detune_cents: 2.0
                    };
                    11
                ],
                ..SantoorConfig::standard_10_courses(261.63)
            }
        ),
        Err(IndianInstrumentError::LimitExceeded {
            limit: "MAX_STRINGS",
            actual: 33,
            max: 32
        })
    ));

    // MAX_MODES = 32
    assert!(matches!(
        ModalBodyResonator::new(
            48_000.0,
            &vec![
                ModalSpec {
                    freq_hz: 200.0,
                    decay_radius: 0.98,
                    gain: 0.3
                };
                MAX_MODES + 1
            ],
            0.5,
            0.5
        ),
        Err(IndianInstrumentError::LimitExceeded {
            limit: "MAX_MODES",
            actual: 33,
            max: 32
        })
    ));

    // MAX_BLOCK_SAMPLES = 4096 across all instruments
    let mut huge = vec![0.0; MAX_BLOCK_SAMPLES + 1];
    let mut tanpura = TanpuraSynth::new(48_000.0, TanpuraConfig::default()).unwrap();
    let mut sitar = SitarSynth::new(48_000.0, SitarConfig::yaman_11(261.63)).unwrap();
    let mut sarod = SarodSynth::new(48_000.0, SarodConfig::new(196.0)).unwrap();
    let mut veena =
        VeenaSynth::new(48_000.0, VeenaConfig::new(VeenaVariant::Saraswati, 174.61)).unwrap();
    let mut santoor =
        SantoorSynth::new(48_000.0, SantoorConfig::standard_10_courses(261.63)).unwrap();

    for res in [
        tanpura.render_block(&mut huge),
        sitar.render_block(&mut huge),
        sarod.render_block(&mut huge),
        veena.render_block(&mut huge),
        santoor.render_block(&mut huge),
    ] {
        assert!(matches!(
            res,
            Err(IndianInstrumentError::LimitExceeded {
                limit: "MAX_BLOCK_SAMPLES",
                actual: 4097,
                max: 4096
            })
        ));
    }
}

#[test]
fn transactional_render_block_never_mutates_on_error() {
    let mut sitar_a = SitarSynth::new(48_000.0, SitarConfig::yaman_11(261.63)).unwrap();
    let mut sitar_b = sitar_a.clone();
    sitar_a.pluck_baj(261.63, 0.9, 0.14).unwrap();
    sitar_b.pluck_baj(261.63, 0.9, 0.14).unwrap();

    // Error 1: oversized block
    let mut huge = vec![7.0; MAX_BLOCK_SAMPLES + 1];
    assert!(sitar_a.render_block(&mut huge).is_err());
    assert!(huge.iter().all(|&v| v == 7.0));

    // Error 2: poisoned meend curve mid-block
    let mut poisoned = vec![150.0; 128];
    poisoned[99] = f64::NAN;
    let mut out_err = vec![5.0; 128];
    assert!(sitar_a.render_block_with_meend(&poisoned, &mut out_err).is_err());
    assert!(out_err.iter().all(|&v| v == 5.0));

    // Error 3: length mismatch
    let short_curve = vec![100.0; 64];
    assert!(sitar_a.render_block_with_meend(&short_curve, &mut out_err).is_err());
    assert!(out_err.iter().all(|&v| v == 5.0));

    // State of sitar_a must remain bit-exact with untouched sitar_b.
    let mut block_a = [0.0; 512];
    let mut block_b = [0.0; 512];
    sitar_a.render_block(&mut block_a).unwrap();
    sitar_b.render_block(&mut block_b).unwrap();
    assert_eq!(block_a, block_b);
}

#[test]
fn ftz_and_negative_zero_canonicalized() {
    assert_eq!(flush_denormal(-0.0).unwrap().to_bits(), 0.0_f64.to_bits());
    assert_eq!(flush_denormal(1.0e-35).unwrap().to_bits(), 0.0_f64.to_bits());
    assert_eq!(flush_denormal(-1.0e-35).unwrap().to_bits(), 0.0_f64.to_bits());
    assert_eq!(flush_denormal(1.0e-20).unwrap(), 1.0e-20);
}

#[test]
fn regression_jawari_dc_preserving_and_high_sr_pitch_accuracy() {
    // Finding 1a: Steady DC +0.5 with curvature=0, jiva=0, brightness=1 must converge to +0.5 (H(1) = +1).
    let mut bridge = JawariBridge::new(JawariConfig {
        curvature: 0.0,
        grazing_threshold: 0.15,
        jiva_thread: 0.0,
        brightness: 1.0,
        formant_sweep_depth: 0.5,
    })
    .unwrap();
    let mut refl = 0.0;
    for _ in 0..512 {
        (refl, _) = bridge.reflect(0.5);
    }
    assert!(
        (refl - 0.5).abs() < 1e-3,
        "jawari must preserve DC +0.5 instead of inverting, got {refl}"
    );

    // Finding 1b: High sample-rate low-pitch strings with JawariConfig::tanpura() must not octave-collapse.
    for (sr, target_hz) in [(48_000.0, 20.0), (192_000.0, 55.0), (384_000.0, 65.41)] {
        let mut s = PluckedString::new(
            sr,
            StringParams {
                freq_hz: target_hz,
                decay: 0.9985,
                damping: 0.14,
                pluck_pos: 0.12,
                bend_smoothing_seconds: 0.0,
                jawari: Some(JawariConfig::tanpura()),
            },
            0x7777,
        )
        .unwrap();
        s.pluck(0.8, None, None).unwrap();

        let total = (sr * 0.5) as usize;
        let mut buf = Vec::with_capacity(total);
        for _ in 0..total {
            buf.push(s.process_sample());
        }
        // Estimate fundamental via autocorrelation over the expected period window [0.5*T, 1.5*T].
        let skip = total / 4;
        let expected_lag = (sr / target_hz).round() as usize;
        let min_lag = (expected_lag / 2).max(4);
        let max_lag = (expected_lag * 3 / 2).min(buf.len() - skip - 1);
        let mut best_lag = expected_lag;
        let mut best_corr = f64::NEG_INFINITY;
        for lag in min_lag..=max_lag {
            let mut corr = 0.0;
            for i in skip..(buf.len() - lag) {
                corr += buf[i] * buf[i + lag];
            }
            if corr > best_corr {
                best_corr = corr;
                best_lag = lag;
            }
        }
        let est_hz = sr / (best_lag as f64);
        let cents_err = 1200.0 * (est_hz / target_hz).log2().abs();
        assert!(
            cents_err < 120.0,
            "pitch collapsed at sr={sr}, target={target_hz} Hz: measured {est_hz} Hz ({cents_err:.1} cents off)"
        );
    }
}

#[test]
fn regression_subnormal_and_neg_zero_rejected_or_flushed_in_configs() {
    let tiny = f64::from_bits(1); // 5e-324 hardware subnormal
    assert!(matches!(
        validate_positive_bounded("grazing_threshold", tiny, 1.0),
        Err(IndianInstrumentError::OutOfRange {
            field: "grazing_threshold",
            ..
        })
    ));
    assert!(matches!(
        JawariBridge::new(JawariConfig {
            grazing_threshold: tiny,
            ..JawariConfig::default()
        }),
        Err(IndianInstrumentError::OutOfRange {
            field: "grazing_threshold",
            ..
        })
    ));

    // TarafBank must canonicalize -0.0 and < SUBNORMAL_THRESHOLD to +0.0 bits.
    for val in [-0.0, tiny] {
        let bank = TarafBank::new(
            48_000.0,
            TarafConfig {
                frequencies_hz: vec![261.63],
                bridge_admittance: val,
                decay: 0.998,
                damping: 0.1,
                output_gain: val,
            },
            1,
        )
        .unwrap();
        assert_eq!(bank.bridge_admittance().to_bits(), 0.0_f64.to_bits());
    }

    // Santoor must accept flushed -0.0 / subnormal detune_cents without error.
    let santoor = SantoorSynth::new(
        48_000.0,
        SantoorConfig {
            courses: vec![SantoorCourse {
                freq_hz: 261.63,
                strings_in_course: 3,
                detune_cents: -0.0,
            }],
            ..SantoorConfig::standard_10_courses(261.63)
        },
    )
    .unwrap();
    assert_eq!(santoor.total_strings(), 3);
}

#[test]
fn regression_transactional_setters_and_boundary_detuned_frequencies() {
    // Finding 3a: SitarSynth::pluck_baj must be transactional on error.
    let mut sitar = SitarSynth::new(48_000.0, SitarConfig::yaman_11(261.63)).unwrap();
    let orig_freq = sitar.baj_effective_freq_hz();
    assert!(sitar.pluck_baj(440.0, 0.8, 0.99).is_err());
    assert_eq!(sitar.baj_effective_freq_hz(), orig_freq);
    assert!(sitar.pluck_baj(523.25, 0.8, f64::NAN).is_err());
    assert_eq!(sitar.baj_effective_freq_hz(), orig_freq);

    // Finding 3b: VeenaSynth::set_gamaka must be transactional on error.
    let mut veena_a =
        VeenaSynth::new(48_000.0, VeenaConfig::new(VeenaVariant::Rudra, 130.81)).unwrap();
    veena_a.pluck_melody(130.81, 0.8).unwrap();
    let mut veena_b = veena_a.clone();
    assert!(veena_a.set_gamaka(24.0, f64::NAN).is_err());
    let mut buf_a = [0.0; 256];
    let mut buf_b = [0.0; 256];
    veena_a.render_block(&mut buf_a).unwrap();
    veena_b.render_block(&mut buf_b).unwrap();
    assert_eq!(buf_a, buf_b);

    // Finding 3c: Boundary frequencies with unison detune in Tanpura and Santoor must clamp cleanly.
    let tanpura = TanpuraSynth::new(
        48_000.0,
        TanpuraConfig::new(
            440.0,
            TanpuraTuning::Custom(vec![MAX_STRING_FREQ_HZ; 4]),
        ),
    )
    .unwrap();
    assert_eq!(tanpura.string_count(), 4);

    let santoor = SantoorSynth::new(
        48_000.0,
        SantoorConfig {
            courses: vec![
                SantoorCourse {
                    freq_hz: MIN_STRING_FREQ_HZ,
                    strings_in_course: 3,
                    detune_cents: 15.0,
                },
                SantoorCourse {
                    freq_hz: MAX_STRING_FREQ_HZ,
                    strings_in_course: 3,
                    detune_cents: 15.0,
                },
            ],
            ..SantoorConfig::standard_10_courses(261.63)
        },
    )
    .unwrap();
    assert_eq!(santoor.total_strings(), 6);
}
