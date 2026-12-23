//! # Headless Waveform Peak Pyramid & 2D STFT Spectrogram LOD Cache (`AUD07`)
//!
//! `audio-waveform-peaks` is a strictly headless (zero UI widgets), pure,
//! deterministic, `#![forbid(unsafe_code)]`, `#![warn(rust_2018_idioms)]`,
//! zero-capability (`"capabilities": []`) Rust crate providing:
//!
//! - **Multi-Resolution Waveform Mipmap Peak Pyramid (`waveform`)**:
//!   [`WaveformPyramid`] maintains up to `MAX_LEVELS = 20` mipmap levels
//!   (`stride = 2^k` for `k in 0..20`) across `1..=MAX_CHANNELS` (`16`) audio
//!   channels and up to `MAX_SOURCE_FRAMES = 2^28` frames, supporting
//!   incremental `push_chunk`, incremental `update_dirty_range`, and `O(1)`
//!   zoom/pan `query_peaks` returning exact sample `min`/`max` extrema and
//!   non-negative FTZ-canonicalized `rms`.
//! - **2D STFT Spectrogram LOD Tile Cache (`spectrogram`)**:
//!   [`SpectrogramCache`] delegates STFT framing to `dsp-stft` (`WindowType`,
//!   `stft`), organizes magnitude/dB summaries into bounded tiles
//!   (`<= MAX_TILES = 65_536`), supports incremental `update_dirty_range` with
//!   zero uncharged full-buffer scans, and provides `O(1)` zoom/pan
//!   `query_tiles`.
//! - **Zero-CVE Hardening & Work Budget (`error`, `budget`)**:
//!   Checked `u64`/`usize` arithmetic before every allocation, `MAX_SAMPLE_AMPLITUDE = 1.0e6`,
//!   FTZ canonicalization at `1.0e-30` (`-0.0 -> +0.0`), zero recursion,
//!   explicit [`PeaksError::ZeroDivision`] on zero divisors, atomic rollback on
//!   error, and [`WorkBudget`] (`<= MAX_WORK_BUDGET`) enforced upfront and per
//!   inner loop.
//! - **Exact-Domain Warrant Contract (`warrant_ops`)**:
//!   7 pure `u64` operations bound to `code/specs/audio-waveform-peaks.warrant`.

#![forbid(unsafe_code)]
#![warn(rust_2018_idioms)]

pub mod budget;
pub mod capabilities;
pub mod error;
pub mod spectrogram;
pub mod warrant_ops;
pub mod waveform;

pub use budget::WorkBudget;
pub use dsp_stft::WindowType;
pub use error::{
    canonicalize_sample_f32, canonicalize_sample_f64_to_f32, checked_alloc_count, flush_ftz_f32,
    validate_channel_count, validate_sample_rate, PeaksError, MAX_ALLOC_BYTES, MAX_CHANNELS,
    MAX_CHUNK_FRAMES, MAX_LEVELS, MAX_QUERY_BINS, MAX_SAMPLE_AMPLITUDE, MAX_SAMPLE_AMPLITUDE_F32,
    MAX_SAMPLE_RATE_HZ, MAX_SOURCE_FRAMES, MAX_TILES, MAX_WORK_BUDGET, MIN_CHANNELS,
    MIN_SAMPLE_RATE_HZ, SUBNORMAL_THRESHOLD, SUBNORMAL_THRESHOLD_F32,
};
pub use spectrogram::{
    SpectrogramCache, SpectrogramCell, SpectrogramConfig, SpectrogramQueryResult, SpectrogramTile,
    MAX_DB_FLOOR, MIN_DB_FLOOR, MIN_FFT_SIZE,
};
pub use warrant_ops::{
    compute_bucket_span_u64, dirty_stft_frame_bounds_u64, select_mip_level_u64,
    validate_chunk_bounds_u64, validate_frame_range_u64, validate_tile_budget_u64,
    validate_work_budget_u64, BudgetRemaining, FrameTotal, MipChoice, TileCount,
};
pub use waveform::{PeakQueryResult, WaveformPeak, WaveformPyramid};

#[cfg(test)]
mod tests {
    use super::*;
    use pcm_audio::{PcmAudio, PcmFormat};

    #[test]
    fn waveform_pyramid_incremental_and_dirty_update_match_exact_extrema() {
        let mut pyr = WaveformPyramid::new(2, 48_000).unwrap();
        let ch0_a: Vec<f32> = (0..64).map(|i| ((i as f32) * 0.15).sin()).collect();
        let ch1_a: Vec<f32> = (0..64).map(|i| -((i as f32) * 0.15).cos()).collect();
        pyr.push_chunk(&[&ch0_a, &ch1_a]).unwrap();

        let ch0_b: Vec<f32> = (64..128).map(|i| ((i as f32) * 0.15).sin() * 0.5).collect();
        let ch1_b: Vec<f32> = (64..128).map(|i| -((i as f32) * 0.15).cos() * 0.5).collect();
        pyr.push_chunk(&[&ch0_b, &ch1_b]).unwrap();
        assert_eq!(pyr.total_frames(), 128);

        let mut full0 = ch0_a.clone();
        full0.extend_from_slice(&ch0_b);
        let patch0 = vec![0.95_f32, -0.88, 0.12, -0.33];
        let patch1 = vec![-0.5_f32, 0.5, 0.25, -0.25];
        pyr.update_dirty_range(30, &[&patch0, &patch1]).unwrap();
        full0[30..34].copy_from_slice(&patch0);

        let res = pyr.query_peaks(0, 10, 110, 10).unwrap();
        assert_eq!(res.mip_level, 3); // bucket_frames = 10 -> stride = 8
        assert_eq!(res.stride, 8);
        assert_eq!(res.peaks.len(), 10);

        for (b, peak) in res.peaks.iter().enumerate() {
            let b_start = 10 + (b * 100) / 10;
            let b_end = 10 + ((b + 1) * 100) / 10;
            let mut exact_min = f32::INFINITY;
            let mut exact_max = f32::NEG_INFINITY;
            let mut sum_sq = 0.0_f64;
            for &s in &full0[b_start..b_end] {
                exact_min = exact_min.min(s);
                exact_max = exact_max.max(s);
                sum_sq += (s as f64) * (s as f64);
            }
            let exact_rms = (sum_sq / ((b_end - b_start) as f64)).sqrt() as f32;
            assert_eq!(peak.min, exact_min);
            assert_eq!(peak.max, exact_max);
            assert!((peak.rms - exact_rms).abs() < 1e-4);
            assert!(peak.min <= peak.max);
            assert!(peak.rms >= 0.0);
        }
    }

    #[test]
    fn spectrogram_cache_incremental_dirty_update_and_zoom_pan_query() {
        let cfg = SpectrogramConfig::new(48_000, 64, 32, WindowType::Hann, 8, 16, -120.0).unwrap();
        let mut sig: Vec<f32> = (0..512)
            .map(|i| (2.0 * std::f32::consts::PI * 440.0 * (i as f32) / 48_000.0).sin())
            .collect();

        let mut cache = SpectrogramCache::new(cfg).unwrap();
        cache.push_chunk(&sig[..256]).unwrap();
        cache.push_chunk(&sig[256..]).unwrap();
        assert_eq!(cache.total_source_frames(), 512);
        assert_eq!(cache.total_stft_frames(), 1 + (512 - 64) / 32);

        // Apply dirty update in the middle and compare against fresh rebuild.
        let dirty = vec![0.4_f32; 64];
        cache.update_dirty_range(128, &dirty).unwrap();
        sig[128..192].copy_from_slice(&dirty);

        let fresh = SpectrogramCache::from_samples(cfg, &sig).unwrap();
        assert_eq!(cache.level_tiles(0).unwrap(), fresh.level_tiles(0).unwrap());
        assert_eq!(cache.level_tiles(1).unwrap(), fresh.level_tiles(1).unwrap());

        let q = cache.query_tiles(0, 512, 0, cache.freq_bins(), 6, 12).unwrap();
        assert!(q.width <= 6);
        assert!(q.height <= 12);
        assert!(!q.tiles.is_empty());
        assert_eq!(q.summary.len(), q.width * q.height);
        for cell in &q.summary {
            assert!(cell.mag_min <= cell.mag_max);
            assert!(cell.mag_rms >= 0.0);
            assert!(cell.db_max >= cfg.db_floor);
        }
    }

    #[test]
    fn pcm_audio_ingestion_builds_waveform_and_spectrogram() {
        let fmt = PcmFormat::new(44_100.0, 2, 16, 1.0).unwrap();
        let samples: Vec<i16> = (0..1024)
            .flat_map(|i| {
                let s = ((i as f64) * 0.05).sin() * 16_000.0;
                [s as i16, -(s as i16)]
            })
            .collect();
        let pcm = PcmAudio::from_i16(samples, fmt, 0.0).unwrap();

        let pyr = WaveformPyramid::from_pcm_audio(&pcm).unwrap();
        assert_eq!(pyr.channels(), 2);
        assert_eq!(pyr.total_frames(), 1024);

        let cfg = SpectrogramConfig {
            sample_rate_hz: 44_100,
            ..SpectrogramConfig::default()
        };
        let spec = SpectrogramCache::from_pcm_audio(cfg, &pcm, 1).unwrap();
        assert_eq!(spec.total_source_frames(), 1024);
        assert!(spec.total_stft_frames() > 0);
    }
}
