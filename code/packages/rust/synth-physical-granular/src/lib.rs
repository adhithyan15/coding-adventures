//! # `synth-physical-granular` (`SYN03`)
//!
//! Pure, deterministic, `#![forbid(unsafe_code)]`, zero-dependency physical
//! modeling and granular cloud DSP synthesizers in `f64`:
//!
//! - [`KarplusStrongString`] & [`BidirectionalWaveguide`]: Fractional Thiran
//!   allpass & centered cubic Lagrange delay tuning, bridge lowpass damping
//!   (`|g| < 1.0`, proved passive Lyapunov energy decay via `total_energy_sq()`),
//!   pick-position comb filter (`0.0..=1.0`), and continuous pitch-bend / *meend*
//!   frequency glides.
//! - [`ModalResonator`] & [`ModalMode`]: Up to `MAX_MODES = 64` damped 2-pole
//!   conjugate resonators (`|p| < 1.0`, Nyquist guard `freq_hz < 0.495 * sr`,
//!   `decay_seconds > 0`), proved exact per-sample passive decay, and FTZ (`1e-30`).
//! - [`GranularSynth`] & [`GrainWindow`]: Bounded grain scheduler
//!   (`MAX_GRAINS = 128`, `MAX_SOURCE_SAMPLES = 16_777_216`), deterministic
//!   SplitMix64 spray/pitch/pan jitter, Hann/Tukey/Gaussian windows,
//!   cubic-Hermite/linear interpolation, and overlap-normalized stereo output.

#![forbid(unsafe_code)]

pub mod error;
pub mod granular;
pub mod modal;
pub mod waveguide;

pub use error::{
    flush_denormal, ms_to_samples_checked, validate_bridge_gain, validate_finite,
    validate_nyquist_freq, validate_positive_bounded, validate_range, validate_sample_rate,
    SynthError, MAX_BLOCK_FRAMES, MAX_BRIDGE_GAIN, MAX_DECAY_SECONDS, MAX_GLIDE_MS, MAX_GRAINS,
    MAX_GRAIN_DENSITY_HZ, MAX_GRAIN_DURATION_MS, MAX_GRAIN_GAIN, MAX_MODES, MAX_MODE_AMPLITUDE,
    MAX_PITCH_RATIO, MAX_PITCH_SPRAY_SEMITONES, MAX_PLUCK_AMPLITUDE, MAX_SAMPLE_RATE_HZ,
    MAX_SOURCE_SAMPLES, MAX_STRING_DELAY_SAMPLES, MIN_DECAY_SECONDS, MIN_GRAIN_DURATION_MS,
    MIN_PITCH_RATIO, MIN_SAMPLE_RATE_HZ, NYQUIST_GUARD_RATIO, SUBNORMAL_THRESHOLD,
};
pub use granular::{GrainInterpolation, GrainWindow, GranularConfig, GranularSynth};
pub use modal::{ModalMode, ModalResonator};
pub use waveguide::{
    BidirectionalWaveguide, BidirectionalWaveguideConfig, FractionalDelayMode,
    KarplusStrongConfig, KarplusStrongString,
};

#[cfg(test)]
mod tests {
    use super::*;
    use std::f64::consts::PI;

    #[test]
    fn karplus_strong_thiran_passive_energy_decay_and_tuning() {
        let sr = 48_000.0;
        let mut ks = KarplusStrongString::new(
            sr,
            KarplusStrongConfig {
                frequency_hz: 440.0,
                damping_gain: 0.996,
                brightness: 0.5,
                pick_position: 0.25,
                fractional_mode: FractionalDelayMode::ThiranAllpass,
                ..KarplusStrongConfig::default()
            },
        )
        .unwrap();
        assert!(ks.thiran_coeff().abs() < 1.0);
        assert!(ks.bridge_gain().abs() < 1.0);
        ks.pluck(1.0, 0xCAFE_BABE).unwrap();

        let mut prev_e = ks.total_energy_sq();
        assert!(prev_e > 0.0);
        for _ in 0..32 {
            let mut out = [0.0; 1];
            ks.process_block(None, &mut out).unwrap();
            let next_e = ks.total_energy_sq();
            assert!(
                next_e <= prev_e + 1e-12,
                "KS energy increased: {prev_e} -> {next_e}"
            );
            prev_e = next_e;
        }
        let mut tail = vec![0.0; 4_000];
        ks.process_block(None, &mut tail).unwrap();
        let final_e = ks.total_energy_sq();
        assert!(final_e < prev_e);
    }

    #[test]
    fn karplus_strong_pick_position_comb_attenuates_even_harmonics() {
        let sr = 48_000.0;
        let f0 = 240.0; // exact integer period 200 samples
        let mut ks_center = KarplusStrongString::new(
            sr,
            KarplusStrongConfig {
                frequency_hz: f0,
                damping_gain: 0.999,
                brightness: 1.0,
                pick_position: 0.5,
                ..KarplusStrongConfig::default()
            },
        )
        .unwrap();
        ks_center.pluck(1.0, 42).unwrap();
        let mut buf = vec![0.0; 2_000];
        ks_center.process_block(None, &mut buf).unwrap();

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
        let fund = dft_mag(&buf, f0);
        let h2 = dft_mag(&buf, 2.0 * f0);
        assert!(fund > 1.0, "fundamental too weak: {fund}");
        assert!(
            h2 < fund * 0.25,
            "2nd harmonic should be notched at pick=0.5: h2={h2}, fund={fund}"
        );
    }

    #[test]
    fn bidirectional_waveguide_passive_decay_and_meend_glide() {
        let sr = 48_000.0;
        let mut wg = BidirectionalWaveguide::new(
            sr,
            BidirectionalWaveguideConfig {
                frequency_hz: 220.0,
                bridge_damping_gain: 0.995,
                nut_reflection_gain: -1.0,
                fractional_mode: FractionalDelayMode::ThiranAllpass,
                ..BidirectionalWaveguideConfig::default()
            },
        )
        .unwrap();
        wg.pluck(1.0, 0x1234_5678).unwrap();
        let mut prev_e = wg.total_energy_sq();
        assert!(prev_e > 0.0);
        for _ in 0..48 {
            let mut out = [0.0; 1];
            wg.process_block(None, &mut out).unwrap();
            let next_e = wg.total_energy_sq();
            assert!(
                next_e <= prev_e + 1e-12,
                "WG energy increased: {prev_e} -> {next_e}"
            );
            prev_e = next_e;
        }

        // Continuous meend glide up a fifth over 25 ms
        wg.set_pitch_bend_semitones(220.0, 7.0, 25.0).unwrap();
        let mut glide_buf = vec![0.0; 1_200];
        wg.process_block(None, &mut glide_buf).unwrap();
        assert!((wg.frequency_hz() - 220.0 * 2.0_f64.powf(7.0 / 12.0)).abs() < 1e-6);
        assert!(glide_buf.iter().all(|s| s.is_finite()));
    }

    #[test]
    fn modal_resonator_strict_per_sample_energy_decay() {
        let sr = 48_000.0;
        let modes = [
            ModalMode {
                freq_hz: 220.0,
                decay_seconds: 0.8,
                amplitude: 0.8,
            },
            ModalMode {
                freq_hz: 587.0,
                decay_seconds: 0.4,
                amplitude: 0.5,
            },
            ModalMode {
                freq_hz: 1_240.0,
                decay_seconds: 0.2,
                amplitude: 0.3,
            },
        ];
        let mut modal = ModalResonator::new(sr, &modes).unwrap();
        assert!(modal.pole_radii().iter().all(|&r| r < 1.0));
        modal.strike(1.0).unwrap();
        let mut prev_e = modal.total_energy_sq();
        assert!(prev_e > 0.0);
        for _ in 0..200 {
            let mut out = [0.0; 1];
            modal.process_block(&[0.0], &mut out).unwrap();
            let next_e = modal.total_energy_sq();
            assert!(
                next_e < prev_e,
                "modal energy failed strict decay: {prev_e} -> {next_e}"
            );
            prev_e = next_e;
        }
    }

    #[test]
    fn granular_synth_deterministic_windows_and_overlap_normalization() {
        let sr = 48_000.0;
        let src: Vec<f64> = (0..4_800)
            .map(|n| (2.0 * PI * 330.0 * (n as f64) / sr).sin())
            .collect();

        for window in [
            GrainWindow::Hann,
            GrainWindow::Tukey { alpha: 0.5 },
            GrainWindow::Gaussian { sigma: 0.25 },
        ] {
            let cfg = GranularConfig {
                window,
                interpolation: GrainInterpolation::CubicHermite,
                density_hz: 200.0,
                grain_duration_ms: 40.0,
                position_spray: 0.15,
                pitch_spray_semitones: 3.0,
                pan_spray: 0.5,
                gain: 1.0,
                seed: 0xDEAD_BEEF,
                ..GranularConfig::default()
            };
            let mut g1 = GranularSynth::new(sr, &src, cfg).unwrap();
            let mut g2 = GranularSynth::new(sr, &src, cfg).unwrap();
            let mut l1 = vec![0.0; 2_048];
            let mut r1 = vec![0.0; 2_048];
            let mut l2 = vec![0.0; 2_048];
            let mut r2 = vec![0.0; 2_048];
            g1.render_block(&mut l1, &mut r1).unwrap();
            g2.render_block(&mut l2, &mut r2).unwrap();
            assert_eq!(l1, l2);
            assert_eq!(r1, r2);
            assert!(l1.iter().any(|&s| s.abs() > 0.05));
            assert!(l1.iter().chain(r1.iter()).all(|&s| s.abs() <= 1.05));
        }
    }
}
