//! # Audio Spectral Editor (`AUD04`)
//!
//! `audio-spectral-editor` provides a pure, deterministic, `#![forbid(unsafe_code)]`,
//! `#![warn(rust_2018_idioms)]`, zero-capability (`capabilities: []`) 2D spectral
//! editing, audio region finder, silence truncation, and ITU-R BS.1770-4 loudness
//! metering & normalization library:
//!
//! - **2D Spectral Frequency Selection & Spot-Healing Brush ([`spectral_edit`])**:
//!   - [`SpectralRegion`] & [`SpectralMask`] (`MAX_MASKS = 256`, `[start_frame, end_frame)`
//!     x `[low_hz, high_hz]`, `feather_bins <= 64`, `feather_frames <= 32`,
//!     `gain_db in [-96.0, +24.0]`).
//!   - [`SpectralSpotHeal`] (`neighborhood_radius in 1..=16`): STFT-domain
//!     time-frequency magnitude inpainting to heal coughs, squeaks, and clicks.
//!   - Bounded chunked `dsp-stft` / `dsp-fft` processing with `COLA_NORM_FLOOR = 1.0e-3`.
//! - **Audio Finders & Truncate Silence ([`finders`])**:
//!   - [`find_silence`] / [`find_sound`] (`threshold_db`, `min_duration_ms`).
//!   - [`find_clipping`] (`threshold in [0.1, 1.0]`, `min_run >= 1`).
//!   - [`phase_correlation`] (stereo `L`/`R` Pearson correlation in `[-1.0, +1.0]`
//!     with `1e-30` zero-energy guard).
//!   - [`find_onsets`] (spectral-flux / `music-analysis` onset regions).
//!   - [`truncate_silence`] (truncates or compresses silent regions preserving
//!     `<= MAX_OUTPUT_FRAMES`, with optional raised-cosine splice crossfade).
//! - **ITU-R BS.1770-4 Loudness Metering & Normalization ([`loudness`])**:
//!   - Self-contained pole-checked K-weighting pre-filter + RLB high-pass (`|p| < 1.0`)
//!     supporting exact `48_000` Hz coefficients and bilinear-transformed coefficients
//!     across `[8_000, 384_000]` Hz.
//!   - Channel weights (`1.0` for `L/R/C`, `1.41` for surround channels when `>= 4` ch).
//!   - `Momentary` (`400 ms`), `ShortTerm` (`3000 ms`), `Integrated` LUFS (`-70 LKFS`
//!     absolute gate + `-10 LU` relative gate), `LRA`, 4x oversampled True-Peak,
//!     and [`normalize_lufs`] with `true_peak_ceiling_dbtp`.
//! - **Zero-CVE Hardening ([`error`])**:
//!   - Upfront caps (`MAX_CHANNELS = 16`, `MAX_INPUT_FRAMES = 1_048_576`,
//!     `MAX_OUTPUT_FRAMES = 4_194_304`, `MAX_MASKS = 256`,
//!     `MAX_SAMPLE_AMPLITUDE = 1.0e6`, `MAX_WORK_BUDGET = 268_435_456` charged
//!     upfront on `channels * frames` and on every inner loop), FTZ `1e-30`
//!     (`-0.0 -> +0.0`), zero recursion, checked arithmetic, `ZeroDivision`, and
//!     atomic rollback.

#![forbid(unsafe_code)]
#![warn(rust_2018_idioms)]

pub mod error;
pub mod finders;
pub mod loudness;
pub mod spectral_edit;

pub use dsp_stft::WindowType;
pub use error::{
    canonicalize_sample, canonicalize_scalar, flush_denormal_unchecked, validate_channels,
    validate_finite_range, validate_positive_nonzero, validate_sample_rate, verify_biquad_poles,
    BiquadCoeffs, SpectralEditorError, WorkBudget, COLA_NORM_FLOOR, MAX_CHANNELS,
    MAX_CLIP_THRESHOLD, MAX_CROSSFADE_MS, MAX_DB_THRESHOLD, MAX_FEATHER_BINS, MAX_FEATHER_FRAMES,
    MAX_FFT_SIZE, MAX_FINDER_REGIONS, MAX_GAIN_DB, MAX_INPUT_FRAMES, MAX_LUFS, MAX_MASKS,
    MAX_MIN_DURATION_MS, MAX_OUTPUT_FRAMES, MAX_SAMPLE_AMPLITUDE, MAX_SAMPLE_RATE_HZ,
    MAX_SPOT_RADIUS, MAX_TRUE_PEAK_DBTP, MAX_WORK_BUDGET, MIN_CHANNELS, MIN_CLIP_THRESHOLD,
    MIN_DB_THRESHOLD, MIN_FFT_SIZE, MIN_GAIN_DB, MIN_LUFS, MIN_SAMPLE_RATE_HZ,
    MIN_TRUE_PEAK_DBTP, SUBNORMAL_THRESHOLD,
};
pub use finders::{
    find_clipping, find_clipping_mono, find_clipping_with_budget, find_onsets,
    find_onsets_simple, find_onsets_with_budget, find_silence, find_silence_mono,
    find_silence_with_budget, find_sound, find_sound_mono, find_sound_with_budget,
    phase_correlation, phase_correlation_with_budget, truncate_silence, truncate_silence_mono,
    truncate_silence_with_budget, AudioRegion, ClipRegion, OnsetConfig, TruncateSilenceConfig,
};
pub use loudness::{
    measure_loudness, measure_loudness_with_budget, measure_true_peak_4x,
    measure_true_peak_4x_with_budget, normalize_lufs, normalize_lufs_inplace,
    normalize_lufs_with_budget, resolve_channel_weights, ChannelWeights, KWeightingFilter,
    LoudnessConfig, LoudnessReport,
};
pub use spectral_edit::{
    apply_spectral_masks, apply_spectral_masks_block, apply_spectral_masks_block_inplace,
    apply_spectral_masks_block_with_budget, apply_spectral_masks_with_budget, apply_spot_heal,
    apply_spot_heal_block, apply_spot_heal_with_budget, SpectralConfig, SpectralMask,
    SpectralRegion, SpectralSpotHeal,
};

#[cfg(test)]
mod tests {
    use super::*;
    use std::f64::consts::PI;

    #[test]
    fn spectral_mask_attenuates_only_selected_band_and_time() {
        let sr = 48_000.0;
        let n = 16_384;
        // Mix 500 Hz (keep) + 4000 Hz (attenuate in [4096..12288))
        let mut sig = Vec::with_capacity(n);
        for i in 0..n {
            let t = (i as f64) / sr;
            sig.push(0.4 * (2.0 * PI * 500.0 * t).sin() + 0.4 * (2.0 * PI * 4000.0 * t).sin());
        }
        let cfg = SpectralConfig {
            sample_rate_hz: sr,
            fft_size: 1_024,
            hop_size: 256,
            window: WindowType::Hann,
        };
        let reg = SpectralRegion::new(4_096, 12_288, 3_500.0, 4_500.0, 4, 2, sr).unwrap();
        let mask = SpectralMask::new(reg, -48.0).unwrap();
        let out = apply_spectral_masks(&sig, cfg, &[mask]).unwrap();

        // Outside [4096..12288) remains essentially unchanged; inside [5500..10500) 4 kHz is suppressed.
        let outside_rms_diff = (0..2_048)
            .map(|i| (sig[i] - out[i]).powi(2))
            .sum::<f64>()
            / 2_048.0;
        assert!(outside_rms_diff.sqrt() < 1.0e-3);

        // Compare correlation with pure 500 Hz in the masked middle window.
        let mut err_vs_500 = 0.0_f64;
        let count = (10_000 - 6_000) as f64;
        for (idx, &val) in out.iter().enumerate().take(10_000).skip(6_000) {
            let ref500 = 0.4 * (2.0 * PI * 500.0 * (idx as f64) / sr).sin();
            err_vs_500 += (val - ref500).powi(2);
        }
        assert!(
            (err_vs_500 / count).sqrt() < 0.02,
            "4 kHz component was not suppressed cleanly"
        );
    }

    #[test]
    fn spectral_spot_heal_removes_localized_squeak_from_background() {
        let sr = 48_000.0;
        let n = 16_384;
        // Clean 440 Hz tone + strong 3000 Hz squeak burst in [6000..9000)
        let mut clean = Vec::with_capacity(n);
        let mut dirty = Vec::with_capacity(n);
        for i in 0..n {
            let t = (i as f64) / sr;
            let base = 0.3 * (2.0 * PI * 440.0 * t).sin();
            clean.push(base);
            let squeak = if (6_000..9_000).contains(&i) {
                0.6 * (2.0 * PI * 3_000.0 * t).sin()
            } else {
                0.0
            };
            dirty.push(base + squeak);
        }
        let cfg = SpectralConfig {
            sample_rate_hz: sr,
            fft_size: 1_024,
            hop_size: 256,
            window: WindowType::Hann,
        };
        let reg = SpectralRegion::new(5_500, 9_500, 2_500.0, 3_500.0, 4, 2, sr).unwrap();
        let heal = SpectralSpotHeal::new(reg, 4, 1.0).unwrap();
        let healed = apply_spot_heal(&dirty, cfg, &[heal]).unwrap();

        let dirty_err = (6_000..9_000)
            .map(|i| (dirty[i] - clean[i]).powi(2))
            .sum::<f64>();
        let healed_err = (6_000..9_000)
            .map(|i| (healed[i] - clean[i]).powi(2))
            .sum::<f64>();
        assert!(
            healed_err < dirty_err * 0.05,
            "spot heal did not strongly reduce squeak energy: dirty={dirty_err}, healed={healed_err}"
        );
    }

    #[test]
    fn finders_silence_sound_clipping_phase_and_onsets() {
        let sr = 48_000.0;
        let mut sig = vec![0.0_f64; 24_000];
        // Sound bursts at [2400..7200) (100 ms) and [14400..21600) (150 ms)
        for (i, s) in sig.iter_mut().enumerate().take(7_200).skip(2_400) {
            *s = 0.5 * (2.0 * PI * 220.0 * (i as f64) / sr + 0.5).sin();
        }
        for (i, s) in sig.iter_mut().enumerate().take(21_600).skip(14_400) {
            *s = 0.8 * (2.0 * PI * 440.0 * (i as f64) / sr + 0.5).sin();
        }

        let sil = find_silence_mono(&sig, sr, -40.0, 40.0).unwrap();
        assert_eq!(sil.len(), 3); // [0..2400), [7200..14400), [21600..24000)
        assert_eq!((sil[1].start_frame, sil[1].end_frame), (7_200, 14_400));

        let snd = find_sound_mono(&sig, sr, -40.0, 50.0).unwrap();
        assert_eq!(snd.len(), 2);

        // Clipping finder
        let mut clip_buf = vec![0.2_f64; 32];
        clip_buf[4..9].fill(0.95);
        clip_buf[12..16].fill(-0.98);
        let clips = find_clipping(&[&clip_buf], 0.9, 3).unwrap();
        assert_eq!(clips.len(), 2);
        assert_eq!((clips[0].start_frame, clips[0].end_frame, clips[0].polarity), (4, 9, 1));
        assert_eq!((clips[1].start_frame, clips[1].end_frame, clips[1].polarity), (12, 16, -1));

        // Phase correlation
        let l: Vec<f64> = (0..1_024).map(|i| (2.0 * PI * 100.0 * (i as f64) / sr).sin()).collect();
        let r_inv: Vec<f64> = l.iter().map(|&x| -x).collect();
        let r_quad: Vec<f64> = (0..1_024).map(|i| (2.0 * PI * 100.0 * (i as f64) / sr).cos()).collect();
        assert!((phase_correlation(&l, &l).unwrap() - 1.0).abs() < 1.0e-12);
        assert!((phase_correlation(&l, &r_inv).unwrap() + 1.0).abs() < 1.0e-12);
        assert!(phase_correlation(&l, &r_quad).unwrap().abs() < 0.05);

        // Onset finder (music-analysis integration)
        let onsets = find_onsets_simple(&sig, sr).unwrap();
        assert!(!onsets.is_empty());
        // Also test high sample rate > 192 kHz path
        let onsets_hi = find_onsets(&sig, 384_000.0, OnsetConfig::default()).unwrap();
        assert!(!onsets_hi.is_empty());
    }

    #[test]
    fn truncate_silence_hard_and_compressed_modes() {
        let sr = 48_000.0;
        let mut sig = vec![0.0_f64; 24_000];
        for (i, s) in sig.iter_mut().enumerate().take(4_800) {
            *s = 0.5 * (2.0 * PI * 440.0 * (i as f64) / sr + 0.5).sin();
        }
        // 14,400 frames (300 ms) of silence in [4800..19200)
        for (i, s) in sig.iter_mut().enumerate().take(24_000).skip(19_200) {
            *s = 0.5 * (2.0 * PI * 440.0 * (i as f64) / sr + 0.5).sin();
        }

        let hard = truncate_silence_mono(
            &sig,
            TruncateSilenceConfig {
                sample_rate_hz: sr,
                threshold_db: -40.0,
                min_silence_ms: 100.0,
                max_retained_silence_ms: 20.0,
                compression_ratio: None,
                crossfade_ms: 2.0,
            },
        )
        .unwrap();
        // Kept 4800 + 960 + 4800 = 10560 frames
        assert_eq!(hard.len(), 10_560);

        let compressed = truncate_silence_mono(
            &sig,
            TruncateSilenceConfig {
                sample_rate_hz: sr,
                threshold_db: -40.0,
                min_silence_ms: 100.0,
                max_retained_silence_ms: 20.0,
                compression_ratio: Some(3.0),
                crossfade_ms: 2.0,
            },
        )
        .unwrap();
        // 14400 / 3 = 4800 retained silence -> total 14400
        assert_eq!(compressed.len(), 14_400);
    }

    #[test]
    fn bs1770_4_loudness_calibration_gating_surround_lra_and_true_peak() {
        let sr = 48_000.0;
        let frames = 48_000 * 4; // 4 seconds (>= 3000 ms for Short-Term + LRA)
        let mono_0db: Vec<f64> = (0..frames)
            .map(|i| (2.0 * PI * 1_000.0 * (i as f64) / sr).sin())
            .collect();

        // 1. ITU-R BS.1770-4 reference: 1 kHz 0 dBFS 1-ch sine wave = -3.01 LKFS, 2-ch = ~0.00 LKFS.
        let r1 = measure_loudness(&[&mono_0db], LoudnessConfig::default()).unwrap();
        let l1 = r1.integrated_lufs.unwrap();
        assert!((l1 - (-3.0036)).abs() < 0.05, "1ch 1kHz LUFS={l1}");
        assert!(r1.short_term_max_lufs.is_some());
        assert!(r1.lra_lu < 0.2);

        let r2 = measure_loudness(&[&mono_0db, &mono_0db], LoudnessConfig::default()).unwrap();
        let l2 = r2.integrated_lufs.unwrap();
        assert!((l2 - 0.0067).abs() < 0.05, "2ch 1kHz LUFS={l2}");

        // 2. Surround weight 1.41 (+1.5 dB) when >= 4 ch: putting tone solely on ch3 (Ls) vs ch0 (L)
        let silent = vec![0.0_f64; frames];
        let r_front = measure_loudness(
            &[&mono_0db, &silent, &silent, &silent],
            LoudnessConfig::default(),
        )
        .unwrap();
        let r_surr = measure_loudness(
            &[&silent, &silent, &silent, &mono_0db],
            LoudnessConfig::default(),
        )
        .unwrap();
        let delta = r_surr.integrated_lufs.unwrap() - r_front.integrated_lufs.unwrap();
        assert!(
            (delta - 10.0 * 1.41_f64.log10()).abs() < 0.05,
            "surround weight delta={delta}"
        );

        // 3. Relative -10 LU gate: 2s loud (0 dBFS) + 2s very quiet (-25 dB below loud) -> quiet blocks gated out!
        let mut gated_sig = Vec::with_capacity(frames);
        for i in 0..frames {
            let a = if i < frames / 2 { 1.0 } else { 0.03 }; // ~ -30 dB lower
            gated_sig.push(a * (2.0 * PI * 1_000.0 * (i as f64) / sr).sin());
        }
        let r_gated = measure_loudness(&[&gated_sig], LoudnessConfig::default()).unwrap();
        // Relative gate ignores the -30 dB tail so integrated stays near loud segment (-3 dB) instead of -6 dB!
        assert!(r_gated.integrated_lufs.unwrap() > -4.0);
        assert!(r_gated.lra_lu >= 0.0);

        // 4. 4x True-Peak inter-sample overshoot detection: fs/4 sine shifted by pi/4 has sample peak cos(pi/4)=0.7071, true peak ~1.0!
        let isp: Vec<f64> = (0..128)
            .map(|i| (PI * 0.25 + PI * 0.5 * (i as f64)).cos())
            .collect();
        let sample_peak = isp.iter().map(|x| x.abs()).fold(0.0_f64, f64::max);
        let tp = measure_true_peak_4x(&[&isp]).unwrap();
        assert!(sample_peak < 0.72 && tp > 0.95, "sample_peak={sample_peak}, tp={tp}");

        // 5. normalize_lufs respects true_peak_ceiling_dbtp even if target_lufs asks for higher gain!
        let quiet_tone: Vec<f64> = mono_0db.iter().map(|&x| x * 0.1).collect(); // ~ -23 LUFS, peak 0.1
        let norm_tp_limited = normalize_lufs(&[&quiet_tone], LoudnessConfig::default(), -1.0, -3.0).unwrap();
        let post = measure_loudness(&[&norm_tp_limited[0]], LoudnessConfig::default()).unwrap();
        assert!(post.true_peak_dbtp.unwrap() <= -3.0 + 1.0e-6);

        // Target -14 LUFS when ceiling (-1 dBTP) allows it hits -14 LUFS accurately.
        let norm_target = normalize_lufs(&[&quiet_tone], LoudnessConfig::default(), -14.0, -1.0).unwrap();
        let post_target = measure_loudness(&[&norm_target[0]], LoudnessConfig::default()).unwrap();
        assert!((post_target.integrated_lufs.unwrap() - (-14.0)).abs() < 0.05);
    }
}
