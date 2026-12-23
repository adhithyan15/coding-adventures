//! Hostile input tests proving CWE-20, CWE-190, CWE-369, CWE-400, CWE-407,
//! CWE-674, CWE-681, CWE-789 resilience, work-budget enforcement, boundary
//! exactness (lo-1, lo, hi, hi+1), and atomic error rollback in `audio-time-pitch` (`AUD02`).

use audio_time_pitch::{
    canonicalize_input_sample, canonicalize_output_sample, checked_interleaved_len,
    checked_output_frames, checked_output_frames_u64, flush_denormal, measure_peak_frequency_hz,
    validate_channels, validate_frame_size, validate_pitch_semitones, validate_sample_rate,
    validate_search_window, validate_time_ratio, validate_transient_threshold, PhaseVocoder,
    PhaseVocoderConfig, TimePitchConfig, TimePitchError, TimePitchMode, TimePitchProcessor,
    WindowType, WorkBudget, WsolaConfig, WsolaTimeStretcher, MAX_CHANNELS, MAX_FRAME_SIZE,
    MAX_INPUT_FRAMES, MAX_OUTPUT_FRAMES, MAX_PITCH_SEMITONES, MAX_SAMPLE_AMPLITUDE,
    MAX_SAMPLE_RATE_HZ, MAX_SEARCH_WINDOW, MAX_TIME_RATIO, MAX_TRANSIENT_THRESHOLD,
    MAX_WORK_BUDGET, MIN_CHANNELS, MIN_FRAME_SIZE, MIN_PITCH_SEMITONES, MIN_SAMPLE_RATE_HZ,
    MIN_TIME_RATIO, MIN_TRANSIENT_THRESHOLD, SUBNORMAL_THRESHOLD,
};

const NON_FINITES: [f64; 3] = [f64::NAN, f64::INFINITY, f64::NEG_INFINITY];
const SUBNORMALS: [f64; 2] = [f64::MIN_POSITIVE / 2.0, -f64::MIN_POSITIVE / 4.0];

#[test]
fn hostile_cwe_20_non_finite_and_subnormal_scalars_rejected() {
    for bad in NON_FINITES {
        assert!(matches!(
            validate_sample_rate(bad),
            Err(TimePitchError::NonFiniteInput {
                field: "sample_rate_hz"
            })
        ));
        assert!(matches!(
            validate_time_ratio(bad),
            Err(TimePitchError::NonFiniteInput {
                field: "time_ratio"
            })
        ));
        assert!(matches!(
            validate_pitch_semitones(bad),
            Err(TimePitchError::NonFiniteInput {
                field: "pitch_semitones"
            })
        ));
        assert!(matches!(
            validate_transient_threshold(bad),
            Err(TimePitchError::NonFiniteInput {
                field: "transient_threshold"
            })
        ));
        assert!(matches!(
            checked_output_frames(1_024, bad),
            Err(TimePitchError::NonFiniteInput {
                field: "time_ratio"
            })
        ));
        assert!(matches!(
            flush_denormal(bad),
            Err(TimePitchError::NonFiniteOutput)
        ));
        assert!(matches!(
            canonicalize_input_sample(bad),
            Err(TimePitchError::NonFiniteInput { field: "input" })
        ));
        assert!(matches!(
            canonicalize_output_sample(bad),
            Err(TimePitchError::NonFiniteOutput)
        ));
        assert!(matches!(
            TimePitchProcessor::render_offline(
                TimePitchConfig {
                    time_ratio: bad,
                    ..TimePitchConfig::default()
                },
                &[0.1; 128]
            ),
            Err(TimePitchError::NonFiniteInput {
                field: "time_ratio"
            })
        ));
    }

    for sub in SUBNORMALS {
        assert!(matches!(
            validate_sample_rate(sub),
            Err(TimePitchError::SubnormalInput {
                field: "sample_rate_hz"
            })
        ));
        assert!(matches!(
            validate_time_ratio(sub),
            Err(TimePitchError::SubnormalInput {
                field: "time_ratio"
            })
        ));
        assert!(matches!(
            validate_pitch_semitones(sub),
            Err(TimePitchError::SubnormalInput {
                field: "pitch_semitones"
            })
        ));
        assert!(matches!(
            validate_transient_threshold(sub),
            Err(TimePitchError::SubnormalInput {
                field: "transient_threshold"
            })
        ));
        assert!(matches!(
            checked_output_frames(usize::MAX, sub),
            Err(TimePitchError::SubnormalInput {
                field: "time_ratio"
            })
        ));
    }
}

#[test]
fn hostile_cwe_20_exact_boundaries_lo_minus_1_lo_hi_hi_plus_1() {
    // Channels: [1, 16]
    assert!(matches!(
        validate_channels(MIN_CHANNELS - 1),
        Err(TimePitchError::ZeroDimension { field: "channels" })
    ));
    assert_eq!(validate_channels(MIN_CHANNELS).unwrap(), MIN_CHANNELS);
    assert_eq!(validate_channels(MAX_CHANNELS).unwrap(), MAX_CHANNELS);
    assert!(matches!(
        validate_channels(MAX_CHANNELS + 1),
        Err(TimePitchError::LimitExceeded {
            limit: "MAX_CHANNELS",
            ..
        })
    ));

    // Sample rate: [8000, 384000], zero -> ZeroDivision
    assert!(matches!(
        validate_sample_rate(0.0),
        Err(TimePitchError::ZeroDivision {
            field: "sample_rate_hz"
        })
    ));
    assert!(matches!(
        validate_sample_rate(MIN_SAMPLE_RATE_HZ - 1.0),
        Err(TimePitchError::OutOfRange {
            field: "sample_rate_hz",
            ..
        })
    ));
    assert_eq!(
        validate_sample_rate(MIN_SAMPLE_RATE_HZ).unwrap(),
        MIN_SAMPLE_RATE_HZ
    );
    assert_eq!(
        validate_sample_rate(MAX_SAMPLE_RATE_HZ).unwrap(),
        MAX_SAMPLE_RATE_HZ
    );
    assert!(matches!(
        validate_sample_rate(MAX_SAMPLE_RATE_HZ + 1.0),
        Err(TimePitchError::OutOfRange {
            field: "sample_rate_hz",
            ..
        })
    ));

    // Time ratio: [0.25, 4.0], zero -> ZeroDivision
    assert!(matches!(
        validate_time_ratio(0.0),
        Err(TimePitchError::ZeroDivision {
            field: "time_ratio"
        })
    ));
    assert!(matches!(
        validate_time_ratio(MIN_TIME_RATIO - 1.0e-6),
        Err(TimePitchError::OutOfRange {
            field: "time_ratio",
            ..
        })
    ));
    assert_eq!(validate_time_ratio(MIN_TIME_RATIO).unwrap(), MIN_TIME_RATIO);
    assert_eq!(validate_time_ratio(MAX_TIME_RATIO).unwrap(), MAX_TIME_RATIO);
    assert!(matches!(
        validate_time_ratio(MAX_TIME_RATIO + 1.0e-6),
        Err(TimePitchError::OutOfRange {
            field: "time_ratio",
            ..
        })
    ));

    // Pitch semitones: [-24.0, +24.0]
    assert!(matches!(
        validate_pitch_semitones(MIN_PITCH_SEMITONES - 1.0e-6),
        Err(TimePitchError::OutOfRange {
            field: "pitch_semitones",
            ..
        })
    ));
    assert_eq!(
        validate_pitch_semitones(MIN_PITCH_SEMITONES).unwrap(),
        MIN_PITCH_SEMITONES
    );
    assert_eq!(validate_pitch_semitones(0.0).unwrap(), 0.0);
    assert_eq!(
        validate_pitch_semitones(MAX_PITCH_SEMITONES).unwrap(),
        MAX_PITCH_SEMITONES
    );
    assert!(matches!(
        validate_pitch_semitones(MAX_PITCH_SEMITONES + 1.0e-6),
        Err(TimePitchError::OutOfRange {
            field: "pitch_semitones",
            ..
        })
    ));

    // Frame size: power of 2 in [64, 8192]
    assert!(matches!(
        validate_frame_size(0),
        Err(TimePitchError::ZeroDimension {
            field: "frame_size"
        })
    ));
    assert!(matches!(
        validate_frame_size(MIN_FRAME_SIZE - 1),
        Err(TimePitchError::OutOfRange {
            field: "frame_size",
            ..
        })
    ));
    assert_eq!(validate_frame_size(MIN_FRAME_SIZE).unwrap(), MIN_FRAME_SIZE);
    assert!(matches!(
        validate_frame_size(MIN_FRAME_SIZE + 1),
        Err(TimePitchError::InvalidParameter {
            field: "frame_size",
            ..
        })
    ));
    assert_eq!(validate_frame_size(MAX_FRAME_SIZE).unwrap(), MAX_FRAME_SIZE);
    assert!(matches!(
        validate_frame_size(MAX_FRAME_SIZE + 1),
        Err(TimePitchError::LimitExceeded {
            limit: "MAX_FRAME_SIZE",
            ..
        })
    ));

    // Search window: [0, 1024]
    assert_eq!(validate_search_window(0).unwrap(), 0);
    assert_eq!(
        validate_search_window(MAX_SEARCH_WINDOW).unwrap(),
        MAX_SEARCH_WINDOW
    );
    assert!(matches!(
        validate_search_window(MAX_SEARCH_WINDOW + 1),
        Err(TimePitchError::LimitExceeded {
            limit: "MAX_SEARCH_WINDOW",
            ..
        })
    ));

    // Transient threshold: [1.0, 20.0]
    assert!(matches!(
        validate_transient_threshold(MIN_TRANSIENT_THRESHOLD - 0.01),
        Err(TimePitchError::OutOfRange {
            field: "transient_threshold",
            ..
        })
    ));
    assert_eq!(
        validate_transient_threshold(MIN_TRANSIENT_THRESHOLD).unwrap(),
        MIN_TRANSIENT_THRESHOLD
    );
    assert_eq!(
        validate_transient_threshold(MAX_TRANSIENT_THRESHOLD).unwrap(),
        MAX_TRANSIENT_THRESHOLD
    );
    assert!(matches!(
        validate_transient_threshold(MAX_TRANSIENT_THRESHOLD + 0.01),
        Err(TimePitchError::OutOfRange {
            field: "transient_threshold",
            ..
        })
    ));
}

#[test]
fn hostile_cwe_20_amplitude_bounds_and_ftz_canonicalization() {
    assert_eq!(
        canonicalize_input_sample(MAX_SAMPLE_AMPLITUDE).unwrap(),
        MAX_SAMPLE_AMPLITUDE
    );
    assert_eq!(
        canonicalize_input_sample(-MAX_SAMPLE_AMPLITUDE).unwrap(),
        -MAX_SAMPLE_AMPLITUDE
    );
    assert!(matches!(
        canonicalize_input_sample(MAX_SAMPLE_AMPLITUDE + 1.0),
        Err(TimePitchError::OutOfRange { field: "input", .. })
    ));
    assert!(matches!(
        canonicalize_input_sample(-MAX_SAMPLE_AMPLITUDE - 1.0),
        Err(TimePitchError::OutOfRange { field: "input", .. })
    ));

    // Output clamps excessive magnitude safely to [-MAX_SAMPLE_AMPLITUDE, MAX_SAMPLE_AMPLITUDE]
    assert_eq!(
        canonicalize_output_sample(MAX_SAMPLE_AMPLITUDE * 3.0).unwrap(),
        MAX_SAMPLE_AMPLITUDE
    );
    assert_eq!(
        canonicalize_output_sample(-MAX_SAMPLE_AMPLITUDE * 3.0).unwrap(),
        -MAX_SAMPLE_AMPLITUDE
    );

    // -0.0 and sub-threshold magnitudes canonicalize to +0.0
    assert_eq!(
        canonicalize_input_sample(-0.0).unwrap().to_bits(),
        0.0_f64.to_bits()
    );
    assert_eq!(
        canonicalize_output_sample(-0.0).unwrap().to_bits(),
        0.0_f64.to_bits()
    );
    assert_eq!(
        canonicalize_output_sample(SUBNORMAL_THRESHOLD * 0.5)
            .unwrap()
            .to_bits(),
        0.0_f64.to_bits()
    );
    assert_eq!(
        canonicalize_output_sample(f64::MIN_POSITIVE / 2.0)
            .unwrap()
            .to_bits(),
        0.0_f64.to_bits()
    );
}

#[test]
fn hostile_cwe_190_789_checked_output_frames_before_allocation() {
    // Ratio validated BEFORE input_frames / allocation math
    assert!(matches!(
        checked_output_frames(usize::MAX, f64::NAN),
        Err(TimePitchError::NonFiniteInput {
            field: "time_ratio"
        })
    ));
    assert!(matches!(
        checked_output_frames(usize::MAX, f64::INFINITY),
        Err(TimePitchError::NonFiniteInput {
            field: "time_ratio"
        })
    ));
    assert!(matches!(
        checked_output_frames(usize::MAX, 0.0),
        Err(TimePitchError::ZeroDivision {
            field: "time_ratio"
        })
    ));
    assert!(matches!(
        checked_output_frames(MAX_INPUT_FRAMES, 4.0001),
        Err(TimePitchError::OutOfRange {
            field: "time_ratio",
            ..
        })
    ));

    // Exact boundary: MAX_INPUT_FRAMES * 4.0 == MAX_OUTPUT_FRAMES
    assert_eq!(
        checked_output_frames(MAX_INPUT_FRAMES, MAX_TIME_RATIO).unwrap(),
        MAX_OUTPUT_FRAMES
    );
    assert!(matches!(
        checked_output_frames(MAX_INPUT_FRAMES + 1, 1.0),
        Err(TimePitchError::LimitExceeded {
            limit: "MAX_INPUT_FRAMES",
            ..
        })
    ));
    assert!(matches!(
        checked_output_frames(usize::MAX, 2.0),
        Err(TimePitchError::LimitExceeded {
            limit: "MAX_INPUT_FRAMES",
            ..
        })
    ));

    // Integer-domain model boundaries
    assert_eq!(
        checked_output_frames_u64(MAX_INPUT_FRAMES as u64, 4_000).unwrap(),
        MAX_OUTPUT_FRAMES as u64
    );
    assert!(matches!(
        checked_output_frames_u64(u64::MAX, 4_000),
        Err(TimePitchError::LimitExceeded {
            limit: "MAX_INPUT_FRAMES",
            ..
        })
    ));
    assert!(matches!(
        checked_output_frames_u64(48_000, 0),
        Err(TimePitchError::ZeroDivision {
            field: "time_ratio"
        })
    ));
    assert!(matches!(
        checked_output_frames_u64(48_000, 249),
        Err(TimePitchError::OutOfRange {
            field: "time_ratio",
            ..
        })
    ));
    assert_eq!(checked_output_frames_u64(48_000, 250).unwrap(), 12_000);
    assert!(matches!(
        checked_output_frames_u64(48_000, 4_001),
        Err(TimePitchError::OutOfRange {
            field: "time_ratio",
            ..
        })
    ));

    assert!(matches!(
        checked_interleaved_len(usize::MAX, 2),
        Err(TimePitchError::CheckedOverflow {
            field: "interleaved_samples"
        })
    ));
}

#[test]
fn hostile_cwe_400_407_work_budget_charged_at_every_loop_level() {
    // Unit boundary on WorkBudget
    let mut b = WorkBudget::default_budget();
    b.charge(MAX_WORK_BUDGET).unwrap();
    assert_eq!(b.remaining(), 0);
    assert!(matches!(
        b.charge(1),
        Err(TimePitchError::LimitExceeded {
            limit: "MAX_WORK_BUDGET",
            ..
        })
    ));

    // Construct an input that passes EVERY individual parameter cap:
    // channels = 4 (<= 16), frame_size = 4096 (<= 8192), search_window = 1024 (<= 1024),
    // time_ratio = 4.0 (<= 4.0), input_frames = 16_384 (<= 1_048_576), output = 65_536 (<= 4_194_304).
    // Yet 4 ch * 32 hops * 2049 candidates * 2048 inner samples ~= 5.37e8 > MAX_WORK_BUDGET (2.68e8)!
    let cfg = TimePitchConfig {
        mode: TimePitchMode::Wsola,
        sample_rate_hz: 48_000.0,
        channels: 4,
        time_ratio: 4.0,
        frame_size: 4_096,
        search_window: MAX_SEARCH_WINDOW,
        ..TimePitchConfig::default()
    };
    let input = vec![0.1_f64; 16_384 * 4];
    let err = TimePitchProcessor::render_offline(cfg, &input).unwrap_err();
    assert!(
        matches!(
            err,
            TimePitchError::LimitExceeded {
                limit: "MAX_WORK_BUDGET",
                ..
            }
        ),
        "expected MAX_WORK_BUDGET exhaustion, got {err:?}"
    );
}

#[test]
fn hostile_atomic_rollback_on_rejected_calls_and_budget_exhaustion() {
    // 1. WSOLA atomic rollback
    let cfg = TimePitchConfig {
        mode: TimePitchMode::Wsola,
        sample_rate_hz: 48_000.0,
        channels: 2,
        time_ratio: 1.5,
        frame_size: 512,
        search_window: 128,
        ..TimePitchConfig::default()
    };
    let mut proc_a = TimePitchProcessor::new(cfg).unwrap();
    let warmup: Vec<f64> = (0..1_200 * 2).map(|i| ((i as f64) * 0.01).sin()).collect();
    let out_warm_a = proc_a.process(&warmup).unwrap();
    let mut proc_ref = proc_a.clone();

    // Inject shape mismatch (odd length for stereo)
    assert!(matches!(
        proc_a.process(&[0.1, 0.2, 0.3]),
        Err(TimePitchError::ShapeMismatch { .. })
    ));
    // Inject NaN inside valid-length chunk
    let mut poisoned = vec![0.1_f64; 512 * 2];
    poisoned[900] = f64::NAN;
    assert!(matches!(
        proc_a.process(&poisoned),
        Err(TimePitchError::NonFiniteInput { field: "input" })
    ));
    // Inject out-of-bounds amplitude
    let mut over_amp = vec![0.1_f64; 512 * 2];
    over_amp[100] = MAX_SAMPLE_AMPLITUDE + 10.0;
    assert!(matches!(
        proc_a.process(&over_amp),
        Err(TimePitchError::OutOfRange { field: "input", .. })
    ));

    assert_eq!(proc_a.total_in_frames(), proc_ref.total_in_frames());
    assert_eq!(proc_a.total_out_frames(), proc_ref.total_out_frames());

    // Subsequent valid audio + flush must match untouched clone bit-for-bit
    let tail_in: Vec<f64> = (0..800 * 2).map(|i| ((i as f64) * 0.02).cos()).collect();
    let out_a1 = proc_a.process(&tail_in).unwrap();
    let out_r1 = proc_ref.process(&tail_in).unwrap();
    assert_eq!(out_a1, out_r1);
    assert_eq!(proc_a.flush().unwrap(), proc_ref.flush().unwrap());
    assert!(!out_warm_a.is_empty());

    // 2. Budget-exhaustion atomic rollback on PhaseVocoder & WSOLA
    let mut heavy_wsola = TimePitchProcessor::new(TimePitchConfig {
        mode: TimePitchMode::Wsola,
        sample_rate_hz: 48_000.0,
        channels: 4,
        time_ratio: 4.0,
        frame_size: 4_096,
        search_window: MAX_SEARCH_WINDOW,
        ..TimePitchConfig::default()
    })
    .unwrap();
    let small_ok = vec![0.25_f64; 2_500 * 4];
    let _ = heavy_wsola.process(&small_ok).unwrap();
    let snapshot_in = heavy_wsola.total_in_frames();
    let snapshot_out = heavy_wsola.total_out_frames();
    let snapshot_clone = heavy_wsola.clone();

    let huge_work = vec![0.2_f64; 16_384 * 4];
    assert!(matches!(
        heavy_wsola.process(&huge_work),
        Err(TimePitchError::LimitExceeded {
            limit: "MAX_WORK_BUDGET",
            ..
        })
    ));
    assert_eq!(heavy_wsola.total_in_frames(), snapshot_in);
    assert_eq!(heavy_wsola.total_out_frames(), snapshot_out);
    assert_eq!(
        heavy_wsola.flush().unwrap(),
        snapshot_clone.clone().flush().unwrap()
    );

    // 3. PhaseVocoder setter and process rollback
    let mut pv = PhaseVocoder::new(PhaseVocoderConfig {
        sample_rate_hz: 48_000.0,
        channels: 2,
        time_ratio: 1.0,
        pitch_semitones: 5.0,
        frame_size: 512,
        ..PhaseVocoderConfig::default()
    })
    .unwrap();
    let _ = pv.process(&warmup).unwrap();
    let pv_ref = pv.clone();
    assert!(pv.set_time_ratio(f64::NAN).is_err());
    assert!(pv.set_pitch_semitones(25.0).is_err());
    assert!(pv.process(&poisoned).is_err());
    assert_eq!(pv.config(), pv_ref.config());
    assert_eq!(pv.total_in_frames(), pv_ref.total_in_frames());
    assert_eq!(pv.flush().unwrap(), pv_ref.clone().flush().unwrap());

    // 4. Reject WSOLA with non-zero pitch_semitones and short STFT signal
    assert!(matches!(
        TimePitchProcessor::new(TimePitchConfig {
            mode: TimePitchMode::Wsola,
            pitch_semitones: 1.0,
            ..TimePitchConfig::default()
        }),
        Err(TimePitchError::InvalidParameter {
            field: "pitch_semitones",
            ..
        })
    ));
    assert!(matches!(
        measure_peak_frequency_hz(&[0.0; 16], 48_000.0, 256),
        Err(TimePitchError::InvalidParameter {
            field: "signal",
            ..
        })
    ));
}

#[test]
fn audit_r1_f1_linear_ring_buffer_and_projected_output_cap() {
    // 1. 240k-frame mono WSOLA (frame_size=64, time_ratio=4.0, search_window=0)
    // and 160k-frame mono PhaseVocoder (pitch=+24, frame_size=4096) must finish linearly.
    let wsola_in = vec![0.1_f64; 240_000];
    let wsola_out = WsolaTimeStretcher::render_offline(
        WsolaConfig {
            sample_rate_hz: 48_000.0,
            channels: 1,
            time_ratio: 4.0,
            frame_size: 64,
            search_window: 0,
        },
        &wsola_in,
    )
    .unwrap();
    assert_eq!(wsola_out.len(), 960_000);

    let pv_in = vec![0.1_f64; 160_000];
    let pv_out = PhaseVocoder::render_offline(
        PhaseVocoderConfig {
            sample_rate_hz: 48_000.0,
            channels: 1,
            time_ratio: 1.0,
            pitch_semitones: 24.0,
            frame_size: 4_096,
            ..PhaseVocoderConfig::default()
        },
        &pv_in,
    )
    .unwrap();
    assert_eq!(pv_out.len(), 160_000);

    // 2. 2-call streaming projected output cap check upfront before allocation:
    // Call 1 buffers 8,191 frames (< frame_size + search_window = 9,216), emitting 0;
    // Call 2 passes MAX_INPUT_FRAMES at 4.0x -> projected output > MAX_OUTPUT_FRAMES -> rejected upfront.
    let mut w = WsolaTimeStretcher::new(WsolaConfig {
        sample_rate_hz: 48_000.0,
        channels: 1,
        time_ratio: 4.0,
        frame_size: 8_192,
        search_window: 1_024,
    })
    .unwrap();
    let warm = vec![0.0_f64; 8_191];
    assert!(w.process(&warm).unwrap().is_empty());
    let huge = vec![0.0_f64; MAX_INPUT_FRAMES];
    assert!(matches!(
        w.process(&huge),
        Err(TimePitchError::LimitExceeded {
            limit: "MAX_OUTPUT_FRAMES",
            ..
        })
    ));
}

#[test]
fn audit_r1_f2_long_multichunk_phase_vocoder_flush_succeeds() {
    // 66 chunks of 4,096 frames at 4.0x / +24st (>5.6s at 48 kHz; cumulative PV > MAX_OUTPUT_FRAMES)
    let mut pv = PhaseVocoder::new(PhaseVocoderConfig {
        sample_rate_hz: 48_000.0,
        channels: 1,
        time_ratio: 4.0,
        pitch_semitones: 24.0,
        frame_size: 1_024,
        ..PhaseVocoderConfig::default()
    })
    .unwrap();
    let chunk = vec![0.05_f64; 4_096];
    let mut total_out = 0_usize;
    for _ in 0..66 {
        total_out += pv.process(&chunk).unwrap().len();
    }
    let tail = pv.flush().unwrap();
    total_out += tail.len();
    assert_eq!(total_out, 66 * 4_096 * 4);
}

#[test]
fn audit_r1_f3_blackman_silent_prefix_no_roundoff_amplification() {
    let mut input = vec![0.0_f64; 16_384];
    for (i, s) in input.iter_mut().enumerate().skip(1_024) {
        *s = 0.8 * (2.0 * std::f64::consts::PI * 440.0 * (i as f64) / 48_000.0).sin();
    }
    let out = PhaseVocoder::render_offline(
        PhaseVocoderConfig {
            sample_rate_hz: 48_000.0,
            channels: 1,
            time_ratio: 1.0,
            pitch_semitones: 0.0,
            frame_size: 8_192,
            window: WindowType::Blackman,
            ..PhaseVocoderConfig::default()
        },
        &input,
    )
    .unwrap();
    assert_eq!(out.len(), 16_384);
    for (idx, &v) in out.iter().enumerate().take(512) {
        assert!(
            v.abs() < 1.0e-4,
            "silent prefix sample {idx} amplified to {v}"
        );
    }
}

#[test]
fn audit_r1_f4_midstream_ratio_and_pitch_switching_continuity() {
    // (a1) WSOLA buffered-input re-pricing:
    // With frame_size=2048 (Hs=1024), buf1=2000 buffers 0 hops; after switching 4.0 -> 0.25,
    // buf2=600 emits 1 hop (1024) and flush() emits 0 (no 6,102 bogus trailing zeros).
    let mut w_buf = WsolaTimeStretcher::new(WsolaConfig {
        sample_rate_hz: 48_000.0,
        channels: 1,
        time_ratio: 4.0,
        frame_size: 2_048,
        search_window: 256,
    })
    .unwrap();
    let buf1 = vec![0.3_f64; 2_000];
    let buf2 = vec![0.3_f64; 600];
    assert!(w_buf.process(&buf1).unwrap().is_empty());
    w_buf.set_time_ratio(0.25).unwrap();
    let out_b = w_buf.process(&buf2).unwrap();
    let out_c = w_buf.flush().unwrap();
    assert_eq!(out_b.len(), 1_024);
    assert_eq!(out_c.len(), 0);

    // With frame_size=512 (Hs=256), buf1=600 buffers 0 hops; switching 4.0 -> 0.25
    // before buf2=2000 hits exact target 650 frames.
    let mut w_exact = WsolaTimeStretcher::new(WsolaConfig {
        sample_rate_hz: 48_000.0,
        channels: 1,
        time_ratio: 4.0,
        frame_size: 512,
        search_window: 256,
    })
    .unwrap();
    assert!(w_exact.process(&vec![0.3_f64; 600]).unwrap().is_empty());
    w_exact.set_time_ratio(0.25).unwrap();
    let ex_b = w_exact.process(&vec![0.3_f64; 2_000]).unwrap();
    let ex_c = w_exact.flush().unwrap();
    assert_eq!(ex_b.len() + ex_c.len(), 650);

    let mut w_buf_rev = WsolaTimeStretcher::new(WsolaConfig {
        sample_rate_hz: 48_000.0,
        channels: 1,
        time_ratio: 0.25,
        frame_size: 2_048,
        search_window: 256,
    })
    .unwrap();
    assert!(w_buf_rev.process(&buf1).unwrap().is_empty());
    w_buf_rev.set_time_ratio(4.0).unwrap();
    let rev_b = w_buf_rev.process(&buf2).unwrap();
    let rev_c = w_buf_rev.flush().unwrap();
    assert_eq!(rev_b.len() + rev_c.len(), 10_400);

    // (a2) WSOLA active-hop re-pricing (frame_size=1024)
    let mut w1 = WsolaTimeStretcher::new(WsolaConfig {
        sample_rate_hz: 48_000.0,
        channels: 1,
        time_ratio: 4.0,
        frame_size: 1_024,
        search_window: 256,
    })
    .unwrap();
    let out1a = w1.process(&buf1).unwrap();
    w1.set_time_ratio(0.25).unwrap();
    let out1b = w1.process(&buf2).unwrap();
    let out1c = w1.flush().unwrap();
    assert_eq!(out1a.len(), 3_072);
    assert_eq!(out1b.len(), 512);
    assert_eq!(out1c.len(), 0); // zero bogus trailing zeros

    let mut w2 = WsolaTimeStretcher::new(WsolaConfig {
        sample_rate_hz: 48_000.0,
        channels: 1,
        time_ratio: 0.25,
        frame_size: 1_024,
        search_window: 256,
    })
    .unwrap();
    let out2a = w2.process(&buf1).unwrap();
    w2.set_time_ratio(4.0).unwrap();
    let out2b = w2.process(&buf2).unwrap();
    let out2c = w2.flush().unwrap();
    // 1 hop ran at 0.25x (512 out, next_a_pos=2048); remaining 552 frames at 4.0x = 2208 -> 2720
    assert_eq!(out2a.len() + out2b.len() + out2c.len(), 2_720);

    // (b) PhaseVocoder pitch != 0 -> pitch == 0 must not replay lookbehind samples
    let mut pv = PhaseVocoder::new(PhaseVocoderConfig {
        sample_rate_hz: 48_000.0,
        channels: 1,
        time_ratio: 1.0,
        pitch_semitones: 0.001,
        frame_size: 512,
        ..PhaseVocoderConfig::default()
    })
    .unwrap();
    let ramp1: Vec<f64> = (0..2_000).map(|i| (i as f64) * 1.0e-4).collect();
    let ramp2: Vec<f64> = (2_000..4_000).map(|i| (i as f64) * 1.0e-4).collect();
    let p1 = pv.process(&ramp1).unwrap();
    pv.set_pitch_semitones(0.0).unwrap();
    let p2 = pv.process(&ramp2).unwrap();
    let p3 = pv.flush().unwrap();
    let last_p1 = *p1.last().unwrap();
    let first_p2 = p2[0];
    assert!(
        first_p2 > last_p1,
        "lookbehind replay detected across pitch switch: {last_p1} -> {first_p2}"
    );
    assert_eq!(p1.len() + p2.len() + p3.len(), 4_000);
}

#[test]
fn audit_r1_f5_render_offline_wav_prevalidates_before_dsp() {
    // Empty input rejected upfront
    assert!(matches!(
        TimePitchProcessor::render_offline_wav(TimePitchConfig::default(), &[]),
        Err(TimePitchError::PcmExportError(_))
    ));
    // Oversized duration (> 60s at 48 kHz) rejected upfront before DSP
    let huge = vec![0.0_f64; MAX_INPUT_FRAMES];
    assert!(matches!(
        TimePitchProcessor::render_offline_wav(
            TimePitchConfig {
                mode: TimePitchMode::Wsola,
                sample_rate_hz: 48_000.0,
                channels: 1,
                time_ratio: 4.0,
                ..TimePitchConfig::default()
            },
            &huge
        ),
        Err(TimePitchError::PcmExportError(_))
    ));
}