//! Hostile input tests proving CWE-20, CWE-190, CWE-369, CWE-400, CWE-674, CWE-835,
//! and CWE-1333 resilience + transactional atomicity + zero hot-path allocations
//! in `indian-percussion` (`IND04`).

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;

use indian_percussion::{
    clamp_derived_freq_hz, flush_denormal, parse_bols, safe_soft_clip, validate_coupling,
    validate_pole_radius, Bayan, BayanConfig, BayanStroke, Dayan, DayanConfig, DayanStroke,
    Dholak, DholakConfig, DholakStroke, Ghatam, GhatamConfig, GhatamStroke, HelmholtzCavity,
    Kanjira, KanjiraConfig, KanjiraStroke, ModalBank, ModalResonator, ModeSpec, Mridangam,
    MridangamConfig, MridangamStroke, Pakhawaj, PakhawajConfig, PakhawajStroke,
    PercussionError, PercussionInstrument, Tabla, TablaConfig, TablaStroke, TalaRenderer,
    MAX_BLOCK_SAMPLES, MAX_BOL_BYTES, MAX_BOL_TOKENS, MAX_GROUP_DEPTH, MAX_MODES, MAX_SUBDIV,
    MAX_TEMPO_BPM, MIN_FREQ_HZ, MIN_SAMPLE_RATE_HZ, MIN_TEMPO_BPM, SUBNORMAL_THRESHOLD,
};

struct CountingAlloc;

thread_local! {
    static COUNT_THIS_THREAD: Cell<bool> = const { Cell::new(false) };
}
static ALLOC_COUNT: AtomicUsize = AtomicUsize::new(0);
static TEST_SERIAL: Mutex<()> = Mutex::new(());

#[global_allocator]
static GLOBAL: CountingAlloc = CountingAlloc;

#[allow(unsafe_code)]
unsafe impl GlobalAlloc for CountingAlloc {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        if COUNT_THIS_THREAD.try_with(|c| c.get()).unwrap_or(false) {
            ALLOC_COUNT.fetch_add(1, Ordering::Relaxed);
        }
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        unsafe { System.dealloc(ptr, layout) }
    }
}

const NON_FINITES: [f64; 3] = [f64::NAN, f64::INFINITY, f64::NEG_INFINITY];

#[test]
fn hostile_cwe_20_non_finite_and_subnormal_rejected() {
    let _g = TEST_SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    for bad in NON_FINITES {
        assert!(matches!(
            flush_denormal(bad),
            Err(PercussionError::NonFiniteOutput)
        ));
        assert!(matches!(
            safe_soft_clip(bad),
            Err(PercussionError::NonFiniteOutput)
        ));
        assert!(matches!(
            Dayan::new(bad, DayanConfig::default()),
            Err(PercussionError::NonFiniteInput {
                field: "sample_rate_hz"
            })
        ));
        assert!(matches!(
            Dayan::new(
                48_000.0,
                DayanConfig {
                    fundamental_hz: bad,
                    ..DayanConfig::default()
                }
            ),
            Err(PercussionError::NonFiniteInput {
                field: "dayan.fundamental_hz"
            })
        ));
        assert!(matches!(
            Bayan::new(
                48_000.0,
                BayanConfig {
                    heel_pressure: bad,
                    ..BayanConfig::default()
                }
            ),
            Err(PercussionError::NonFiniteInput {
                field: "bayan.heel_pressure"
            })
        ));
        assert!(matches!(
            Mridangam::new(
                48_000.0,
                MridangamConfig {
                    gumki_pressure: bad,
                    ..MridangamConfig::default()
                }
            ),
            Err(PercussionError::NonFiniteInput {
                field: "mridangam.gumki_pressure"
            })
        ));
        assert!(matches!(
            Pakhawaj::new(
                48_000.0,
                PakhawajConfig {
                    cavity_coupling: bad,
                    ..PakhawajConfig::default()
                }
            ),
            Err(PercussionError::NonFiniteInput {
                field: "pakhawaj.cavity_coupling"
            })
        ));
        assert!(matches!(
            Ghatam::new(
                48_000.0,
                GhatamConfig {
                    shell_hz: bad,
                    ..GhatamConfig::default()
                }
            ),
            Err(PercussionError::NonFiniteInput {
                field: "ghatam.shell_hz"
            })
        ));
        assert!(matches!(
            Kanjira::new(
                48_000.0,
                KanjiraConfig {
                    jingle_mix: bad,
                    ..KanjiraConfig::default()
                }
            ),
            Err(PercussionError::NonFiniteInput {
                field: "kanjira.jingle_mix"
            })
        ));
        assert!(matches!(
            Dholak::new(
                48_000.0,
                DholakConfig {
                    bass_bend: bad,
                    ..DholakConfig::default()
                }
            ),
            Err(PercussionError::NonFiniteInput {
                field: "dholak.bass_bend"
            })
        ));
    }

    // Positive validators must reject subnormals < SUBNORMAL_THRESHOLD.
    let sub = 1.0e-35_f64;
    assert!(sub > 0.0 && sub < SUBNORMAL_THRESHOLD);
    assert!(matches!(
        Dayan::new(sub, DayanConfig::default()),
        Err(PercussionError::SubnormalInput {
            field: "sample_rate_hz"
        })
    ));
    assert!(matches!(
        Dayan::new(
            48_000.0,
            DayanConfig {
                fundamental_hz: sub,
                ..DayanConfig::default()
            }
        ),
        Err(PercussionError::SubnormalInput {
            field: "dayan.fundamental_hz"
        })
    ));
    assert!(matches!(
        ModalResonator::new(48_000.0, 220.0, sub, 1.0),
        Err(PercussionError::SubnormalInput {
            field: "decay_seconds"
        })
    ));
    assert!(matches!(
        TalaRenderer::new(
            48_000.0,
            sub,
            "Dha",
            false,
            PercussionInstrument::tabla_default(48_000.0).unwrap()
        ),
        Err(PercussionError::SubnormalInput { field: "tempo_bpm" })
    ));
}

#[test]
fn hostile_validate_canonicalizes_negative_zero_and_subnormals() {
    let _g = TEST_SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let neg_zero = -0.0_f64;
    let tiny_neg = -1.0e-35_f64;
    let tiny_pos = 1.0e-35_f64;

    let d_cfg = DayanConfig {
        fundamental_hz: 293.66,
        syahi_harmonics: neg_zero,
        damping: tiny_pos,
        seed: 1,
    }
    .validate(48_000.0)
    .unwrap();
    assert_eq!(d_cfg.syahi_harmonics.to_bits(), 0.0_f64.to_bits());
    assert_eq!(d_cfg.damping.to_bits(), 0.0_f64.to_bits());

    let b_cfg = BayanConfig {
        fundamental_hz: 98.0,
        cavity_hz: 132.0,
        cavity_coupling: neg_zero,
        heel_pressure: tiny_pos,
        damping: neg_zero,
        seed: 2,
    }
    .validate(48_000.0)
    .unwrap();
    assert_eq!(b_cfg.cavity_coupling.to_bits(), 0.0_f64.to_bits());
    assert_eq!(b_cfg.heel_pressure.to_bits(), 0.0_f64.to_bits());
    assert_eq!(b_cfg.damping.to_bits(), 0.0_f64.to_bits());

    let mode = ModeSpec {
        ratio: 1.0,
        gain: neg_zero,
        decay_seconds: 0.25,
    }
    .validate()
    .unwrap();
    assert_eq!(mode.gain.to_bits(), 0.0_f64.to_bits());

    assert_eq!(flush_denormal(neg_zero).unwrap().to_bits(), 0.0_f64.to_bits());
    assert_eq!(flush_denormal(tiny_neg).unwrap().to_bits(), 0.0_f64.to_bits());
    assert_eq!(flush_denormal(tiny_pos).unwrap().to_bits(), 0.0_f64.to_bits());
}

#[test]
fn hostile_cwe_369_zero_divisors_and_out_of_range_rejected() {
    let _g = TEST_SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    assert!(matches!(
        Dayan::new(0.0, DayanConfig::default()),
        Err(PercussionError::ZeroDivision {
            field: "sample_rate_hz"
        })
    ));
    assert!(matches!(
        Dayan::new(MIN_SAMPLE_RATE_HZ - 1.0, DayanConfig::default()),
        Err(PercussionError::OutOfRange {
            field: "sample_rate_hz",
            ..
        })
    ));
    assert!(matches!(
        TalaRenderer::new(
            48_000.0,
            0.0,
            "Dha",
            false,
            PercussionInstrument::tabla_default(48_000.0).unwrap()
        ),
        Err(PercussionError::ZeroDivision { field: "tempo_bpm" })
    ));
    assert!(matches!(
        TalaRenderer::new(
            48_000.0,
            MIN_TEMPO_BPM - 0.5,
            "Dha",
            false,
            PercussionInstrument::tabla_default(48_000.0).unwrap()
        ),
        Err(PercussionError::OutOfRange {
            field: "tempo_bpm",
            ..
        })
    ));
    assert!(matches!(
        TalaRenderer::new(
            48_000.0,
            MAX_TEMPO_BPM + 0.5,
            "Dha",
            false,
            PercussionInstrument::tabla_default(48_000.0).unwrap()
        ),
        Err(PercussionError::OutOfRange {
            field: "tempo_bpm",
            ..
        })
    ));
    assert!(matches!(
        ModalResonator::new(48_000.0, 220.0, 0.0, 1.0),
        Err(PercussionError::ZeroDivision {
            field: "decay_seconds"
        })
    ));
}

#[test]
fn hostile_pole_stability_coupling_and_derived_frequency_clamping() {
    let _g = TEST_SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    for bad_pole in [1.0, -1.0, 0.99995, -0.99995, 2.0, f64::NAN] {
        assert!(validate_pole_radius("p", bad_pole).is_err());
    }
    for bad_k in [0.99, -0.99, 1.0, -1.0, f64::INFINITY] {
        assert!(validate_coupling("k", bad_k).is_err());
    }
    assert!(HelmholtzCavity::new(48_000.0, 120.0, 0.3, 0.99, 0.5).is_err());

    // Derived frequencies clamp strictly into [MIN_FREQ_HZ, (sr * 0.45).min(MAX_FREQ_HZ)].
    assert_eq!(clamp_derived_freq_hz(5.0, 48_000.0).unwrap(), MIN_FREQ_HZ);
    assert_eq!(clamp_derived_freq_hz(9_000.0, 8_000.0).unwrap(), 3_600.0);
    assert_eq!(clamp_derived_freq_hz(25_000.0, 192_000.0).unwrap(), 20_000.0);

    let bank = ModalBank::from_specs(
        8_000.0,
        1_000.0,
        &[ModeSpec {
            ratio: 50.0,
            gain: 1.0,
            decay_seconds: 10.0,
        }],
    )
    .unwrap();
    assert_eq!(bank.modes()[0].current_freq_hz(), 3_600.0);
    assert!(bank.modes()[0].pole_radius() < 1.0);
}

#[test]
fn hostile_cwe_400_674_1333_resource_caps_and_bol_syntax_rejected() {
    let _g = TEST_SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    // Oversized block rejected before mutation
    let mut big_block = vec![0.0; MAX_BLOCK_SAMPLES + 1];
    let mut tabla = Tabla::new(48_000.0, TablaConfig::default()).unwrap();
    assert!(matches!(
        tabla.render_block(&mut big_block),
        Err(PercussionError::LimitExceeded {
            limit: "MAX_BLOCK_SAMPLES",
            ..
        })
    ));

    let inst = PercussionInstrument::tabla_default(48_000.0).unwrap();
    let mut renderer = TalaRenderer::new(48_000.0, 120.0, "Dha Dhin", true, inst).unwrap();
    assert!(matches!(
        renderer.render_block(&mut big_block),
        Err(PercussionError::LimitExceeded {
            limit: "MAX_BLOCK_SAMPLES",
            ..
        })
    ));

    // > MAX_MODES rejected
    let too_many_modes = vec![
        ModeSpec {
            ratio: 1.0,
            gain: 0.5,
            decay_seconds: 0.2,
        };
        MAX_MODES + 1
    ];
    assert!(matches!(
        ModalBank::from_specs(48_000.0, 200.0, &too_many_modes),
        Err(PercussionError::LimitExceeded {
            limit: "MAX_MODES",
            ..
        })
    ));

    // > MAX_BOL_BYTES rejected
    let huge_bol = "Dha ".repeat(MAX_BOL_BYTES / 4 + 10);
    assert!(huge_bol.len() > MAX_BOL_BYTES);
    assert!(matches!(
        parse_bols(&huge_bol),
        Err(PercussionError::LimitExceeded {
            limit: "MAX_BOL_BYTES",
            ..
        })
    ));

    // > MAX_BOL_TOKENS within byte cap rejected
    let too_many_tokens = "- ".repeat(MAX_BOL_TOKENS + 1);
    assert!(too_many_tokens.len() <= MAX_BOL_BYTES);
    assert!(matches!(
        parse_bols(&too_many_tokens),
        Err(PercussionError::LimitExceeded {
            limit: "MAX_BOL_TOKENS",
            ..
        })
    ));

    // > MAX_SUBDIV inside [...] rejected
    let over_subdiv = format!("[{}]", "Ta ".repeat(MAX_SUBDIV + 1));
    assert!(matches!(
        parse_bols(&over_subdiv),
        Err(PercussionError::LimitExceeded {
            limit: "MAX_SUBDIV",
            ..
        })
    ));

    // > MAX_GROUP_DEPTH rejected iteratively
    let deep = format!("{}Dha{}", "[".repeat(MAX_GROUP_DEPTH + 1), "]".repeat(MAX_GROUP_DEPTH + 1));
    assert!(matches!(
        parse_bols(&deep),
        Err(PercussionError::LimitExceeded {
            limit: "MAX_GROUP_DEPTH",
            ..
        })
    ));

    // Malformed syntax rejected
    for bad_bol in [
        "[Dha Dhin",
        "Dha ]",
        "[]",
        "Dha | []",
        "Dha UnknownSyllable",
        "Dha \x07",
        "Dha धिन",
    ] {
        assert!(
            matches!(parse_bols(bad_bol), Err(PercussionError::SyntaxError { .. })),
            "expected SyntaxError for {bad_bol:?}"
        );
    }
}

#[test]
fn hostile_transactional_atomicity_on_rejected_calls() {
    let _g = TEST_SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let sr = 48_000.0;

    let mut tabla = Tabla::new(sr, TablaConfig::default()).unwrap();
    tabla.trigger(TablaStroke::Dha, 0.8).unwrap();
    let snap = tabla.clone();
    assert!(tabla.trigger(TablaStroke::Dhin, f64::NAN).is_err());
    assert!(tabla.trigger(TablaStroke::Dhin, 1.5).is_err());
    assert!(tabla.set_heel_pressure(-0.1).is_err());
    assert_eq!(tabla, snap);

    let mut bayan = Bayan::new(sr, BayanConfig::default()).unwrap();
    bayan.trigger(BayanStroke::Ge, 0.7).unwrap();
    let b_snap = bayan.clone();
    assert!(bayan.set_heel_pressure(f64::INFINITY).is_err());
    assert!(bayan.trigger(BayanStroke::Kat, -0.5).is_err());
    assert_eq!(bayan, b_snap);

    let mut dayan = Dayan::new(sr, DayanConfig::default()).unwrap();
    dayan.trigger(DayanStroke::Na, 0.7).unwrap();
    let d_snap = dayan.clone();
    assert!(dayan.trigger(DayanStroke::Tin, 2.0).is_err());
    assert_eq!(dayan, d_snap);

    let mut mridangam = Mridangam::new(sr, MridangamConfig::default()).unwrap();
    mridangam.trigger(MridangamStroke::Thom, 0.8).unwrap();
    let m_snap = mridangam.clone();
    assert!(mridangam.set_gumki_pressure(1.2).is_err());
    assert!(mridangam.trigger(MridangamStroke::Chapu, f64::NAN).is_err());
    assert_eq!(mridangam, m_snap);

    let mut pakhawaj = Pakhawaj::new(sr, PakhawajConfig::default()).unwrap();
    pakhawaj.trigger(PakhawajStroke::Dha, 0.8).unwrap();
    let p_snap = pakhawaj.clone();
    assert!(pakhawaj.set_gumki_pressure(-0.01).is_err());
    assert!(pakhawaj.trigger(PakhawajStroke::Kat, f64::NEG_INFINITY).is_err());
    assert_eq!(pakhawaj, p_snap);

    let mut ghatam = Ghatam::new(sr, GhatamConfig::default()).unwrap();
    ghatam.trigger(GhatamStroke::Gumki, 0.8).unwrap();
    let g_snap = ghatam.clone();
    assert!(ghatam.set_gumki_pressure(f64::NAN).is_err());
    assert!(ghatam.trigger(GhatamStroke::Ki, 1.1).is_err());
    assert_eq!(ghatam, g_snap);

    let mut kanjira = Kanjira::new(sr, KanjiraConfig::default()).unwrap();
    kanjira.trigger(KanjiraStroke::Tha, 0.8).unwrap();
    let k_snap = kanjira.clone();
    assert!(kanjira.set_pitch_bend(2.0).is_err());
    assert!(kanjira.trigger(KanjiraStroke::Nam, -1.0).is_err());
    assert_eq!(kanjira, k_snap);

    let mut dholak = Dholak::new(sr, DholakConfig::default()).unwrap();
    dholak.trigger(DholakStroke::Dha, 0.8).unwrap();
    let dh_snap = dholak.clone();
    assert!(dholak.set_bass_bend(-0.5).is_err());
    assert!(dholak.trigger(DholakStroke::Ge, f64::NAN).is_err());
    assert_eq!(dholak, dh_snap);

    let mut tala = TalaRenderer::new(
        sr,
        120.0,
        "Dha Dhin Dhin Dha",
        true,
        PercussionInstrument::tabla_default(sr).unwrap(),
    )
    .unwrap();
    let mut buf = [0.0; 256];
    tala.render_block(&mut buf).unwrap();
    let t_snap = tala.clone();
    assert!(tala.load_bols("Dha [Unclosed").is_err());
    assert!(tala.set_tempo_bpm(900.0).is_err());
    let mut bad_buf = vec![0.0; MAX_BLOCK_SAMPLES + 1];
    assert!(tala.render_block(&mut bad_buf).is_err());
    assert_eq!(tala, t_snap);
}

#[test]
fn hostile_zero_heap_allocations_on_audio_hot_path() {
    const fn assert_copy<T: Copy>() {}
    assert_copy::<ModalResonator>();
    assert_copy::<ModalBank>();

    let _g = TEST_SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let sr = 48_000.0;

    let mut tabla = Tabla::new(sr, TablaConfig::default()).unwrap();
    let mut tabla_buf = [0.0_f64; 4_096];

    let inst = PercussionInstrument::tabla_default(sr).unwrap();
    let mut tala = TalaRenderer::new(
        sr,
        120.0,
        "Dha Dhin Dhin Dha | Dha Tin Tin Ta",
        true,
        inst,
    )
    .unwrap();
    let mut tala_buf = [0.0_f64; 4_096];

    ALLOC_COUNT.store(0, Ordering::SeqCst);
    COUNT_THIS_THREAD.with(|c| c.set(true));

    tabla.trigger(TablaStroke::Tirakit, 0.9).unwrap();
    for _ in 0..4 {
        tabla.render_block(&mut tabla_buf).unwrap();
    }
    for _ in 0..48 {
        tala.render_block(&mut tala_buf).unwrap();
    }

    COUNT_THIS_THREAD.with(|c| c.set(false));
    assert_eq!(
        ALLOC_COUNT.load(Ordering::SeqCst),
        0,
        "audio hot path (Tabla Tirakit + TalaRenderer) must perform zero heap allocations"
    );
}

#[test]
fn hostile_explicit_modal_and_helmholtz_frequencies_rejected() {
    let _g = TEST_SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let specs = [ModeSpec {
        ratio: 1.0,
        gain: 1.0,
        decay_seconds: 0.2,
    }];

    for bad_freq in [0.0, -500.0, 1.0e-35, 19.9, 22_000.0, f64::NAN, f64::INFINITY] {
        assert!(
            ModalResonator::new(48_000.0, bad_freq, 0.2, 1.0).is_err(),
            "ModalResonator::new must reject {bad_freq:?}"
        );
        assert!(
            ModalBank::from_specs(48_000.0, bad_freq, &specs).is_err(),
            "ModalBank::from_specs must reject {bad_freq:?}"
        );
        assert!(
            HelmholtzCavity::new(48_000.0, bad_freq, 0.2, 0.5, 0.5).is_err(),
            "HelmholtzCavity::new must reject {bad_freq:?}"
        );
    }

    // Above 0.45 * 8000 = 3600 Hz must also be rejected explicitly.
    assert!(ModalResonator::new(8_000.0, 4_000.0, 0.2, 1.0).is_err());
    assert!(ModalBank::from_specs(8_000.0, 4_000.0, &specs).is_err());
    assert!(HelmholtzCavity::new(8_000.0, 4_000.0, 0.2, 0.5, 0.5).is_err());
}

#[test]
fn hostile_tala_late_subdivision_fires_and_sr_mismatch_rejected() {
    let _g = TEST_SERIAL.lock().unwrap_or_else(|e| e.into_inner());

    // Sample-rate mismatch between TalaRenderer and instrument must fail closed.
    let mismatch = TalaRenderer::new(
        384_000.0,
        120.0,
        "Dha Dhin",
        true,
        PercussionInstrument::tabla_default(8_000.0).unwrap(),
    );
    assert!(matches!(
        mismatch,
        Err(PercussionError::InvalidConfiguration { .. })
    ));

    // Depth-3 late subdivision (4095/4096 of a beat at 8 kHz, 400 BPM -> cycle_samples = 1200)
    // must fire inside 0..1200 rather than rounding onto 1200 and getting dropped.
    let deep_late = "[- - - - - - - - - - - - - - - [- - - - - - - - - - - - - - - [- - - - - - - - - - - - - - - Dha]]]";
    let mut renderer = TalaRenderer::new(
        8_000.0,
        400.0,
        deep_late,
        false,
        PercussionInstrument::tabla_default(8_000.0).unwrap(),
    )
    .unwrap();
    let mut cycle = vec![0.0_f64; 1_200];
    renderer.render_block(&mut cycle).unwrap();
    let peak = cycle.iter().copied().fold(0.0_f64, |acc, s| acc.max(s.abs()));
    assert!(peak > 0.002, "late-beat subdivision Dha was dropped (peak={peak})");

    // Pressure setters mark bend_dirty = true so live modulation takes effect without retriggering.
    let mut bayan_a = Bayan::new(48_000.0, BayanConfig::default()).unwrap();
    let mut bayan_b = Bayan::new(48_000.0, BayanConfig::default()).unwrap();
    bayan_a.trigger(BayanStroke::Ge, 0.9).unwrap();
    bayan_b.trigger(BayanStroke::Ge, 0.9).unwrap();
    let mut warm = [0.0; 256];
    bayan_a.render_block(&mut warm).unwrap();
    bayan_b.render_block(&mut warm).unwrap();
    bayan_b.set_heel_pressure(0.95).unwrap();
    let mut out_a = [0.0; 512];
    let mut out_b = [0.0; 512];
    bayan_a.render_block(&mut out_a).unwrap();
    bayan_b.render_block(&mut out_b).unwrap();
    let diff: f64 = out_a.iter().zip(out_b.iter()).map(|(x, y)| (x - y).abs()).sum();
    assert!(diff > 0.5, "live set_heel_pressure did not modulate resonator");
}
