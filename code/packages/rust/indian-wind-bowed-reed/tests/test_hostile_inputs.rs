//! Hostile input, Zero-CVE, FTZ, passive stability, and transactional rollback
//! tests for `indian-wind-bowed-reed` (`IND03`).

use indian_wind_bowed_reed::{
    clamp_derived_freq_hz, flush_denormal, safe_soft_clip, validate_bridge_coupling,
    validate_frequency_hz, validate_pole_radius, validate_sample_rate, Bansuri, BansuriConfig,
    DroneStop, FormantBank, FormantFilter, FormantSpec, Harmonium, HarmoniumConfig,
    InstrumentError, OnePoleLoss, PitchExpression, ReedBankMode, Sarangi, SarangiConfig, Shehnai,
    ShehnaiConfig, TarafStringConfig, TuningSystem, MAX_BLOCK_SAMPLES, MAX_BRIDGE_COUPLING,
    MAX_DRONE_STOPS, MAX_FORMANTS, MAX_FREQ_HZ, MAX_MAIN_STRINGS, MAX_POLE_RADIUS,
    MAX_SAMPLE_RATE_HZ, MAX_TARAF_STRINGS, MAX_VOICES, MIN_FREQ_HZ, MIN_SAMPLE_RATE_HZ,
    SUBNORMAL_THRESHOLD,
};

const NON_FINITES: [f64; 3] = [f64::NAN, f64::INFINITY, f64::NEG_INFINITY];
const TINY_SUBNORMAL: f64 = 1.0e-35;

#[test]
fn exported_constants_match_ind03_contract() {
    assert_eq!(MIN_SAMPLE_RATE_HZ, 8_000.0);
    assert_eq!(MAX_SAMPLE_RATE_HZ, 384_000.0);
    assert_eq!(MIN_FREQ_HZ, 20.0);
    assert_eq!(MAX_FREQ_HZ, 20_000.0);
    assert_eq!(MAX_TARAF_STRINGS, 36);
    assert_eq!(MAX_VOICES, 32);
    assert_eq!(MAX_BLOCK_SAMPLES, 4_096);
    assert_eq!(MAX_FORMANTS, 16);
    assert_eq!(MAX_MAIN_STRINGS, 3);
    assert_eq!(MAX_DRONE_STOPS, 4);
    assert_eq!(SUBNORMAL_THRESHOLD, 1.0e-30);
}

#[test]
fn hostile_non_finite_rejected_before_saturation_and_mutation() {
    for bad in NON_FINITES {
        assert_eq!(flush_denormal(bad), Err(InstrumentError::NonFiniteOutput));
        assert_eq!(safe_soft_clip(bad), Err(InstrumentError::NonFiniteOutput));
        assert_eq!(
            clamp_derived_freq_hz(bad, 48_000.0),
            Err(InstrumentError::NonFiniteInput { field: "freq_hz" })
        );
        assert_eq!(
            clamp_derived_freq_hz(440.0, bad),
            Err(InstrumentError::NonFiniteInput {
                field: "sample_rate_hz"
            })
        );
        assert!(matches!(
            validate_sample_rate(bad),
            Err(InstrumentError::NonFiniteInput {
                field: "sample_rate_hz"
            })
        ));
        assert!(matches!(
            validate_pole_radius("p", bad),
            Err(InstrumentError::NonFiniteInput { field: "p" })
        ));
        assert!(matches!(
            validate_bridge_coupling("k", bad),
            Err(InstrumentError::NonFiniteInput { field: "k" })
        ));

        let mut b_cfg = BansuriConfig::default_for(48_000.0).unwrap();
        b_cfg.breath_pressure = bad;
        assert!(matches!(
            Bansuri::new(b_cfg),
            Err(InstrumentError::NonFiniteInput {
                field: "breath_pressure"
            })
        ));

        let mut s_cfg = ShehnaiConfig::default_for(48_000.0).unwrap();
        s_cfg.reed_stiffness = bad;
        assert!(matches!(
            Shehnai::new(s_cfg),
            Err(InstrumentError::NonFiniteInput {
                field: "reed_stiffness"
            })
        ));

        let mut h_cfg = HarmoniumConfig::default_for(48_000.0).unwrap();
        h_cfg.bellows_capacity = bad;
        assert!(matches!(
            Harmonium::new(h_cfg),
            Err(InstrumentError::NonFiniteInput {
                field: "bellows_capacity"
            })
        ));

        let mut sar_cfg = SarangiConfig::default_for(48_000.0).unwrap();
        sar_cfg.bow_force = bad;
        assert!(matches!(
            Sarangi::new(sar_cfg),
            Err(InstrumentError::NonFiniteInput { field: "bow_force" })
        ));
    }
}

#[test]
fn hostile_subnormals_rejected_in_positive_validators_and_canonicalized_in_configs() {
    // Positive validators must reject 0 < x < SUBNORMAL_THRESHOLD (1e-30)
    assert!(matches!(
        validate_sample_rate(0.0),
        Err(InstrumentError::ZeroDivision {
            field: "sample_rate_hz"
        })
    ));
    assert!(matches!(
        validate_sample_rate(TINY_SUBNORMAL),
        Err(InstrumentError::SubnormalInput {
            field: "sample_rate_hz"
        })
    ));

    let mut b_cfg = BansuriConfig::default_for(48_000.0).unwrap();
    b_cfg.base_freq_hz = TINY_SUBNORMAL;
    assert!(matches!(
        b_cfg.validate(),
        Err(InstrumentError::SubnormalInput {
            field: "base_freq_hz"
        })
    ));

    let mut s_cfg = ShehnaiConfig::default_for(48_000.0).unwrap();
    s_cfg.reed_stiffness = TINY_SUBNORMAL;
    assert!(matches!(
        s_cfg.validate(),
        Err(InstrumentError::SubnormalInput {
            field: "reed_stiffness"
        })
    ));

    let bad_formant = FormantSpec {
        freq_hz: TINY_SUBNORMAL,
        bandwidth_hz: 100.0,
        gain: 1.0,
    };
    assert!(matches!(
        bad_formant.validate(48_000.0),
        Err(InstrumentError::SubnormalInput {
            field: "formant.freq_hz"
        })
    ));

    // Stored fields allowing 0.0 must canonicalize -0.0 and < 1e-30 to +0.0
    let mut canon_b = BansuriConfig::default_for(48_000.0).unwrap();
    canon_b.breath_pressure = -0.0;
    canon_b.breath_noise_level = TINY_SUBNORMAL;
    canon_b.bore_damping = -0.0;
    canon_b.meend_glide_seconds = TINY_SUBNORMAL;
    canon_b.gamaka_rate_hz = -0.0;
    canon_b.gamaka_depth_cents = TINY_SUBNORMAL;
    let out_b = canon_b.validate().unwrap();
    assert_eq!(out_b.breath_pressure.to_bits(), 0.0_f64.to_bits());
    assert_eq!(out_b.breath_noise_level.to_bits(), 0.0_f64.to_bits());
    assert_eq!(out_b.bore_damping.to_bits(), 0.0_f64.to_bits());
    assert_eq!(out_b.meend_glide_seconds.to_bits(), 0.0_f64.to_bits());
    assert_eq!(out_b.gamaka_rate_hz.to_bits(), 0.0_f64.to_bits());
    assert_eq!(out_b.gamaka_depth_cents.to_bits(), 0.0_f64.to_bits());

    let mut canon_sar = SarangiConfig::default_for(48_000.0).unwrap();
    canon_sar.bow_velocity = -0.0;
    canon_sar.bridge_coupling = TINY_SUBNORMAL;
    canon_sar.taraf_strings[0].coupling = -TINY_SUBNORMAL;
    let out_sar = canon_sar.validate().unwrap();
    assert_eq!(out_sar.bow_velocity.to_bits(), 0.0_f64.to_bits());
    assert_eq!(out_sar.bridge_coupling.to_bits(), 0.0_f64.to_bits());
    assert_eq!(out_sar.taraf_strings[0].coupling.to_bits(), 0.0_f64.to_bits());
}

#[test]
fn hostile_strict_bounds_cwe_400_and_passive_stability() {
    // Sample rate bounds [8000, 384000]
    assert!(validate_sample_rate(7_999.99).is_err());
    assert!(validate_sample_rate(384_000.01).is_err());
    assert!(validate_sample_rate(8_000.0).is_ok());
    assert!(validate_sample_rate(384_000.0).is_ok());

    // Pole stability |p| < 1 and bridge coupling |k| < 1
    assert!(validate_pole_radius("p", 1.0).is_err());
    assert!(validate_pole_radius("p", -1.0).is_err());
    assert!(validate_pole_radius("p", MAX_POLE_RADIUS + 0.00005).is_err());
    assert!(validate_bridge_coupling("k", 1.0).is_err());
    assert!(validate_bridge_coupling("k", -1.0).is_err());
    assert!(validate_bridge_coupling("k", MAX_BRIDGE_COUPLING + 0.001).is_err());

    // MAX_FORMANTS = 16
    let too_many_formants = vec![
        FormantSpec {
            freq_hz: 400.0,
            bandwidth_hz: 100.0,
            gain: 1.0,
        };
        MAX_FORMANTS + 1
    ];
    assert!(matches!(
        FormantBank::new(&too_many_formants, 48_000.0),
        Err(InstrumentError::LimitExceeded {
            limit: "MAX_FORMANTS",
            actual: 17,
            max: 16
        })
    ));

    // MAX_TARAF_STRINGS = 36
    let mut sar_cfg = SarangiConfig::default_for(48_000.0).unwrap();
    sar_cfg.taraf_strings = vec![
        TarafStringConfig {
            freq_hz: 261.63,
            damping: 0.1,
            coupling: 0.5,
        };
        MAX_TARAF_STRINGS + 1
    ];
    assert!(matches!(
        Sarangi::new(sar_cfg),
        Err(InstrumentError::LimitExceeded {
            limit: "MAX_TARAF_STRINGS",
            actual: 37,
            max: 36
        })
    ));

    // MAX_BLOCK_SAMPLES = 4096 across all 4 instruments
    let mut too_big = vec![0.0; MAX_BLOCK_SAMPLES + 1];
    let mut bansuri = Bansuri::new(BansuriConfig::default_for(48_000.0).unwrap()).unwrap();
    let mut shehnai = Shehnai::new(ShehnaiConfig::default_for(48_000.0).unwrap()).unwrap();
    let mut harmonium = Harmonium::new(HarmoniumConfig::default_for(48_000.0).unwrap()).unwrap();
    let mut sarangi = Sarangi::new(SarangiConfig::default_for(48_000.0).unwrap()).unwrap();

    for res in [
        bansuri.render_block(&mut too_big),
        shehnai.render_block(&mut too_big),
        harmonium.render_block(&mut too_big),
        sarangi.render_block(&mut too_big),
    ] {
        assert!(matches!(
            res,
            Err(InstrumentError::LimitExceeded {
                limit: "MAX_BLOCK_SAMPLES",
                actual: 4097,
                max: 4096
            })
        ));
    }
}

#[test]
fn transactional_fail_closed_setters_preserve_state_on_error() {
    // Bansuri
    let cfg_b = BansuriConfig::default_for(48_000.0).unwrap();
    let mut b1 = Bansuri::new(cfg_b.clone()).unwrap();
    let mut b2 = Bansuri::new(cfg_b).unwrap();
    assert!(b1.set_breath_pressure(f64::NAN).is_err());
    assert!(b1.set_target_frequency(50_000.0).is_err());
    assert!(b1.set_meend_cents(10_000.0).is_err());
    assert!(b1.set_gamaka(-1.0, 10.0).is_err());
    assert!(b1.trigger_murki(10.0, TINY_SUBNORMAL).is_err());
    let mut out1 = [0.0; 256];
    let mut out2 = [0.0; 256];
    b1.render_block(&mut out1).unwrap();
    b2.render_block(&mut out2).unwrap();
    assert_eq!(out1, out2);

    // Harmonium
    let cfg_h = HarmoniumConfig::default_for(48_000.0).unwrap();
    let mut h1 = Harmonium::new(cfg_h.clone()).unwrap();
    let mut h2 = Harmonium::new(cfg_h).unwrap();
    h1.pump_bellows(0.9).unwrap();
    h2.pump_bellows(0.9).unwrap();
    assert!(h1.note_on(22, 0, 0.8).is_err()); // Shruti22 only 0..22
    assert!(h1.note_on(0, 0, f64::INFINITY).is_err());
    assert!(h1.set_reed_bank(ReedBankMode::Triple, 100.0, true).is_err());
    assert!(h1
        .set_drone_stop(
            MAX_DRONE_STOPS,
            DroneStop {
                enabled: true,
                degree: 0,
                octave_offset: 0,
                gain: 0.5
            }
        )
        .is_err());
    h1.render_block(&mut out1).unwrap();
    h2.render_block(&mut out2).unwrap();
    assert_eq!(out1, out2);

    // Sarangi
    let cfg_s = SarangiConfig::default_for(48_000.0).unwrap();
    let mut s1 = Sarangi::new(cfg_s.clone()).unwrap();
    let mut s2 = Sarangi::new(cfg_s).unwrap();
    assert!(s1.select_main_string(3).is_err());
    assert!(s1.set_bow(0.5, f64::NAN).is_err());
    assert!(s1.set_bridge_coupling(1.0).is_err());
    assert!(s1
        .set_taraf_strings(&vec![
            TarafStringConfig {
                freq_hz: 220.0,
                damping: 0.1,
                coupling: 0.5
            };
            MAX_TARAF_STRINGS + 1
        ])
        .is_err());
    s1.render_block(&mut out1).unwrap();
    s2.render_block(&mut out2).unwrap();
    assert_eq!(out1, out2);
}

#[test]
fn dc_preserving_loss_and_zero_dc_formant_filters() {
    let mut loss = OnePoleLoss::new(0.9).unwrap();
    let mut y = 0.0;
    for _ in 0..500 {
        y = loss.process(0.5).unwrap();
    }
    assert!((y - 0.5).abs() < 1e-10, "OnePoleLoss must preserve DC: {y}");

    let mut formant = FormantFilter::new(
        FormantSpec {
            freq_hz: 1_000.0,
            bandwidth_hz: 120.0,
            gain: 1.5,
        },
        48_000.0,
    )
    .unwrap();
    assert!(formant.pole_radius() < 1.0);
    let mut fy = 0.0;
    for _ in 0..6_000 {
        fy = formant.process(0.5).unwrap();
    }
    assert!(fy.abs() < 1e-12, "FormantFilter must reject DC: {fy}");

    // TuningSystem bounds check
    let mut h = Harmonium::new(HarmoniumConfig::default_for(48_000.0).unwrap()).unwrap();
    h.set_tuning(TuningSystem::TwelveTet);
    assert!(h.tuning_freq_hz(12, 0).is_err());
    assert!(h.tuning_freq_hz(11, 0).is_ok());
}

#[test]
fn regression_public_sample_rate_validation_across_all_apis() {
    let bad_rates = [
        0.0,
        -48_000.0,
        100.0,
        7_999.99,
        384_000.01,
        TINY_SUBNORMAL,
        f64::NAN,
        f64::INFINITY,
        f64::NEG_INFINITY,
    ];
    let spec = FormantSpec {
        freq_hz: 600.0,
        bandwidth_hz: 100.0,
        gain: 1.0,
    };
    let taraf = TarafStringConfig {
        freq_hz: 261.63,
        damping: 0.1,
        coupling: 0.5,
    };

    assert_eq!(
        clamp_derived_freq_hz(440.0, 0.0),
        Err(InstrumentError::ZeroDivision {
            field: "sample_rate_hz"
        })
    );

    for &sr in &bad_rates {
        assert!(clamp_derived_freq_hz(440.0, sr).is_err(), "sr={sr}");
        assert!(validate_frequency_hz("f", 440.0, sr).is_err(), "sr={sr}");
        assert!(spec.validate(sr).is_err(), "sr={sr}");
        assert!(FormantFilter::new(spec, sr).is_err(), "sr={sr}");
        assert!(FormantBank::new(&[spec], sr).is_err(), "sr={sr}");
        assert!(FormantBank::new(&[], sr).is_err(), "sr={sr}");
        assert!(PitchExpression::new(sr, 440.0, 0.05, 5.0, 10.0).is_err(), "sr={sr}");
        assert!(taraf.validate(sr).is_err(), "sr={sr}");
    }
}

#[test]
fn regression_harmonium_set_tuning_retunes_and_prunes_out_of_domain_degrees() {
    let cfg = HarmoniumConfig::default_for(48_000.0).unwrap();
    let mut h = Harmonium::new(cfg).unwrap();
    h.pump_bellows(1.0).unwrap();
    h.set_pump_rate(1.5).unwrap();

    // Activate valid Shruti22 degrees: 7 (within 12-TET too) and 21 (out of TwelveTet domain)
    h.note_on(7, 0, 0.8).unwrap();
    h.note_on(21, 0, 0.9).unwrap();
    assert_eq!(h.active_voice_count(), 2);

    // Enable drones at degree 7 and degree 21
    h.set_drone_stop(
        0,
        DroneStop {
            enabled: true,
            degree: 21,
            octave_offset: 0,
            gain: 0.8,
        },
    )
    .unwrap();
    h.set_drone_stop(
        1,
        DroneStop {
            enabled: true,
            degree: 7,
            octave_offset: 0,
            gain: 0.6,
        },
    )
    .unwrap();

    // Switch Shruti22 -> TwelveTet: degree 21 voice & drone must be deactivated/reset, degree 7 kept
    h.set_tuning(TuningSystem::TwelveTet);
    assert_eq!(h.tuning(), TuningSystem::TwelveTet);
    assert_eq!(h.active_voice_count(), 1);

    let d0 = h.drone_stop(0).unwrap();
    assert!(!d0.enabled);
    assert!(d0.degree < 12);

    let d1 = h.drone_stop(1).unwrap();
    assert!(d1.enabled);
    assert_eq!(d1.degree, 7);

    let mut block = [0.0; 256];
    h.render_block(&mut block).unwrap();
    for &s in &block {
        assert!(s.is_finite());
    }
}
