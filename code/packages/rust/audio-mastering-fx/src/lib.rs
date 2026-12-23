//! # `audio-mastering-fx` — AUD05 Mastering DSP Suite
//!
//! Pure, deterministic, `#![forbid(unsafe_code)]`, `#![warn(rust_2018_idioms)]`,
//! zero-ambient-capability audio mastering processors built on `dsp-fft`,
//! `daw-mixer`, and `daw-eq-dynamics`:
//!
//! - **4-Band Linkwitz-Riley (LR4) Multiband Compressor / Limiter**
//!   ([`MultibandCompressor`], [`MultibandConfig`], [`BandCompressorConfig`],
//!   [`MultibandTelemetry`]): Jury/pole-checked (`|p| < 1.0`) phase-aligned
//!   4th-order Linkwitz-Riley 3-crossover network (`|H_low + H_mid1 + H_mid2 + H_high| ≈ 1.0`
//!   when bypassed), independent per-band compressors (`ratio in [1.0, 20.0]`,
//!   `solo`/`bypass`), and master 4x polyphase true-peak safety limiter.
//! - **31-Band ISO Graphic EQ + Match EQ** ([`GraphicEq`], [`MatchEq`],
//!   [`SpectralProfile`]): Standard 31-band 1/3-octave ISO centers
//!   (`20 Hz..20 kHz`, safely skipped above `0.45 * sample_rate_hz`), bounded
//!   `[-18.0, +18.0] dB` Jury-checked DFII-T peaking biquads, plus `dsp-fft`
//!   smoothed spectral matching.
//! - **Mid-Side Stereo Imager & Sidechain Auto-Duck** ([`MidSideImager`],
//!   [`MidSideImagerConfig`], [`AutoDuck`], [`AutoDuckConfig`]): Exact M/S
//!   encoding/decoding, bounded `width in [0.0, 2.0]`, optional LR4 mono-bass
//!   crossover, bit-clean unity bypass, and sidechain attack/hold/release ducking.
//! - **Uniformly Partitioned FFT Overlap-Save Convolution Reverb**
//!   ([`ConvolutionReverb`], [`ConvolutionConfig`]): `MAX_IR_SAMPLES = 960_000`,
//!   `MAX_PARTITIONS = 512`, power-of-two `block_size in [64, 4096]`, `O(N log N)`
//!   via `dsp-fft`, `wet_dry in [0.0, 1.0]`, and optional L2 `ir_gain_norm`.
//!
//! ## Zero-CVE Security Invariants
//!
//! - `#![forbid(unsafe_code)]`, `required_capabilities.json`: `[]`.
//! - **CWE-20 / CWE-190 / CWE-369 / CWE-400 / CWE-674**: `MAX_CHANNELS = 16`,
//!   `MAX_INPUT_FRAMES = 1_048_576`, `MAX_SAMPLE_AMPLITUDE = 1.0e6`,
//!   `MAX_WORK_BUDGET = 268_435_456` (charged upfront on `channels * frames` and
//!   in every inner loop/band/partition), FTZ `1e-30` + `-0.0 -> +0.0`, zero
//!   recursion, checked `u64`/`usize` math, `ZeroDivision` on zero divisors, and
//!   atomic error rollback.

#![forbid(unsafe_code)]
#![warn(rust_2018_idioms)]

pub mod convolver;
pub mod error;
pub mod graphic_eq;
pub mod multiband;
pub mod stereo_duck;

pub use convolver::{
    ConvolutionConfig, ConvolutionReverb, MAX_CONVOLVER_BLOCK_SIZE, MAX_IR_SAMPLES,
    MAX_PARTITIONS, MIN_CONVOLVER_BLOCK_SIZE,
};
pub use error::{
    begin_block_budget, canonicalize_sample, db_to_linear, linear_to_db_floored, ms_to_samples,
    validate_channels, validate_finite, validate_positive_nonzero, validate_range,
    validate_sample, validate_sample_rate, MasteringError, WorkBudget, MAX_CHANNELS,
    MAX_INPUT_FRAMES, MAX_SAMPLE_AMPLITUDE, MAX_SAMPLE_RATE_HZ, MAX_WORK_BUDGET, MIN_CHANNELS,
    MIN_GAIN_DB, MIN_SAMPLE_RATE_HZ, NYQUIST_GUARD_RATIO, SUBNORMAL_THRESHOLD,
};
pub use graphic_eq::{
    GraphicEq, MatchEq, SpectralProfile, DEFAULT_GRAPHIC_Q, ISO_31_BAND_CENTERS_HZ,
    MATCH_EQ_FFT_SIZE, MAX_GRAPHIC_GAIN_DB, MAX_GRAPHIC_Q, MIN_GRAPHIC_GAIN_DB, MIN_GRAPHIC_Q,
    NUM_GRAPHIC_BANDS,
};
pub use multiband::{
    BandCompressorConfig, MultibandCompressor, MultibandConfig, MultibandTelemetry, MAX_ATTACK_MS,
    MAX_BAND_RATIO, MAX_CEILING_DB, MAX_CROSSOVER_NYQUIST_RATIO, MAX_KNEE_DB,
    MAX_LIMITER_LOOKAHEAD_MS, MAX_MAKEUP_DB, MAX_RELEASE_MS, MIN_BAND_RATIO, MIN_CEILING_DB,
    MIN_CROSSOVER_HZ, MIN_MAKEUP_DB, MIN_THRESHOLD_DB, NUM_MULTIBAND_BANDS,
};
pub use stereo_duck::{
    decode_mid_side, encode_mid_side, AutoDuck, AutoDuckConfig, AutoDuckTelemetry, MidSideImager,
    MidSideImagerConfig, MAX_DUCK_DB, MAX_HOLD_MS, MAX_MS_WIDTH, MIN_DUCK_DB, MIN_MS_WIDTH,
};

#[cfg(test)]
mod tests {
    use super::*;
    use dsp_fft::rfft_scalar;
    use std::f64::consts::PI;

    fn sine_wave(freq_hz: f64, sr: f64, len: usize, amp: f64) -> Vec<f64> {
        (0..len)
            .map(|n| amp * (2.0 * PI * freq_hz * (n as f64) / sr).sin())
            .collect()
    }

    #[test]
    fn lr4_bypassed_crossover_sum_is_flat_all_pass() {
        let sr = 48_000.0;
        let mut cfg = MultibandConfig::default();
        for b in &mut cfg.bands {
            b.bypass = true;
        }
        let mut mb = MultibandCompressor::new(sr, 1, cfg).unwrap();
        assert!(mb.max_crossover_pole_radius() < 1.0);

        let n = 4_096_usize;
        let mut impulse = vec![0.0_f64; n];
        impulse[0] = 0.5;
        mb.process_block(&mut [&mut impulse]).unwrap();

        let imp_f32: Vec<f32> = impulse.iter().map(|&x| x as f32).collect();
        let spec = rfft_scalar(&imp_f32).unwrap();
        // Exclude only the very first/last bins if truncated IR tail exists; check 20 Hz..20 kHz.
        let bin_hz = sr / (n as f64);
        for k in 2..=(n / 2) {
            let freq = (k as f64) * bin_hz;
            if (20.0..=20_000.0).contains(&freq) {
                let re = f64::from(spec[2 * k]);
                let im = f64::from(spec[2 * k + 1]);
                let mag = (re * re + im * im).sqrt();
                assert!(
                    (mag - 0.5).abs() < 1.0e-4,
                    "LR4 sum magnitude drift at {freq:.1} Hz: {mag}"
                );
            }
        }
    }

    #[test]
    fn multiband_solo_bypass_and_master_limiter_ceiling() {
        let sr = 48_000.0;
        let mut cfg = MultibandConfig::default();
        cfg.bands[0].solo = true;
        cfg.bands[0].bypass = true;
        let mut mb = MultibandCompressor::new(sr, 2, cfg).unwrap();

        // High-frequency 10 kHz tone should be strongly attenuated when only Low band (< 120 Hz) is soloed.
        let mut l = sine_wave(10_000.0, sr, 2_048, 0.5);
        let mut r = sine_wave(10_000.0, sr, 2_048, 0.5);
        mb.process_block(&mut [&mut l, &mut r]).unwrap();
        let steady_peak = l[1_024..].iter().fold(0.0_f64, |m, &x| m.max(x.abs()));
        assert!(steady_peak < 1.0e-3, "10kHz leak in low solo: {steady_peak}");

        // Overdrive with +24 dB makeup and confirm master safety limiter keeps |out| <= 1.0.
        let mut hot_cfg = MultibandConfig::default();
        for b in &mut hot_cfg.bands {
            b.makeup_db = 24.0;
        }
        let mut mb_hot = MultibandCompressor::new(sr, 2, hot_cfg).unwrap();
        let mut hl = sine_wave(440.0, sr, 2_048, 0.9);
        let mut hr = sine_wave(440.0, sr, 2_048, 0.9);
        let tel = mb_hot.process_block(&mut [&mut hl, &mut hr]).unwrap();
        assert!(tel.output_peak <= 1.0 + 1.0e-12);
        assert!(hl.iter().all(|&x| x.abs() <= 1.0 + 1.0e-12));
        assert!(hr.iter().all(|&x| x.abs() <= 1.0 + 1.0e-12));
    }

    #[test]
    fn graphic_eq_nyquist_skip_and_match_eq_fit() {
        let mut geq = GraphicEq::new(44_100.0, 2).unwrap();
        // 20_000 Hz > 0.45 * 44_100 = 19_845 Hz -> safely skipped.
        assert_eq!(geq.is_band_in_nyquist(30), Some(false));
        assert_eq!(geq.band_max_pole_radius(30), None);
        // 1_000 Hz (index 17) is active and pole-stable.
        assert_eq!(geq.is_band_in_nyquist(17), Some(true));
        assert!(geq.band_max_pole_radius(17).unwrap() < 1.0);

        // Flat EQ is exact identity.
        let orig_l = sine_wave(1_000.0, 44_100.0, 512, 0.3);
        let mut l = orig_l.clone();
        let mut r = orig_l.clone();
        geq.process_block(&mut [&mut l, &mut r]).unwrap();
        assert_eq!(l, orig_l);

        // MatchEq fits a curve bounded in [-18, +18] dB.
        let mut meq = MatchEq::new(48_000.0, 1).unwrap();
        let src = sine_wave(1_000.0, 48_000.0, 8_192, 0.1);
        let ref_sig = sine_wave(1_000.0, 48_000.0, 8_192, 0.8);
        let curve = meq.fit_audio(&[&src], &[&ref_sig], 2, 1.0).unwrap();
        for &g in &curve {
            assert!((-18.0..=18.0).contains(&g));
        }
        assert!(curve[17] > 10.0, "1 kHz boost expected, got {}", curve[17]);
    }

    #[test]
    fn mid_side_bit_clean_identity_mono_bass_and_autoduck() {
        let mut imager = MidSideImager::new(48_000.0, MidSideImagerConfig::default()).unwrap();
        let orig_l = vec![0.123_456_789, -0.987_654_321, 0.5, -0.25];
        let orig_r = vec![-0.444_444_444, 0.777_777_777, 0.1, 0.8];
        let mut l = orig_l.clone();
        let mut r = orig_r.clone();
        imager.process_block(&mut [&mut l, &mut r]).unwrap();
        assert_eq!(l, orig_l);
        assert_eq!(r, orig_r);

        // Mono bass below 200 Hz collapses 50 Hz opposite-phase tone to zero energy.
        let mut mono_imager = MidSideImager::new(
            48_000.0,
            MidSideImagerConfig {
                width: 1.0,
                mono_below_hz: Some(200.0),
            },
        )
        .unwrap();
        let mut bl = sine_wave(50.0, 48_000.0, 4_096, 0.5);
        let mut br: Vec<f64> = bl.iter().map(|&x| -x).collect();
        mono_imager.process_block(&mut [&mut bl, &mut br]).unwrap();
        let diff_peak = bl[2_048..]
            .iter()
            .zip(&br[2_048..])
            .fold(0.0_f64, |m, (&a, &b)| m.max((a - b).abs()));
        assert!(diff_peak < 0.02, "50 Hz side energy not monoed: {diff_peak}");

        // AutoDuck attenuates target bed when sidechain exceeds threshold.
        let mut duck = AutoDuck::new(
            48_000.0,
            2,
            AutoDuckConfig {
                threshold_db: -20.0,
                duck_db: 12.0,
                attack_ms: 0.5,
                release_ms: 20.0,
                hold_ms: 5.0,
            },
        )
        .unwrap();
        let mut bed_l = vec![0.5; 1_024];
        let mut bed_r = vec![0.5; 1_024];
        let sc = vec![0.8; 1_024];
        let tel = duck
            .process_block(&mut [&mut bed_l, &mut bed_r], &[&sc])
            .unwrap();
        assert!(tel.max_attenuation_db < -11.0);
        // -12 dB ~= 0.2512 * 0.5 = 0.1256
        assert!(bed_l[1_000].abs() < 0.14);
    }

    #[test]
    fn convolver_matches_direct_convolution_on_short_ir() {
        let ir = [0.6_f64, -0.35, 0.2, 0.1, -0.05];
        let mut conv = ConvolutionReverb::new(
            48_000.0,
            1,
            &[&ir],
            ConvolutionConfig {
                block_size: 64,
                wet_dry: 1.0,
                ir_gain_norm: false,
            },
        )
        .unwrap();
        let x: Vec<f64> = (0..173).map(|i| ((i as f64) * 0.17).sin() * 0.7).collect();
        let mut direct = vec![0.0_f64; x.len()];
        for n in 0..x.len() {
            let mut acc = 0.0;
            for (k, &h) in ir.iter().enumerate() {
                if n >= k {
                    acc += h * x[n - k];
                }
            }
            direct[n] = acc;
        }
        let mut y = x.clone();
        conv.process_block(&mut [&mut y]).unwrap();
        let max_err = y
            .iter()
            .zip(direct.iter())
            .fold(0.0_f64, |m, (&a, &b)| m.max((a - b).abs()));
        assert!(max_err < 1.0e-5, "convolver mismatch: {max_err}");
    }
}
