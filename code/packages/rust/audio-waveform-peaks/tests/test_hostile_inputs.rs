//! Zero-CVE hostile-input test suite for `audio-waveform-peaks` (`AUD07`).
//!
//! Exercises all security and robustness invariants:
//! - **CWE-20**: NaN / ±Inf / `-0.0` / subnormals `< 1e-30`, amplitude `> 1e6`,
//!   invalid sample rates, empty/mismatched channels, empty ranges, invalid `db_floor`.
//! - **CWE-369**: `ZeroDivision` on `num_buckets == 0`, `stride == 0`, `n_fft == 0`,
//!   `hop_length == 0`, `tile_frames == 0`, `tile_bins == 0`, `max_width == 0`, `max_height == 0`.
//! - **CWE-190 / CWE-191 / CWE-789**: `u64::MAX` overflow guards and `MAX_ALLOC_BYTES`.
//! - **CWE-400 / CWE-407**: `MAX_CHANNELS+1`, `MAX_LEVELS+1`, `MAX_SOURCE_FRAMES+1`,
//!   `MAX_CHUNK_FRAMES+1`, `MAX_TILES+1`, `MAX_QUERY_BINS+1`, `MAX_WORK_BUDGET+1`,
//!   and `WorkBudget` exhaustion upfront + inside inner loops.
//! - **Atomic Rollback**: every failed mutating operation leaves state untouched.

use audio_waveform_peaks::{
    canonicalize_sample_f32, canonicalize_sample_f64_to_f32, checked_alloc_count,
    compute_bucket_span_u64, dirty_stft_frame_bounds_u64, select_mip_level_u64,
    validate_chunk_bounds_u64, validate_frame_range_u64, validate_tile_budget_u64,
    validate_work_budget_u64, PeaksError, SpectrogramCache, SpectrogramConfig, WaveformPyramid,
    WindowType, WorkBudget, MAX_ALLOC_BYTES, MAX_CHANNELS, MAX_CHUNK_FRAMES, MAX_LEVELS,
    MAX_QUERY_BINS, MAX_SAMPLE_AMPLITUDE, MAX_SAMPLE_AMPLITUDE_F32, MAX_SOURCE_FRAMES, MAX_TILES,
    MAX_WORK_BUDGET, SUBNORMAL_THRESHOLD, SUBNORMAL_THRESHOLD_F32,
};

#[test]
fn hostile_cwe20_non_finite_amplitude_subnormal_and_neg_zero() {
    for bad_f32 in [
        f32::NAN,
        f32::INFINITY,
        f32::NEG_INFINITY,
        MAX_SAMPLE_AMPLITUDE_F32 + 1.0,
        -(MAX_SAMPLE_AMPLITUDE_F32 + 1.0),
    ] {
        assert!(matches!(
            canonicalize_sample_f32("s", bad_f32),
            Err(PeaksError::InvalidParameter { .. })
        ));
    }

    for bad_f64 in [
        f64::NAN,
        f64::INFINITY,
        f64::NEG_INFINITY,
        MAX_SAMPLE_AMPLITUDE + 0.5,
        -(MAX_SAMPLE_AMPLITUDE + 0.5),
    ] {
        assert!(matches!(
            canonicalize_sample_f64_to_f32("s", bad_f64),
            Err(PeaksError::InvalidParameter { .. })
        ));
    }

    // Subnormals and -0.0 canonicalize to +0.0.
    for tiny in [-0.0_f32, 1.0e-31, -1.0e-31, 1.0e-40, -1.0e-40] {
        let c = canonicalize_sample_f32("s", tiny).unwrap();
        assert_eq!(c, 0.0_f32);
        assert!(c.is_sign_positive());
    }
    assert_eq!(
        canonicalize_sample_f32("s", SUBNORMAL_THRESHOLD_F32).unwrap(),
        SUBNORMAL_THRESHOLD_F32
    );
    assert_eq!(
        canonicalize_sample_f64_to_f32("s", -1.0e-31).unwrap(),
        0.0_f32
    );
    assert!(canonicalize_sample_f64_to_f32("s", -0.0_f64)
        .unwrap()
        .is_sign_positive());
    assert_eq!(
        canonicalize_sample_f64_to_f32("s", SUBNORMAL_THRESHOLD).unwrap(),
        SUBNORMAL_THRESHOLD_F32
    );

    // Invalid sample rates & channels.
    for bad_sr in [0, 1, 7_999, 384_001, u32::MAX] {
        assert!(WaveformPyramid::new(1, bad_sr).is_err());
        assert!(SpectrogramConfig::new(bad_sr, 64, 32, WindowType::Hann, 8, 8, -120.0).is_err());
    }
    assert!(WaveformPyramid::new(0, 48_000).is_err());
    assert!(SpectrogramConfig::new(48_000, 1, 1, WindowType::Hann, 8, 8, -120.0).is_err());
    assert!(SpectrogramConfig::new(48_000, 64, 32, WindowType::Hann, 8, 8, f32::NAN).is_err());
    assert!(SpectrogramConfig::new(48_000, 64, 32, WindowType::Hann, 8, 8, -201.0).is_err());
    assert!(SpectrogramConfig::new(48_000, 64, 32, WindowType::Hann, 8, 8, 0.0).is_err());
}

#[test]
fn hostile_cwe369_zero_division_rejected() {
    let pyr = WaveformPyramid::from_samples(48_000, &[&[0.1_f32; 64]]).unwrap();
    assert!(matches!(
        pyr.query_peaks(0, 0, 64, 0),
        Err(PeaksError::ZeroDivision { .. })
    ));

    assert!(matches!(
        select_mip_level_u64(0, MAX_LEVELS as u64),
        Err(PeaksError::ZeroDivision { .. })
    ));
    assert!(matches!(
        compute_bucket_span_u64(0, 100, 0, 0),
        Err(PeaksError::ZeroDivision { .. })
    ));
    assert!(matches!(
        validate_tile_budget_u64(0, 4, 0),
        Err(PeaksError::ZeroDivision { .. })
    ));
    assert!(matches!(
        validate_tile_budget_u64(4, 0, 0),
        Err(PeaksError::ZeroDivision { .. })
    ));
    assert!(matches!(
        dirty_stft_frame_bounds_u64(0, 64, 0, 32, 10),
        Err(PeaksError::ZeroDivision { .. })
    ));
    assert!(matches!(
        dirty_stft_frame_bounds_u64(0, 64, 64, 0, 10),
        Err(PeaksError::ZeroDivision { .. })
    ));

    assert!(matches!(
        SpectrogramConfig::new(48_000, 0, 32, WindowType::Hann, 8, 8, -120.0),
        Err(PeaksError::ZeroDivision { .. })
    ));
    assert!(matches!(
        SpectrogramConfig::new(48_000, 64, 0, WindowType::Hann, 8, 8, -120.0),
        Err(PeaksError::ZeroDivision { .. })
    ));
    assert!(matches!(
        SpectrogramConfig::new(48_000, 64, 32, WindowType::Hann, 0, 8, -120.0),
        Err(PeaksError::ZeroDivision { .. })
    ));
    assert!(matches!(
        SpectrogramConfig::new(48_000, 64, 32, WindowType::Hann, 8, 0, -120.0),
        Err(PeaksError::ZeroDivision { .. })
    ));

    let cfg = SpectrogramConfig::default();
    let cache = SpectrogramCache::from_samples(cfg, &[0.2_f32; 512]).unwrap();
    assert!(matches!(
        cache.query_tiles(0, 512, 0, cache.freq_bins(), 0, 16),
        Err(PeaksError::ZeroDivision { .. })
    ));
    assert!(matches!(
        cache.query_tiles(0, 512, 0, cache.freq_bins(), 16, 0),
        Err(PeaksError::ZeroDivision { .. })
    ));
}

#[test]
fn hostile_cwe190_cwe789_overflow_and_alloc_caps() {
    assert!(matches!(
        validate_chunk_bounds_u64(u64::MAX, 1),
        Err(PeaksError::ArithmeticOverflow { .. })
    ));
    assert!(matches!(
        validate_tile_budget_u64(u64::MAX, 2, 0),
        Err(PeaksError::ArithmeticOverflow { .. })
    ));
    assert!(matches!(
        validate_tile_budget_u64(100, 100, u64::MAX - 10),
        Err(PeaksError::ArithmeticOverflow { .. })
    ));
    assert!(matches!(
        checked_alloc_count(u64::MAX, 16, "overflow"),
        Err(PeaksError::ArithmeticOverflow { .. })
    ));
    assert!(matches!(
        checked_alloc_count((MAX_ALLOC_BYTES as u64) + 1, 1, "too big"),
        Err(PeaksError::LimitExceeded {
            limit: "MAX_ALLOC_BYTES",
            ..
        })
    ));

    let mut pyr = WaveformPyramid::from_samples(48_000, &[&[0.5_f32; 16]]).unwrap();
    assert!(matches!(
        pyr.update_dirty_range(u64::MAX - 4, &[&[0.1_f32; 8]]),
        Err(PeaksError::ArithmeticOverflow { .. })
    ));

    let mut spec = SpectrogramCache::from_samples(SpectrogramConfig::default(), &[0.1_f32; 512]).unwrap();
    assert!(matches!(
        spec.update_dirty_range(u64::MAX - 4, &[0.1_f32; 8]),
        Err(PeaksError::ArithmeticOverflow { .. })
    ));
}

#[test]
fn hostile_cwe400_cwe407_resource_caps_and_work_budget() {
    assert!(matches!(
        WaveformPyramid::new(MAX_CHANNELS + 1, 48_000),
        Err(PeaksError::LimitExceeded {
            limit: "MAX_CHANNELS",
            ..
        })
    ));
    assert!(matches!(
        select_mip_level_u64(1, (MAX_LEVELS + 1) as u64),
        Err(PeaksError::LimitExceeded {
            limit: "MAX_LEVELS",
            ..
        })
    ));
    assert!(matches!(
        validate_frame_range_u64(0, 1, MAX_SOURCE_FRAMES + 1),
        Err(PeaksError::LimitExceeded {
            limit: "MAX_SOURCE_FRAMES",
            ..
        })
    ));
    assert!(matches!(
        validate_chunk_bounds_u64(0, (MAX_CHUNK_FRAMES + 1) as u64),
        Err(PeaksError::LimitExceeded {
            limit: "MAX_CHUNK_FRAMES",
            ..
        })
    ));
    assert!(matches!(
        validate_chunk_bounds_u64(MAX_SOURCE_FRAMES, 1),
        Err(PeaksError::LimitExceeded {
            limit: "MAX_SOURCE_FRAMES",
            ..
        })
    ));
    assert!(matches!(
        validate_tile_budget_u64(256, 257, 0),
        Err(PeaksError::LimitExceeded {
            limit: "MAX_TILES",
            ..
        })
    ));
    assert!(matches!(
        WorkBudget::new(MAX_WORK_BUDGET + 1),
        Err(PeaksError::LimitExceeded {
            limit: "MAX_WORK_BUDGET",
            ..
        })
    ));
    assert!(matches!(
        validate_work_budget_u64(10, 11),
        Err(PeaksError::WorkBudgetExhausted { .. })
    ));

    let pyr = WaveformPyramid::from_samples(48_000, &[&[0.1_f32; 64]]).unwrap();
    assert!(matches!(
        pyr.query_peaks(0, 0, 64, MAX_QUERY_BINS + 1),
        Err(PeaksError::LimitExceeded {
            limit: "MAX_QUERY_BINS",
            ..
        })
    ));

    // Spectrogram tile cap enforcement before allocation:
    // n_fft = 16384 -> freq_bins = 8193; tile_bins = 1 -> tiles_y = 8193.
    // With tile_frames = 1 and >= 8 STFT frames, level 0 alone needs 8 * 8193 = 65544 > 65536 tiles!
    let tight_tile_cfg =
        SpectrogramConfig::new(48_000, 16_384, 1024, WindowType::Hann, 1, 1, -120.0).unwrap();
    let mut tile_cache = SpectrogramCache::new(tight_tile_cfg).unwrap();
    let long_sig = vec![0.1_f32; 16_384 + 7 * 1024]; // 8 STFT frames
    let snap_tiles = tile_cache.clone();
    assert!(matches!(
        tile_cache.push_chunk(&long_sig),
        Err(PeaksError::LimitExceeded {
            limit: "MAX_TILES",
            ..
        })
    ));
    assert_eq!(tile_cache, snap_tiles);

    // WorkBudget enforcement inside SpectrogramCache dirty update (zero uncharged full-buffer scans).
    let cfg = SpectrogramConfig::new(48_000, 64, 32, WindowType::Hann, 8, 16, -120.0).unwrap();
    let mut spec = SpectrogramCache::from_samples(cfg, &[0.2_f32; 2048]).unwrap();
    let spec_snap = spec.clone();
    let mut tiny_budget = WorkBudget::new(10).unwrap();
    assert!(matches!(
        spec.update_dirty_range_with_budget(512, &[0.5_f32; 128], &mut tiny_budget),
        Err(PeaksError::WorkBudgetExhausted { .. })
    ));
    assert_eq!(spec, spec_snap);
}

#[test]
fn hostile_atomic_rollback_on_all_mutating_errors() {
    let mut pyr = WaveformPyramid::from_samples(48_000, &[&[0.1_f32; 64], &[0.2_f32; 64]]).unwrap();
    let pyr_snap = pyr.clone();

    // NaN in second channel fails atomically.
    let mut bad_ch1 = vec![0.3_f32; 16];
    bad_ch1[15] = f32::NAN;
    assert!(pyr.push_chunk(&[&[0.3_f32; 16], &bad_ch1]).is_err());
    assert_eq!(pyr, pyr_snap);

    // Mismatched channel count or lengths fail atomically.
    assert!(pyr.push_chunk(&[&[0.1_f32; 16]]).is_err());
    assert!(pyr.push_chunk(&[&[0.1_f32; 16], &[0.1_f32; 15]]).is_err());
    assert_eq!(pyr, pyr_snap);

    // Failing dirty range (amplitude > 1e6, OOB, empty, tiny budget) rolls back atomically.
    assert!(pyr
        .update_dirty_range(0, &[&[0.1_f32; 8], &[MAX_SAMPLE_AMPLITUDE_F32 * 2.0; 8]])
        .is_err());
    assert!(pyr
        .update_dirty_range(60, &[&[0.1_f32; 8], &[0.1_f32; 8]])
        .is_err());
    assert!(pyr.update_dirty_range(0, &[&[], &[]]).is_err());
    let mut tight = WorkBudget::new(5).unwrap();
    assert!(pyr
        .update_dirty_range_with_budget(0, &[&[0.1_f32; 16], &[0.1_f32; 16]], &mut tight)
        .is_err());
    assert_eq!(pyr, pyr_snap);

    // Spectrogram atomic rollback on NaN, OOB, empty, budget.
    let cfg = SpectrogramConfig::default();
    let mut spec = SpectrogramCache::from_samples(cfg, &[0.2_f32; 512]).unwrap();
    let spec_snap = spec.clone();

    let mut bad_sig = vec![0.1_f32; 128];
    bad_sig[127] = f32::INFINITY;
    assert!(spec.push_chunk(&bad_sig).is_err());
    assert!(spec.update_dirty_range(64, &bad_sig).is_err());
    assert!(spec.update_dirty_range(400, &[0.1_f32; 200]).is_err());
    assert!(spec.push_chunk(&[]).is_err());
    assert!(spec.update_dirty_range(0, &[]).is_err());
    assert_eq!(spec, spec_snap);
}

#[test]
fn hostile_query_bounds_and_max_tiles_boundary() {
    let pyr = WaveformPyramid::from_samples(48_000, &[&[0.1_f32; 32]]).unwrap();
    assert!(matches!(pyr.query_peaks(1, 0, 32, 4), Err(PeaksError::OutOfBounds { .. })));
    assert!(matches!(pyr.query_peaks(0, 16, 16, 4), Err(PeaksError::InvalidParameter { .. })));
    assert!(matches!(pyr.query_peaks(0, 20, 10, 4), Err(PeaksError::InvalidParameter { .. })));
    assert!(matches!(pyr.query_peaks(0, 0, 33, 4), Err(PeaksError::OutOfBounds { .. })));
    assert!(matches!(pyr.level_peaks(1, 0), Err(PeaksError::OutOfBounds { .. })));
    assert!(matches!(pyr.level_peaks(0, MAX_LEVELS), Err(PeaksError::OutOfBounds { .. })));

    let cfg = SpectrogramConfig::default();
    let spec = SpectrogramCache::from_samples(cfg, &[0.1_f32; 512]).unwrap();
    assert!(matches!(
        spec.query_tiles(0, 512, 10, 10, 8, 8),
        Err(PeaksError::InvalidParameter { .. })
    ));
    assert!(matches!(
        spec.query_tiles(0, 512, 0, spec.freq_bins() + 1, 8, 8),
        Err(PeaksError::OutOfBounds { .. })
    ));
    assert!(matches!(
        spec.query_tiles(0, 513, 0, spec.freq_bins(), 8, 8),
        Err(PeaksError::OutOfBounds { .. })
    ));
    assert!(matches!(
        spec.query_tiles(0, 512, 0, spec.freq_bins(), MAX_QUERY_BINS + 1, 8),
        Err(PeaksError::LimitExceeded { limit: "MAX_QUERY_BINS", .. })
    ));
    assert!(matches!(
        spec.query_tiles(0, 512, 0, spec.freq_bins(), 8, MAX_QUERY_BINS + 1),
        Err(PeaksError::LimitExceeded { limit: "MAX_QUERY_BINS", .. })
    ));
    assert!(validate_tile_budget_u64(256, 256, 0).is_ok()); // exactly MAX_TILES = 65536
    assert_eq!(MAX_TILES, 65_536);
    assert!(matches!(
        validate_tile_budget_u64(256, 256, 1),
        Err(PeaksError::LimitExceeded { limit: "MAX_TILES", .. })
    ));
}

#[test]
fn hostile_cumulative_alloc_bytes_and_work_budget_hardening() {
    // Finding 1: cumulative MAX_ALLOC_BYTES enforcement across all 20 pyramid levels.
    // 16 channels * 750_000 frames -> ~2 * 16 * 750_000 * 12 = ~288 MiB (ok),
    // second 750_000-frame push -> ~576 MiB > 512 MiB MAX_ALLOC_BYTES -> fails closed atomically.
    let mut pyr = WaveformPyramid::new(MAX_CHANNELS, 48_000).unwrap();
    let chunk_data = vec![0.25_f32; 750_000];
    let refs: Vec<&[f32]> = vec![chunk_data.as_slice(); MAX_CHANNELS];
    pyr.push_chunk(&refs).unwrap();
    assert_eq!(pyr.total_frames(), 750_000);
    assert!(matches!(
        pyr.push_chunk(&refs),
        Err(PeaksError::LimitExceeded {
            limit: "MAX_ALLOC_BYTES",
            ..
        })
    ));
    assert_eq!(pyr.total_frames(), 750_000);

    // Finding 2: Bluestein non-power-of-two n_fft = 16_383, hop = 1 (256 frames) exceeds
    // MAX_WORK_BUDGET upfront (before running 32,768-pt x3 Bluestein FFTs).
    let bluestein_cfg =
        SpectrogramConfig::new(48_000, 16_383, 1, WindowType::Hann, 64, 64, -120.0).unwrap();
    let sig = vec![0.1_f32; 16_383 + 255];
    let mut default_budget = WorkBudget::default_max();
    assert!(matches!(
        SpectrogramCache::from_samples_with_budget(bluestein_cfg, &sig, &mut default_budget),
        Err(PeaksError::WorkBudgetExhausted { .. })
    ));

    // Finding 2: query_tiles_with_budget charges full tile.cells.len() on cloned tiles.
    let q_cfg =
        SpectrogramConfig::new(48_000, 256, 32, WindowType::Hann, 128, 129, -120.0).unwrap();
    let q_sig = vec![0.2_f32; 4096];
    let cache = SpectrogramCache::from_samples(q_cfg, &q_sig).unwrap();
    let mut tiny_q_budget = WorkBudget::new(100).unwrap();
    assert!(matches!(
        cache.query_tiles_with_budget(0, 4096, 0, cache.freq_bins(), 128, 129, &mut tiny_q_budget),
        Err(PeaksError::WorkBudgetExhausted { .. })
    ));

    // Finding 2: spent WorkBudget is NOT rolled back when a mutating call fails mid-way.
    let mut spec = SpectrogramCache::from_samples(
        SpectrogramConfig::new(48_000, 64, 32, WindowType::Hann, 8, 16, -120.0).unwrap(),
        &[0.3_f32; 512],
    )
    .unwrap();
    let spec_snap = spec.clone();
    let mut bad_patch = vec![0.1_f32; 64];
    bad_patch[63] = f32::NAN;
    let mut tracked_budget = WorkBudget::new(100_000).unwrap();
    assert!(spec
        .update_dirty_range_with_budget(64, &bad_patch, &mut tracked_budget)
        .is_err());
    assert_eq!(spec, spec_snap);
    assert_eq!(tracked_budget.spent(), 64);
}

#[test]
fn hostile_weighted_spectrogram_rms_and_pcm_sample_rate_match() {
    use pcm_audio::{PcmAudio, PcmFormat};

    // Finding 4: 512 silent STFT frames + 1 active frame (DC = 16.0 with n_fft=4 Rect -> DC mag 64.0).
    // Weighted RMS across 513 frames must be sqrt(64^2 / 513) = 2.82567..., not unweighted 45.25483.
    let cfg = SpectrogramConfig::new(48_000, 4, 4, WindowType::Rectangular, 64, 4, -120.0).unwrap();
    let mut sig = vec![0.0_f32; 513 * 4];
    for s in &mut sig[512 * 4..513 * 4] {
        *s = 16.0_f32;
    }
    let cache = SpectrogramCache::from_samples(cfg, &sig).unwrap();
    let top_lvl = cache.num_levels() - 1;
    let top_cell = cache.level_tiles(top_lvl).unwrap()[0].cell(0, 0).unwrap();
    let expected_rms = ((64.0_f64 * 64.0_f64) / 513.0_f64).sqrt() as f32;
    assert!(
        (top_cell.mag_rms - expected_rms).abs() < 1e-4,
        "expected weighted RMS {expected_rms}, got {}",
        top_cell.mag_rms
    );
    let q = cache
        .query_tiles(0, sig.len() as u64, 0, 1, 1, 1)
        .unwrap();
    assert!((q.summary[0].mag_rms - expected_rms).abs() < 1e-4);

    // Finding 5: SpectrogramCache::from_pcm_audio rejects mismatched sample rate.
    let pcm_8k = PcmAudio::from_i16(
        vec![1000_i16; 256],
        PcmFormat::new(8_000.0, 1, 16, 1.0).unwrap(),
        0.0,
    )
    .unwrap();
    let cfg_384k = SpectrogramConfig::new(384_000, 64, 32, WindowType::Hann, 8, 16, -120.0).unwrap();
    assert!(matches!(
        SpectrogramCache::from_pcm_audio(cfg_384k, &pcm_8k, 0),
        Err(PeaksError::InvalidParameter {
            field: "sample_rate_hz",
            ..
        })
    ));
}

#[test]
fn hostile_large_tile_frames_dirty_update_and_push_avoid_whole_tile_clone() {
    // Round-2 Finding: single huge tile (tile_frames = 1_048_576, ~64 MiB total across levels).
    // Repeated 1-sample dirty updates and 1-sample chunk appends must execute in O(dirty_cols)
    // without cloning the 64 MiB tile.
    let cfg = SpectrogramConfig::new(
        48_000,
        2,
        1,
        WindowType::Rectangular,
        MAX_CHUNK_FRAMES,
        2,
        -120.0,
    )
    .unwrap();
    let init_sig = vec![0.1_f32; 500_000];
    let mut cache = SpectrogramCache::from_samples(cfg, &init_sig).unwrap();
    let mut budget = WorkBudget::default_max();

    for _ in 0..10 {
        cache
            .update_dirty_range_with_budget(250_000, &[0.2_f32], &mut budget)
            .unwrap();
    }
    let spent_dirty = budget.spent();
    assert!(spent_dirty > 0 && spent_dirty < 5_000);

    for _ in 0..10 {
        cache.push_chunk_with_budget(&[0.3_f32], &mut budget).unwrap();
    }
    assert_eq!(cache.total_source_frames(), 500_010);
    assert_eq!(cache.total_stft_frames(), 500_009);
}
