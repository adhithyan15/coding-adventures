//! # `daw-time-fx` — DAW06 Studio Time & Modulation FX
//!
//! Pure, deterministic, `#![forbid(unsafe_code)]`, zero-dependency DSP processors
//! for digital audio workstations:
//!
//! - **Modulated Stereo & Ping-Pong Tape Delay** ([`TapeDelay`],
//!   [`TapeDelayConfig`], [`DelayMode`]): Cubic Hermite interpolation up to
//!   [`MAX_DELAY_SECONDS`] (`10.0 s`), bounded feedback (`|g| <= 0.995`) with
//!   proved energy decay, LFO wow/flutter, tape damping lowpass, soft `tanh`
//!   saturation, and FTZ.
//! - **Multi-Voice Chorus** ([`Chorus`], [`ChorusConfig`]): Up to
//!   [`MAX_VOICES`] (`8`) modulated cubic-Hermite delay lines per channel,
//!   phase spread, bounded feedback, wet/dry mix, and FTZ.
//! - **Through-Zero Flanger** ([`ThroughZeroFlanger`],
//!   [`ThroughZeroFlangerConfig`]): Dual delay lines (reference + modulated)
//!   crossing smoothly through zero relative delay, polarity inversion, bounded
//!   feedback (`|g| <= 0.995`), and FTZ.
//! - **All-Pass Phaser** ([`Phaser`], [`PhaserConfig`]): Up to [`MAX_STAGES`]
//!   (`16`) cascaded 1st-order bilinear all-pass stages, exponential LFO sweep
//!   strictly below Nyquist (`< 0.495 * sample_rate_hz`), bounded feedback
//!   (`|g| <= 0.995`), and FTZ.
//! - **Algorithmic Reverb** ([`FdnReverb`], [`FdnReverbConfig`],
//!   [`FdnMatrix`]): 8-channel unitary Hadamard/Householder Feedback Delay
//!   Network with mutually prime delay lengths scaled by sample rate and room
//!   size, bounded RT60 decay & damping, proved Lyapunov energy decay, optional
//!   pre-delay, and FTZ.
//!
//! ## Zero-CVE Security Invariants
//!
//! - `#![forbid(unsafe_code)]` and `required_capabilities.json`: `[]`.
//! - **CWE-20 / CWE-190 / CWE-369 / CWE-400 / CWE-674 / CWE-681**: Non-finite
//!   inputs fail closed, zero divisors and dimensions return explicit errors,
//!   all buffers/stages/voices/frames are bounded upfront, zero recursion is
//!   used, and every `process_block` call is strictly transactional.

#![forbid(unsafe_code)]
#![warn(rust_2018_idioms)]

pub mod chorus;
pub mod delay;
pub mod error;
pub mod flanger;
pub mod phaser;
pub mod reverb;

pub use chorus::{Chorus, ChorusConfig};
pub use delay::{DelayMode, TapeDelay, TapeDelayConfig};
pub use error::{
    flush_denormal, seconds_to_samples_checked, validate_channels, validate_feedback,
    validate_finite, validate_nyquist_freq, validate_positive_bounded, validate_range,
    validate_sample_rate, TimeFxError, FDN_CHANNELS, MAX_BLOCK_FRAMES, MAX_CHANNELS,
    MAX_CHORUS_BASE_DELAY_MS, MAX_DELAY_SECONDS, MAX_DRIVE, MAX_FEEDBACK, MAX_FLANGER_DELAY_MS,
    MAX_LFO_RATE_HZ, MAX_MOD_DEPTH_MS, MAX_PRE_DELAY_MS, MAX_ROOM_SIZE, MAX_RT60_SECONDS,
    MAX_SAMPLE_RATE_HZ, MAX_STAGES, MAX_VOICES, MIN_ROOM_SIZE, MIN_RT60_SECONDS,
    MIN_SAMPLE_RATE_HZ, NYQUIST_GUARD_RATIO, SUBNORMAL_THRESHOLD,
};
pub use flanger::{ThroughZeroFlanger, ThroughZeroFlangerConfig};
pub use phaser::{Phaser, PhaserConfig};
pub use reverb::{FdnMatrix, FdnReverb, FdnReverbConfig};

#[cfg(test)]
mod tests {
    use super::*;
    use std::f64::consts::PI;

    #[test]
    fn tape_delay_stereo_and_ping_pong_impulse_decay() {
        let sr = 1_000.0;
        let mut stereo = TapeDelay::new(
            sr,
            2,
            TapeDelayConfig {
                mode: DelayMode::Stereo,
                delay_seconds: 0.01, // 10 samples
                right_delay_seconds: Some(0.02),
                feedback: 0.5,
                damping_hz: Some(450.0),
                wow_flutter_rate_hz: 0.0,
                wow_flutter_depth_ms: 0.0,
                saturation_drive: 0.0,
                mix: 1.0,
            },
        )
        .unwrap();

        let mut l = vec![0.0; 64];
        let mut r = vec![0.0; 64];
        l[0] = 1.0;
        stereo.process_block(&mut [&mut l, &mut r]).unwrap();
        assert!((l[10] - 1.0).abs() < 1e-12);
        assert_eq!(r, vec![0.0; 64]);

        let mut ping = TapeDelay::new(
            sr,
            2,
            TapeDelayConfig {
                mode: DelayMode::PingPong,
                delay_seconds: 0.01,
                right_delay_seconds: None,
                feedback: 0.5,
                damping_hz: Some(450.0),
                wow_flutter_rate_hz: 0.0,
                wow_flutter_depth_ms: 0.0,
                saturation_drive: 0.0,
                mix: 1.0,
            },
        )
        .unwrap();
        let mut pl = vec![0.0; 64];
        let mut pr = vec![0.0; 64];
        pl[0] = 1.0;
        ping.process_block(&mut [&mut pl, &mut pr]).unwrap();
        assert!((pl[10] - 1.0).abs() < 1e-12);
        // Right channel picks up the bounced echo at sample 20.
        assert!(pr[20].abs() > 0.1);
    }

    #[test]
    fn tape_delay_ringdown_energy_decays_monotonically() {
        let mut delay = TapeDelay::new(
            48_000.0,
            2,
            TapeDelayConfig {
                mode: DelayMode::PingPong,
                delay_seconds: 0.01,
                feedback: 0.995,
                wow_flutter_depth_ms: 0.0,
                saturation_drive: 1.0,
                mix: 1.0,
                ..TapeDelayConfig::default()
            },
        )
        .unwrap();
        let mut l = vec![0.0; 512];
        let mut r = vec![0.0; 512];
        l[0] = 0.9;
        r[0] = -0.7;
        delay.process_block(&mut [&mut l, &mut r]).unwrap();
        let mut prev_energy = delay.total_energy_sq();
        assert!(prev_energy > 0.0);

        for _ in 0..8 {
            let mut zl = vec![0.0; 512];
            let mut zr = vec![0.0; 512];
            delay.process_block(&mut [&mut zl, &mut zr]).unwrap();
            let next_energy = delay.total_energy_sq();
            assert!(
                next_energy <= prev_energy,
                "energy grew from {prev_energy} to {next_energy}"
            );
            prev_energy = next_energy;
        }
    }

    #[test]
    fn through_zero_flanger_crosses_zero_and_cancels() {
        let sr = 48_000.0;
        let mut flanger = ThroughZeroFlanger::new(
            sr,
            2,
            ThroughZeroFlangerConfig {
                center_delay_ms: 2.0,
                depth_ms: 1.5,
                rate_hz: 10.0,
                feedback: 0.0,
                phase_spread: 0.0,
                invert: true,
                mix: 1.0,
            },
        )
        .unwrap();

        let mut saw_neg = false;
        let mut saw_pos = false;
        let mut buf_l = vec![0.5; 256];
        let mut buf_r = vec![0.5; 256];
        for _ in 0..30 {
            flanger.process_block(&mut [&mut buf_l, &mut buf_r]).unwrap();
            let rel = flanger.current_relative_delay_samples(0).unwrap();
            if rel < -1.0 {
                saw_neg = true;
            }
            if rel > 1.0 {
                saw_pos = true;
            }
        }
        assert!(saw_neg && saw_pos, "must cross both sides of zero delay");

        // At depth = 0, feedback = 0, invert = true, mix = 1.0, ref and mod match and cancel.
        let mut cancel = ThroughZeroFlanger::new(
            sr,
            1,
            ThroughZeroFlangerConfig {
                center_delay_ms: 2.0,
                depth_ms: 0.0,
                rate_hz: 0.0,
                feedback: 0.0,
                phase_spread: 0.0,
                invert: true,
                mix: 1.0,
            },
        )
        .unwrap();
        let mut sig: Vec<f64> = (0..512)
            .map(|n| (2.0 * PI * 440.0 * (n as f64) / sr).sin())
            .collect();
        cancel.process_block(&mut [&mut sig]).unwrap();
        assert!(sig.iter().all(|&s| s == 0.0));
    }

    #[test]
    fn phaser_stages_and_chorus_voices_produce_clean_output() {
        let sr = 48_000.0;
        let mut chorus = Chorus::new(sr, 2, ChorusConfig::default()).unwrap();
        let mut phaser = Phaser::new(sr, 2, PhaserConfig::default()).unwrap();
        let mut l: Vec<f64> = (0..512)
            .map(|n| 0.5 * (2.0 * PI * 330.0 * (n as f64) / sr).sin())
            .collect();
        let mut r = l.clone();
        chorus.process_block(&mut [&mut l, &mut r]).unwrap();
        phaser.process_block(&mut [&mut l, &mut r]).unwrap();
        assert!(l.iter().all(|s| s.is_finite()));
        assert!(r.iter().all(|s| s.is_finite()));
    }

    #[test]
    fn fdn_reverb_primes_coprime_and_lyapunov_decay() {
        for &matrix in &[FdnMatrix::Hadamard, FdnMatrix::Householder] {
            let mut rev = FdnReverb::new(
                48_000.0,
                2,
                FdnReverbConfig {
                    matrix,
                    rt60_seconds: 1.5,
                    room_size: 1.0,
                    pre_delay_ms: 0.0,
                    mix: 1.0,
                    ..FdnReverbConfig::default()
                },
            )
            .unwrap();
            let lens = rev.delay_lengths();
            for i in 0..FDN_CHANNELS {
                for j in (i + 1)..FDN_CHANNELS {
                    assert_ne!(lens[i], lens[j]);
                    assert_eq!(gcd(lens[i], lens[j]), 1);
                }
            }
            assert!(rev
                .line_gains()
                .iter()
                .all(|&g| g < 1.0 && (g == 0.0 || g >= SUBNORMAL_THRESHOLD)));

            let mut l = vec![0.0; 256];
            let mut r = vec![0.0; 256];
            l[0] = 1.0;
            r[0] = -0.5;
            rev.process_block(&mut [&mut l, &mut r]).unwrap();

            let mut prev_v = rev.tank_energy();
            assert!(prev_v > 0.0);
            for _ in 0..32 {
                let mut zl = vec![0.0; 128];
                let mut zr = vec![0.0; 128];
                rev.process_block(&mut [&mut zl, &mut zr]).unwrap();
                let next_v = rev.tank_energy();
                assert!(
                    next_v <= prev_v + 1e-12,
                    "Lyapunov tank energy increased: {prev_v} -> {next_v}"
                );
                prev_v = next_v;
            }
            assert!(prev_v < 1.0);
        }
    }

    fn gcd(mut a: usize, mut b: usize) -> usize {
        while b != 0 {
            let t = a % b;
            a = b;
            b = t;
        }
        a
    }
}
