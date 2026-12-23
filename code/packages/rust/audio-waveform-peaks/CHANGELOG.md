# Changelog

## 0.1.0

- Round-2 audit fix (#710): eliminated whole-tile `existing.clone()` inside `SpectrogramCache` `stage_dirty_tile_patches` by staging contiguous dirty column strips per level and patching/resizing tiles in-place during `commit_staged_tile_patches` (`O(dirty_cols * freq_bins)` independent of `tile_frames`).
- Round-1 audit fixes (#706): incremental tail/dirty-tile staging in `WaveformPyramid::push_chunk` and `SpectrogramCache::{push_chunk, update_dirty_range}` (zero full-buffer `.clone()`), cumulative `MAX_ALLOC_BYTES` checks, direct `&mut WorkBudget` charging (spent work never rolled back) with upfront radix-2/Bluestein FFT and cloned-tile cell accounting plus `from_*_with_budget` entry points, weighted `mag_rms` across partial tail STFT columns, sample-rate match validation in `SpectrogramCache::from_pcm_audio`, CI-S16 `std::panic::set_hook` removal from `tests/generated/warrant_evidence.rs`, and `warrantEvidenceRow("audio-waveform-peaks")` registration in `code/programs/go/build-tool/repository_inputs.go`.

- Initial **AUD07** implementation of `audio-waveform-peaks`:
  - Bounded domain constants (`MAX_LEVELS = 20`, `MAX_CHANNELS = 16`, `MAX_SOURCE_FRAMES = 2^28`, `MAX_CHUNK_FRAMES = 2^20`, `MAX_TILES = 65_536`, `MAX_QUERY_BINS = 16_384`, `MAX_SAMPLE_AMPLITUDE = 1.0e6`, `MAX_WORK_BUDGET = 2^28`, `SUBNORMAL_THRESHOLD = 1.0e-30`).
  - Multi-channel [`WaveformPyramid`] with incremental `push_chunk`, `update_dirty_range`, `from_pcm_audio`, and `O(1)` zoom/pan `query_peaks` matching exact sample extrema (`min <= max`, `rms >= 0.0`).
  - 2D STFT [`SpectrogramCache`] using `dsp-stft` with bounded LOD tile summaries (`<= MAX_TILES`), incremental dirty-range STFT recompute, `O(1)` zoom/pan `query_tiles`, and upfront + per-loop [`WorkBudget`] enforcement (`0` uncharged full-buffer scans).
  - Zero-CVE hardening (`CWE-20`, `CWE-190/191`, `CWE-369` `ZeroDivision`, `CWE-400/407`, `CWE-674` zero recursion, `CWE-789` checked allocations, atomic rollback on error).
  - Exact-domain Warrant v1 contract (`validate_frame_range_u64`, `validate_chunk_bounds_u64`, `select_mip_level_u64`, `compute_bucket_span_u64`, `validate_tile_budget_u64`, `validate_work_budget_u64`, `dirty_stft_frame_bounds_u64`) bound via `evidence.bindings`.
  - Hostile-input suite (`tests/test_hostile_inputs.rs`), SplitMix64 brute-force-equivalence PBT + release throughput suite (`tests/test_pbt.rs`), `VER08b` runtime capability gate (`tests/runtime_capability.rs`), and full `VER01`/`VER04h`/`VER15` Warrant artifacts.
