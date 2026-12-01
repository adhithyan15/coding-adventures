//! # `indian-wind-bowed-reed` — IND03 Physical Instrument Models
//!
//! Pure, deterministic, `#![forbid(unsafe_code)]`, zero-dependency physical,
//! formant, and waveguide models for four expressive Indian instruments:
//!
//! - **[`Bansuri`]**: Bamboo side-blown flute with nonlinear air-jet excitation,
//!   deterministic `SplitMix64` breath turbulence noise, cylindrical acoustic
//!   bore waveguide, and half-hole / finger-hole continuous *meend* plus
//!   *gamaka*/*murki* ornaments.
//! - **[`Shehnai`]**: Quadruple-reed conical oboe with pressure-controlled
//!   nonlinear reed valve, conical-bore waveguide, nasal/piercing formant
//!   bandpass bank (`<= MAX_FORMANTS = 16`), and continuous *meend*/*gamaka*.
//! - **[`Harmonium`]**: Indian hand-pumped free-reed aerophone with coupled
//!   leaky bellows reservoir, dual/triple-reed bank with subtle reed-beat detune,
//!   22-Shruti and 12-TET tuning support, 4 drone coupler stops, up to
//!   `MAX_VOICES = 32` polyphonic voices, and passive wooden box resonance.
//! - **[`Sarangi`]**: Bowed fretless lute with Friedlander/Helmholtz stick-slip
//!   bow-string friction, 3 main gut strings with continuous fingernail-slide
//!   *meend*, passive skin/wood body formants, and up to `MAX_TARAF_STRINGS = 36`
//!   sympathetic strings coupled passively via bridge admittance `|k| < 1`.
//!
//! ## Zero-CVE & Real-Time Audio Safety
//!
//! - `#![forbid(unsafe_code)]`, zero external dependencies (`std` only), zero
//!   regexes (**CWE-1333**), zero recursion (**CWE-674**), and zero heap
//!   allocations on `process_sample` / `render_block`.
//! - FTZ (`SUBNORMAL_THRESHOLD = 1.0e-30`): positive validators reject
//!   subnormals `< 1.0e-30`, and all stored fields / DSP registers canonicalize
//!   `-0.0` and subnormals to `+0.0`.
//! - Transactional fail-closed validation across all constructors and setters,
//!   strict bounds (`sample_rate in [8000.0, 384000.0]`, `MAX_TARAF_STRINGS = 36`,
//!   `MAX_VOICES = 32`, `MAX_BLOCK_SAMPLES = 4096`, `MAX_FORMANTS = 16`), passive
//!   poles `|p| < 1`, passive bridge coupling `|k| < 1`, and derived frequencies
//!   clamped to `[MIN_FREQ_HZ, (sr * 0.45).min(MAX_FREQ_HZ)]`.

#![forbid(unsafe_code)]
#![warn(rust_2018_idioms)]

pub mod bansuri;
pub mod bore;
pub mod error;
pub mod harmonium;
pub mod sarangi;
pub mod shehnai;

pub use bansuri::{Bansuri, BansuriConfig};
pub use bore::{
    DcBlocker, FormantBank, FormantFilter, FormantSpec, OnePoleLoss, PitchExpression, SplitMix64,
    WaveguideDelay,
};
pub use error::{
    cents_to_ratio, clamp_derived_freq_hz, flush_denormal, max_derived_freq_hz, safe_soft_clip,
    validate_block_len, validate_bridge_coupling, validate_finite, validate_frequency_hz,
    validate_pole_radius, validate_positive_finite, validate_positive_range_finite,
    validate_range_finite, validate_sample_rate, InstrumentError, MAX_BLOCK_SAMPLES,
    MAX_BRIDGE_COUPLING, MAX_DELAY_SAMPLES, MAX_DETUNE_CENTS, MAX_DRONE_STOPS, MAX_FORMANTS,
    MAX_FREQ_HZ, MAX_GLIDE_SECONDS, MAX_MAIN_STRINGS, MAX_MEEND_CENTS, MAX_ORNAMENT_CENTS,
    MAX_POLE_RADIUS, MAX_SAMPLE_RATE_HZ, MAX_TARAF_STRINGS, MAX_VOICES, MIN_FREQ_HZ,
    MIN_SAMPLE_RATE_HZ, SUBNORMAL_THRESHOLD,
};
pub use harmonium::{
    DroneStop, Harmonium, HarmoniumConfig, ReedBankMode, TuningSystem, SHRUTI_22_RATIOS,
};
pub use sarangi::{Sarangi, SarangiConfig, TarafStringConfig};
pub use shehnai::{Shehnai, ShehnaiConfig};

#[cfg(test)]
mod tests {
    use super::*;

    fn assert_audio_hygienic(buf: &[f64]) {
        for &s in buf {
            assert!(s.is_finite(), "non-finite sample {s}");
            assert!((-1.0..=1.0).contains(&s), "sample out of [-1, 1]: {s}");
            assert!(
                s == 0.0 || s.abs() >= SUBNORMAL_THRESHOLD,
                "subnormal sample {s:e}"
            );
            assert_ne!(s.to_bits(), (-0.0_f64).to_bits(), "negative zero emitted");
        }
    }

    #[test]
    fn bansuri_self_oscillates_and_glides_with_meend_and_murki() {
        let cfg = BansuriConfig::default_for(48_000.0).unwrap();
        let mut flute = Bansuri::new(cfg).unwrap();
        let mut block = [0.0; 1024];
        flute.render_block(&mut block).unwrap();
        assert_audio_hygienic(&block);

        let energy_1: f64 = block.iter().map(|s| s * s).sum();
        assert!(energy_1 > 0.1, "bansuri failed to sustain oscillation: {energy_1}");

        // Half-hole meend + murki ornament
        flute.set_meend_cents(200.0).unwrap();
        flute.trigger_murki(150.0, 0.04).unwrap();
        flute.render_block(&mut block).unwrap();
        assert_audio_hygienic(&block);
        let target = flute.target_frequency_hz().unwrap();
        assert!(target > 360.0 && target < 380.0, "unexpected target freq {target}");
    }

    #[test]
    fn bansuri_determinism_across_reset() {
        let cfg = BansuriConfig::default_for(44_100.0).unwrap();
        let mut b1 = Bansuri::new(cfg.clone()).unwrap();
        let mut b2 = Bansuri::new(cfg).unwrap();
        let mut out1 = [0.0; 512];
        let mut out2 = [0.0; 512];
        b1.render_block(&mut out1).unwrap();
        b2.render_block(&mut out2).unwrap();
        assert_eq!(out1, out2);

        b1.reset();
        let mut out3 = [0.0; 512];
        b1.render_block(&mut out3).unwrap();
        assert_eq!(out1, out3);
    }

    #[test]
    fn shehnai_quad_reed_and_nasal_formants_render_cleanly() {
        let cfg = ShehnaiConfig::default_for(48_000.0).unwrap();
        let mut shehnai = Shehnai::new(cfg).unwrap();
        assert_eq!(shehnai.formant_count(), 4);

        let mut block = [0.0; 2048];
        shehnai.render_block(&mut block).unwrap();
        shehnai.render_block(&mut block).unwrap();
        assert_audio_hygienic(&block);

        let energy: f64 = block.iter().map(|s| s * s).sum();
        assert!(energy > 0.1, "shehnai failed to produce sustained tone: {energy}");

        shehnai.set_target_frequency(392.0).unwrap();
        shehnai.set_gamaka(7.0, 25.0).unwrap();
        shehnai.render_block(&mut block).unwrap();
        assert_audio_hygienic(&block);
    }

    #[test]
    fn harmonium_22_shruti_vs_12_tet_and_bellows_decay() {
        let cfg = HarmoniumConfig::default_for(48_000.0).unwrap();
        let mut h = Harmonium::new(cfg).unwrap();

        // 22-shruti Shuddha Ga (index 7 = 5/4) vs 12-TET major third (index 4 = 2^(4/12))
        let f_shruti = h.tuning_freq_hz(7, 0).unwrap();
        h.set_tuning(TuningSystem::TwelveTet);
        let f_tet = h.tuning_freq_hz(4, 0).unwrap();
        assert!((f_shruti * 4.0 / 5.0 - 261.625_565_300_598_6).abs() < 1e-6);
        assert!((f_tet - f_shruti).abs() > 1.5);

        h.set_tuning(TuningSystem::Shruti22);
        h.pump_bellows(1.0).unwrap();
        h.note_on(0, 0, 0.9).unwrap();
        h.note_on(13, 0, 0.8).unwrap();
        h.set_drone_stop(
            0,
            DroneStop {
                enabled: true,
                degree: 0,
                octave_offset: -1,
                gain: 0.5,
            },
        )
        .unwrap();

        let mut b1 = [0.0; 512];
        h.render_block(&mut b1).unwrap();
        assert_audio_hygienic(&b1);
        let p_after_1 = h.bellows_pressure();
        assert!(p_after_1 > 0.5 && p_after_1 < 1.0);

        // Without pumping, bellows reservoir leaks naturally
        let mut b2 = [0.0; 4096];
        for _ in 0..20 {
            h.render_block(&mut b2).unwrap();
            assert_audio_hygienic(&b2);
        }
        assert!(h.bellows_pressure() < p_after_1 * 0.4);
    }

    #[test]
    fn harmonium_polyphony_capped_at_max_voices_with_deterministic_steal() {
        let cfg = HarmoniumConfig::default_for(48_000.0).unwrap();
        let mut h = Harmonium::new(cfg).unwrap();
        h.set_pump_rate(2.0).unwrap();
        h.pump_bellows(1.0).unwrap();

        // Trigger more than 32 distinct (degree, octave) notes
        for oct in -1..=1 {
            for deg in 0..22 {
                h.note_on(deg, oct, 0.8).unwrap();
            }
        }
        assert_eq!(h.active_voice_count(), MAX_VOICES);

        let mut block = [0.0; 256];
        h.render_block(&mut block).unwrap();
        assert_audio_hygienic(&block);
    }

    #[test]
    fn sarangi_sympathetic_taraf_resonates_and_decays_passively() {
        let mut cfg = SarangiConfig::default_for(48_000.0).unwrap();
        cfg.gamaka_depth_cents = 0.0;
        // Tune string 0 (261.63 Hz), taraf[0] matches 261.63 Hz, taraf[1] detuned 371.0 Hz
        cfg.taraf_strings = vec![
            TarafStringConfig {
                freq_hz: cfg.main_string_freqs_hz[0],
                damping: 0.05,
                coupling: 0.85,
            },
            TarafStringConfig {
                freq_hz: 371.0,
                damping: 0.05,
                coupling: 0.85,
            },
        ];
        let mut sarangi = Sarangi::new(cfg).unwrap();
        assert_eq!(sarangi.taraf_count(), 2);

        let mut block = [0.0; 2048];
        let mut match_acc = 0.0;
        let mut mismatch_acc = 0.0;
        for iter in 0..16 {
            for s in &mut block {
                *s = sarangi.process_sample().unwrap();
                if iter >= 12 {
                    match_acc += sarangi.taraf_wave_amplitude(0).unwrap();
                    mismatch_acc += sarangi.taraf_wave_amplitude(1).unwrap();
                }
            }
            assert_audio_hygienic(&block);
        }
        assert!(
            match_acc > mismatch_acc * 4.0,
            "matched sympathetic string ({match_acc}) should resonate >4x more than detuned ({mismatch_acc})"
        );

        // Stop bowing -> passive bridge + damping must decay energy toward zero
        sarangi.set_bow(0.0, 0.0).unwrap();
        let mut tail_a = [0.0; 2048];
        let mut tail_b = [0.0; 2048];
        sarangi.render_block(&mut tail_a).unwrap();
        for _ in 0..8 {
            sarangi.render_block(&mut tail_b).unwrap();
        }
        let rms_a: f64 = tail_a.iter().map(|x| x * x).sum();
        let rms_b: f64 = tail_b.iter().map(|x| x * x).sum();
        assert!(
            rms_b < rms_a,
            "unbowed sarangi energy must decay passively: rms_a={rms_a}, rms_b={rms_b}"
        );
    }

    #[test]
    fn sarangi_supports_up_to_36_taraf_strings_and_meend() {
        let mut cfg = SarangiConfig::default_for(48_000.0).unwrap();
        cfg.taraf_strings = (0..MAX_TARAF_STRINGS)
            .map(|i| TarafStringConfig {
                freq_hz: 180.0 + (i as f64) * 18.0,
                damping: 0.10,
                coupling: 0.70,
            })
            .collect();
        let mut sarangi = Sarangi::new(cfg).unwrap();
        assert_eq!(sarangi.taraf_count(), 36);

        sarangi.select_main_string(1).unwrap();
        sarangi.set_meend_cents(350.0).unwrap();
        sarangi.set_gamaka(6.0, 20.0).unwrap();
        let mut block = [0.0; 512];
        sarangi.render_block(&mut block).unwrap();
        assert_audio_hygienic(&block);
    }

    fn dft_magnitude_at(samples: &[f64], freq_hz: f64, sr: f64) -> f64 {
        let mut re = 0.0;
        let mut im = 0.0;
        let step = 2.0 * std::f64::consts::PI * freq_hz / sr;
        for (n, &s) in samples.iter().enumerate() {
            let ang = step * (n as f64);
            re += s * ang.cos();
            im -= s * ang.sin();
        }
        (re * re + im * im).sqrt() / (samples.len() as f64)
    }

    fn peak_freq_in_band(samples: &[f64], sr: f64, f_min: f64, f_max: f64, steps: usize) -> (f64, f64) {
        let mut best_f = f_min;
        let mut best_mag = -1.0;
        for i in 0..=steps {
            let f = f_min + (f_max - f_min) * ((i as f64) / (steps as f64));
            let mag = dft_magnitude_at(samples, f, sr);
            if mag > best_mag {
                best_mag = mag;
                best_f = f;
            }
        }
        (best_f, best_mag)
    }

    #[test]
    fn derived_frequency_clamps_within_nyquist_bounds() {
        let f_hi = clamp_derived_freq_hz(50_000.0, 8_000.0).unwrap();
        assert_eq!(f_hi, 3_600.0);
        let f_lo = clamp_derived_freq_hz(2.0, 8_000.0).unwrap();
        assert_eq!(f_lo, MIN_FREQ_HZ);
        let f_hi_192 = clamp_derived_freq_hz(50_000.0, 192_000.0).unwrap();
        assert_eq!(f_hi_192, MAX_FREQ_HZ);
    }

    #[test]
    fn long_horizon_sustained_oscillation_and_pitch_accuracy() {
        for &sr in &[8_000.0, 48_000.0, 192_000.0] {
            let warmup_samples = (sr * 0.55) as usize;
            let measure_blocks = if sr > 96_000.0 { 4 } else { 1 };
            let measure_len = MAX_BLOCK_SAMPLES * measure_blocks;

            // 1. Bansuri with zero breath noise (pure deterministic jet limit cycle)
            let mut b_cfg = BansuriConfig::default_for(sr).unwrap();
            b_cfg.breath_noise_level = 0.0;
            b_cfg.gamaka_depth_cents = 0.0;
            let b_target = b_cfg.base_freq_hz;
            let mut bansuri = Bansuri::new(b_cfg).unwrap();
            let mut tmp = vec![0.0; MAX_BLOCK_SAMPLES];
            let mut rem = warmup_samples;
            while rem > 0 {
                let n = rem.min(MAX_BLOCK_SAMPLES);
                bansuri.render_block(&mut tmp[..n]).unwrap();
                rem -= n;
            }
            let mut b_meas = vec![0.0; measure_len];
            for chunk in b_meas.chunks_mut(MAX_BLOCK_SAMPLES) {
                bansuri.render_block(chunk).unwrap();
                assert_audio_hygienic(chunk);
            }
            let b_rms = (b_meas.iter().map(|x| x * x).sum::<f64>() / (measure_len as f64)).sqrt();
            assert!(b_rms > 0.05, "bansuri decayed to silence at sr={sr}: rms={b_rms}");
            let (b_peak, _) = peak_freq_in_band(&b_meas, sr, b_target * 0.7, b_target * 1.3, 120);
            let b_cents = (1200.0 * (b_peak / b_target).log2()).abs();
            assert!(b_cents <= 30.0, "bansuri sr={sr} pitch drift {b_cents}c (peak={b_peak}, target={b_target})");

            // 2. Shehnai steady reed oscillation
            let mut s_cfg = ShehnaiConfig::default_for(sr).unwrap();
            s_cfg.gamaka_depth_cents = 0.0;
            let s_target = s_cfg.base_freq_hz;
            let mut shehnai = Shehnai::new(s_cfg).unwrap();
            rem = warmup_samples;
            while rem > 0 {
                let n = rem.min(MAX_BLOCK_SAMPLES);
                shehnai.render_block(&mut tmp[..n]).unwrap();
                rem -= n;
            }
            let mut s_meas = vec![0.0; measure_len];
            for chunk in s_meas.chunks_mut(MAX_BLOCK_SAMPLES) {
                shehnai.render_block(chunk).unwrap();
                assert_audio_hygienic(chunk);
            }
            let s_rms = (s_meas.iter().map(|x| x * x).sum::<f64>() / (measure_len as f64)).sqrt();
            assert!(s_rms > 0.05, "shehnai decayed to silence at sr={sr}: rms={s_rms}");
            let (s_peak, _) = peak_freq_in_band(&s_meas, sr, s_target * 0.7, s_target * 1.3, 120);
            let s_cents = (1200.0 * (s_peak / s_target).log2()).abs();
            assert!(s_cents <= 30.0, "shehnai sr={sr} pitch drift {s_cents}c (peak={s_peak}, target={s_target})");
        }

        // 3. Sarangi f0 dominance over 2*f0 after 0.55s warmup at 48 kHz
        let sr = 48_000.0;
        let mut sar_cfg = SarangiConfig::default_for(sr).unwrap();
        sar_cfg.gamaka_depth_cents = 0.0;
        let f0 = sar_cfg.main_string_freqs_hz[0];
        let mut sarangi = Sarangi::new(sar_cfg).unwrap();
        let mut tmp = [0.0; MAX_BLOCK_SAMPLES];
        for _ in 0..7 {
            sarangi.render_block(&mut tmp).unwrap();
        }
        let mut meas = [0.0; MAX_BLOCK_SAMPLES];
        sarangi.render_block(&mut meas).unwrap();
        assert_audio_hygienic(&meas);
        let mag_f0 = dft_magnitude_at(&meas, f0, sr);
        let mag_2f0 = dft_magnitude_at(&meas, 2.0 * f0, sr);
        let (peak_f, _) = peak_freq_in_band(&meas, sr, f0 * 0.7, f0 * 1.3, 120);
        let sar_cents = (1200.0 * (peak_f / f0).log2()).abs();
        assert!(
            mag_f0 > mag_2f0,
            "sarangi must not octave-lock: mag_f0={mag_f0}, mag_2f0={mag_2f0}"
        );
        assert!(sar_cents <= 25.0, "sarangi pitch drift {sar_cents}c");
    }
}
