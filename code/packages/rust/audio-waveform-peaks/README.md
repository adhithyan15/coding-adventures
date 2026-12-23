# audio-waveform-peaks

Strictly headless (zero UI widgets), pure, deterministic, `#![forbid(unsafe_code)]`, `#![warn(rust_2018_idioms)]` Rust crate implementing **AUD07**: multi-resolution waveform mipmap peak pyramid and 2D STFT spectrogram LOD tile cache with incremental dirty-range updates.

## Features

- **Waveform Mipmap Peak Pyramid (`waveform`)**:
  - [`WaveformPyramid`] maintains up to `MAX_LEVELS = 20` mipmap levels (`stride = 2^k` for `k in 0..20`) across `1..=MAX_CHANNELS` (`16`) channels and up to `MAX_SOURCE_FRAMES = 2^28` frames.
  - Incremental `push_chunk`, `update_dirty_range(start_frame, samples)`, `from_samples`, `from_samples_f64`, and `from_pcm_audio` via `pcm-audio`.
  - `O(1)` zoom/pan `query_peaks(channel, start_frame, end_frame, num_buckets)` selects the coarsest mip level with `stride <= bucket_frames.max(1)` and computes exact sample `min`/`max` extrema and non-negative FTZ-canonicalized `rms` per bucket.
- **2D STFT Spectrogram LOD Tile Cache (`spectrogram`)**:
  - [`SpectrogramCache`] delegates STFT framing to `dsp-stft` (`WindowType`, `stft`) and organizes magnitude/dB summaries (`SpectrogramCell { mag_min, mag_max, mag_rms, db_max }`) into bounded tiles (`<= MAX_TILES = 65_536`).
  - Incremental `push_chunk` and `update_dirty_range` recompute only overlapping STFT frames and propagate only affected ancestor tiles (`0` uncharged full-buffer scans).
  - `query_tiles(start_frame, end_frame, low_bin, high_bin, max_width, max_height)` delivers `O(1)` zoom/pan tile slices and downsampled summary grids.
- **Zero-CVE Hardening & Work Budget (`error`, `budget`)**:
  - Checked `u64`/`usize` arithmetic before every allocation (`CWE-190/789`), `MAX_SAMPLE_AMPLITUDE = 1.0e6`, FTZ canonicalization at `1.0e-30` (`-0.0 -> +0.0`), zero recursion (`CWE-674`), explicit [`PeaksError::ZeroDivision`] on zero divisors (`num_buckets == 0`, `stride == 0`, `hop_length == 0`, `n_fft == 0`), atomic rollback on error, and [`WorkBudget`] (`<= MAX_WORK_BUDGET = 2^28`) enforced upfront and inside every inner loop.

## Assurance & Verification

`audio-waveform-peaks` adopts `VER01` / `VER04h` / `VER15`:
- Pure computation (`required_capabilities.json` declares `"capabilities": []`, verified by `ca-capability-analyzer`, `effect_certificate.json`, and `tests/runtime_capability.rs`).
- Formal specification in `code/specs/audio-waveform-peaks.warrant` (mirrored byte-for-byte at `audio-waveform-peaks.warrant`), bound via `evidence.bindings`, verified by `tests/warrant_evidence.rs`, `warrant_negctl.py`, `warrant-oracle check`, and `assurance_report.json`.
