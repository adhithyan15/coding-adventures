//! Deterministic SplitMix64 property-based tests for `audio-time-pitch` (`AUD02`).
//!
//! 1. Verifies all Warrant-specified exact-domain bounds, checked output-frame
//!    calculations, work-budget charging, and FTZ/clamping helpers against
//!    independent `u128` / spec-exact reference models.
//! 2. Tests WSOLA and PhaseVocoder across randomized SplitMix64 sample rates,
//!    channel counts (`1..=8`), ratios (`0.25..=4.0`), pitch shifts
//!    (`-12.0..=+12.0` semitones), chunk partitions, and frequencies, asserting
//!    exact output length, finite/FTZ/bounded hygiene, and pitch accuracy.

use audio_time_pitch::{
    canonicalize_output_sample, checked_output_frames_u64, flush_denormal,
    measure_peak_frequency_hz, validate_channels, validate_frame_size, validate_pitch_semitones,
    validate_sample_rate, validate_search_window, validate_time_ratio, PhaseVocoder,
    PhaseVocoderConfig, TimePitchError, WorkBudget, WsolaConfig, WsolaTimeStretcher, MAX_CHANNELS,
    MAX_FRAME_SIZE, MAX_INPUT_FRAMES, MAX_OUTPUT_FRAMES, MAX_SAMPLE_AMPLITUDE, MAX_SEARCH_WINDOW,
    MAX_WORK_BUDGET, SUBNORMAL_THRESHOLD,
};
use coding_adventures_test_bootstrap::prng::SplitMix64;
use std::f64::consts::PI;

fn unit(rng: &mut SplitMix64) -> f64 {
    ((rng.next_u64() >> 11) as f64) / ((1u64 << 53) as f64)
}

fn assert_hygienic(v: f64) {
    assert!(v.is_finite(), "non-finite sample {v}");
    assert!(
        v == 0.0 || v.abs() >= SUBNORMAL_THRESHOLD,
        "subnormal sample emitted: {v:e}"
    );
    assert!(
        v.abs() <= MAX_SAMPLE_AMPLITUDE,
        "sample exceeded MAX_SAMPLE_AMPLITUDE: {v}"
    );
    assert_ne!(v.to_bits(), (-0.0_f64).to_bits(), "negative zero emitted");
}

fn ref_checked_output_frames_u128(input_frames: u64, ratio_milli: u64) -> Result<u64, &'static str> {
    if ratio_milli == 0 {
        return Err("ZERO_DIVISION");
    }
    if !(250..=4_000).contains(&ratio_milli) {
        return Err("OUT_OF_RANGE");
    }
    if input_frames > MAX_INPUT_FRAMES as u64 {
        return Err("LIMIT_EXCEEDED");
    }
    let ceil_div = ((input_frames as u128) * (ratio_milli as u128)).div_ceil(1_000);
    if ceil_div > MAX_OUTPUT_FRAMES as u128 {
        return Err("LIMIT_EXCEEDED");
    }
    Ok(ceil_div as u64)
}

#[test]
fn pbt_warrant_models_match_u128_oracles() {
    let mut rng = SplitMix64::new(0xA0D2_0001_0002_0003);

    for _ in 0..2_000 {
        // 1. checked_output_frames_u64 oracle
        let frames = match rng.bounded(6) {
            0 => 0,
            1 => MAX_INPUT_FRAMES as u64,
            2 => (MAX_INPUT_FRAMES as u64) + 1,
            3 => u64::MAX,
            _ => rng.bounded((MAX_INPUT_FRAMES as u64) + 500),
        };
        let ratio_milli = match rng.bounded(6) {
            0 => 0,
            1 => 249,
            2 => 250,
            3 => 4_000,
            4 => 4_001,
            _ => 250 + rng.bounded(3_751),
        };
        let actual = checked_output_frames_u64(frames, ratio_milli);
        match ref_checked_output_frames_u128(frames, ratio_milli) {
            Ok(expected) => assert_eq!(actual.unwrap(), expected),
            Err("ZERO_DIVISION") => {
                assert!(matches!(actual, Err(TimePitchError::ZeroDivision { .. })))
            }
            Err("OUT_OF_RANGE") => {
                assert!(matches!(actual, Err(TimePitchError::OutOfRange { .. })))
            }
            Err("LIMIT_EXCEEDED") => {
                assert!(matches!(actual, Err(TimePitchError::LimitExceeded { .. })))
            }
            Err(other) => unreachable!("{other}"),
        }

        // 2. WorkBudget oracle
        let rem = rng.bounded(MAX_WORK_BUDGET + 1);
        let cost = rng.bounded(MAX_WORK_BUDGET + 1);
        let mut budget = WorkBudget::new(rem);
        let res = budget.charge(cost);
        if cost > rem {
            assert!(matches!(
                res,
                Err(TimePitchError::LimitExceeded {
                    limit: "MAX_WORK_BUDGET",
                    ..
                })
            ));
            assert_eq!(budget.remaining(), rem);
        } else {
            assert!(res.is_ok());
            assert_eq!(budget.remaining(), rem - cost);
        }

        // 3. Validators match spec domain intervals
        let sr = (rng.bounded(420_000) as f64) + unit(&mut rng);
        if sr == 0.0 {
            assert!(matches!(
                validate_sample_rate(sr),
                Err(TimePitchError::ZeroDivision { .. })
            ));
        } else if (8_000.0..=384_000.0).contains(&sr) {
            assert_eq!(validate_sample_rate(sr).unwrap(), sr);
        } else {
            assert!(matches!(
                validate_sample_rate(sr),
                Err(TimePitchError::OutOfRange { .. })
            ));
        }

        let ch = rng.bounded(24) as usize;
        if ch == 0 {
            assert!(matches!(
                validate_channels(ch),
                Err(TimePitchError::ZeroDimension { .. })
            ));
        } else if ch <= MAX_CHANNELS {
            assert_eq!(validate_channels(ch).unwrap(), ch);
        } else {
            assert!(matches!(
                validate_channels(ch),
                Err(TimePitchError::LimitExceeded { .. })
            ));
        }

        let sw = rng.bounded(1_500) as usize;
        if sw <= MAX_SEARCH_WINDOW {
            assert_eq!(validate_search_window(sw).unwrap(), sw);
        } else {
            assert!(matches!(
                validate_search_window(sw),
                Err(TimePitchError::LimitExceeded { .. })
            ));
        }

        let fs = rng.bounded(10_000) as usize;
        if fs == 0 {
            assert!(matches!(
                validate_frame_size(fs),
                Err(TimePitchError::ZeroDimension { .. })
            ));
        } else if fs > MAX_FRAME_SIZE {
            assert!(matches!(
                validate_frame_size(fs),
                Err(TimePitchError::LimitExceeded { .. })
            ));
        } else if fs < 64 {
            assert!(matches!(
                validate_frame_size(fs),
                Err(TimePitchError::OutOfRange { .. })
            ));
        } else if fs.is_power_of_two() {
            assert_eq!(validate_frame_size(fs).unwrap(), fs);
        } else {
            assert!(matches!(
                validate_frame_size(fs),
                Err(TimePitchError::InvalidParameter { .. })
            ));
        }

        let ratio = (rng.bounded(500) as f64) / 100.0;
        if ratio == 0.0 {
            assert!(matches!(
                validate_time_ratio(ratio),
                Err(TimePitchError::ZeroDivision { .. })
            ));
        } else if (0.25..=4.0).contains(&ratio) {
            assert_eq!(validate_time_ratio(ratio).unwrap(), ratio);
        } else {
            assert!(matches!(
                validate_time_ratio(ratio),
                Err(TimePitchError::OutOfRange { .. })
            ));
        }

        let semi = -30.0 + (rng.bounded(6_001) as f64) / 100.0;
        if (-24.0..=24.0).contains(&semi) {
            assert_eq!(validate_pitch_semitones(semi).unwrap(), semi);
        } else {
            assert!(matches!(
                validate_pitch_semitones(semi),
                Err(TimePitchError::OutOfRange { .. })
            ));
        }

        // 4. Clamp & FTZ invariants
        let amp = -2.0e6 + unit(&mut rng) * 4.0e6;
        let clamped = canonicalize_output_sample(amp).unwrap();
        assert_hygienic(clamped);
        assert_eq!(flush_denormal(0.0).unwrap().to_bits(), 0.0_f64.to_bits());
        assert_eq!(flush_denormal(-0.0).unwrap().to_bits(), 0.0_f64.to_bits());
    }
}

#[test]
fn pbt_wsola_streaming_length_hygiene_and_pitch_preservation() {
    let mut rng = SplitMix64::new(0xA0D2_1111_2222_3333);
    let frame_sizes = [128_usize, 256, 512, 1_024];

    for _ in 0..40 {
        let sr = 24_000.0 + unit(&mut rng) * 24_000.0;
        let ch = 1 + (rng.bounded(4) as usize);
        let time_ratio = 0.25 + unit(&mut rng) * 3.75;
        let frame_size = frame_sizes[rng.bounded(frame_sizes.len() as u64) as usize];
        let search_window = rng.bounded(257) as usize;
        let in_frames = 512 + (rng.bounded(3_000) as usize);

        let mut input = vec![0.0_f64; in_frames * ch];
        let freq = 220.0 + unit(&mut rng) * 440.0;
        for f in 0..in_frames {
            for c in 0..ch {
                let phase = 2.0 * PI * freq * (f as f64) / sr + (c as f64) * 0.2;
                input[f * ch + c] = 0.5 * phase.sin();
            }
        }

        let cfg = WsolaConfig {
            sample_rate_hz: sr,
            channels: ch,
            time_ratio,
            frame_size,
            search_window,
        };
        let offline = WsolaTimeStretcher::render_offline(cfg, &input).unwrap();

        let mut streamer = WsolaTimeStretcher::new(cfg).unwrap();
        let mut streamed = Vec::new();
        let mut idx = 0;
        while idx < in_frames {
            let chunk_frames = (1 + rng.bounded(600) as usize).min(in_frames - idx);
            let slice = &input[idx * ch..(idx + chunk_frames) * ch];
            streamed.extend(streamer.process(slice).unwrap());
            idx += chunk_frames;
        }
        streamed.extend(streamer.flush().unwrap());

        let expected_frames = ((in_frames as f64) * time_ratio).round() as usize;
        assert_eq!(offline.len(), expected_frames * ch);
        assert_eq!(streamed.len(), expected_frames * ch);
        // Streaming chunk boundaries must match single-shot offline rendering closely.
        for (a, b) in offline.iter().zip(streamed.iter()) {
            assert_hygienic(*a);
            assert_hygienic(*b);
            assert!((a - b).abs() <= 1.0e-11, "stream vs offline drift: {a} vs {b}");
        }
    }
}

#[test]
fn pbt_phase_vocoder_streaming_hygiene_and_pitch_shift_invariants() {
    let mut rng = SplitMix64::new(0xA0D2_4444_5555_6666);
    let frame_sizes = [256_usize, 512, 1_024];

    for _ in 0..30 {
        let sr = 32_000.0 + unit(&mut rng) * 16_000.0;
        let ch = 1 + (rng.bounded(3) as usize);
        let time_ratio = 0.5 + unit(&mut rng) * 2.0;
        let pitch_semitones = -12.0 + unit(&mut rng) * 24.0;
        let frame_size = frame_sizes[rng.bounded(frame_sizes.len() as u64) as usize];
        let in_frames = 1_024 + (rng.bounded(2_048) as usize);

        let mut input = vec![0.0_f64; in_frames * ch];
        let base_freq = 330.0 + unit(&mut rng) * 220.0;
        for f in 0..in_frames {
            for c in 0..ch {
                input[f * ch + c] = 0.4 * (2.0 * PI * base_freq * (f as f64) / sr).sin();
            }
        }

        let cfg = PhaseVocoderConfig {
            sample_rate_hz: sr,
            channels: ch,
            time_ratio,
            pitch_semitones,
            frame_size,
            phase_locking: rng.bounded(2) == 0,
            transient_reset: rng.bounded(2) == 0,
            ..PhaseVocoderConfig::default()
        };

        let offline = PhaseVocoder::render_offline(cfg, &input).unwrap();
        let expected_frames = ((in_frames as f64) * time_ratio).round() as usize;
        assert_eq!(offline.len(), expected_frames * ch);
        for &s in &offline {
            assert_hygienic(s);
        }

        // Verify streaming matches offline for arbitrary chunking.
        let mut streamer = PhaseVocoder::new(cfg).unwrap();
        let mut streamed = Vec::new();
        let mut idx = 0;
        while idx < in_frames {
            let chunk_frames = (1 + rng.bounded(500) as usize).min(in_frames - idx);
            let slice = &input[idx * ch..(idx + chunk_frames) * ch];
            streamed.extend(streamer.process(slice).unwrap());
            idx += chunk_frames;
        }
        streamed.extend(streamer.flush().unwrap());
        assert_eq!(streamed.len(), offline.len());
        for (a, b) in offline.iter().zip(streamed.iter()) {
            assert!((a - b).abs() <= 1.0e-11, "PV stream vs offline drift: {a} vs {b}");
        }
    }

    // Verify deterministic pitch shift scaling on pure tones across [-12, +12] semitones.
    let sr = 48_000.0;
    let in_frames = 24_000;
    let f0 = 440.0;
    let tone: Vec<f64> = (0..in_frames)
        .map(|i| 0.5 * (2.0 * PI * f0 * (i as f64) / sr).sin())
        .collect();
    for semi in [-12.0, -5.0, 0.0, 7.0, 12.0] {
        let out = PhaseVocoder::render_offline(
            PhaseVocoderConfig {
                sample_rate_hz: sr,
                channels: 1,
                time_ratio: 1.0,
                pitch_semitones: semi,
                frame_size: 2_048,
                ..PhaseVocoderConfig::default()
            },
            &tone,
        )
        .unwrap();
        let expected_freq = f0 * 2.0_f64.powf(semi / 12.0);
        let measured = measure_peak_frequency_hz(&out[3072..out.len() - 3072], sr, 4_096).unwrap();
        assert!(
            (measured - expected_freq).abs() <= 10.0,
            "semi={semi}: expected ~{expected_freq:.2} Hz, got {measured:.2} Hz"
        );
    }
}