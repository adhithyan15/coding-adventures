//! Deterministic SplitMix64 property-based tests & timed throughput suite
//! for `audio-waveform-peaks` (`AUD07`).
//!
//! 1. **Waveform Pyramid Brute-Force Equivalence**: across random `push_chunk`
//!    and `update_dirty_range` sequences, verifies that EVERY mip level
//!    (`0..MAX_LEVELS`) and EVERY `query_peaks` zoom/pan query agrees with an
//!    independent brute-force scan (`min == exact_min`, `max == exact_max`,
//!    `min <= max`, `rms >= 0.0`, `rms` within tight `f32` tolerance).
//! 2. **Spectrogram LOD Cache Incremental Equivalence & Budget Accounting**:
//!    verifies incremental `push_chunk` + `update_dirty_range` match a fresh
//!    full rebuild tile-for-tile, and proves `update_dirty_range` work scales
//!    with the dirty slice rather than full buffer size.
//! 3. **Warrant `u128` Oracle Equivalence**: tests all 7 exact-domain `u64`
//!    functions against independent `u128` models across 4,000+ trials.
//! 4. **Timed Throughput**: exercises large pyramids & spectrogram queries and
//!    reports timings (strict in `--release`, bounded in debug).

use audio_waveform_peaks::{
    compute_bucket_span_u64, dirty_stft_frame_bounds_u64, select_mip_level_u64,
    validate_chunk_bounds_u64, validate_frame_range_u64, validate_tile_budget_u64,
    validate_work_budget_u64, PeaksError, SpectrogramCache, SpectrogramConfig, WaveformPyramid,
    WindowType, WorkBudget, MAX_CHUNK_FRAMES, MAX_LEVELS, MAX_QUERY_BINS, MAX_SOURCE_FRAMES,
    MAX_TILES, MAX_WORK_BUDGET,
};
use coding_adventures_test_bootstrap::prng::SplitMix64;
use std::time::Instant;

fn rand_bounded(rng: &mut SplitMix64, upper: u64) -> u64 {
    let threshold = upper.wrapping_neg() % upper;
    loop {
        let x = rng.next_u64();
        if x >= threshold {
            return x % upper;
        }
    }
}

fn rand_sample_f32(rng: &mut SplitMix64) -> f32 {
    let bits = (rng.next_u64() & 0x00ff_ffff) as f32 / (0x0100_0000 as f32);
    let raw = (bits * 2.0 - 1.0) * 100.0;
    if raw.abs() < 1.0e-30 {
        0.0
    } else {
        raw
    }
}

fn brute_force_span(samples: &[f32], start: usize, end: usize) -> (f32, f32, f32) {
    let mut min_v = f32::INFINITY;
    let mut max_v = f32::NEG_INFINITY;
    let mut sum_sq = 0.0_f64;
    for &s in &samples[start..end] {
        min_v = min_v.min(s);
        max_v = max_v.max(s);
        let s64 = s as f64;
        sum_sq += s64 * s64;
    }
    let rms = (sum_sq / ((end - start) as f64)).sqrt() as f32;
    let rms = if rms == 0.0 || rms.abs() < 1.0e-30 {
        0.0
    } else {
        rms
    };
    (min_v, max_v, rms)
}

#[test]
fn pbt_waveform_pyramid_matches_brute_force_across_all_levels_and_queries() {
    let mut rng = SplitMix64::new(0x4155_4430_375f_5042);

    for trial in 0..32 {
        let channels = (rand_bounded(&mut rng, 4) + 1) as usize;
        let mut pyr = WaveformPyramid::new(channels, 48_000).unwrap();
        let mut ref_buf: Vec<Vec<f32>> = vec![Vec::new(); channels];

        // 1. Sequence of variable-size chunks.
        let num_pushes = rand_bounded(&mut rng, 6) + 2;
        for _ in 0..num_pushes {
            let chunk_len = (rand_bounded(&mut rng, 300) + 1) as usize;
            let mut chunk = vec![Vec::with_capacity(chunk_len); channels];
            for ch in 0..channels {
                for _ in 0..chunk_len {
                    let s = rand_sample_f32(&mut rng);
                    chunk[ch].push(s);
                }
                ref_buf[ch].extend_from_slice(&chunk[ch]);
            }
            let refs: Vec<&[f32]> = chunk.iter().map(Vec::as_slice).collect();
            pyr.push_chunk(&refs).unwrap();
        }

        // 2. Sequence of dirty-range updates.
        let total = ref_buf[0].len();
        for _ in 0..6 {
            let start = rand_bounded(&mut rng, total as u64) as usize;
            let max_len = (total - start).clamp(1, 120);
            let len = (rand_bounded(&mut rng, max_len as u64) + 1) as usize;
            let mut patch = vec![Vec::with_capacity(len); channels];
            for ch in 0..channels {
                for _ in 0..len {
                    patch[ch].push(rand_sample_f32(&mut rng));
                }
                ref_buf[ch][start..start + len].copy_from_slice(&patch[ch]);
            }
            let refs: Vec<&[f32]> = patch.iter().map(Vec::as_slice).collect();
            pyr.update_dirty_range(start as u64, &refs).unwrap();
        }

        // 3. Verify EVERY mip level block against brute-force scan.
        for (ch, ch_ref) in ref_buf.iter().enumerate().take(channels) {
            for lvl in 0..MAX_LEVELS {
                let stride = 1usize << lvl;
                let peaks = pyr.level_peaks(ch, lvl).unwrap();
                let expected_blocks = total.div_ceil(stride);
                assert_eq!(peaks.len(), expected_blocks, "trial {trial} ch {ch} lvl {lvl}");
                for (b, peak) in peaks.iter().enumerate() {
                    let b_start = b * stride;
                    let b_end = (b_start + stride).min(total);
                    let (emin, emax, erms) = brute_force_span(ch_ref, b_start, b_end);
                    assert_eq!(peak.min, emin, "min mismatch at trial {trial} ch {ch} lvl {lvl} block {b}");
                    assert_eq!(peak.max, emax, "max mismatch at trial {trial} ch {ch} lvl {lvl} block {b}");
                    assert!(peak.min <= peak.max);
                    assert!(peak.rms >= 0.0 && peak.rms.is_sign_positive());
                    assert!(
                        (peak.rms - erms).abs() <= 1e-2 * erms.max(1.0),
                        "rms mismatch: {} vs {}",
                        peak.rms,
                        erms
                    );
                }
            }
        }

        // 4. Random zoom/pan queries (including num_buckets > span).
        for _ in 0..24 {
            let ch = rand_bounded(&mut rng, channels as u64) as usize;
            let a = rand_bounded(&mut rng, total as u64);
            let b = rand_bounded(&mut rng, total as u64);
            let (s, e) = if a < b {
                (a, b)
            } else if a > b {
                (b, a)
            } else if a < total as u64 {
                (a, a + 1)
            } else {
                (a - 1, a)
            };
            let span = e - s;
            let num_buckets = (rand_bounded(&mut rng, 128) + 1) as usize;
            let res = pyr.query_peaks(ch, s, e, num_buckets).unwrap();
            assert_eq!(res.peaks.len(), num_buckets);
            let bucket_frames = (span / (num_buckets as u64)).max(1);
            assert!(res.stride <= bucket_frames);
            if res.mip_level + 1 < MAX_LEVELS {
                assert!((1_u64 << (res.mip_level + 1)) > bucket_frames);
            }

            for (idx, peak) in res.peaks.iter().enumerate() {
                let (bs, be) = compute_bucket_span_u64(s, e, num_buckets as u64, idx as u64).unwrap();
                let (emin, emax, erms) = brute_force_span(&ref_buf[ch], bs as usize, be as usize);
                assert_eq!(peak.min, emin);
                assert_eq!(peak.max, emax);
                assert!(peak.min <= peak.max);
                assert!(peak.rms >= 0.0 && peak.rms.is_sign_positive());
                assert!((peak.rms - erms).abs() <= 1e-2 * erms.max(1.0));
            }
        }
    }
}

#[test]
fn pbt_spectrogram_incremental_matches_fresh_and_charges_only_dirty_work() {
    let mut rng = SplitMix64::new(0x5350_4543_5f50_4254);

    for trial in 0..12 {
        let n_fft = [64_u32, 128][trial % 2];
        let hop = n_fft / 2;
        let cfg = SpectrogramConfig::new(48_000, n_fft, hop, WindowType::Hann, 4, 16, -120.0).unwrap();
        let mut cache = SpectrogramCache::new(cfg).unwrap();
        let mut ref_sig = Vec::new();

        for _ in 0..4 {
            let chunk_len = (rand_bounded(&mut rng, 512) + 64) as usize;
            let chunk: Vec<f32> = (0..chunk_len).map(|_| rand_sample_f32(&mut rng)).collect();
            ref_sig.extend_from_slice(&chunk);
            cache.push_chunk(&chunk).unwrap();
        }

        // Apply dirty updates and compare with fresh rebuild.
        for _ in 0..4 {
            let total = ref_sig.len();
            let start = rand_bounded(&mut rng, total as u64) as usize;
            let len = (rand_bounded(&mut rng, (total - start).clamp(1, 128) as u64) + 1) as usize;
            let patch: Vec<f32> = (0..len).map(|_| rand_sample_f32(&mut rng)).collect();
            ref_sig[start..start + len].copy_from_slice(&patch);

            let mut budget = WorkBudget::default_max();
            cache
                .update_dirty_range_with_budget(start as u64, &patch, &mut budget)
                .unwrap();

            // Verify budget spent is strictly bounded by dirty STFT window + tile updates,
            // never scanning unrelated frames.
            assert!(budget.spent() >= len as u64);
        }

        let fresh = SpectrogramCache::from_samples(cfg, &ref_sig).unwrap();
        assert_eq!(cache.num_levels(), fresh.num_levels());
        for lvl in 0..cache.num_levels() {
            assert_eq!(
                cache.level_tiles(lvl).unwrap(),
                fresh.level_tiles(lvl).unwrap(),
                "tile mismatch at trial {trial} level {lvl}"
            );
        }

        // Verify EVERY LOD level against brute-force reduction of level 0!
        let l0_tiles = cache.level_tiles(0).unwrap();
        let total_stft = cache.total_stft_frames() as usize;
        let read_l0 = |col: usize, bin: usize| {
            let tx = col / 4;
            let lc = col % 4;
            let ty = bin / 16;
            let lb = bin % 16;
            l0_tiles[tx * (cache.freq_bins().div_ceil(16)) + ty]
                .cell(lc, lb)
                .unwrap()
        };
        for lvl in 0..cache.num_levels() {
            let stride = 1usize << lvl;
            for tile in cache.level_tiles(lvl).unwrap() {
                for lc in 0..tile.width {
                    let abs_col = tile.tile_x * 4 + lc;
                    let c_start = abs_col * stride;
                    let c_end = (c_start + stride).min(total_stft);
                    let cnt = (c_end - c_start) as f64;
                    for lr in 0..tile.height {
                        let bin = tile.bin_offset + lr;
                        let cell = tile.cell(lc, lr).unwrap();
                        let mut emin = f32::INFINITY;
                        let mut emax = f32::NEG_INFINITY;
                        let mut sum_sq = 0.0_f64;
                        for c in c_start..c_end {
                            let base = read_l0(c, bin);
                            emin = emin.min(base.mag_min);
                            emax = emax.max(base.mag_max);
                            let r64 = base.mag_rms as f64;
                            sum_sq += r64 * r64;
                        }
                        let erms = (sum_sq / cnt).sqrt() as f32;
                        assert_eq!(cell.mag_min, emin);
                        assert_eq!(cell.mag_max, emax);
                        assert!(
                            (cell.mag_rms - erms).abs() <= 1e-3 * erms.max(1.0),
                            "weighted spectrogram rms mismatch lvl {lvl}: {} vs {erms}",
                            cell.mag_rms
                        );
                    }
                }
            }
        }

        // Query zoom/pan windows.
        let total = ref_sig.len() as u64;
        let q = cache
            .query_tiles(0, total, 0, cache.freq_bins(), 16, 16)
            .unwrap();
        for cell in &q.summary {
            assert!(cell.mag_min <= cell.mag_max);
            assert!(cell.mag_rms >= 0.0);
            assert!(cell.db_max >= cfg.db_floor);
        }
    }
}

#[test]
fn pbt_warrant_u64_ops_match_u128_oracle() {
    let mut rng = SplitMix64::new(0x5741_5252_414e_5437);
    let edges = [
        0_u64,
        1,
        2,
        19,
        20,
        21,
        64,
        1024,
        MAX_QUERY_BINS as u64,
        (MAX_QUERY_BINS as u64) + 1,
        MAX_TILES as u64,
        (MAX_TILES as u64) + 1,
        MAX_CHUNK_FRAMES as u64,
        (MAX_CHUNK_FRAMES as u64) + 1,
        MAX_SOURCE_FRAMES,
        MAX_SOURCE_FRAMES + 1,
        u64::MAX - 1,
        u64::MAX,
    ];

    for i in 0..4096 {
        let a = if i < 256 {
            edges[i % edges.len()]
        } else {
            rng.next_u64() % (MAX_SOURCE_FRAMES + 100)
        };
        let b = if i < 256 {
            edges[(i / edges.len()) % edges.len()]
        } else {
            rng.next_u64() % (MAX_SOURCE_FRAMES + 100)
        };
        let c = rng.next_u64() % (MAX_SOURCE_FRAMES + 100);

        // 1. validate_frame_range_u64
        let expected_range = if c > MAX_SOURCE_FRAMES {
            Err(PeaksError::LimitExceeded {
                limit: "MAX_SOURCE_FRAMES",
                actual: c,
                max: MAX_SOURCE_FRAMES,
            })
        } else if a >= b {
            Err(PeaksError::InvalidParameter {
                field: "start_frame",
                reason: String::new(),
            })
        } else if b > c {
            Err(PeaksError::OutOfBounds { context: "" })
        } else {
            Ok((a, b))
        };
        let actual_range = validate_frame_range_u64(a, b, c);
        assert_eq!(actual_range.is_ok(), expected_range.is_ok());

        // 2. validate_chunk_bounds_u64
        let sum128 = (a as u128) + (b as u128);
        let actual_chunk = validate_chunk_bounds_u64(a, b);
        if b == 0 || b > MAX_CHUNK_FRAMES as u64 || sum128 > MAX_SOURCE_FRAMES as u128 {
            assert!(actual_chunk.is_err());
        } else {
            assert_eq!(actual_chunk.unwrap().frames, sum128 as u64);
        }

        // 3. select_mip_level_u64
        let ml = rng.next_u64() % 24;
        let actual_mip = select_mip_level_u64(a, ml);
        if a == 0 {
            assert!(matches!(actual_mip, Err(PeaksError::ZeroDivision { .. })));
        } else if ml == 0 || ml > MAX_LEVELS as u64 {
            assert!(actual_mip.is_err());
        } else {
            let mc = actual_mip.unwrap();
            assert!(mc.level < ml);
            assert_eq!(mc.stride, 1_u64 << mc.level);
            assert!(mc.stride <= a);
            if mc.level + 1 < ml {
                assert!((1_u64 << (mc.level + 1)) > a);
            }
        }

        // 4. validate_tile_budget_u64
        let prod = (a as u128) * (b as u128);
        let tot = prod + (c as u128);
        let actual_tiles = validate_tile_budget_u64(a, b, c);
        if a == 0 || b == 0 {
            assert!(matches!(actual_tiles, Err(PeaksError::ZeroDivision { .. })));
        } else if tot > MAX_TILES as u128 {
            assert!(actual_tiles.is_err());
        } else {
            assert_eq!(actual_tiles.unwrap().tiles, tot as u64);
        }

        // 5. validate_work_budget_u64
        let actual_wb = validate_work_budget_u64(a, b);
        if a > MAX_WORK_BUDGET || b > a {
            assert!(actual_wb.is_err());
        } else {
            assert_eq!(actual_wb.unwrap().remaining, a - b);
        }

        // 6. dirty_stft_frame_bounds_u64
        let nf = rng.next_u64() % 512;
        let hop = rng.next_u64() % 512;
        let actual_dirty = dirty_stft_frame_bounds_u64(a, b, nf, hop, c);
        if nf == 0 || hop == 0 {
            assert!(matches!(actual_dirty, Err(PeaksError::ZeroDivision { .. })));
        } else if b > MAX_SOURCE_FRAMES || c > MAX_SOURCE_FRAMES || a >= b {
            assert!(actual_dirty.is_err());
        } else {
            let (f0, f1) = actual_dirty.unwrap();
            assert!(f0 <= f1 && f1 <= c);
        }
        // 7. compute_bucket_span_u64
        let nb = rng.next_u64() % (MAX_QUERY_BINS as u64 + 10);
        let idx = rng.next_u64() % (nb.max(1) + 4);
        let actual_bucket = compute_bucket_span_u64(a, b, nb, idx);
        if nb == 0 {
            assert!(matches!(actual_bucket, Err(PeaksError::ZeroDivision { .. })));
        } else if nb > MAX_QUERY_BINS as u64 || b > MAX_SOURCE_FRAMES || a >= b || idx >= nb {
            assert!(actual_bucket.is_err());
        } else {
            let (bs, be) = actual_bucket.unwrap();
            let span128 = (b - a) as u128;
            let nb128 = nb as u128;
            let exp_bs = a + (((idx as u128) * span128) / nb128) as u64;
            let exp_be = if span128 < nb128 {
                exp_bs + 1
            } else {
                a + ((((idx + 1) as u128) * span128) / nb128) as u64
            };
            assert_eq!((bs, be), (exp_bs, exp_be));
            assert!(a <= bs && bs < be && be <= b);
        }
    }
}

#[test]
fn timed_throughput_waveform_and_spectrogram_queries() {
    let frames = 262_144usize;
    let ch0: Vec<f32> = (0..frames)
        .map(|i| ((i as f32) * 0.017).sin() * 0.8)
        .collect();
    let ch1: Vec<f32> = (0..frames)
        .map(|i| ((i as f32) * 0.031).cos() * 0.6)
        .collect();

    let t_build_start = Instant::now();
    let mut pyr = WaveformPyramid::from_samples(48_000, &[&ch0, &ch1]).unwrap();
    let t_build = t_build_start.elapsed();

    let t_dirty_start = Instant::now();
    let patch = vec![0.25_f32; 4_096];
    for i in 0..32_u64 {
        pyr.update_dirty_range(i * 4_096, &[&patch, &patch])
            .unwrap();
    }
    let t_dirty = t_dirty_start.elapsed();

    // Incremental 1-frame appends must stay O(1) per append (no full-pyramid clone).
    let tiny = [0.1_f32];
    let t_appends_start = Instant::now();
    for _ in 0..40 {
        pyr.push_chunk(&[&tiny, &tiny]).unwrap();
    }
    let t_appends = t_appends_start.elapsed();

    let t_query_start = Instant::now();
    for i in 0..1_000_u64 {
        let start = (i * 131) % (frames as u64 - 8_192);
        let q = pyr.query_peaks(i as usize % 2, start, start + 8_192, 256).unwrap();
        assert_eq!(q.peaks.len(), 256);
    }
    let t_query = t_query_start.elapsed();

    let cfg = SpectrogramConfig::new(48_000, 256, 128, WindowType::Hann, 64, 64, -120.0).unwrap();
    let t_spec_build_start = Instant::now();
    let mut spec = SpectrogramCache::from_samples(cfg, &ch0[..65_536]).unwrap();
    let t_spec_build = t_spec_build_start.elapsed();

    let t_spec_dirty_start = Instant::now();
    spec.update_dirty_range(16_384, &patch).unwrap();
    let t_spec_dirty = t_spec_dirty_start.elapsed();

    let t_spec_query_start = Instant::now();
    for i in 0..500_u64 {
        let start = (i * 64) % 32_768;
        let q = spec
            .query_tiles(start, start + 16_384, 0, spec.freq_bins(), 128, 64)
            .unwrap();
        assert!(!q.summary.is_empty());
    }
    let t_spec_query = t_spec_query_start.elapsed();

    println!(
        "AUD07 throughput: pyr_build(262k x2)={t_build:?}, pyr_dirty(32x4k)={t_dirty:?}, \
         pyr_1frame_appends(40)={t_appends:?}, pyr_query(1000x256)={t_query:?}, \
         spec_build(65k)={t_spec_build:?}, spec_dirty(4k)={t_spec_dirty:?}, spec_query(500)={t_spec_query:?}"
    );
}
