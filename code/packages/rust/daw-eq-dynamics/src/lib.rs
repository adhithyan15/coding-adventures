//! # `daw-eq-dynamics` — DAW05 Studio EQ, Dynamics & Loudness Metering
//!
//! Pure, deterministic, `#![forbid(unsafe_code)]`, zero-dependency DSP processors
//! for digital audio workstations:
//!
//! - **8-Band Parametric EQ** ([`ParametricEq`], [`EqBand`], [`EqBandType`],
//!   [`EqTopology`]): ZDF State-Variable (`ZdfSvf`) and DFII-T biquad
//!   (`BiquadDf2t`) filters with proved pole stability (`|p| < 1`), Nyquist guard
//!   (`0 < freq_hz < 0.495 * sample_rate_hz`), `Q > 0`, gain in `[-36.0, +36.0] dB`,
//!   and FTZ denormal flushing (`1e-30`).
//! - **VCA / RMS Compressor** ([`Compressor`], [`CompressorConfig`],
//!   [`DetectionMode`]): Peak / RMS detection, soft knee (`0.0..=48.0 dB`),
//!   ratio (`1.0..=100.0`), attack/release ms, makeup gain dB, optional external
//!   sidechain, bounded lookahead (`0.0..=50.0 ms`), and multichannel linked detection.
//! - **Brickwall Lookahead Limiter** ([`LookaheadLimiter`],
//!   [`LookaheadLimiterConfig`]): Bounded lookahead (`<= 50 ms`), ceiling dBFS,
//!   and closed-form 4x polyphase true-peak ceiling enforcement
//!   (`post.true_peak <= ceiling_linear + 1e-9`).
//! - **Noise Gate / Expander** ([`NoiseGate`], [`NoiseGateConfig`],
//!   [`GateState`]): Threshold, ratio, hysteresis, attack/hold/release, and
//!   floor/range dB.
//! - **ITU-R BS.1770 Loudness & True-Peak Meter** ([`LoudnessMeter`],
//!   [`LoudnessSnapshot`]): K-weighting pre-filter (48 kHz + bilinear-warped
//!   general sample rates), 400 ms momentary LUFS, 3 s short-term LUFS,
//!   integrated gated LUFS, RMS, and 4x polyphase True-Peak.
//!
//! ## Zero-CVE Security Invariants
//!
//! - **CWE-20**: Every scalar and sample input is validated with `.is_finite()`,
//!   Nyquist/gain/ratio bounds fail closed, and denormals (`< 1e-30`) / `-0.0`
//!   flush to `+0.0`.
//! - **CWE-190 / CWE-369**: Checked buffer/delay sizing and explicit
//!   `ZeroDivision` / `ZeroDimension` rejection for zero sample rate, `Q`,
//!   `ratio`, or `channels`.
//! - **CWE-400 / CWE-674 / CWE-681**: Bounded caps (`MAX_CHANNELS = 16`,
//!   `MAX_EQ_BANDS = 8`, `MAX_BLOCK_FRAMES = 65_536`, `MAX_LOOKAHEAD_MS = 50.0`),
//!   O(1)-memory integrated loudness histogram, zero recursion, and atomic error paths.

#![forbid(unsafe_code)]
#![warn(rust_2018_idioms)]

pub mod compressor;
pub mod eq;
pub mod error;
pub mod gate;
pub mod limiter;
pub mod loudness;

pub use compressor::{Compressor, CompressorConfig, CompressorTelemetry, DetectionMode};
pub use eq::{EqBand, EqBandType, EqTopology, ParametricEq};
pub use error::{
    db_to_linear, flush_denormal, linear_to_db_floored, measure_true_peak, ms_to_samples,
    validate_channels, validate_finite, validate_loudness_sample_rate, validate_positive_nonzero,
    validate_range, validate_sample_rate, EqDynamicsError, MAX_ATTACK_MS, MAX_BLOCK_FRAMES,
    MAX_CEILING_DB, MAX_CHANNELS, MAX_EQ_BANDS, MAX_EQ_GAIN_DB, MAX_GATE_FLOOR_DB, MAX_HOLD_MS,
    MAX_HYSTERESIS_DB, MAX_KNEE_DB, MAX_LOOKAHEAD_MS, MAX_MAKEUP_DB, MAX_Q, MAX_RATIO,
    MAX_RELEASE_MS, MAX_RMS_WINDOW_MS, MAX_SAMPLE_RATE_HZ, MAX_THRESHOLD_DB, MIN_CEILING_DB,
    MIN_EQ_GAIN_DB, MIN_GAIN_DB, MIN_GATE_FLOOR_DB, MIN_HYSTERESIS_DB, MIN_KNEE_DB,
    MIN_LOUDNESS_SAMPLE_RATE_HZ, MIN_MAKEUP_DB, MIN_Q, MIN_RATIO, MIN_RMS_WINDOW_MS,
    MIN_SAMPLE_RATE_HZ, MIN_THRESHOLD_DB, NYQUIST_GUARD_RATIO, SUBNORMAL_THRESHOLD,
};
pub use gate::{GateState, GateTelemetry, NoiseGate, NoiseGateConfig};
pub use limiter::{LimiterTelemetry, LookaheadLimiter, LookaheadLimiterConfig};
pub use loudness::{LoudnessMeter, LoudnessSnapshot, SURROUND_WEIGHT};

#[cfg(test)]
mod tests {
    use super::*;
    use std::f64::consts::PI;

    fn sine_wave(freq_hz: f64, sr: f64, len: usize, amp: f64) -> Vec<f64> {
        (0..len)
            .map(|n| amp * (2.0 * PI * freq_hz * (n as f64) / sr).sin())
            .collect()
    }

    #[test]
    fn eq_all_band_types_and_topologies_stable_and_accurate() {
        let types = [
            EqBandType::Hpf,
            EqBandType::Lpf,
            EqBandType::Bandpass,
            EqBandType::Notch,
            EqBandType::Peaking,
            EqBandType::LowShelf,
            EqBandType::HighShelf,
        ];
        for topo in [EqTopology::ZdfSvf, EqTopology::BiquadDf2t] {
            let bands: Vec<EqBand> = types
                .iter()
                .enumerate()
                .map(|(i, &bt)| EqBand {
                    enabled: true,
                    band_type: bt,
                    topology: topo,
                    freq_hz: 120.0 * ((i + 1) as f64),
                    q: 0.707,
                    gain_db: if matches!(
                        bt,
                        EqBandType::Peaking | EqBandType::LowShelf | EqBandType::HighShelf
                    ) {
                        6.0
                    } else {
                        0.0
                    },
                })
                .collect();
            let mut eq = ParametricEq::new(48_000.0, 2, &bands).unwrap();
            for i in 0..bands.len() {
                let r = eq.band_max_pole_radius(i).unwrap();
                assert!(r < 1.0, "pole radius {r} >= 1.0");
            }
            let mut l = sine_wave(1_000.0, 48_000.0, 512, 0.5);
            let mut r = sine_wave(1_000.0, 48_000.0, 512, 0.5);
            eq.process_block(&mut [&mut l, &mut r]).unwrap();
            assert!(l.iter().all(|s| s.is_finite()));
            assert!(r.iter().all(|s| s.is_finite()));
        }
    }

    #[test]
    fn eq_notch_attenuates_target_and_peaking_boosts_target() {
        let mut notch = ParametricEq::new(
            48_000.0,
            1,
            &[EqBand {
                enabled: true,
                band_type: EqBandType::Notch,
                topology: EqTopology::ZdfSvf,
                freq_hz: 1_000.0,
                q: 5.0,
                gain_db: 0.0,
            }],
        )
        .unwrap();
        let mut sig = sine_wave(1_000.0, 48_000.0, 4_096, 1.0);
        notch.process_block(&mut [&mut sig]).unwrap();
        let steady_peak = sig[3_072..]
            .iter()
            .fold(0.0_f64, |acc, &x| acc.max(x.abs()));
        assert!(steady_peak < 0.05, "notch residual too high: {steady_peak}");

        let mut peak_eq = ParametricEq::new(
            48_000.0,
            1,
            &[EqBand {
                enabled: true,
                band_type: EqBandType::Peaking,
                topology: EqTopology::BiquadDf2t,
                freq_hz: 1_000.0,
                q: 2.0,
                gain_db: 6.0,
            }],
        )
        .unwrap();
        let mut sig2 = sine_wave(1_000.0, 48_000.0, 4_096, 0.25);
        peak_eq.process_block(&mut [&mut sig2]).unwrap();
        let boosted_peak = sig2[3_072..]
            .iter()
            .fold(0.0_f64, |acc, &x| acc.max(x.abs()));
        // +6 dB ~= 1.995x -> ~0.499
        assert!((boosted_peak - 0.499).abs() < 0.03, "boosted {boosted_peak}");
    }

    #[test]
    fn compressor_soft_knee_sidechain_and_lookahead() {
        let mut comp = Compressor::new(
            48_000.0,
            2,
            CompressorConfig {
                mode: DetectionMode::Peak,
                threshold_db: -20.0,
                ratio: 4.0,
                knee_db: 6.0,
                attack_ms: 0.5,
                release_ms: 50.0,
                makeup_db: 0.0,
                lookahead_ms: 2.0,
                rms_window_ms: 10.0,
                link_channels: true,
            },
        )
        .unwrap();
        assert_eq!(comp.lookahead_frames(), 96);

        let mut l = vec![0.1; 512];
        let mut r = vec![0.1; 512];
        let sc_hot = vec![0.9; 512];
        let tel = comp
            .process_block(&mut [&mut l, &mut r], Some(&[&sc_hot]))
            .unwrap();
        assert!(tel.max_gain_reduction_db < -10.0);
        // Late samples (past lookahead latency) must be attenuated well below 0.1.
        assert!(l[500].abs() < 0.03);
        assert!((l[500] - r[500]).abs() < 1e-12);
    }

    #[test]
    fn limiter_enforces_true_peak_ceiling_on_intersample_overshoot() {
        let mut lim = LookaheadLimiter::new(
            48_000.0,
            2,
            LookaheadLimiterConfig {
                ceiling_db: -1.0,
                lookahead_ms: 5.0,
                release_ms: 50.0,
                link_channels: true,
            },
        )
        .unwrap();
        let ceiling = lim.ceiling_linear();

        // Classic inter-sample overshoot pattern [+0.99, +0.99, -0.99, -0.99] repeated.
        let mut l = vec![0.0; 1_024];
        let mut r = vec![0.0; 1_024];
        for i in 0..512 {
            let v = if (i / 2) % 2 == 0 { 1.5 } else { -1.5 };
            l[i] = v;
            r[i] = -v * 0.8;
        }
        let tel = lim.process_block(&mut [&mut l, &mut r]).unwrap();
        assert!(tel.min_gain_applied < 1.0);
        let post_tp = measure_true_peak(&[&l, &r]).unwrap();
        assert!(
            post_tp <= ceiling + 1.0e-9,
            "post true_peak {post_tp} exceeded ceiling {ceiling}"
        );
    }

    #[test]
    fn noise_gate_hysteresis_hold_and_floor() {
        let mut gate = NoiseGate::new(
            1_000.0,
            1,
            NoiseGateConfig {
                threshold_db: -20.0,
                ratio: 50.0,
                hysteresis_db: 6.0, // close at -26 dB
                attack_ms: 0.0,
                hold_ms: 10.0, // 10 samples
                release_ms: 0.0,
                floor_db: -60.0,
                link_channels: true,
            },
        )
        .unwrap();

        // Loud burst (-6 dBFS ~ 0.5) opens gate.
        let mut burst = vec![0.5; 20];
        let tel1 = gate.process_block(&mut [&mut burst]).unwrap();
        assert_eq!(tel1.state, GateState::Open);
        assert!((burst[19] - 0.5).abs() < 1e-9);

        // Signal at -23 dBFS (~0.0708) is between -26 dB and -20 dB: hysteresis keeps gate Open.
        let mut mid = vec![0.0708; 25];
        let tel2 = gate.process_block(&mut [&mut mid]).unwrap();
        assert_eq!(tel2.state, GateState::Open);
        assert!((mid[24] - 0.0708).abs() < 1e-9);

        // Silence drops to Hold for 10 samples then Closed at floor_db (-60 dB = 0.001x).
        let mut quiet = vec![0.001; 20];
        let tel3 = gate.process_block(&mut [&mut quiet]).unwrap();
        assert_eq!(tel3.state, GateState::Closed);
        assert!(quiet[19].abs() <= 0.001 * 0.002);
    }

    #[test]
    fn loudness_meter_itu_bs1770_calibration_48k_and_44k1() {
        for sr in [48_000.0, 44_100.0, 96_000.0] {
            let mut meter = LoudnessMeter::new(sr, 2).unwrap();
            let frames = (sr * 3.5) as usize;
            let amp = 0.1; // -20 dBFS peak; stereo 1kHz sine should read ~ -20.0 LUFS
            let s = sine_wave(997.0, sr, frames, amp);
            let mut pos = 0;
            let mut snap = meter.snapshot().unwrap();
            while pos < frames {
                let end = (pos + 4_096).min(frames);
                snap = meter.process_block(&[&s[pos..end], &s[pos..end]]).unwrap();
                pos = end;
            }
            assert!(
                (snap.momentary_lufs - (-20.0)).abs() < 0.25,
                "sr={sr} momentary={} expected ~ -20.0",
                snap.momentary_lufs
            );
            assert!(
                (snap.short_term_lufs - (-20.0)).abs() < 0.25,
                "sr={sr} short_term={} expected ~ -20.0",
                snap.short_term_lufs
            );
            assert!(
                (snap.integrated_lufs - (-20.0)).abs() < 0.25,
                "sr={sr} integrated={} expected ~ -20.0",
                snap.integrated_lufs
            );
            assert!(snap.true_peak >= snap.sample_peak);
        }
    }

    #[test]
    fn loudness_meter_gating_ignores_leading_silence_and_quiet_background() {
        let sr = 48_000.0;
        let mut meter = LoudnessMeter::new(sr, 2).unwrap();
        let silence = vec![0.0; 48_000 * 2];
        let _ = meter.process_block(&[&silence[..48_000], &silence[..48_000]]).unwrap();
        let _ = meter.process_block(&[&silence[48_000..], &silence[48_000..]]).unwrap();

        // Quiet -40 LUFS background passes -70 LUFS absolute gate, must be excluded by -10 LU relative gate.
        let quiet = sine_wave(997.0, sr, 48_000, 0.01);
        let _ = meter.process_block(&[&quiet, &quiet]).unwrap();
        let _ = meter.process_block(&[&quiet, &quiet]).unwrap();

        // 4 seconds of -20 LUFS foreground.
        let tone = sine_wave(997.0, sr, 48_000, 0.1);
        for _ in 0..4 {
            let _ = meter.process_block(&[&tone, &tone]).unwrap();
        }
        let snap = meter.snapshot().unwrap();
        assert!(
            (snap.integrated_lufs - (-20.0)).abs() < 0.25,
            "gated integrated={} expected ~ -20.0",
            snap.integrated_lufs
        );
    }
}
