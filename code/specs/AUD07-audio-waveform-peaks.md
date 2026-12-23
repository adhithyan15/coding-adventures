# AUD07 — Headless Waveform Mipmap Peak Pyramid & 2D STFT Spectrogram LOD Cache (`audio-waveform-peaks`)

**Status**: V1 specification (`audio-waveform-peaks` Rust crate).

**Scope**: Strictly headless (zero UI widgets), pure, deterministic, `#![forbid(unsafe_code)]`, `#![warn(rust_2018_idioms)]`, zero-capability (`"capabilities": []`) multi-resolution audio waveform peak pyramid and 2D STFT spectrogram LOD tile cache:

1. **Bounded Domain & Numeric Hygiene (`src/error.rs`, `src/budget.rs`)**:
   - Upfront security caps against resource exhaustion (**CWE-400 / CWE-789**):
     - `MIN_CHANNELS = 1`, `MAX_CHANNELS = 16`
     - `MAX_LEVELS = 20` (mipmap strides $2^k$, $k \in 0..20$, i.e. `1..=524_288`)
     - `MAX_SOURCE_FRAMES = 268_435_456` (`2^28`)
     - `MAX_CHUNK_FRAMES = 1_048_576` (`2^20`)
     - `MAX_TILES = 65_536` (`2^16`)
     - `MAX_QUERY_BINS = 16_384` (`2^14`)
     - `MAX_SAMPLE_AMPLITUDE = 1.0e6`
     - `MAX_WORK_BUDGET = 268_435_456` (`2^28`)
     - `SUBNORMAL_THRESHOLD = 1.0e-30`
     - `MIN_SAMPLE_RATE_HZ = 8_000`, `MAX_SAMPLE_RATE_HZ = 384_000`
   - Every floating-point input validates `.is_finite()`, rejects non-finite `NaN` / `±Inf` and magnitudes `|x| > MAX_SAMPLE_AMPLITUDE`, and flushes `-0.0` and subnormal magnitudes (`|x| < SUBNORMAL_THRESHOLD`) to `+0.0` (FTZ canonicalization, **CWE-20**).
   - Checked `u64` / `usize` arithmetic before every allocation and index calculation (**CWE-190 / CWE-191 / CWE-789**), including cumulative `MAX_ALLOC_BYTES` (`512 MiB`) checks across all mipmap levels and spectrogram buffers/tiles.
   - Explicit `ZeroDivision` errors on zero divisors (`num_buckets == 0`, `stride == 0`, `hop_length == 0`, `n_fft == 0`, `tile_frames == 0`, `tile_bins == 0`, `max_width == 0`, `max_height == 0`).
   - Zero recursion (**CWE-674**): all mipmap construction, dirty-range propagation, segment-tree bucket reduction, and 2D tile queries are purely iterative.
   - `WorkBudget`: explicit per-call/shared work counter bounded by `MAX_WORK_BUDGET`, validated upfront (including window + radix-2/Bluestein FFT butterfly costs and cloned tile cell counts) and charged directly inside every inner loop (`0` uncharged full-buffer scans or `.clone()` copies).
   - Transactional atomicity: every mutating operation (`push_chunk`, `update_dirty_range`) validates all parameters, budgets, bounds, and samples before mutating state; on any `Err`, data state remains byte-for-byte unchanged while spent work remains charged to `WorkBudget`.

2. **Waveform Mipmap Peak Pyramid (`src/waveform.rs`)**:
   - `WaveformPeak { min: f32, max: f32, rms: f32 }` (finite, FTZ-canonicalized, bounded by `MAX_SAMPLE_AMPLITUDE`).
   - `WaveformPyramid`: multi-channel (`1..=MAX_CHANNELS`) mipmap hierarchy of up to `MAX_LEVELS = 20` levels (`stride = 2^k`).
   - Incremental construction (`push_chunk`, `push_chunk_f64`, `from_samples`, `from_pcm_audio`) and incremental dirty-range updates (`update_dirty_range(start_frame, samples)`) touching only the dirty slice and its ancestor blocks (`O(dirty_len + MAX_LEVELS)`).
   - `O(1)` zoom/pan `query_peaks(channel, start_frame, end_frame, num_buckets)` picks the coarsest mip level whose `stride <= bucket_frames.max(1)` and combines aligned mip blocks plus bounded edge remainders (`<= 2 * MAX_LEVELS` nodes per bucket for spans `<= 2^19`) so that across every mip level and query bucket:
     - `min <= max`
     - `rms >= 0.0` (with `+0.0` sign on silence)
     - `min` and `max` match the exact sample extrema over each bucket's covered span `[b_start, b_end)`.

3. **2D STFT Spectrogram LOD Tile Cache (`src/spectrogram.rs`)**:
   - `SpectrogramConfig { sample_rate_hz, n_fft, hop_length, window, tile_frames, tile_bins, db_floor }` using `dsp-stft` (`WindowType`, `stft`).
   - `SpectrogramCell { mag_min: f32, mag_max: f32, mag_rms: f32, db_max: f32 }` and `SpectrogramTile { level, tile_x, tile_y, stride, frame_offset, bin_offset, width, height, cells }`.
   - `SpectrogramCache`: maintains time-mip LOD tile hierarchy (`level in 0..MAX_LEVELS`, time stride `2^level` STFT frames per column, total tiles across all levels `<= MAX_TILES = 65_536`, `mag_rms^2` weighted by each column's actual covered level-0 STFT frame count). `from_pcm_audio` validates sample-rate agreement against `SpectrogramConfig`.
   - `push_chunk(samples)` and `update_dirty_range(start_frame, samples)`: recomputes ONLY the overlapping STFT frames (`[first_stft_frame, last_stft_frame_excl)`) via `dsp_stft::stft` in bounded chunks, updates affected level-0 tiles, and propagates dirty tile columns upward (`0` uncharged full-buffer scans).
   - `query_tiles(start_frame, end_frame, low_bin, high_bin, max_width, max_height)`: selects the coarsest time-LOD level whose `stride <= target_time_stride` for `O(1)` zoom/pan spectrogram rendering, returning the intersecting LOD tiles and a downsampled summary grid (`<= max_width * max_height` cells) while enforcing `WorkBudget` upfront and per inner loop.

4. **Exact-Domain Warrant Contract (`code/specs/audio-waveform-peaks.warrant`)**:
   Seven pure `u64` validation and geometry operations formalized in Warrant v1 and bound via `evidence.bindings`:
   1. `validate_frame_range_u64(start_frame, end_frame, total_frames) -> Result<(U64, U64), PeaksError>`
   2. `validate_chunk_bounds_u64(current_frames, chunk_frames) -> Result<FrameTotal, PeaksError>`
   3. `select_mip_level_u64(bucket_frames, max_levels) -> Result<MipChoice, PeaksError>`
   4. `compute_bucket_span_u64(start_frame, end_frame, num_buckets, bucket_idx) -> Result<(U64, U64), PeaksError>`
   5. `validate_tile_budget_u64(tiles_x, tiles_y, existing_tiles) -> Result<TileCount, PeaksError>`
   6. `validate_work_budget_u64(remaining, requested) -> Result<BudgetRemaining, PeaksError>`
   7. `dirty_stft_frame_bounds_u64(dirty_start, dirty_end, n_fft, hop_length, total_stft_frames) -> Result<(U64, U64), PeaksError>`

## Relationship to Existing Specs

`AUD07` sits alongside `AUD01` (`audio-edit-core`), `DSP05` (`dsp-stft`), and `MUS01` Stage 5 (`pcm-audio`), depending only on `dsp-stft` and `pcm-audio` and never touching `dsp-filters/` or `audio-mixer-realtime/`.

## CWE Hardening Summary

| Constant | Value | Purpose / CWE |
|---|---|---|
| `MAX_LEVELS` | `20` | Maximum mipmap hierarchy depth (`stride = 2^k`, `k in 0..20`) (**CWE-400 / CWE-674**) |
| `MAX_CHANNELS` | `16` | Maximum audio channels per pyramid (**CWE-400**) |
| `MAX_SOURCE_FRAMES` | `268435456` | Maximum source audio frames (`2^28`) (**CWE-400**) |
| `MAX_CHUNK_FRAMES` | `1048576` | Maximum frames per `push_chunk` / `update_dirty_range` call (**CWE-400**) |
| `MAX_TILES` | `65536` | Maximum 2D spectrogram LOD tiles across all levels (**CWE-400 / CWE-789**) |
| `MAX_QUERY_BINS` | `16384` | Maximum query buckets, FFT size, or render grid width/height (**CWE-400**) |
| `MAX_SAMPLE_AMPLITUDE` | `1.0e6` | Maximum absolute sample amplitude (**CWE-20**) |
| `MAX_WORK_BUDGET` | `268435456` | Maximum work units charged per `WorkBudget` (**CWE-400 / CWE-407**) |
| `SUBNORMAL_THRESHOLD` | `1.0e-30` | FTZ threshold for canonicalizing subnormals and `-0.0` (**CWE-20**) |
